use super::managed_tests::{Scene, feeds, ids, next, scene};
use super::*;
use crate::agents::{self as records, Snapshot};
use crate::harness::fake_t3::{fail, ok};
use crate::{Permissions, TaskChange};
use std::time::Duration;

const TASKS: &str = "scheduledTasks.subscribe";
const THREADS: &str = "orchestration.getThreadLinkMetadata";

fn routine(id: &str) -> Value {
    let mut routine = feeds();
    routine["id"] = json!(id);
    routine
}

async fn with(ids: &[&str]) -> Scene {
    let scene = scene(Permissions::FullAccess).await;
    let shared = &scene.session.shared;
    let routines: Vec<_> = ids.iter().map(|id| routine(id)).collect();
    for routine in &routines {
        liquid::record(&shared.store.db(), routine, routine).unwrap();
    }
    let seen = Snapshot {
        routines: routines.iter().map(records::observed_routine).collect(),
        ..Default::default()
    };
    records::set_seen(&shared.store.db(), &scene.agent.id, &seen).unwrap();
    *crate::util::lock(&scene.tasks) = routines;
    scene
}

impl Scene {
    fn list(&self, ids: &[&str]) {
        let tasks: Vec<_> = ids.iter().map(|id| routine(id)).collect();
        crate::util::lock(&self.tasks).clone_from(&tasks);
        self.fake.push(TASKS, vec![json!({"tasks": tasks})]);
    }

    fn threads(&self, there: Value) {
        *crate::util::lock(&self.there) = Some(there);
    }

    fn switches(&self, to: &str) {
        let db = self.session.shared.store.db();
        records::advance(&db, &self.agent.id, to, "thread-1").unwrap();
        drop(db);
        super::agents::announce(&self.session.shared);
    }

    fn forgets(&self, id: &str) {
        let db = self.session.shared.store.db();
        let mut seen = records::seen(&db, &self.agent.id).unwrap();
        seen.routines.retain(|routine| routine["id"] != id);
        records::set_seen(&db, &self.agent.id, &seen).unwrap();
    }

    fn settles(&self) {
        records::settle(&self.session.shared.store.db(), &self.agent.id).unwrap();
        super::agents::announce(&self.session.shared);
    }

    fn may_miss(&self, unfinished: bool) -> Value {
        let (agent, title) = (&self.agent.id, &self.agent.title);
        json!([{"agent": agent, "title": title, "unfinished": unfinished}])
    }

    async fn watched(&self, look: impl AsyncFnOnce(&mut Shown)) {
        let (out, shown) = Outgoing::new();
        let watching = liquid::watch(&self.session.shared, None, &out, 7);
        let mut shown = Shown(shown);
        tokio::select! {
            ended = watching => panic!("{ended:?}"),
            () = look(&mut shown) => {}
        }
    }
}

struct Shown(mpsc::Receiver<(Message, OwnedSemaphorePermit)>);

impl Shown {
    async fn is(&mut self, expected: &[&str], may_miss: &Value) {
        let frame = next(&mut self.0).await;
        let list = frame.get("ok").unwrap_or(&frame["item"]);
        assert_eq!(ids(&list["tasks"]), expected);
        assert_eq!(list["may_miss"], *may_miss);
    }

