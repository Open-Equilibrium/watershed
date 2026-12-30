use super::*;
use crate::harness::fake_t3::{Fake, chunk, ok};
use crate::harness::{SUBSCRIBE, projection};
use crate::tests::Dir;
use std::sync::atomic::{AtomicBool, Ordering};

const CREATED: &str = "2026-01-01T00:00:00.000Z";
const LATER: &str = "2026-01-02T00:00:00.000Z";
const TASKS: &str = "scheduledTasks.subscribe";
const RUN: &str = "scheduledTasks.runNow";

pub(super) async fn session(home: &Path, fake: &Fake) -> Session {
    #[cfg(unix)]
    let binary = crate::tests::fake_t3(&home.join("t3"), "exit 1").await;
    #[cfg(windows)]
    let binary = {
        let path = home.join("t3.cmd");
        let version = crate::t3_version();
        let script = format!("@if not \"%1\"==\"--version\" exit /b 1\r\n@echo t3 v{version}\r\n");
        std::fs::write(&path, script).unwrap();
        crate::t3::verified(&path).await.unwrap()
    };
    let client = fake.client().await;
    let project = Project {
        client: client.clone(),
        id: "project-1".into(),
        root: "/repo".into(),
    };
    let store = Store::open(&home.join("meta-harness.sqlite")).unwrap();
    crate::routines::give_to_liquid(&store.db(), ("poll", CREATED)).unwrap();
    Session {
        shared: Arc::new(Shared {
            host: Arc::new(Host::scripted(client, binary.clone())),
            home: home.to_owned(),
            agents: Default::default(),
            thread_sets: Default::default(),
            store,
            homes: Homes::under(home),
            tools: Default::default(),
            token: String::new(),
            stopping: tokio::sync::watch::channel(false).1,
            _lock: take_lock(home).unwrap(),
            revoked: tokio::sync::broadcast::channel(1).0,
            announced: tokio::sync::broadcast::channel(1).0,
            name: String::new(),
            remote_bind: None,
            remote: Default::default(),
            remote_serial: Default::default(),
            links: Links::disconnected(binary),
            local_handshakes: Arc::new(Semaphore::new(0)),
            remote_handshakes: Arc::new(Semaphore::new(0)),
            detached: Default::default(),
            device_calls: Default::default(),
            device_threads: DeviceThreads::new(home, PathBuf::new()),
            liq: PathBuf::new(),
            followed: Default::default(),
            listed: Default::default(),
            updates: Default::default(),
        }),
        client: String::new(),
        pairing: None,
        since: None,
        caller: Caller::Local,
        projects: Mutex::new(HashMap::from([(project.root.clone(), project)])),
        previews: Default::default(),
        viewers: Default::default(),
    }
}

