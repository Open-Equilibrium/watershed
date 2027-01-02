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
        viewers: Default::default(),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_move_recovers_from_a_failed_thread_read_only_if_the_thread_is_gone() {
    use crate::harness::fake_t3::fail;

    for (metadata, expected) in [
        (Some(json!({"thread-1":{}})), Err("lost".into())),
        (None, Err("busy".into())),
        (Some(json!({})), Ok(true)),
    ] {
        let home = Dir::new();
        let fake = Fake::start(move |tag, _, id| match tag {
            crate::t3::SHELL => {
                let shell = json!({"snapshot":{
                    "projects":[{"id":"p","workspaceRoot":"/repo"}],
                    "threads":[{"id":"thread-1","projectId":"p"}]
                }});
                vec![chunk(id, vec![shell])]
            }
            SUBSCRIBE => vec![chunk(id, vec![json!({"kind":"snapshot"})])],
            crate::harness::RECORDS => {
                let lost = json!([{"_tag":"Fail","error":{"message":"lost"}}]);
                vec![fail(id, lost)]
            }
            "orchestration.getThreadLinkMetadata" => match &metadata {
                Some(known) => vec![ok(id, known.clone())],
                None => vec![fail(id, json!({"_tag":"Fail","error":"busy"}))],
            },
            _ => vec![ok(id, json!({}))],
        })
        .await;
        let shared = session(&home, &fake).await.shared;
        let new = named("news-bot");
        let agent = crate::agents::create(&shared.store.db(), &home, &new, "thread-1").unwrap();
        let reviewed = rollback::reviewed(&shared, &agent).await;
        assert_eq!(reviewed, expected);
    }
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
        _ => vec![ok(id, projection(json!({})))],
    })
    .await;
    let session = session(&home, &fake).await;
    let mut agent = None;
    if answered_for_agent.is_some() {
        let db = session.shared.store.db();
        let id = crate::agents::create(&db, &home, &named("news-bot"), "thread-1")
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

fn named(name: &str) -> crate::NewAgent {
    let mut new = crate::tests::agents::new_agent(crate::Permissions::FullAccess);
    new.name = Some(name.into());
    new
}

type Calls = Vec<(bool, bool, Box<dyn Fn(&str) -> Call>)>;

fn calls() -> Calls {
    use crate::{Delivery::SteerOrStart, TaskChange, TaskEdit};
    let edit = TaskEdit {
        prompt: Some("Poll twice.".into()),
        ..Default::default()
    };
    let on_host = [
        (true, TaskChange::Enabled(true)),
        (true, TaskChange::Delivery(SteerOrStart)),
        (true, TaskChange::Edit(Box::new(edit))),
        (true, TaskChange::RunNow),
        (false, TaskChange::Enabled(false)),
        (false, TaskChange::Delete),
    ];
    let mut calls: Calls = Vec::new();
    for (active, change) in on_host {
        let call = move |created: &str| {
            Call::Host(HostCall::ChangeTask {
                id: "poll".into(),
                created_at: created.into(),
                change: change.clone(),
            })
        };
        calls.push((true, active, Box::new(call)));
    }
    type OnThread = fn(String, String) -> ThreadCall;
    let on_thread: [(bool, OnThread); 4] = [
        (true, |id, created_at| ThreadCall::SetAutomationEnabled {
            id,
            created_at,
            enabled: true,
        }),
        (true, |id, created_at| ThreadCall::SetAutomationDelivery {
            id,
            created_at,
            delivery: SteerOrStart,
        }),
        (true, |id, created_at| ThreadCall::RunAutomationNow {
            id,
            created_at,
        }),
        (false, |id, created_at| ThreadCall::SetAutomationEnabled {
            id,
            created_at,
            enabled: false,
        }),
    ];
    for (active, call) in on_thread {
        let call = move |created: &str| Call::Thread {
            root: "/repo".into(),
            id: "thread-1".into(),
            call: call("poll".into(), created.into()),
        };
        calls.push((false, active, Box::new(call)));
    }
    calls
}

#[tokio::test(flavor = "multi_thread")]
async fn a_change_checks_the_last_list_and_the_task_that_t3_answers_with() {
    let mut wrong = Vec::new();
    for (_, active, call) in calls() {
        let direct = call(CREATED);
        let liquid = || Call::Liquid(Box::new(direct.clone()));
        for sent in [direct.clone(), liquid()] {
            let ran = ran_as([CREATED; 3], usize::MAX, Some(LATER), sent).await;
            let told = format!("{direct:?}").contains("Delete");
            let checked = ran.result.is_ok() == told && (told || !ran.absorbed);
            if !checked || ran.writes.len() != 1 {
                wrong.push((format!("{direct:?}"), usize::MAX, ran.result, ran.writes));
            }
        }
        for from in 1..3 {
            let ran = ran_as([CREATED; 3], from, Some(CREATED), liquid()).await;
            let written = !(active && ran.restricted);
            if (ran.result.is_ok(), ran.writes.len()) != (written, usize::from(written)) {
                wrong.push((format!("{direct:?}"), from, ran.result, ran.writes));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn no_call_reaches_a_task_created_again_under_the_same_id() {
    for (host, _, call) in calls() {
        for liquid in [false, true] {
            let call = |created| match liquid {
                true => Call::Liquid(Box::new(call(created))),
                false => call(created),
            };
            let runs = format!("{:?}", call(CREATED)).contains("Now");
            let ran = ran_as([CREATED; 3], usize::MAX, None, call(CREATED)).await;
            ran.result.unwrap();
            assert_eq!(ran.writes.len(), 1);
            assert_eq!(ran.writes[0]["id"], "poll");
            assert_eq!(ran.writes[0].get("creationSource"), None);
            let mut stale = vec![
                ([CREATED; 3], LATER),
                ([CREATED; 3], ""),
                ([LATER; 3], CREATED),
            ];
            if runs {
                stale.push(([CREATED, LATER, LATER], CREATED));
            }
            if liquid && !host {
                stale.push((
                    [CREATED, if runs { CREATED } else { LATER }, LATER],
                    CREATED,
                ));
            }
            for (reads, created) in stale {
                let ran = ran_as(reads, usize::MAX, None, call(created)).await;
                let what = format!("{liquid} {host} {reads:?} {:?}", ran.writes);
                assert_eq!(ran.result.unwrap_err(), crate::TASK_CHANGED, "{what}");
                assert!(ran.writes.is_empty(), "{what}");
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
    let agent = crate::agents::create(&store.db(), &home, &named("news-bot"), "thread-1").unwrap();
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
async fn a_routine_an_agent_can_still_bring_back_leaves_its_request_open() {
    let (home, _fake, session, agent) = asked_while(|_| true).await;
    let store = &session.shared.store;
    let desk = crate::agents::create(&store.db(), &home, &named("desk"), "thread-2").unwrap();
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
    let (_home, _fake, session, _) = asked_while(|_| false).await;
    assert_eq!(withdrawn(&session).await, "unknown", "its thread is gone");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_routine_another_agent_carries_away_leaves_its_request_open() {
    let (home, _fake, session, _) = asked_while(|_| true).await;
    let store = &session.shared.store;
    let desk = crate::agents::create(&store.db(), &home, &named("desk"), "thread-2").unwrap();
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

#[cfg(unix)]
#[test]
fn a_program_that_starts_meanwhile_does_not_keep_the_home_locked() {
    let dir = crate::tests::Dir::new();
    let done = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                while !done.load(Ordering::Relaxed) {
                    let mut program = std::process::Command::new("true");
                    program.status().unwrap();
                }
            });
        }
        let kept = (0..2_000).filter(|_| {
            drop(take_lock(&dir));
            take_lock(&dir).is_err()
        });
        let kept = kept.count();
        done.store(true, Ordering::Relaxed);
        assert_eq!(kept, 0);
    });
}

#[tokio::test]
async fn unpublished_t3_refuses_host_invitations_and_pairing_but_devices_still_pair() {
    let home = Dir::new();
    let published = AtomicBool::new(true);
    let fake = Fake::start(move |_, _, id| {
        let config = if published.swap(false, Ordering::Relaxed) {
            json!({"directEndpoints":[{"kind":"tailnet","httpBaseUrl":"https://desk.tail.ts.net"}]})
        } else {
            json!({})
        };
        vec![ok(id, config)]
    })
    .await;
    let mut session = session(&home, &fake).await;
    let invite = |kind| Call::Invite {
        kind,
        access: Access::Auto,
    };
    assert!(session.call(invite(ClientKind::Host)).await.is_ok());
    let refused = session.call(invite(ClientKind::Host)).await;
    assert!(
        matches!(&refused, Err(e) if e.contains("Tailscale") && e.contains("T3CODE_TAILSCALE_SERVE") && e.contains("--operator") && e.contains("443"))
    );
    assert!(session.call(invite(ClientKind::Device)).await.is_ok());

    session.caller = Caller::Host(Access::Auto);
    let pairing = Call::Hosts(HostsCall::T3Pairing {
        access: Access::Auto,
        label: "Desk".into(),
    });
    assert_eq!(session.call(pairing).await, refused);
}

#[tokio::test]
async fn t3_counts_as_lost_once_its_process_ended_and_status_fails_without_its_connection() {
    let home = Dir::new();
    let fake = Fake::start(|_, _, _| Vec::new()).await;
    let session = session(&home, &fake).await;
    let status = || session.call(Call::Host(HostCall::Status));
    status().await.unwrap();
    let host = &session.shared.host;
    let lost = tokio::time::timeout(std::time::Duration::from_secs(5), host.lost_t3());
    lost.await.unwrap();
    assert!(host.client.connected());
    fake.close();
    crate::tests::until("disconnected".into(), || !host.client.connected()).await;
    assert!(status().await.is_err());
}

#[tokio::test]
async fn partial_binds_recover_the_other_address_on_retry() {
    let home = Dir::new();
    let fake = Fake::start(|_, _, _| Vec::new()).await;
    let mut shared = session(&home, &fake).await.shared;
    let busy = TcpListener::bind("[::1]:0").await.unwrap();
    let port = busy.local_addr().unwrap().port();
    let setup = Arc::get_mut(&mut shared).unwrap();
    setup.remote_bind = Some(vec!["127.0.0.1".parse().unwrap(), "::1".parse().unwrap()]);
    setup.remote_handshakes = Arc::new(Semaphore::new(1));
    let first = listener::on(&shared, port).await.unwrap();
    assert_eq!(first.addresses, [format!("ws://127.0.0.1:{port}")]);
    let code = hosts::invite(
        &shared.store.db(),
        ClientKind::Device,
        Access::Auto,
        now_ms(),
    )
    .unwrap();
    let address = &first.addresses[0];
    let device = crate::remote::pair(address, &code, "phone").await.unwrap();
    let client = crate::remote::Host::connect_to(address, &device.token, "test")
        .await
        .unwrap();
    client.status().await.unwrap();
    drop(busy);
    tokio::time::pause();
    let retry = tokio::spawn(listener::retry(shared.clone()));
    tokio::task::yield_now().await;
    tokio::time::advance(std::time::Duration::from_secs(31)).await;
    tokio::task::yield_now().await;
    assert_eq!(listener::status(&shared).unwrap().addresses.len(), 2);
    retry.abort();
    tokio::time::resume();
    let unknown = Err("Tailscale did not answer".into());
    let _ = crate::util::lock(&shared.remote).refresh(&shared, port, unknown);
    assert_eq!(listener::status(&shared).unwrap().addresses.len(), 2);
    client.status().await.unwrap();
    crate::util::lock(&shared.remote)
        .refresh(&shared, port, Ok(vec!["::1".parse().unwrap()]))
        .unwrap();
    assert_eq!(
        listener::status(&shared).unwrap().addresses,
        [format!("ws://[::1]:{port}")]
    );
    assert!(client.status().await.is_err());
    listener::off(&shared).await.unwrap();
}
