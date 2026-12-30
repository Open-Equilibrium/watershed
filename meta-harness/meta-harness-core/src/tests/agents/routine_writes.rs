use super::{Dir, Permissions, Store, agents, new_agent};
use crate::api::ThreadCall;
use crate::service::agents::{remove_routine, retune};
use crate::service::liquid;
use crate::tests::fake_t3::{Fake, chunk, ok};
use crate::tests::thread::{follow_answering, projection};
use crate::{Agent, Delivery, Thread};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, Ordering};

const CREATED: &str = "2026-01-01T00:00:00.000Z";
const LATER: &str = "2026-01-02T00:00:00.000Z";

fn task(id: &str, created: &str) -> Value {
    json!({
        "id":id, "createdAt":created, "title":"Poll", "prompt":"poll", "enabled":true,
        "schedule":{"type":"interval","everyMs":300000}, "threadId":"thread-1",
        "threadMode":"continue", "runtimeMode":"full-access", "projectId":"project-1",
        "sendMode":"queue"
    })
}

async fn after_preflight(home: &Dir, next: Vec<Value>) -> (Store, Agent, Fake, Thread) {
    let store = Store::open(&home.join("meta-harness.sqlite")).unwrap();
    let agent = agents::create(
        &store.db(),
        home,
        &new_agent(Permissions::FullAccess),
        "thread-1",
    )
    .unwrap();
    crate::routines::give_to_liquid(&store.db(), ("poll", CREATED)).unwrap();
    let first = AtomicBool::new(true);
    let (fake, thread) =
        follow_answering(
            projection(json!({})),
            1,
            move |tag, request, id| match tag {
                "scheduledTasks.subscribe" => {
                    let list = if first.swap(false, Ordering::Relaxed) {
                        json!({"tasks":[task("poll", CREATED)]})
                    } else {
                        json!({"tasks":next})
                    };
                    vec![chunk(id, vec![list])]
                }
                _ => {
                    let created = if request["id"] == "poll" {
                        CREATED
                    } else {
                        LATER
                    };
                    let saved = json!({"id":request["id"], "createdAt":created});
                    vec![ok(id, json!({"task":saved}))]
                }
            },
        )
        .await;
    let list = thread.task_list().await.unwrap();
    let saved = liquid::automation(&store, &list, thread.id(), ("poll", CREATED), true).unwrap();
    assert_eq!(agents::routine_identity(saved), Some(("poll", CREATED)));
    (store, agent, fake, thread)
}