async fn ran(reads: [&'static str; 3], call: Call) -> (Result<Value, String>, Vec<Value>) {
    let ran = ran_as(reads, usize::MAX, None, call).await;
    (ran.result, ran.writes)
}

struct Ran {
    result: Result<Value, String>,
    writes: Vec<Value>,
    restricted: bool,
    absorbed: bool,
}

async fn ran_as(
    reads: [&'static str; 3],
    restricted_from: usize,
    answered_for_agent: Option<&'static str>,
    call: Call,
) -> Ran {
    let home = Dir::new();
    let read = std::sync::atomic::AtomicUsize::new(0);
    let fake = Fake::start(move |tag, _, id| match tag {
        SUBSCRIBE => vec![chunk(
            id,
            vec![json!({
                "kind":"snapshot", "snapshotSequence":1, "projection":projection(json!({}))
            })],
        )],
        "orchestration.subscribeShell" => vec![chunk(
            id,
            vec![json!({"snapshot":{"projects":[],"threads":[]}})],
        )],
        TASKS => {
            let read = read.fetch_add(1, Ordering::Relaxed);
            let restricted = read >= restricted_from;
            let mode = ["full-access", "approval-required"][usize::from(restricted)];
            let task = json!({
                "id":"poll", "createdAt":reads[read.min(2)], "title":"Poll", "prompt":"poll",
                "enabled":true, "schedule":{"type":"interval","everyMs":300000},
                "threadId":"thread-1", "threadMode":"continue", "runtimeMode":mode,
                "projectId":"project-1", "sendMode":"queue", "creationSource":"mcp"
            });
            vec![chunk(id, vec![json!({"tasks":[task]})])]
        }
        RUN | "scheduledTasks.setEnabled" | "scheduledTasks.upsert" => {
            let created = answered_for_agent.unwrap_or(CREATED);
            vec![ok(id, json!({"task":{"id":"poll", "createdAt":created}}))]
        }
        _ => vec![ok(id, json!({}))],
    })
    .await;
    let session = session(&home, &fake).await;
    let mut agent = None;
    if answered_for_agent.is_some() {
        let db = session.shared.store.db();
        let id = crate::agents::create(&db, &home, &news_bot(), "thread-1")
            .unwrap()
            .id;
        let mut seen = crate::agents::seen(&db, &id).unwrap();
        seen.routines
            .push(json!({"id":"poll", "createdAt":CREATED}));
        crate::agents::set_seen(&db, &id, &seen).unwrap();
        agent = Some((id, seen));
    }
    let result = session.call(call).await;
    let writes = [
        RUN,
        "scheduledTasks.setEnabled",
        "scheduledTasks.upsert",
        "scheduledTasks.delete",
    ];
    let writes = writes.into_iter().flat_map(|call| fake.payloads(call));
    let restricted = fake.payloads(TASKS).len() > restricted_from;
    let writes = writes.collect();
    let absorbed = agent.is_some_and(|(id, before)| {
        crate::agents::seen(&session.shared.store.db(), &id)
            .unwrap()
            .routines
            != before.routines
    });
    Ran {
        result,
        writes,
        restricted,
        absorbed,
    }
}

fn news_bot() -> crate::NewAgent {
    crate::NewAgent {
        name: Some("news-bot".into()),
        root: "/repo".into(),
        model: crate::ModelChoice {
            instance: "codex".into(),
            model: "gpt-6.1".into(),
            options: Vec::new(),
        },
        permissions: crate::Permissions::FullAccess,
        instructions: "Read the news.".into(),
        request: None,
        thread: None,
        set: Default::default(),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_change_checks_the_last_list_and_the_task_that_t3_answers_with() {
    use crate::{Delivery::SteerOrStart, TaskChange, TaskEdit};
    let edit = TaskEdit {
        prompt: Some("Poll twice.".into()),
        ..Default::default()
    };
    let (id, created_at) = (|| "poll".to_owned(), || CREATED.to_owned());
    let on_host = [
        (true, TaskChange::Enabled(true)),
        (true, TaskChange::Delivery(SteerOrStart)),
        (true, TaskChange::Edit(Box::new(edit))),
        (true, TaskChange::RunNow),
        (false, TaskChange::Enabled(false)),
        (false, TaskChange::Delete),
    ];
    let on_host = on_host.map(|(active, change)| {
        let (id, created_at) = (id(), created_at());
        let call = HostCall::ChangeTask {
            id,
            created_at,
            change,
        };
        (active, Call::Host(call))
    });
    let enable = |enabled| ThreadCall::SetAutomationEnabled {
        id: id(),
        created_at: created_at(),
        enabled,
    };
    let deliver = ThreadCall::SetAutomationDelivery {
        id: id(),
        created_at: created_at(),
        delivery: SteerOrStart,
    };
    let run = ThreadCall::RunAutomationNow {
        id: id(),
        created_at: created_at(),
    };
    let on_thread = [
        (true, enable(true)),
        (true, deliver),
        (true, run),
        (false, enable(false)),
    ];
    let on_thread = on_thread.map(|(active, call)| {
        let (root, id) = ("/repo".into(), "thread-1".into());
        (active, Call::Thread { root, id, call })
    });
    let mut wrong = Vec::new();
    for (active, call) in on_host.into_iter().chain(on_thread) {
        for liquid in [false, true] {
            let sent = match liquid {
                true => Call::Liquid(Box::new(call.clone())),
                false => call.clone(),
            };
            let ran = ran_as([CREATED; 3], usize::MAX, Some(LATER), sent).await;
            let told = matches!(
                call,
                Call::Host(HostCall::ChangeTask {
                    change: TaskChange::Delete,
                    ..
                })
            );
            let checked = ran.result.is_ok() == told && (told || !ran.absorbed);
            if !checked || ran.writes.len() != 1 {
                wrong.push((format!("{call:?}"), usize::MAX, ran.result, ran.writes));
            }
        }
        for from in 1..3 {
            let liquid = Call::Liquid(Box::new(call.clone()));
            let ran = ran_as([CREATED; 3], from, Some(CREATED), liquid).await;
            let Ran {
                result,
                writes,
                restricted,
                ..
            } = ran;
            let written = !(active && restricted);
            if (result.is_ok(), writes.len()) != (written, usize::from(written)) {
                wrong.push((format!("{call:?}"), from, result, writes));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_change_never_reaches_a_task_created_again_under_the_same_id() {
    use crate::{Delivery::SteerOrStart, TaskChange, TaskEdit};
    let edit = TaskEdit {
        prompt: Some("Poll twice.".into()),
        ..Default::default()
    };
    let on_host = [
        TaskChange::Enabled(false),
        TaskChange::Enabled(true),
        TaskChange::Delivery(SteerOrStart),
        TaskChange::Edit(Box::new(edit)),
        TaskChange::Delete,
    ]
    .map(|change| {
        Box::new(move |created: &str| {
            Call::Host(HostCall::ChangeTask {
                id: "poll".into(),
                created_at: created.into(),
                change: change.clone(),
            })
        }) as Box<dyn Fn(&str) -> Call>
    });
    let on_thread = [Some(false), Some(true), None].map(|enabled| {
        Box::new(move |created: &str| {
            let (id, created_at) = ("poll".into(), created.into());
            Call::Thread {
                root: "/repo".into(),
                id: "thread-1".into(),
                call: match enabled {
                    Some(enabled) => ThreadCall::SetAutomationEnabled {
                        id,
                        created_at,
                        enabled,
                    },
                    None => ThreadCall::SetAutomationDelivery {
                        id,
                        created_at,
                        delivery: SteerOrStart,
                    },
                },
            }
        }) as Box<dyn Fn(&str) -> Call>
    });
    let calls = on_host.iter().map(|call| (true, call));
    let calls = calls.chain(on_thread.iter().map(|call| (false, call)));
    for (host, call) in calls {
        for liquid in [false, true] {
            let call = |created| match liquid {
                true => Call::Liquid(Box::new(call(created))),
                false => call(created),
            };
            let (result, writes) = ran([CREATED; 3], call(CREATED)).await;
            result.unwrap();
            assert_eq!(writes.len(), 1);
            assert_eq!(writes[0]["id"], "poll");
            assert_eq!(writes[0].get("creationSource"), None);
            let mut stale = vec![
                ([CREATED; 3], LATER),
                ([CREATED; 3], ""),
                ([LATER; 3], CREATED),
            ];
            if liquid && !host {
                stale.push(([CREATED, LATER, LATER], CREATED));
            }
            for (reads, created) in stale {
                let (result, writes) = ran(reads, call(created)).await;
                assert_eq!(result.unwrap_err(), crate::TASK_CHANGED);
                assert!(writes.is_empty(), "{liquid} {host} {reads:?} {writes:?}");
            }
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_never_starts_a_task_created_again_under_the_same_id() {
    use crate::TASK_CHANGED as GONE;
    let on_thread = |created: &str| Call::Thread {
        root: "/repo".into(),
        id: "thread-1".into(),
        call: ThreadCall::RunAutomationNow {
            id: "poll".into(),
            created_at: created.into(),
        },
    };
    let on_host = |created: &str| {
        Call::Host(HostCall::ChangeTask {
            id: "poll".into(),
            created_at: created.into(),
            change: crate::TaskChange::RunNow,
        })
    };
    let liquid = |call| Call::Liquid(Box::new(call));
    let same = [CREATED; 3];
    let runs = [json!({"id":"poll"})];
    for wrap in [false, true] {
        for host in [false, true] {
            let call = |created| {
                let call = if host {
                    on_host(created)
                } else {
                    on_thread(created)
                };
                if wrap { liquid(call) } else { call }
            };
            let (result, ran_now) = ran(same, call(CREATED)).await;
            result.unwrap();
            assert_eq!(ran_now, runs);
            let last = if wrap && !host {
                [CREATED, CREATED, LATER]
            } else {
                [CREATED, LATER, LATER]
            };
            for (reads, created) in [
                (same, LATER),
                (same, ""),
                ([CREATED, LATER, LATER], CREATED),
                (last, CREATED),
            ] {
                let (result, ran_now) = ran(reads, call(created)).await;
                assert_eq!(
                    result.unwrap_err(),
                    GONE,
                    "{wrap} {host} {reads:?} {created}"
                );
                assert!(ran_now.is_empty());
            }
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn liquid_reads_the_webhook_of_the_authorized_creation_only() {
    let home = Dir::new();
    let first = AtomicBool::new(true);
    let fake = Fake::start(move |tag, _, id| match tag {
        TASKS => {
            let (stamp, path) = if first.swap(false, Ordering::Relaxed) {
                (CREATED, "/original")
            } else {
                (LATER, "/replacement")
            };
            let task = json!({
                "id":"poll", "createdAt":stamp, "title":"Poll", "prompt":"poll", "enabled":true,
                "schedule":{"type":"webhook"}, "threadId":"thread-1", "threadMode":"continue",
                "runtimeMode":"approval-required", "projectId":"project-1", "webhook":{"path":path}
            });
            vec![chunk(id, vec![json!({"tasks":[task]})])]
        }
        "server.getConfig" => vec![ok(
            id,
            json!({"directEndpoints":[
                {"kind":"tailnet","httpBaseUrl":"https://example.invalid"}
            ]}),
        )],
        _ => panic!("unexpected request"),
    })
    .await;
    let session = session(&home, &fake).await;
    let read = || Call::Host(HostCall::TaskWebhook("poll".into()));
    let liquid = || Call::Liquid(Box::new(read()));
    let original = session.call(liquid()).await;
    assert!(original.is_ok_and(|value| value == "https://example.invalid/original"));
    assert!(matches!(session.call(liquid()).await, Err(error) if error == liquid::FOREIGN));
    let generic = session.call(read()).await;
    assert!(generic.is_ok_and(|value| value == "https://example.invalid/replacement"));
}

async fn asked_while(
    during: impl Fn(&Shared) -> bool + Send + 'static,
) -> (Dir, Fake, Session, String) {
    let home = Dir::new();
    let reached: Arc<std::sync::OnceLock<Arc<Shared>>> = Arc::default();
    let there = reached.clone();
    let deleted = AtomicBool::new(false);
    let fake = Fake::start(move |tag, _, id| match tag {
        "orchestration.getThreadLinkMetadata" if deleted.load(Ordering::SeqCst) => {
            vec![ok(id, json!({}))]
        }
        "orchestration.getThreadLinkMetadata" => {
            vec![ok(id, json!({"thread-1": {"projectId": null}}))]
        }
        "orchestration.subscribeShell" => vec![chunk(
            id,
            vec![json!({"kind": "snapshot", "snapshot": {"projects": [], "threads": []}})],
        )],
        TASKS => {
            if let Some(shared) = there.get() {
                deleted.store(!during(shared), Ordering::SeqCst);
            }
            vec![chunk(id, vec![json!({"tasks": []})])]
        }
        _ => vec![ok(id, json!({}))],
    })
    .await;
    let session = session(&home, &fake).await;
    let store = &session.shared.store;
    let agent = crate::agents::create(&store.db(), &home, &news_bot(), "thread-1").unwrap();
    store
        .db()
        .execute(
            "INSERT INTO routine (id, agent, thread, origin, state, created)
             VALUES ('asked', ?1, 'thread-1', 'request', 'here', ?2)",
            [&agent.id, CREATED],
        )
        .unwrap();
    assert!(reached.set(session.shared.clone()).is_ok());
    (home, fake, session, agent.id)
}

fn sending(carried: Vec<Value>) -> crate::agents::Sent {
    crate::agents::Sent {
        thread: "thread-1".into(),
        carried,
        ..Default::default()
    }
}

async fn withdrawn(session: &Session) -> Value {
    let call = Call::Agents(crate::api::AgentsCall::WithdrawRoutine("asked".into()));
    session.call(Call::Liquid(Box::new(call))).await.unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_routine_packed_for_a_move_is_not_told_as_removed_before_the_move_ends() {
    use crate::unfinished_moves::{Departed, State, note};
    let (_home, _fake, session, _) = asked_while(|_| true).await;
    let shared = &session.shared;
    let departed = Departed {
        thread: "thread-1".into(),
        handoff: "first".into(),
        environment: "elsewhere".into(),
        label: "Elsewhere".into(),
        arrived_as: "thread-2".into(),
    };
    assert_eq!(withdrawn(&session).await, "removed");
    note(&shared.store.db(), &departed, State::Waits).unwrap();
    assert_eq!(withdrawn(&session).await, "unknown");
    note(&shared.store.db(), &departed, State::Failed).unwrap();
    assert_eq!(withdrawn(&session).await, "removed");
    crate::util::lock(&shared.agents.retrying).insert("thread-1".into());
    assert_eq!(withdrawn(&session).await, "unknown");
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_very_routine_a_move_carried_counts_as_moved() {
    let (_home, _fake, session, _) = asked_while(|_| true).await;
    for (requested, before, carried, state) in [
        (CREATED, "here", CREATED, "moved"),
        (CREATED, "waits", CREATED, "moved"),
        (CREATED, "here", LATER, "here"),
        ("", "sent", CREATED, "untraced"),
    ] {
        let db = session.shared.store.db();
        db.execute(
            "UPDATE routine SET created = ?1, state = ?2 WHERE id = 'asked'",
            [requested, before],
        )
        .unwrap();
        let task = json!({"id": "asked", "createdAt": carried});
        crate::routines::moved(&db, &[task]).unwrap();
        let told: String = db
            .query_row("SELECT state FROM routine WHERE id = 'asked'", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(told, state, "{requested:?} {carried}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_deleted_right_before_t3_lists_its_tasks_leaves_its_request_open() {
    let (_home, _fake, session, _) = asked_while(|_| false).await;
    assert_eq!(withdrawn(&session).await, "unknown");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_routine_an_agent_can_still_bring_back_leaves_its_request_open() {
    let (home, _fake, session, agent) = asked_while(|_| true).await;
    let store = &session.shared.store;
    let new = crate::NewAgent {
        name: Some("desk".into()),
        root: "/repo".into(),
        model: crate::ModelChoice {
            instance: "codex".into(),
            model: "gpt-6.1".into(),
            options: Vec::new(),
        },
        permissions: crate::Permissions::FullAccess,
        instructions: "Keep the desk.".into(),
        request: None,
        thread: None,
        set: Default::default(),
    };
    let desk = crate::agents::create(&store.db(), &home, &new, "thread-2").unwrap();
    let seen = |agent: &str, created: Option<&str>| {
        let task = created.map(|created| json!({"id": "asked", "createdAt": created}));
        let seen = crate::agents::Snapshot {
            routines: task.into_iter().collect(),
            ..Default::default()
        };
        crate::agents::set_seen(&store.db(), agent, &seen).unwrap();
    };
    for agent in [&agent, &desk.id] {
        seen(agent, Some(CREATED));
        assert_eq!(withdrawn(&session).await, "unknown");
        seen(agent, None);
    }
    seen(&desk.id, Some(LATER));
    assert_eq!(withdrawn(&session).await, "removed", "another routine");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_routine_another_agent_carries_away_leaves_its_request_open() {
    let (home, _fake, session, _) = asked_while(|_| true).await;
    let store = &session.shared.store;
    let new = crate::NewAgent {
        name: Some("desk".into()),
        root: "/repo".into(),
        model: crate::ModelChoice {
            instance: "codex".into(),
            model: "gpt-6.1".into(),
            options: Vec::new(),
        },
        permissions: crate::Permissions::FullAccess,
        instructions: "Keep the desk.".into(),
        request: None,
        thread: None,
        set: Default::default(),
    };
    let desk = crate::agents::create(&store.db(), &home, &new, "thread-2").unwrap();
    let task = json!({"id": "asked", "createdAt": CREATED});
    let agents = &session.shared.agents;
    agents.pack("thread-2", std::slice::from_ref(&task));
    assert_eq!(withdrawn(&session).await, "unknown", "not noted yet");
    agents.unpack("thread-2");
    assert_eq!(withdrawn(&session).await, "removed");
    let sent = crate::agents::Sent {
        thread: "thread-2".into(),
        carried: vec![task],
        ..Default::default()
    };
    crate::agents::note_sent(&store.db(), &desk.id, &sent).unwrap();
    assert_eq!(withdrawn(&session).await, "unknown");
    crate::agents::remove(&store.db(), &desk.id).unwrap();
    assert_eq!(withdrawn(&session).await, "untraced");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_without_an_answer_stays_uncertain_once_a_move_carried_its_id() {
    for confirmed in [true, false] {
        let (_home, _fake, session, agent) = asked_while(|_| true).await;
        let shared = &session.shared;
        let db = shared.store.db();
        let agent = crate::agents::get(&db, &shared.home, &agent)
            .unwrap()
            .unwrap();
        db.execute(
            "UPDATE routine SET state = 'sent', created = '' WHERE id = 'asked'",
            [],
        )
        .unwrap();
        let carried = vec![json!({"id": "asked", "createdAt": CREATED})];
        crate::agents::note_sent(&db, &agent.id, &sending(carried)).unwrap();
        if confirmed {
            crate::agents::leave(&db, &agent, &[], &[]).unwrap();
        } else {
            crate::agents::remove(&db, &agent.id).unwrap();
        }
        let told: String = db
            .query_row("SELECT state FROM routine WHERE id = 'asked'", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(told, "untraced", "confirmed: {confirmed}");
    }
}
