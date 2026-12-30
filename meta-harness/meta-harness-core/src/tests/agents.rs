use super::{Dir, WAIT};
use crate::agents::{self, AgentChangeKind, CarriedFile, NewAgent};
use crate::store::Store;
use crate::{AgentEvent, ModelChoice, Permissions, ThreadEvent};
use base64::Engine as _;
use futures_util::StreamExt as _;
use serde_json::{Value, json};

pub(crate) fn new_agent(permissions: Permissions) -> NewAgent {
    NewAgent {
        name: Some("news-bot".to_owned()),
        root: "/repo".to_owned(),
        model: ModelChoice {
            instance: "codex".to_owned(),
            model: "gpt-6.1".to_owned(),
            options: Vec::new(),
        },
        permissions,
        instructions: "Keep the news page current.".to_owned(),
        request: None,
        thread: None,
        set: Default::default(),
    }
}

fn file(path: &str, text: &str) -> CarriedFile {
    CarriedFile {
        path: path.to_owned(),
        bytes: base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(text),
    }
}

fn unpack(folder: &std::path::Path, files: &[CarriedFile]) -> Result<(), String> {
    agents::unpack(folder, files, |_| Ok(()))
}

fn text(path: std::path::PathBuf) -> String {
    std::fs::read_to_string(path).unwrap()
}

#[cfg(unix)]
fn assert_private(path: &std::path::Path) {
    use std::os::unix::fs::PermissionsExt;
    let mode = path.metadata().unwrap().permissions().mode() & 0o777;
    let expected = if path.is_dir() { 0o700 } else { 0o600 };
    assert_eq!(mode, expected, "{}", path.display());
}

#[cfg(windows)]
fn assert_private(path: &std::path::Path) {
    let path: std::path::PathBuf = path.components().collect();
    let output = std::process::Command::new("icacls")
        .arg(&path)
        .output()
        .unwrap();
    let listed = String::from_utf8_lossy(&output.stdout);
    let user = std::env::var("USERNAME").unwrap();
    assert_eq!(listed.matches(":(").count(), 1, "{listed}");
    assert!(listed.contains(&format!("\\{user}:(")), "{listed}");
    assert!(listed.contains("(F)"), "{listed}");
    assert!(!listed.contains("(I)"), "{listed}");
}

const CREATED: &str = "2026-01-01T00:00:00.000Z";

#[test]
fn a_switch_whose_second_record_is_refused_leaves_both_as_they_were() {
    let home = Dir::new();
    let path = home.join("meta-harness.sqlite");
    let store = Store::open(&path).unwrap();
    let id = agents::create(&store.db(), &home, &new_agent(Permissions::Auto), "old")
        .unwrap()
        .id;
    let refuse = "CREATE TRIGGER cut_off BEFORE INSERT ON agent_thread
                  BEGIN SELECT RAISE(ABORT, 'cut off'); END;";
    store.db().execute_batch(refuse).unwrap();
    assert!(agents::advance(&store.db(), &id, "next", "old").is_err());
    drop(store);

    let store = Store::open(&path).unwrap();
    let records = || {
        let agent = agents::get(&store.db(), &home, &id).unwrap().unwrap();
        let threads = agents::threads(&store.db(), &id).unwrap();
        (agent.thread, agent.previous, agent.generation, threads)
    };
    let (_, _, first, _) = records();
    let old = || "old".to_owned();
    assert_eq!(records(), (old(), None, first, vec![old()]));
    store.db().execute_batch("DROP TRIGGER cut_off").unwrap();
    agents::advance(&store.db(), &id, "next", "old").unwrap();
    let next = || "next".to_owned();
    let both = vec![next(), old()];
    assert_eq!(records(), (next(), Some(old()), first + 1, both));
}

#[test]
fn an_agent_s_instructions_are_kept_private_whole_and_apart_from_its_other_files() {
    let home = Dir::new();
    let store = Store::open(&home.join("meta-harness.sqlite")).unwrap();
    let new = NewAgent {
        name: None,
        ..new_agent(Permissions::Auto)
    };
    let agent = agents::create(&store.db(), &home, &new, "thread-1").unwrap();
    assert!(!agent.named);
    assert_eq!(agents::instructions(&agent).unwrap(), new.instructions);
    let seen = agents::seen(&store.db(), &agent.id).unwrap();
    assert_eq!(seen.instructions, new.instructions);
    assert_private(&agent.memory);
    let kept = agent.memory.join("instructions.tmp");
    std::fs::write(&kept, "kept").unwrap();
    agents::write_instructions(&agent, "Rewritten.").unwrap();
    assert_eq!(text(kept), "kept");
    assert_eq!(agents::instructions(&agent).unwrap(), "Rewritten.");
    assert_private(&agents::instructions_file(&agent));
}