#[tokio::test(flavor = "multi_thread")]
async fn liquid_retune_rejects_a_foreign_addition_on_a_generic_profile() {
    let home = Dir::new();
    let (store, agent, fake, thread) =
        after_preflight(&home, vec![task("poll", CREATED), task("new", LATER)]).await;
    let mut model = agent.model.clone();
    model.model = "another-model".into();
    let result = retune(&store, &agent, &[thread], &model, None, true).await;
    let writes = fake.payloads("scheduledTasks.upsert");
    assert!(writes.is_empty(), "{} writes", writes.len());
    assert!(result.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn liquid_removal_rejects_a_replacement() {
    let home = Dir::new();
    let (store, _, fake, thread) = after_preflight(&home, vec![task("poll", LATER)]).await;
    let result = remove_routine(&thread, ("poll", CREATED), Some(&store)).await;
    assert!(fake.payloads("scheduledTasks.delete").is_empty());
    assert_eq!(result.unwrap_err(), crate::TASK_CHANGED);
}

async fn set_delivery(store: &Store, thread: &Thread) -> Result<Value, String> {
    let call = ThreadCall::SetAutomationDelivery {
        id: "poll".into(),
        created_at: CREATED.into(),
        delivery: Delivery::SteerOrStart,
    };
    let allowed = liquid::allowed(store, true, true);
    thread.change_automation(&call, &allowed).await
}

#[tokio::test(flavor = "multi_thread")]
async fn liquid_delivery_rejects_a_replacement() {
    let home = Dir::new();
    let (store, _, fake, thread) = after_preflight(&home, vec![task("poll", LATER)]).await;
    let result = set_delivery(&store, &thread).await;
    assert!(fake.payloads("scheduledTasks.upsert").is_empty());
    assert_eq!(result.unwrap_err(), crate::TASK_CHANGED);
}

#[tokio::test(flavor = "multi_thread")]
async fn liquid_run_now_rejects_a_replacement_before_checking_tools() {
    let home = Dir::new();
    let (store, _, _fake, thread) = after_preflight(&home, vec![task("poll", LATER)]).await;
    let list = thread.task_list().await.unwrap();
    let result = liquid::automation(&store, &list, thread.id(), ("poll", CREATED), true);
    assert_eq!(result.unwrap_err(), crate::TASK_CHANGED);
}

#[tokio::test(flavor = "multi_thread")]
async fn retuning_only_ever_lowers_a_foreign_routine_and_never_adopts_it() {
    use Permissions::{Auto, AutoAcceptEdits, FullAccess, Supervised};
    for (managed, liquid, before, mode, held, foreign) in [
        (true, true, FullAccess, None, FullAccess, None),
        (true, false, FullAccess, None, FullAccess, None),
        (false, false, FullAccess, None, FullAccess, None),
        (
            true,
            false,
            FullAccess,
            Some(Supervised),
            FullAccess,
            Some(Supervised),
        ),
        (
            false,
            false,
            FullAccess,
            Some(Supervised),
            FullAccess,
            Some(Supervised),
        ),
        (
            false,
            false,
            Auto,
            Some(AutoAcceptEdits),
            FullAccess,
            Some(AutoAcceptEdits),
        ),
        (false, false, Supervised, Some(FullAccess), Supervised, None),
        (
            false,
            false,
            FullAccess,
            Some(AutoAcceptEdits),
            Supervised,
            None,
        ),
        (true, false, Supervised, Some(Auto), FullAccess, None),
        (false, false, Supervised, Some(Auto), FullAccess, None),
        (false, false, Auto, Some(Auto), FullAccess, None),
    ] {
        let home = Dir::new();
        let mut new = task("new", LATER);
        new["modelSelection"] = json!({"instanceId":"kept","model":"kept"});
        new["runtimeMode"] = json!(held.mode());
        let (store, mut agent, fake, thread) =
            after_preflight(&home, vec![task("poll", CREATED), new.clone()]).await;
        agent.permissions = before;
        if managed {
            store
                .db()
                .execute("INSERT INTO liquid_agent VALUES (?1)", [&agent.id])
                .unwrap();
        }
        let mut model = agent.model.clone();
        model.model = "another-model".into();
        let threads = std::slice::from_ref(&thread);
        retune(&store, &agent, threads, &model, mode, liquid)
            .await
            .unwrap();
        let writes = fake.payloads("scheduledTasks.upsert");
        assert_eq!(writes[0]["id"], "poll");
        assert_eq!(writes[0]["modelSelection"], model.to_t3());
        assert_eq!(writes.len(), 1 + usize::from(foreign.is_some()));
        if let Some(lowered) = foreign {
            assert_eq!(writes[1]["id"], "new");
            assert_eq!(writes[1]["requireExisting"], true);
            assert_eq!(writes[1]["modelSelection"], new["modelSelection"]);
            assert_eq!(writes[1]["runtimeMode"], lowered.mode());
        }
        let list = thread.task_list().await.unwrap();
        assert!(liquid::automation(&store, &list, thread.id(), ("new", LATER), false).is_err());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_restriction_stops_active_liquid_edits_but_allows_removal() {
    let home = Dir::new();
    let mut restricted = task("poll", CREATED);
    restricted["runtimeMode"] = json!("approval-required");
    let (store, agent, fake, thread) = after_preflight(&home, vec![restricted]).await;
    let result = set_delivery(&store, &thread).await;
    assert!(result.unwrap_err().contains("Full Access"));
    let result = retune(
        &store,
        &agent,
        std::slice::from_ref(&thread),
        &agent.model,
        None,
        true,
    )
    .await;
    assert!(result.unwrap_err().contains("Full Access"));
    assert!(fake.payloads("scheduledTasks.upsert").is_empty());
    remove_routine(&thread, ("poll", CREATED), Some(&store))
        .await
        .unwrap();
    assert_eq!(
        fake.payloads("scheduledTasks.delete"),
        [json!({"id":"poll"})]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn lowered_permissions_leave_every_task_its_destination() {
    let home = Dir::new();
    let fresh = |id: &str, created: &str| {
        let mut task = task(id, created);
        task["threadMode"] = json!("fresh_session");
        task
    };
    let mut unnamed = task("unnamed", LATER);
    unnamed.as_object_mut().unwrap().remove("threadMode");
    let listed = vec![
        fresh("poll", CREATED),
        fresh("new", LATER),
        task("kept", LATER),
        unnamed,
    ];
    let (store, agent, fake, thread) = after_preflight(&home, listed).await;
    let mode = Some(Permissions::Supervised);
    let threads = std::slice::from_ref(&thread);
    retune(&store, &agent, threads, &agent.model, mode, false)
        .await
        .unwrap();
    let writes = fake.payloads("scheduledTasks.upsert");
    let writes: Vec<_> = writes
        .iter()
        .map(|task| {
            ["id", "threadMode", "runtimeMode", "threadId"].map(|key| task[key].as_str().unwrap())
        })
        .collect();
    let lowered = "approval-required";
    assert_eq!(
        writes,
        [
            ["poll", "fresh_session", lowered, "thread-1"],
            ["new", "fresh_session", lowered, "thread-1"],
            ["kept", "continue", lowered, "thread-1"],
            ["unnamed", "continue", lowered, "thread-1"],
        ]
    );
}
