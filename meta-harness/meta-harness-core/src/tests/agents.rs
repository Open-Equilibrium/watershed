use super::{Dir, WAIT};
use crate::agents::{self, AgentChangeKind, CarriedFile, NewAgent};
use crate::store::Store;
use crate::{AgentEvent, ModelChoice, Permissions, ThreadEvent};
use base64::Engine as _;
use futures_util::StreamExt as _;

pub(super) fn new_agent(permissions: Permissions) -> NewAgent {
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
        agents::routine_copy(&serde_json::json!({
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
    let task = |enabled: bool, schedule: serde_json::Value| serde_json::json!({"enabled": enabled, "schedule": schedule});
    let once = serde_json::json!({"type": "once", "runAt": "1970-01-01T00:00:10.000Z"});
    let returns = |enabled, schedule: &serde_json::Value, now_ms| {
        agents::can_return(&task(enabled, schedule.clone()), now_ms)
    };
    assert!(returns(true, &once, 9_999));
    assert!(!returns(true, &once, 10_000));
    assert!(returns(false, &once, 10_000));
    assert!(returns(
        true,
        &serde_json::json!({"type": "interval", "everyMs": 1}),
        0
    ));
    assert!(!returns(true, &serde_json::json!({"type": "webhook"}), 0));
}

#[test]
fn a_routine_whose_last_state_is_not_known_or_not_the_person_s_returns_paused() {
    let task = |id: &str, title: &str, enabled: bool| serde_json::json!({"id": id, "title": title, "enabled": enabled});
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
        serde_json::json!({"id": "foreign", "threadId": "other", "projectId": "other",
            "title": "Poll", "prompt": "Check.", "enabled": true, "runtimeMode": mode,
            "schedule": {"type": "webhook"}, "modelSelection": {"model": "m1"},
            "interactionMode": "default", "workspaceStrategy": {"type": "worktree"}})
    };
    for (asked, given) in [
        ("full-access", "auto"),
        ("approval-required", "approval-required"),
        ("unknown", "approval-required"),
    ] {
        let mut expected = carried(given);
        for foreign in ["id", "threadId", "projectId"] {
            expected.as_object_mut().unwrap().remove(foreign);
        }
        expected["workspaceStrategy"] = serde_json::json!({"type": "root"});
        let adopted = agents::adopted_routine(&carried(asked), Permissions::Auto);
        assert_eq!(adopted, expected, "{asked}");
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
        let mut task = serde_json::json!({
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
    let carry = agents::pack(&agent, Vec::new()).unwrap();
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
        let tasks = serde_json::json!({"tasks": [{
            "id": "task-1", "title": "Poll", "prompt": "poll", "enabled": true,
            "schedule": {"type": "interval", "everyMs": 300000}, "threadId": "thread-1",
            "runtimeMode": before.mode(),
        }]});
        let (fake, thread) = follow_answering(
            projection(serde_json::json!({})),
            1,
            move |tag, payload, id| match tag {
                "scheduledTasks.subscribe" => vec![chunk(id, vec![tasks.clone()])],
                _ if tag == refused || payload["type"] == refused => {
                    vec![fail(id, serde_json::json!("refused"))]
                }
                _ => vec![ok(id, serde_json::json!({"task": {}}))],
            },
        )
        .await;
        let mut model = agent.model.clone();
        model.model = "another-model".to_owned();
        let result = crate::service::agents::retune(&store, &agent, &[thread], &model, after).await;
        let stored = agents::get(&store.db(), &home, "news-bot")
            .unwrap()
            .unwrap();
        let commands = fake.payloads("orchestration.dispatchCommand");
        let set_model = |p: &serde_json::Value| p["type"] == "thread.model-selection.set";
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
            let names_before = error.contains(before.mode());
            assert!(error.contains(kept), "{error}");
            assert_eq!(names_before, kept != "model", "{error}");
            assert!(names_before || error.contains(after.mode()), "{error}");
        }
    }
}

#[test]
fn what_was_sent_before_is_known_before_it_is_replaced_or_nothing_is_written() {
    let home = Dir::new();
    let store = Store::open(&home.join("meta-harness.sqlite")).unwrap();
    let new = new_agent(Permissions::Auto);
    let id = agents::create(&store.db(), &home, &new, "thread-1")
        .unwrap()
        .id;
    let mark = || agents::mark_of(&store.db(), &id, agents::Mark::Sent).unwrap();
    let note = |handoff: &str| {
        let sent = agents::Sent {
            handoff: handoff.to_owned(),
            ..Default::default()
        };
        agents::note_sent(&store.db(), &id, sent)
    };
    assert_eq!(note("first").unwrap(), None);
    let first = mark();
    assert_eq!(note("second").unwrap(), first);
    let unreadable = Some("not a record");
    agents::set_mark(&store.db(), &id, agents::Mark::Sent, unreadable).unwrap();
    assert!(note("third").is_err());
    assert_eq!(mark().as_deref(), unreadable);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_routine_added_or_changed_after_it_was_sent_stays_on_the_host_the_agent_left() {
    use super::fake_t3::{chunk, ok};
    use super::thread::{follow_answering, projection};
    let task = |id: &str, prompt: &str| serde_json::json!({"id": id, "title": id, "prompt": prompt, "threadId": "thread-1"});
    let copy = |id: &str, prompt: &str| agents::routine_copy(&task(id, prompt));
    let home = Dir::new();
    let store = Store::open(&home.join("meta-harness.sqlite")).unwrap();
    let new = new_agent(Permissions::Auto);
    let id = agents::create(&store.db(), &home, &new, "thread-1")
        .unwrap()
        .id;
    let sent = || agents::sent(&store.db(), &id).unwrap().unwrap();
    let note = |handoff: &str, routines: &[serde_json::Value]| {
        let sent = agents::Sent {
            handoff: handoff.to_owned(),
            routines: routines.to_vec(),
            ..Default::default()
        };
        agents::note_sent(&store.db(), &id, sent).unwrap()
    };
    assert_eq!(note("earlier", &[copy("other", "poll")]), None);
    assert_eq!(sent().handoff, "earlier");
    note("move", &[copy("kept", "poll"), copy("edited", "poll")]);
    let next = [
        copy("kept", "poll"),
        copy("edited", "new"),
        copy("added", "poll"),
    ];
    note("move", &next);
    let sent = sent();
    assert_eq!(sent.handoff, "move");
    assert_eq!(sent.routines, [copy("kept", "poll")]);
    for id in ["kept", "edited", "added"] {
        assert!(sent.ids.contains(&serde_json::json!(id)), "{id}");
    }
    assert!(!sent.ids.contains(&serde_json::json!("other")));

    let tasks = [
        task("kept", "poll"),
        task("edited", "new"),
        task("added", "poll"),
    ];
    let (fake, thread) = follow_answering(
        projection(serde_json::json!({})),
        1,
        move |tag, _, id| match tag {
            "scheduledTasks.subscribe" => {
                vec![chunk(id, vec![serde_json::json!({"tasks": tasks})])]
            }
            _ => vec![ok(id, serde_json::json!({}))],
        },
    )
    .await;
    thread.remove_sent_routines(&sent.routines).await.unwrap();
    let removed = fake.payloads("scheduledTasks.delete");
    assert_eq!(removed, [serde_json::json!({"id": "kept"})]);
}