    async fn stays(&mut self) {
        let more = tokio::time::timeout(Duration::from_millis(300), self.0.recv()).await;
        assert!(more.is_err(), "{:?}", more.unwrap().map(|(frame, _)| frame));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_list_says_which_agent_may_miss_routines_until_its_switch_ends() {
    let scene = with(&["feeds", "mail"]).await;
    scene
        .watched(async |shown| {
            let none = json!([]);
            shown.is(&["feeds", "mail"], &none).await;
            scene.threads(json!({}));
            scene.list(&[]);
            shown.is(&[], &scene.may_miss(false)).await;
            shown.stays().await;
            scene.switches("thread-2");
            shown.is(&[], &scene.may_miss(true)).await;
            scene.list(&["feeds"]);
            shown.is(&["feeds"], &scene.may_miss(true)).await;
            shown.stays().await;

            scene.forgets("mail");
            scene.settles();
            shown.is(&["feeds"], &none).await;
            shown.stays().await;
        })
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_list_holds_what_came_with_a_move_until_a_person_starts_it_and_only_counts_others() {
    let scene = with(&[]).await;
    let mut came = routine("mail");
    came["enabled"] = json!(false);
    let shared = &scene.session.shared;
    crate::routines::arrived(&shared.store.db(), &scene.agent.id, &came, true).unwrap();
    let left = routine("left");
    liquid::record(&shared.store.db(), &left, &left).unwrap();
    crate::routines::moved(&shared.store.db(), std::slice::from_ref(&left)).unwrap();
    let mut passed = routine("passed");
    passed["enabled"] = json!(false);
    crate::routines::arrived(&shared.store.db(), &scene.agent.id, &passed, true).unwrap();
    crate::routines::moved(&shared.store.db(), std::slice::from_ref(&passed)).unwrap();
    let mut foreign = routine("foreign");
    foreign["title"] = json!("Payroll");
    crate::util::lock(&scene.tasks).extend([came, left, passed, foreign]);
    scene
        .watched(async |shown| {
            let first = &next(&mut shown.0).await["ok"];
            assert_eq!(ids(&first["tasks"]), [""; 0]);
            let waiting = &first["waiting"][0];
            assert_eq!(waiting["agent"], scene.agent.id);
            assert_eq!(waiting["arrived"]["routine"]["id"], "mail");
            assert_eq!(waiting["arrived"]["starts"], true);
            assert_eq!(first["outside"], 1);
            assert!(!first.to_string().contains("Payroll"));

            let came = routine("mail");
            let identity = ("mail", came["createdAt"].as_str().unwrap());
            crate::routines::give_to_liquid(&shared.store.db(), identity).unwrap();
            scene.list(&["mail"]);
            let started = &next(&mut shown.0).await["item"];
            assert_eq!(ids(&started["tasks"]), ["mail"]);
            assert_eq!(started["waiting"], json!([]));
            assert_eq!(started["outside"], 0);
        })
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_routine_deleted_from_a_living_thread_is_not_missing() {
    let scene = with(&["feeds", "mail"]).await;
    let none = json!([]);
    scene
        .watched(async |shown| {
            shown.is(&["feeds", "mail"], &none).await;
            scene.threads(json!({"thread-1": {"archivedAt": "2026-01-02T00:00:00.000Z"}}));
            for left in [&["feeds"][..], &[]] {
                scene.list(left);
                shown.is(left, &scene.may_miss(false)).await;
                shown.is(left, &none).await;
                shown.stays().await;
            }
        })
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_without_a_routine_of_liquid_is_never_named() {
    let scene = with(&["feeds"]).await;
    scene.sql("UPDATE routine SET manager = 'host'");
    let none = json!([]);
    scene
        .watched(async |shown| {
            shown.is(&[], &none).await;
            scene.list(&[]);
            shown.is(&[], &none).await;
            scene.switches("thread-2");
            shown.stays().await;
        })
        .await;
    assert!(scene.fake.payloads(THREADS).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn lists_go_on_while_t3_does_not_say_whether_a_thread_exists() {
    let scene = with(&["feeds", "mail"]).await;
    let none = json!([]);
    *crate::util::lock(&scene.there) = None;
    scene
        .watched(async |shown| {
            shown.is(&["feeds", "mail"], &none).await;
            let adding = scene.session.shared.agents.serial.lock().await;
            for left in [&["feeds"][..], &[], &["mail"]] {
                scene.list(left);
                shown.is(left, &scene.may_miss(false)).await;
            }
            assert_eq!(scene.fake.payloads(THREADS).len(), 1);
            drop(adding);
            let there = json!({"thread-1": {}});
            let earlier = scene.fake.request_id(THREADS);
            scene.fake.answer(ok(&earlier, there.clone()));
            scene.asked(2).await;
            shown.stays().await;
            let again = scene.fake.request_id(THREADS);
            scene.fake.answer(ok(&again, there));
            shown.is(&["mail"], &none).await;
        })
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_stays_named_while_its_thread_cannot_be_checked() {
    let scene = with(&["feeds"]).await;
    *crate::util::lock(&scene.there) = None;
    scene
        .watched(async |shown| {
            shown.is(&["feeds"], &json!([])).await;
            scene.list(&[]);
            shown.is(&[], &scene.may_miss(false)).await;
            scene.asked(1).await;
            let refused = json!([{"_tag": "Die", "defect": "no answer"}]);
            scene
                .fake
                .answer(fail(&scene.fake.request_id(THREADS), refused));
            shown.stays().await;
            scene.list(&["feeds"]);
            shown.is(&["feeds"], &json!([])).await;
        })
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn liquids_own_deletion_leaves_no_agent_named() {
    let scene = with(&["feeds"]).await;
    let delete = Call::Host(HostCall::ChangeTask {
        id: "feeds".into(),
        created_at: feeds()["createdAt"].as_str().unwrap().into(),
        change: TaskChange::Delete,
    });
    let delete = Call::Liquid(Box::new(delete));
    scene.session.call(delete).await.unwrap();
    crate::util::lock(&scene.tasks).clear();
    let checked = scene.fake.payloads(THREADS).len();
    scene
        .watched(async |shown| {
            shown.is(&[], &json!([])).await;
            shown.stays().await;
        })
        .await;
    assert_eq!(scene.fake.payloads(THREADS).len(), checked);
}

impl Scene {
    async fn asked(&self, times: usize) {
        let asked = async {
            while self.fake.payloads(THREADS).len() < times {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        let asked = tokio::time::timeout(Duration::from_secs(5), asked).await;
        asked.expect("the thread is checked again");
    }
}
