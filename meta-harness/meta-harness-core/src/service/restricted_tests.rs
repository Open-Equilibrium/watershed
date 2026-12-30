use super::dispatch_tests::session;
use super::managed_tests::{Scene, choice, scene};
use super::*;
use crate::agents::AgentChangeKind;
use crate::api::{AgentsCall, GitCall};
use crate::harness::fake_t3::{Fake, chunk, fail, ok};
use crate::harness::{SUBSCRIBE, projection};
use crate::tests::Dir;
use std::time::Duration;

use crate::{Delivery, Permissions, Schedule, ScheduleKind, TaskChange, TaskEdit, ThreadChange};

const CREATED: &str = "2026-01-01T00:00:00.000Z";

fn thread(call: ThreadCall) -> Call {
    Call::Thread {
        root: "/repo".into(),
        id: "thread-1".into(),
        call,
    }
}

fn threads(calls: Value) -> Vec<Call> {
    let calls: Vec<ThreadCall> = serde_json::from_value(calls).unwrap();
    calls.into_iter().map(thread).collect()
}

fn task(change: TaskChange) -> Call {
    Call::Host(HostCall::ChangeTask {
        id: "feeds".into(),
        created_at: CREATED.into(),
        change,
    })
}

fn watch(watching: bool) -> Call {
    let key = json!({"host":"example.invalid", "repository":"o/r", "number":1});
    let change = json!({"watch_pull_request":{"key":key, "watching":watching}});
    let change: ThreadChange = serde_json::from_value(change).unwrap();
    Call::Project {
        root: "/repo".into(),
        call: ProjectCall::Change {
            thread: "thread-1".into(),
            change,
        },
    }
}

fn agent(name: &str, more: Value) -> Call {
    let mut fields = json!({"name":"news-bot"});
    fields
        .as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    Call::Agents(serde_json::from_value(json!({name:fields})).unwrap())
}

fn hourly(id: &str) -> crate::NewRoutine {
    crate::NewRoutine {
        id: Some(id.into()),
        title: "Hourly".into(),
        prompt: "Look.".into(),
        schedule: Schedule {
            kind: ScheduleKind::Interval,
            every_ms: Some(3_600_000),
            time_of_day: None,
            weekdays: Vec::new(),
            run_at: None,
        },
        delivery: Delivery::Queue,
    }
}

async fn going_on(scene: &Scene) -> Vec<Call> {
    scene.came("feeds");
    let arrived = scene.arrived().await;
    let held = scene.hold(AgentChangeKind::Instructions, Some("Old"), Some("New"));
    let made = scene.hold(AgentChangeKind::Name, Some("Before"), Some("news-bot"));
    scene.sql(&format!(
        "INSERT OR REPLACE INTO routine (agent, id, created, origin, manager, state)
         VALUES ('{}', 'feeds', '{CREATED}', 'move', 'liquid', 'here');
         UPDATE agent_change SET held = 0 WHERE id = {made}",
        scene.agent.id
    ));
    let mut calls = threads(json!([
        {"send_queued_now":1},
        {"edit_queued":{"turn":1, "text":"Go on."}},
        {"move_queued":{"turn":1, "before":null}},
        {"retry_setup":1},
        {"recover_from_limit":{"resume":true, "snooze":null}},
        {"fork":{"turn":1, "fresh":null}},
        {"side_chat":null},
        {"answer":{"request":"ended", "answers":[]}},
        {"handoff_start":{"environment_id":"env-studio", "project_id":null, "request":null}},
        {"link_decline":"request-1"},
        {"set_automation_enabled":{"id":"feeds", "created_at":CREATED, "enabled":true}},
        {"set_automation_delivery":{"id":"feeds", "created_at":CREATED, "delivery":"queue"}},
        {"run_automation_now":{"id":"feeds", "created_at":CREATED}}
    ]));
    let prompt = TaskEdit {
        prompt: Some("Read more.".into()),
        ..Default::default()
    };
    calls.extend([
        thread(ThreadCall::Send {
            text: "Go on.".into(),
            steer: false,
            outgoing: Default::default(),
        }),
        watch(true),
        task(TaskChange::RunNow),
        task(TaskChange::Enabled(true)),
        task(TaskChange::Delivery(Delivery::SteerOrStart)),
        task(TaskChange::Edit(Box::new(prompt))),
        Call::Host(HostCall::RenewTaskWebhook("feeds".into())),
        Call::Host(HostCall::ResumeWorkflow("run-1".into())),
        Call::Host(HostCall::AnswerWorkflow {
            run_id: "run-1".into(),
            name: "Ship".into(),
            choice: "yes".into(),
            reason: None,
        }),
        agent("add_routine", json!({"routine":hourly("hourly")})),
        agent("apply", json!({"change":held})),
        agent("undo", json!({"change":made})),
        agent("start_routines", json!({"routines":[choice(&arrived[0])]})),
        agent(
            "mention",
            json!({"root":"/repo", "thread":"thread-2", "text":"Look."}),
        ),
        Call::Agents(AgentsCall::RequestRoutine {
            thread: "thread-1".into(),
            routine: hourly("requested"),
        }),
    ]);
    calls
}