#[test]
fn routine_changes_are_found_by_what_the_person_sees() {
    let task = |id: &str, title: &str, model: &str| {
        agents::routine_copy(&json!({
            "id": id, "title": title, "prompt": "Check.", "enabled": true,
            "modelSelection": {"model": model}, "nextRunAt": "later",
        }))
    };
    let snapshot = |routines| agents::Snapshot {
        instructions: "# a\n".to_owned(),
        routines,
        fresh: false,
    };
    let seen = snapshot(vec![
        task("kept", "Kept", "m1"),
        task("renamed", "Old", "m1"),
        task("gone", "Gone", "m1"),
    ]);
    let now = snapshot(vec![
        task("kept", "Kept", "m2"),
        task("renamed", "New", "m1"),
        task("new", "New", "m1"),
    ]);
    let found: Vec<_> = agents::differences(&seen, &now)
        .into_iter()
        .map(|(kind, ..)| kind)
        .collect();
    use AgentChangeKind::{RoutineAdded, RoutineChanged, RoutineRemoved};
    assert_eq!(found, [RoutineChanged, RoutineAdded, RoutineRemoved]);
    assert!(task("x", "X", "m").get("nextRunAt").is_none());
}

#[test]
fn a_routine_deleted_with_its_thread_returns_unless_its_time_or_its_address_is_gone() {
    let task = |enabled: bool, schedule: Value| json!({"enabled": enabled, "schedule": schedule});
    let once = json!({"type": "once", "runAt": "1970-01-01T00:00:10.000Z"});
    let returns = |enabled, schedule: &Value, now_ms| {
        agents::can_return(&task(enabled, schedule.clone()), now_ms)
    };
    assert!(returns(true, &once, 9_999));
    assert!(!returns(true, &once, 10_000));
    assert!(returns(false, &once, 10_000));
    assert!(returns(true, &json!({"type": "interval", "everyMs": 1}), 0));
    assert!(!returns(true, &json!({"type": "webhook"}), 0));
}

#[test]
fn a_routine_whose_last_state_is_not_known_or_not_the_person_s_returns_paused() {
    let task = |id: &str, title: &str, enabled: bool| json!({"id": id, "title": title, "enabled": enabled});
    let seen = agents::Snapshot {
        routines: vec![
            task("a", "A", true),
            task("b", "B", true),
            task("c", "C", false),
        ],
        ..Default::default()
    };
    let listed = vec![task("a", "A", true), task("b", "Changed", true)];
    assert_eq!(
        agents::last_state(&seen, Some(&listed)),
        [
            (task("a", "A", true), false),
            (task("b", "Changed", false), true)
        ],
        "a change made during an unfinished turn"
    );
    let mut redirected = seen.clone();
    for (task, to) in redirected
        .routines
        .iter_mut()
        .zip(["fresh_session", "continue"])
    {
        task["threadMode"] = to.into();
    }
    let mut listed = redirected.routines.clone();
    listed[0]["threadMode"] = "continue".into();
    let paused = agents::last_state(&redirected, Some(&listed));
    let paused: Vec<_> = paused
        .iter()
        .map(|(task, paused)| (&task["threadMode"], *paused))
        .collect();
    let expected = ["continue".into(), "continue".into(), Value::Null];
    assert_eq!(
        paused,
        expected
            .iter()
            .zip([true, false, false])
            .collect::<Vec<_>>()
    );
    assert_eq!(
        agents::last_state(&seen, None),
        [
            (task("a", "A", false), true),
            (task("b", "B", false), true),
            (task("c", "C", false), false)
        ],
        "T3 was not followed until the deletion"
    );
}

