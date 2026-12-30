use super::{Dir, Permissions, Store, agents, new_agent};
use crate::arrival;
use crate::routines;
use crate::service::adoption::{place_routines, remove_copies};
use crate::service::agents::{Watchers, remove_routines, retune, return_routines};
use crate::service::liquid;
use crate::tests::fake_t3::{Fake, chunk, fail, ok};
use crate::tests::thread::{follow_answering, projection};
use crate::{Agent, TASK_CHANGED, Thread};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

const CREATED: &str = "2026-01-01T00:00:00.000Z";
const REPLACED: &str = "2026-01-02T00:00:00.000Z";
const SAVED: &str = "2026-01-03T00:00:00.000Z";
const DELETE: &str = "scheduledTasks.delete";
const UPSERT: &str = "scheduledTasks.upsert";

fn task(id: &str, thread: &str) -> Value {
    json!({
        "id":id, "createdAt":CREATED, "updatedAt":CREATED, "title":id, "prompt":"poll",
        "enabled":true, "schedule":{"type":"interval","everyMs":300000}, "threadId":thread,
        "threadMode":"continue", "runtimeMode":"full-access", "projectId":"project-1",
        "sendMode":"queue"
    })
}

fn direct(thread: &str) -> Value {
    let mut task = task("later", thread);
    task["createdAt"] = json!(REPLACED);
    task["updatedAt"] = json!(REPLACED);
    task["prompt"] = json!("A person's own task");
    task
}

struct Scene {
    home: Dir,
    store: Store,
    agent: Agent,
    fake: Fake,
    thread: Thread,
    tasks: Tasks,
}

fn write(tasks: &mut Vec<Value>, tag: &str, request: &Value) -> Result<Value, &'static str> {
    let place = tasks.iter().position(|task| task["id"] == request["id"]);
    if tag == DELETE {
        tasks.remove(place.ok_or("Schedule task not found.")?);
        return Ok(json!({"id":request["id"]}));
    }
    if request["title"] == "Refused" {
        return Err("refused");
    }
    if place.is_none() && request["requireExisting"] == true {
        return Err("Schedule task not found.");
    }
    let mut saved = request.clone();
    saved["updatedAt"] = json!(SAVED);
    saved["createdAt"] = match place {
        Some(place) => tasks.remove(place)["createdAt"].clone(),
        None => json!(SAVED),
    };
    tasks.push(saved.clone());
    Ok(json!({"task":saved}))
}

type Tasks = Arc<Mutex<Vec<Value>>>;

async fn answering(
    listed: Vec<Value>,
    before_write: impl Fn(usize, &Value, &mut Vec<Value>) + Send + 'static,
) -> (Fake, Thread, Tasks) {
    let tasks = Arc::new(Mutex::new(listed));
    let (held, writes) = (tasks.clone(), AtomicUsize::new(0));
    let (fake, thread) =
        follow_answering(
            projection(json!({})),
            1,
            move |tag, request, id| match tag {
                "scheduledTasks.subscribe" => {
                    vec![chunk(id, vec![json!({"tasks":*held.lock().unwrap()})])]
                }
                DELETE | UPSERT => {
                    let mut tasks = held.lock().unwrap();
                    before_write(writes.fetch_add(1, Ordering::Relaxed), request, &mut tasks);
                    vec![match write(&mut tasks, tag, request) {
                        Ok(answer) => ok(id, answer),
                        Err(error) => fail(id, json!(error)),
                    }]
                }
                _ => vec![ok(id, json!({}))],
            },
        )
        .await;
    (fake, thread, tasks)
}

async fn scene(listed: Vec<Value>, replaced_at: usize, replacement: Value) -> Scene {
    let home = Dir::new();
    let store = Store::open(&home.join("meta-harness.sqlite")).unwrap();
    let new = new_agent(Permissions::FullAccess);
    let id = agents::create(&store.db(), &home, &new, "old").unwrap().id;
    agents::advance(&store.db(), &id, "thread-1", "old").unwrap();
    let agent = agents::get(&store.db(), &home, &id).unwrap().unwrap();
    let mut seen = agents::seen(&store.db(), &id).unwrap();
    for id in ["first", "later"] {
        let task = task(id, "old");
        liquid::record(&store.db(), &task, &task).unwrap();
        seen.routines.push(agents::observed_routine(&task));
    }
    agents::set_seen(&store.db(), &id, &seen).unwrap();
    let (fake, thread, tasks) = answering(listed, move |write, _, tasks| {
        if write == replaced_at {
            tasks.retain(|task| task["id"] != "later");
            tasks.push(replacement.clone());
        }
    })
    .await;
    Scene {
        home,
        store,
        agent,
        fake,
        thread,
        tasks,
    }
}

impl Scene {
    fn written(&self, tag: &str) -> Vec<Value> {
        let writes = self.fake.payloads(tag);
        writes.iter().map(|write| write["id"].clone()).collect()
    }