fn ending() -> Vec<Call> {
    let mut calls = threads(json!([
        "stop",
        {"cancel_queued":1},
        {"answer":{"request":"live", "answers":[]}},
        {"answer_secret":{"request":"live", "values":[]}},
        {"respond":{"request":"live", "decision":"accept"}},
        {"dismiss":"ended"},
        {"recover_from_limit":{"resume":false, "snooze":null}},
        {"handoff_decline":"request-1"},
        {"set_automation_enabled":{"id":"feeds", "created_at":CREATED, "enabled":false}},
        "title"
    ]));
    calls.extend([
        watch(false),
        task(TaskChange::Enabled(false)),
        Call::Host(HostCall::CancelWorkflow("run-1".into())),
        Call::Git {
            checkout: api::Checkout::Project("/repo".into()),
            call: GitCall::Status,
        },
        task(TaskChange::Delete),
    ]);
    calls
}

async fn told(scene: &Scene, call: &Call, liquid: bool) -> String {
    let call = match liquid {
        true => Call::Liquid(Box::new(call.clone())),
        false => call.clone(),
    };
    let answer = tokio::time::timeout(Duration::from_secs(20), scene.session.call(call)).await;
    let answer = answer.expect("the service answers");
    answer.err().unwrap_or_default()
}

fn started(scene: &Scene) -> usize {
    let writes = [
        "orchestration.dispatchCommand",
        "scheduledTasks.runNow",
        "scheduledTasks.setEnabled",
        "scheduledTasks.upsert",
        "scheduledTasks.rotateWebhookToken",
        "threadHandoff.start",
        "threadLinks.decline",
        "workflows.answer",
        "workflows.resume",
    ];
    writes
        .iter()
        .map(|tag| scene.fake.payloads(tag).len())
        .sum()
}