#[test]
fn an_unconfirmed_replacement_with_the_same_settings_returns_paused() {
    let original = json!({"id":"same", "enabled":true, "createdAt":"2026-01-02T00:00:00.001Z"});
    let mut replacement = original.clone();
    replacement["createdAt"] = json!("2026-01-02T00:00:00.002Z");
    let seen = agents::Snapshot {
        routines: vec![original],
        ..Default::default()
    };
    let listed = vec![replacement.clone()];
    replacement["enabled"] = json!(false);
    assert_eq!(
        agents::last_state(&seen, Some(&listed)),
        [(replacement, true)]
    );
}

#[test]
fn a_named_agent_is_asked_its_first_request_only_in_its_first_thread() {
    let home = Dir::new();
    let store = Store::open(&home.join("meta-harness.sqlite")).unwrap();
    let new = NewAgent {
        request: Some("Collect the first feeds.".to_owned()),
        ..new_agent(Permissions::Auto)
    };
    let agent = agents::create(&store.db(), &home, &new, "thread-1").unwrap();
    let asked = |generation, named| {
        let agent = crate::Agent {
            generation,
            named,
            ..agent.clone()
        };
        agents::opening(&agent, "", None).contains("Collect the first feeds.")
    };
    assert!(asked(0, true));
    assert!(!asked(1, true));
    assert!(asked(1, false), "its job is known only from the request");
}

#[test]
fn an_adopted_routine_keeps_only_its_own_fields_and_at_most_the_link_s_access() {
    let carried = |mode: &str| {
        json!({"id": "foreign", "threadId": "other", "projectId": "other",
            "title": "Poll", "prompt": "Check.", "enabled": true, "runtimeMode": mode,
            "schedule": {"type": "webhook"}, "modelSelection": {"model": "m1"},
            "interactionMode": "default", "workspaceStrategy": {"type": "worktree"}})
    };
    let fresh = "fresh_session";
    for (asked, given, destination, kept) in [
        ("full-access", "auto", Some(fresh), fresh),
        ("full-access", "auto", Some("continue"), "continue"),
        ("approval-required", "approval-required", None, "continue"),
        ("unknown", "approval-required", Some("unknown"), "continue"),
    ] {
        let mut expected = carried(given);
        expected["threadMode"] = kept.into();
        for foreign in ["id", "threadId", "projectId"] {
            expected.as_object_mut().unwrap().remove(foreign);
        }
        expected["workspaceStrategy"] = json!({"type": "root"});
        let mut sent = carried(asked);
        if let Some(destination) = destination {
            sent["threadMode"] = destination.into();
        }
        let adopted = agents::adopted_routine(&sent, Permissions::Auto);
        assert_eq!(adopted, expected, "{asked} {destination:?}");
    }
}

#[test]
fn a_moving_routine_keeps_how_it_sends_and_a_gate_script_turns_it_off_below_full_access() {
    use Permissions::{Auto, FullAccess, Supervised};
    for (send, gate, enabled, cap, on) in [
        (true, false, true, Auto, true),
        (false, false, true, Supervised, true),
        (false, true, true, FullAccess, true),
        (false, true, true, Auto, false),
        (true, true, false, FullAccess, false),
    ] {
        let mut task = json!({
            "title": "Morning", "runtimeMode": "full-access", "enabled": enabled,
        });
        if send {
            task["sendMode"] = "auto".into();
        }
        if gate {
            task["gateScript"] = "test -f news".into();
        }
        let moved = agents::adopted_routine(&agents::routine_copy(&task), cap);
        for key in ["sendMode", "gateScript"] {
            assert_eq!(moved.get(key), task.get(key), "{task}");
        }
        assert_eq!(moved["enabled"], on, "{task}");
    }
}