    fn kept(&self, replacement: &Value) {
        assert!(self.tasks.lock().unwrap().contains(replacement));
        self.unclaimed(replacement);
    }

    fn unclaimed(&self, replacement: &Value) {
        let db = self.store.db();
        assert_eq!(routines::manager(&db, replacement).unwrap(), None);
        assert!(routines::is_liquids(&db, &task("later", "old")).unwrap());
        let seen = agents::seen(&db, &self.agent.id).unwrap().routines;
        assert!(seen.contains(&agents::observed_routine(&task("later", "old"))));
    }

    async fn returned(&self) -> Result<(), String> {
        let watchers = Watchers::default();
        return_routines(&self.store, &watchers, &self.agent, "old", &self.thread).await
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn removing_an_agent_keeps_a_task_that_replaced_its_routine_meanwhile() {
    for liquid in [false, true] {
        let listed = ["first", "later"].map(|id| task(id, "thread-1"));
        let new = direct("thread-1");
        let scene = scene(listed.to_vec(), 0, new.clone()).await;
        let remove = || remove_routines(&scene.store, &scene.agent, &scene.thread, liquid);
        let result = remove().await;
        assert_eq!(scene.written(DELETE), ["first"]);
        assert_eq!(result.unwrap_err(), TASK_CHANGED);
        scene.kept(&new);
        remove().await.unwrap();
        assert_eq!(scene.written(DELETE), ["first"]);
        scene.kept(&new);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn returning_routines_never_overwrites_a_task_that_took_an_id_meanwhile() {
    let listed = ["first", "later"].map(|id| task(id, "old"));
    let mut edited = listed[1].clone();
    edited["prompt"] = json!("A person's edit");
    for (listed, new) in [
        (listed.to_vec(), direct("old")),
        (listed.to_vec(), direct("elsewhere")),
        (Vec::new(), direct("elsewhere")),
    ] {
        let scene = scene(listed, 0, new.clone()).await;
        let result = scene.returned().await;
        assert_eq!(scene.written(UPSERT), ["first"]);
        assert!(result.is_err());
        scene.kept(&new);
    }
    let scene = scene(listed.to_vec(), 0, edited.clone()).await;
    let result = scene.returned().await;
    assert_eq!(scene.written(UPSERT), ["first"]);
    assert!(result.is_err());
    assert!(scene.tasks.lock().unwrap().contains(&edited));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_task_that_t3_overwrote_instead_of_creating_is_not_told_as_returned() {
    let new = direct("elsewhere");
    let scene = scene(Vec::new(), 1, new.clone()).await;
    let result = scene.returned().await;
    assert_eq!(scene.written(UPSERT), ["first", "later"]);
    assert!(result.is_err());
    scene.unclaimed(&new);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_changed_model_never_reaches_a_task_that_replaced_a_routine_meanwhile() {
    for (replaced_at, written) in [(0, vec!["first"]), (1, vec!["first", "later"])] {
        let listed = ["first", "later"].map(|id| task(id, "thread-1"));
        let new = direct("thread-1");
        let scene = scene(listed.to_vec(), replaced_at, new.clone()).await;
        let mode = Some(Permissions::Supervised);
        let threads = std::slice::from_ref(&scene.thread);
        let model = &scene.agent.model;
        let result = retune(&scene.store, &scene.agent, threads, model, mode, false).await;
        assert_eq!(scene.written(UPSERT), written);
        assert!(result.unwrap_err().contains(TASK_CHANGED));
        let kept = agents::get(&scene.store.db(), &scene.home, &scene.agent.id).unwrap();
        assert_eq!(kept.unwrap().permissions, Permissions::FullAccess);
        scene.unclaimed(&new);
        if replaced_at == 0 {
            scene.kept(&new);
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_changed_model_keeps_what_changed_on_a_later_routine_meanwhile() {
    let listed = ["first", "later"].map(|id| task(id, "thread-1"));
    let mut stopped = listed[1].clone();
    stopped["enabled"] = json!(false);
    stopped["runtimeMode"] = json!("approval-required");
    let moved = task("later", "elsewhere");
    let mut kept = Vec::new();
    for (new, liquid) in [(&stopped, false), (&stopped, true), (&moved, false)] {
        let scene = scene(listed.to_vec(), 0, new.clone()).await;
        let mut model = scene.agent.model.clone();
        model.model = "another-model".into();
        let threads = std::slice::from_ref(&scene.thread);
        let result = retune(&scene.store, &scene.agent, threads, &model, None, liquid).await;
        let tasks = scene.tasks.lock().unwrap();
        let later = tasks.iter().find(|task| task["id"] == "later").unwrap();
        let same = ["enabled", "runtimeMode", "threadId"].map(|key| later[key] == new[key]);
        kept.push((result.is_ok(), scene.written(UPSERT).len(), same));
    }
    let same = [true; 3];
    assert_eq!(kept, [(true, 2, same), (false, 1, same), (false, 1, same)]);
}

#[tokio::test(flavor = "multi_thread")]
async fn routines_arrive_switched_off_and_a_retry_places_the_same_copies() {
    let home = Dir::new();
    let store = Store::open(&home.join("meta-harness.sqlite")).unwrap();
    let id = arrival::begin(&store.db(), "thread-1").unwrap();
    let own = direct("thread-1");
    let (fake, thread, tasks) = answering(vec![own.clone()], |_, _, _| {}).await;
    let place = async |carried: &[Value]| {
        place_routines(&store, &thread, &id, carried, Permissions::FullAccess).await
    };
    let mut routines = ["first", "later", "other"].map(|name| task(name, "elsewhere"));
    routines[0]["threadMode"] = json!("fresh_session");
    routines[1]["threadMode"] = json!("unknown");
    routines[2]["enabled"] = json!(false);
    let placed = place(&routines).await.unwrap();
    let field = |tasks: &[Value], key: &str| {
        let fields = tasks.iter().map(|task| task[key].clone());
        json!(fields.collect::<Vec<_>>())
    };
    assert_eq!(field(&placed, "enabled"), json!([true, true, false]));
    let modes = json!(["fresh_session", "continue", "continue"]);
    assert_eq!(field(&placed, "threadMode"), modes);
    assert_eq!(field(&fake.payloads(UPSERT), "threadMode"), modes);

    for task in tasks.lock().unwrap().iter_mut() {
        task["enabled"] = json!(true);
    }
    routines[0]["prompt"] = json!("Another prompt");
    let again = place(&routines[..2]).await.unwrap();
    assert_eq!(field(&again, "createdAt"), json!([SAVED, SAVED]));
    let left = tasks.lock().unwrap().clone();
    assert_eq!(
        left.len(),
        3,
        "the copy that no longer goes along is removed"
    );
    assert_eq!(left[0]["id"], own["id"]);
    assert_eq!(field(&left[1..], "enabled"), json!([false, false]));
    assert_eq!(left[1]["prompt"], "Another prompt");

    routines[0]["title"] = json!("Refused");
    assert!(place(&routines).await.unwrap_err().contains("refused"));
    let copies = arrival::copies(&store.db(), &id).unwrap();
    remove_copies(&thread, &copies).await.unwrap();
    assert_eq!(field(&tasks.lock().unwrap(), "id"), json!([own["id"]]));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_routine_keeps_a_live_destination_in_the_new_thread_it_returns_to() {
    let listed = ["first", "later"].map(|id| {
        let mut task = task(id, "old");
        task["threadMode"] = json!("fresh_session");
        task
    });
    for (listed, mode) in [(listed.to_vec(), "fresh_session"), (Vec::new(), "continue")] {
        let scene = scene(listed, usize::MAX, Value::Null).await;
        scene.returned().await.unwrap();
        let writes = scene.fake.payloads(UPSERT);
        assert_eq!(writes.len(), 2);
        for write in writes {
            assert_eq!(write["threadId"], "thread-1");
            assert_eq!(write["threadMode"], mode);
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_routine_made_again_keeps_only_a_destination_that_was_known() {
    let scene = scene(Vec::new(), usize::MAX, Value::Null).await;
    let kept = |id: &str, mode: Option<&str>| {
        let mut copy = agents::observed_routine(&task(id, "old"));
        if let Some(mode) = mode {
            copy["threadMode"] = json!(mode);
        }
        copy
    };
    let mut seen = agents::seen(&scene.store.db(), &scene.agent.id).unwrap();
    seen.routines = vec![
        kept("first", Some("fresh_session")),
        kept("later", Some("continue")),
        kept("unknown", None),
        kept("elsewhere", Some("new_thread")),
    ];
    for task in &seen.routines {
        liquid::record(&scene.store.db(), task, task).unwrap();
    }
    agents::set_seen(&scene.store.db(), &scene.agent.id, &seen).unwrap();
    scene.returned().await.unwrap();
    let modes = |tasks: &[Value]| {
        let mode = |task: &Value| task["threadMode"].as_str().unwrap_or_default().to_owned();
        tasks.iter().map(mode).collect::<Vec<_>>()
    };
    let expected = ["fresh_session", "continue", "continue", "continue"];
    let writes = scene.fake.payloads(UPSERT);
    assert_eq!(modes(&writes), expected);
    assert!(writes.iter().all(|write| write["threadId"] == "thread-1"));
    assert!(writes.iter().all(|write| write["creationSource"].is_null()));
    let seen = agents::seen(&scene.store.db(), &scene.agent.id).unwrap();
    assert_eq!(modes(&seen.routines), expected);
}