#[tokio::test(flavor = "multi_thread")]
async fn liquid_lets_no_thread_without_full_access_go_on_through_any_door() {
    for mode in ["approval-required", "auto", "unheard-of"] {
        let scene = scene(Permissions::FullAccess).await;
        let calls = going_on(&scene).await;
        *crate::util::lock(&scene.mode) = mode;
        for call in &calls {
            let told = told(&scene, call, true).await;
            assert!(told.contains("Full Access"), "{mode} {call:?}: {told}");
        }
        assert_eq!(started(&scene), 0, "{mode}");
        for call in ending() {
            let told = told(&scene, &call, true).await;
            assert!(!told.contains("Full Access"), "{mode} {call:?}: {told}");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_goes_on_for_liquid_with_full_access_and_for_others_as_t3_allows() {
    for (liquid, mode) in [(true, "full-access"), (false, "approval-required")] {
        let scene = scene(Permissions::FullAccess).await;
        let calls = going_on(&scene).await;
        *crate::util::lock(&scene.mode) = mode;
        for call in &calls {
            let agents = matches!(call, Call::Agents(_));
            if agents && !liquid {
                continue;
            }
            let told = told(&scene, call, liquid).await;
            assert!(!told.contains("Full Access"), "{mode} {call:?}: {told}");
        }
        assert!(started(&scene) > 0);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn liquid_starts_nothing_new_without_full_access() {
    let scene = scene(Permissions::FullAccess).await;
    let model = json!({"instance":"codex", "model":"gpt", "options":[]});
    let mut start = serde_json::to_value(crate::Outgoing::default()).unwrap();
    let chat = json!({
        "text":"Build it.", "model":model, "workspace":"Checkout", "permissions":"Auto",
        "message_id":null, "thread":null, "device_calls":false, "title":null,
        "set":"default", "changes":{}
    });
    start
        .as_object_mut()
        .unwrap()
        .extend(chat.as_object().unwrap().clone());
    let create = json!({
        "name":"Night desk", "root":"/repo", "model":model, "permissions":"Auto",
        "instructions":"Watch.", "request":null, "thread":null, "set":"default"
    });
    let mut task = serde_json::to_value(hourly("new")).unwrap();
    task["filters"] = json!([]);
    task["signature"] = Value::Null;
    task["setup"] = json!({
        "project":"project-1", "destination":"new_thread", "workspace":"checkout",
        "model":model, "permissions":"Auto"
    });
    for (what, call) in [
        (
            "a chat",
            json!({"project":{"root":"/repo", "call":{"start":start}}}),
        ),
        ("an agent", json!({"agents":{"create":create}})),
        ("a task", json!({"host":{"add_task":task}})),
    ] {
        let call: Call = serde_json::from_value(call).expect(what);
        let told = told(&scene, &call, true).await;
        assert!(told.contains("Full Access"), "{what}: {told}");
    }
    assert_eq!(started(&scene), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn only_a_move_that_may_have_begun_keeps_what_liquid_asked_for() {
    const START: &str = "threadHandoff.start";
    for (lost, kept) in [
        (false, Some(Some("earlier".to_owned()))),
        (true, Some(None)),
    ] {
        let home = Dir::new();
        let fake = Fake::start(|tag, _, id| match tag {
            SUBSCRIBE => {
                let shown = projection(json!({}));
                let shown = json!({"kind":"snapshot", "snapshotSequence":1, "projection":shown});
                vec![chunk(id, vec![shown])]
            }
            "orchestration.subscribeShell" => {
                let empty = json!({"snapshot":{"projects":[],"threads":[]}});
                vec![chunk(id, vec![empty])]
            }
            START => Vec::new(),
            _ => vec![ok(id, projection(json!({})))],
        })
        .await;
        let session = session(&home, &fake).await;
        let db = || session.shared.store.db();
        crate::unfinished_moves::scope_move(&db(), "thread-1", Some(Some("earlier"))).unwrap();
        let moving = thread(ThreadCall::HandoffStart {
            environment_id: "env-studio".into(),
            project_id: None,
            request: None,
        });
        let answer = async {
            fake.received(START, 1).await;
            let why = json!([{"_tag":"Fail", "error":{"message":"No such project."}}]);
            match lost {
                true => fake.drop_connection(),
                false => fake.answer(fail(&fake.request_id(START), why)),
            }
        };
        let (moved, ()) = tokio::join!(session.call(Call::Liquid(Box::new(moving))), answer);
        let told = moved.unwrap_err();
        assert_eq!(crate::remote::answer_lost(&told), lost, "{told}");
        assert_eq!(crate::unfinished_moves::scope(&db(), "thread-1"), Ok(kept));
    }
}