#[test]
fn a_carry_moves_memory_whole_and_refuses_unsafe_paths_and_sizes() {
    let home = Dir::new();
    let store = Store::open(&home.join("meta-harness.sqlite")).unwrap();
    let agent = agents::create(
        &store.db(),
        &home,
        &new_agent(Permissions::Auto),
        "thread-1",
    )
    .unwrap();
    std::fs::create_dir_all(agent.memory.join("days")).unwrap();
    std::fs::write(agent.memory.join("days/raw.md"), "raw").unwrap();
    let sent = json!({"id": "sent", "createdAt": "2026-01-01T00:00:00.000Z"});
    let mut kept = agents::observed_routine(&sent);
    kept["threadMode"] = json!("fresh_session");
    let carry = agents::pack(&agent, vec![kept.clone()]).unwrap();
    assert_eq!(carry.routines, [kept]);
    let paths: Vec<_> = carry.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["days/raw.md", "instructions.md"]);

    let target = home.join("arrived");
    let aside = target.with_extension("replaced");
    std::fs::create_dir_all(&aside).unwrap();
    std::fs::write(aside.join("notes.md"), "kept").unwrap();
    let mut unsafe_paths = vec![
        "../escape.md",
        "/etc/passwd",
        "",
        "days//notes.md",
        "days/./notes.md",
        "days/",
    ];
    if cfg!(windows) {
        unsafe_paths.extend(["days\\notes.md", "notes.md:stream"]);
    }
    for path in unsafe_paths {
        let refused = unpack(&target, &[file("notes.md", "new"), file(path, "x")]);
        assert!(refused.is_err(), "{path:?}");
        assert_eq!(text(target.join("notes.md")), "kept");
    }
    let twice = [file("a.md", "1"), file("a.md", "2")];
    assert!(unpack(&target, &twice).is_err());
    std::fs::write(home.join("probe"), "").unwrap();
    let aliased = [file("a.md", "1"), file("A.md", "2")];
    let refused = unpack(&home.join("aliased"), &aliased).is_err();
    assert_eq!(refused, home.join("PROBE").exists());
    let two = [file("a.md", "0123456789"), file("b.md", "0123456789")];
    assert!(agents::stage(&home.join("fits"), &two, 20).is_ok());
    assert!(agents::stage(&home.join("over"), &two, 19).is_err());

    unpack(&target, &carry.files).unwrap();
    assert_eq!(text(target.join("days/raw.md")), "raw");
    assert!(!target.join("notes.md").exists());
    assert_private(&target.join("days/raw.md"));
}

#[cfg(unix)]
#[test]
fn a_replacement_that_cannot_be_made_durable_leaves_the_previous_memory_active() {
    use std::os::unix::fs::PermissionsExt;
    let home = Dir::new();
    let folder = home.join("arrived");
    unpack(&folder, &[file("notes.md", "old")]).unwrap();
    let mode = |mode| std::fs::set_permissions(&*home, std::fs::Permissions::from_mode(mode));
    mode(0o300).unwrap();
    let outcome = unpack(&folder, &[file("notes.md", "new")]);
    mode(0o700).unwrap();
    assert!(outcome.is_err());
    assert_eq!(text(folder.join("notes.md")), "old");
}

#[cfg(unix)]
#[test]
fn packing_reads_only_plain_files_inside_the_memory_within_the_budget() {
    let home = Dir::new();
    let root = home.canonicalize().unwrap();
    let grown = home.join("grown.md");
    std::fs::write(&grown, "0123456789").unwrap();
    assert_eq!(
        agents::read_within(&root, &grown, 0).unwrap(),
        b"0123456789"
    );
    assert!(agents::read_within(&root, &grown, agents::MAX_MEMORY_BYTES - 10).is_ok());
    assert!(agents::read_within(&root, &grown, agents::MAX_MEMORY_BYTES - 9).is_err());

    let link = home.join("link.md");
    std::os::unix::fs::symlink(&grown, &link).unwrap();
    assert!(agents::read_within(&root, &link, 0).is_err());

    let memory = home.join("memory");
    std::fs::create_dir_all(memory.join("days")).unwrap();
    std::fs::write(memory.join("days/raw.md"), "inside").unwrap();
    let listed = agents::memory_files(&memory).unwrap();
    std::fs::rename(memory.join("days"), home.join("days-aside")).unwrap();
    std::os::unix::fs::symlink(home.join("days-aside"), memory.join("days")).unwrap();
    let memory_root = memory.canonicalize().unwrap();
    assert!(agents::read_within(&memory_root, &listed[0].1, 0).is_err());

    let pipe = memory.join("pipe.md");
    let made = std::process::Command::new("mkfifo").arg(&pipe).status();
    assert!(made.unwrap().success());
    let (sent, outcome) = std::sync::mpsc::channel();
    std::thread::spawn(move || sent.send(agents::read_within(&memory_root, &pipe, 0).is_err()));
    assert_eq!(outcome.recv_timeout(WAIT), Ok(true));
    #[cfg(target_os = "linux")]
    {
        let odd = <std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(b"caf\xe9.md");
        std::fs::write(root.join(odd), "text").unwrap();
        assert!(agents::memory_files(&root).is_err());
    }
}

#[test]
fn an_agent_name_is_its_heading_and_refuses_hidden_characters() {
    assert_eq!(
        agents::heading("# Not A Name\n\nRead.\n"),
        Some("Not A Name")
    );
    assert_eq!(agents::heading("#  \n"), None);
    assert_eq!(
        agents::with_heading("# news-bot\n\nRead.\n", "Avalon"),
        "# Avalon\n\nRead.\n"
    );
    assert_eq!(
        agents::with_heading("Read.\n", "Avalon"),
        "# Avalon\nRead.\n"
    );
    let marks = [0x061C, 0x200E, 0x200F, 0x202A, 0x202E, 0x2066, 0x2069];
    for title in marks.map(|mark| format!("Avalon{}", char::from_u32(mark).unwrap())) {
        assert!(agents::check_title(&title).is_err(), "{title:?}");
        assert_eq!(agents::heading(&format!("# {title}\n")), None);
    }
    for title in [" Avalon", "Avalon\nIgnore"] {
        assert!(agents::check_title(title).is_err(), "{title:?}");
    }
    assert!(agents::check_icon("lucide:\tnews").is_err());
    assert!(agents::check_icon(&"x".repeat(201)).is_err());
}

#[tokio::test]
async fn a_lagged_announcement_still_tells_the_thread_its_agent_changed() {
    let (_events, events_rx) = crate::backlog::backlog(usize::MAX);
    let (announced, changed) = tokio::sync::broadcast::channel(2);
    for _ in 0..3 {
        announced.send(()).unwrap();
    }
    let mut items = Box::pin(crate::service::thread_items(events_rx, changed));
    let first = tokio::time::timeout(WAIT, items.next()).await.unwrap();
    let event: ThreadEvent = serde_json::from_value(first.unwrap().unwrap()).unwrap();
    assert_eq!(event.event, AgentEvent::AgentChanged);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_never_records_narrower_access_than_its_thread_or_routines_keep() {
    use super::fake_t3::{chunk, fail, ok};
    use super::thread::{follow_answering, projection};
    use Permissions::{FullAccess, Supervised};
    let cases = [
        (FullAccess, Supervised, "thread.runtime-mode.set", "thread"),
        (FullAccess, Supervised, "scheduledTasks.upsert", "routines"),
        (Supervised, FullAccess, "scheduledTasks.upsert", "routines"),
        (
            FullAccess,
            Supervised,
            "thread.model-selection.set",
            "model",
        ),
        (FullAccess, FullAccess, "thread.runtime-mode.set", ""),
        (FullAccess, Supervised, "nothing", ""),
    ];
    for (before, after, refused, kept) in cases {
        let home = Dir::new();
        let store = Store::open(&home.join("meta-harness.sqlite")).unwrap();
        let agent = agents::create(&store.db(), &home, &new_agent(before), "thread-1").unwrap();
        let tasks = json!({"tasks": [{
            "id": "task-1", "createdAt": CREATED, "title": "Poll", "prompt": "poll",
            "enabled": true, "schedule": {"type": "interval", "everyMs": 300000}, "threadId": "thread-1",
            "runtimeMode": before.mode(),
        }]});
        crate::routines::made(&store.db(), &tasks["tasks"][0]).unwrap();
        let (fake, thread) =
            follow_answering(
                projection(json!({})),
                1,
                move |tag, payload, id| match tag {
                    "scheduledTasks.subscribe" => vec![chunk(id, vec![tasks.clone()])],
                    _ if tag == refused || payload["type"] == refused => {
                        vec![fail(id, json!("refused"))]
                    }
                    _ => vec![ok(
                        id,
                        json!({"task": {"id": "task-1", "createdAt": CREATED}}),
                    )],
                },
            )
            .await;
        let mut model = agent.model.clone();
        model.model = "another-model".to_owned();
        let result =
            crate::service::agents::retune(&store, &agent, &[thread], &model, Some(after), false)
                .await;
        let stored = agents::get(&store.db(), &home, "news-bot")
            .unwrap()
            .unwrap();
        let commands = fake.payloads("orchestration.dispatchCommand");
        let set_model = |p: &Value| p["type"] == "thread.model-selection.set";
        assert_eq!(
            commands.iter().any(set_model),
            kept != "thread",
            "{refused}"
        );
        if kept.is_empty() {
            result.unwrap();
            assert_eq!((stored.permissions, stored.model), (after, model));
            let modes: Vec<_> = commands
                .iter()
                .filter(|p| p["type"] == "thread.runtime-mode.set")
                .map(|p| (p["threadId"].as_str(), p["runtimeMode"].as_str()))
                .collect();
            let changed = [(Some("thread-1"), Some(after.mode()))];
            assert_eq!(modes, changed[usize::from(before == after)..]);
            let upserts = fake.payloads("scheduledTasks.upsert");
            let upserts: Vec<_> = upserts
                .iter()
                .map(|p| (p["id"].as_str(), p["runtimeMode"].as_str()))
                .collect();
            assert_eq!(upserts, [(Some("task-1"), Some(after.mode()))]);
        } else {
            assert_eq!(stored.permissions, FullAccess, "{refused}");
            let error = result.unwrap_err();
            let mode = match kept {
                "thread" => before.mode(),
                "model" => after.mode(),
                _ => "earlier model and permissions",
            };
            assert!(error.contains(kept) && error.contains(mode), "{error}");
        }
    }
}

#[test]
fn what_an_unresolved_move_carried_stays_uncertain_once_its_record_goes() {
    use crate::database::Database as _;
    let home = Dir::new();
    let store = Store::open(&home.join("meta-harness.sqlite")).unwrap();
    let db = store.db();
    let states = || -> Vec<(String, String)> {
        db.all("SELECT id, state FROM routine ORDER BY id", [], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .unwrap()
    };
    let stand = |expected: [&str; 3]| {
        let ids = ["carried", "kept", "other"];
        assert_eq!(
            states(),
            ids.map(|id| id.to_owned())
                .into_iter()
                .zip(expected.map(str::to_owned))
                .collect::<Vec<_>>()
        );
    };
    let new = new_agent(Permissions::Auto);
    let agent = || agents::create(&db, &home, &new, "thread-1").unwrap().id;
    let begin = |id: &str| {
        db.execute("DELETE FROM routine", []).unwrap();
        for (request, agent) in [("carried", id), ("kept", id), ("other", "another")] {
            db.execute(
                "INSERT INTO routine (id, agent, origin, state) VALUES (?1, ?2, 'request', 'here')",
                [request, agent],
            )
            .unwrap();
        }
    };

    let id = agent();
    begin(&id);
    let sent = agents::Sent {
        carried: ["carried", "other"].map(|id| json!({"id": id})).to_vec(),
        ..Default::default()
    };
    agents::note_sent(&db, &id, &sent).unwrap();
    stand(["here"; 3]);
    agents::remove(&db, &id).unwrap();
    stand(["untraced", "here", "untraced"]);

    let id = agent();
    begin(&id);
    let unreadable = Some("not a record");
    agents::set_mark(&db, &id, agents::Mark::Sent, unreadable).unwrap();
    agents::remove(&db, &id).unwrap();
    stand(["untraced", "untraced", "here"]);

    let id = agent();
    begin(&id);
    agents::remove(&db, &id).unwrap();
    stand(["here"; 3]);
}

#[tokio::test(flavor = "multi_thread")]
async fn changing_only_the_model_preserves_thread_and_routine_restrictions() {
    use super::fake_t3::{chunk, ok};
    use super::thread::{follow_answering, projection};
    let home = Dir::new();
    let store = Store::open(&home.join("meta-harness.sqlite")).unwrap();
    let agent = agents::create(
        &store.db(),
        &home,
        &new_agent(Permissions::FullAccess),
        "thread-1",
    )
    .unwrap();
    let made = json!({"id": "task-1", "createdAt": CREATED});
    crate::routines::made(&store.db(), &made).unwrap();
    let mut snapshot = projection(json!({}));
    snapshot["thread"]["runtimeMode"] = json!("approval-required");
    let (fake, thread) = follow_answering(snapshot, 1, |tag, _, id| match tag {
        "scheduledTasks.subscribe" => vec![chunk(
            id,
            vec![json!({"tasks": [{
                "id": "task-1", "createdAt": CREATED, "title": "Poll", "prompt": "poll",
                "enabled": true, "schedule": {"type": "interval", "everyMs": 300000}, "threadId": "thread-1",
                "runtimeMode": "approval-required"
            }]})],
        )],
        _ => vec![ok(
            id,
            json!({"task": {"id": "task-1", "createdAt": CREATED}}),
        )],
    })
    .await;
    let mut model = agent.model.clone();
    model.model = "another-model".to_owned();
    crate::service::agents::retune(&store, &agent, &[thread], &model, None, false)
        .await
        .unwrap();
    let commands = fake.payloads("orchestration.dispatchCommand");
    assert!(
        commands
            .iter()
            .all(|p| p["type"] != "thread.runtime-mode.set")
    );
    assert!(
        commands
            .iter()
            .any(|p| p["type"] == "thread.model-selection.set")
    );
    assert_eq!(
        fake.payloads("scheduledTasks.upsert")[0]["runtimeMode"],
        "approval-required"
    );

    let mut snapshot = projection(json!({}));
    snapshot["thread"]["runtimeMode"] = json!("approval-required");
    let (_host, restricted) = follow_answering(snapshot, 1, |_, _, id| {
        vec![super::fake_t3::fail(id, json!("model refused"))]
    })
    .await;
    let error = crate::service::agents::retune(&store, &agent, &[restricted], &model, None, false)
        .await
        .unwrap_err();
    assert!(error.contains("model"));
    assert!(!error.contains("full-access"), "{error}");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_arriving_agent_obeys_the_receiving_ceiling_without_raising_the_thread() {
    use super::fake_t3::ok;
    use super::thread::{follow_answering, projection};
    for (mode, ceiling, allowed, lowered) in [
        ("unknown", Permissions::Auto, false, false),
        ("unknown", Permissions::FullAccess, false, false),
        ("approval-required", Permissions::Auto, true, false),
        ("approval-required", Permissions::FullAccess, true, false),
        ("full-access", Permissions::FullAccess, true, false),
        ("full-access", Permissions::Supervised, true, true),
    ] {
        let mut snapshot = projection(json!({}));
        snapshot["thread"]["runtimeMode"] = json!(mode);
        let (fake, thread) =
            follow_answering(snapshot, 1, |_, _, id| vec![ok(id, json!({}))]).await;
        let result = crate::service::agents::apply_arrival_ceiling(&thread, ceiling).await;
        assert_eq!(result.is_ok(), allowed, "{mode}");
        let commands = fake.payloads("orchestration.dispatchCommand");
        assert_eq!(commands.len(), usize::from(lowered), "{mode}");
        if lowered {
            assert_eq!(commands[0]["runtimeMode"], "approval-required");
        }
    }
}

#[tokio::test]
async fn an_incomplete_task_list_never_authorizes_creation_or_replay() {
    use super::fake_t3::{Fake, chunk, ok};
    let task = json!({"id":"sent"});
    for list in [
        json!({"tasks":[{"id":" sent "}]}),
        json!({"tasks":[{"id":""}]}),
        json!({"tasks":[task,task]}),
        json!({"tasks":[task,{}]}),
        json!({}),
        json!({"tasks":{}}),
    ] {
        let reply = list.clone();
        let fake = Fake::start(move |tag, _, id| match tag {
            "scheduledTasks.subscribe" => vec![chunk(id, vec![reply.clone()])],
            _ => vec![ok(id, json!({}))],
        })
        .await;
        let result =
            crate::service::agents::saved_earlier(&fake.client().await, Some("sent")).await;
        assert!(result.is_err(), "{list}");
    }
}

#[tokio::test]
async fn an_incomplete_task_list_never_overwrites_or_claims_a_returning_routine() {
    use super::fake_t3::{chunk, ok};
    use super::thread::{follow_answering, projection};
    use crate::service::agents::{Watchers, return_routines};
    let home = Dir::new();
    let store = Store::open(&home.join("meta-harness.sqlite")).unwrap();
    let agent = agents::create(
        &store.db(),
        &home,
        &new_agent(Permissions::FullAccess),
        "old",
    )
    .unwrap();
    agents::advance(&store.db(), &agent.id, "thread-1", "old").unwrap();
    let agent = agents::get(&store.db(), &home, &agent.id).unwrap().unwrap();
    let original = "2026-01-02T00:00:00.000Z";
    let task = json!({"id":"sent","title":"Sent","threadId":"old","createdAt":original,
        "enabled":true,"runtimeMode":"full-access","schedule":{"type":"interval","everyMs":300000}});
    let mut seen = agents::seen(&store.db(), &agent.id).unwrap();
    seen.routines.push(agents::observed_routine(&task));
    agents::set_seen(&store.db(), &agent.id, &seen).unwrap();
    crate::routines::give_to_liquid(&store.db(), ("sent", original)).unwrap();
    for list in [
        json!({"tasks":[{}]}),
        json!({}),
        json!({"tasks":{}}),
        json!({"tasks":[{"id":" sent "}]}),
        json!({"tasks":[{"id":""}]}),
        json!({"tasks":[task,task]}),
    ] {
        let reply = list.clone();
        let (fake, thread) =
            follow_answering(
                projection(json!({})),
                1,
                move |tag, request, id| match tag {
                    "scheduledTasks.subscribe" => vec![chunk(id, vec![reply.clone()])],
                    "scheduledTasks.upsert" => {
                        let mut saved = request.clone();
                        saved["createdAt"] = json!("2026-01-03T00:00:00.000Z");
                        vec![ok(id, json!({"task":saved}))]
                    }
                    _ => vec![ok(id, json!({}))],
                },
            )
            .await;
        let result = return_routines(&store, &Watchers::default(), &agent, "old", &thread).await;
        let created: String = store
            .db()
            .query_row("SELECT created FROM routine WHERE id='sent'", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(created, original, "{list}");
        assert!(fake.payloads("scheduledTasks.upsert").is_empty(), "{list}");
        assert_eq!(
            agents::seen(&store.db(), &agent.id).unwrap().routines,
            seen.routines
        );
        assert!(result.is_err(), "{list}");
    }
}

mod outside_liquid;
mod replaced;
mod routine_writes;

#[tokio::test]
async fn what_t3_continues_by_itself_belongs_to_the_run_it_continues() {
    use super::thread::{follow, projection, run};
    let by_t3 = |turn: u64, source: &str| json!({"id":format!("m{turn}"), "createdBy":"agent", "creationSource":source});
    let continuing = |turn: u64, key: &str, of: &str| {
        let mut run = run(&format!("r{turn}"), turn, "completed", &format!("m{turn}"));
        run[key] = json!(of);
        run
    };
    let done = |turn: u64| run(&format!("r{turn}"), turn, "completed", &format!("m{turn}"));
    let runs = json!([
        done(1),
        done(2),
        done(3),
        continuing(4, "restartContinuationOfRunId", "r2"),
        continuing(5, "usageLimitContinuationOfRunId", "r4"),
        done(6),
        continuing(7, "manualContinuationOfRunId", "r6"),
        done(8),
        done(9),
        done(10),
        run("r11", 11, "rolled_back", "m11"),
        run("r12", 12, "queued", "m12")
    ]);
    let person =
        |turn: u64| json!({"id":format!("m{turn}"), "createdBy":"user", "creationSource":"web"});
    let mut messages: Vec<_> = [1, 2, 3, 6, 7, 10, 11, 12].map(person).into();
    messages.extend(
        [(4, "server"), (5, "server"), (8, "mcp"), (9, "provider")]
            .map(|(turn, source)| by_t3(turn, source)),
    );
    messages.extend([3, 6, 7, 8, 10].map(|turn: u64| {
        json!({"id":format!("reply{turn}"), "runId":format!("r{turn}"), "role":"assistant",
            "createdBy":"agent", "creationSource":"provider"})
    }));
    for message in &mut messages {
        if ["m2", "m11", "m12"]
            .map(Value::from)
            .contains(&message["id"])
        {
            message["scheduledTaskId"] = json!("feeds");
        }
    }
    let records = json!({"runs":runs, "messages":messages});
    let (_fake, thread) = follow(projection(records), 1).await;
    let routine: Vec<_> = (1..=10)
        .filter(|turn| thread.started_by_routine(*turn))
        .collect();
    assert_eq!(routine, [2, 4, 5]);
    let after = [1, 5, 10, 11].map(|turn| thread.ran_a_routine_after(turn));
    assert_eq!(after, [true, true, true, false]);
}
