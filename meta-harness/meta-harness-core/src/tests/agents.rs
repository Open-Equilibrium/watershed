use super::{Dir, WAIT};
use crate::agents::{self, AgentChangeKind, NewAgent};
use crate::store::Store;
use crate::{AgentEvent, ModelChoice, Permissions, ThreadEvent};
use base64::Engine as _;
use futures_util::StreamExt as _;

fn new_agent(name: &str) -> NewAgent {
    NewAgent {
        name: Some(name.to_owned()),
        root: "/repo".to_owned(),
        model: ModelChoice {
            instance: "codex".to_owned(),
            model: "gpt-6.1".to_owned(),
            options: Vec::new(),
        },
        permissions: Permissions::FullAccess,
        instructions: "Keep the news page current.".to_owned(),
        request: None,
        thread: None,
    }
}

#[cfg(unix)]
fn mode(path: &std::path::Path) -> u32 {
    std::os::unix::fs::PermissionsExt::mode(&path.metadata().unwrap().permissions()) & 0o777
}

fn tree(folder: &std::path::Path) -> Vec<(String, Vec<u8>)> {
    let mut found = Vec::new();
    let mut pending = vec![folder.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path);
            } else {
                let name = path
                    .strip_prefix(folder)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned();
                found.push((name, std::fs::read(&path).unwrap()));
            }
        }
    }
    found.sort();
    found
}

#[test]
fn routine_changes_are_found_by_what_the_person_sees() {
    let task = |id: &str, title: &str, model: &str| {
        agents::routine_copy(&serde_json::json!({
            "id": id, "title": title, "prompt": "Check.", "enabled": true,
            "schedule": {"type": "interval", "everyMs": 60_000},
            "modelSelection": {"instanceId": "codex", "model": model}, "nextRunAt": "later",
        }))
    };
    let seen = agents::Snapshot {
        instructions: "# a\n".to_owned(),
        routines: vec![
            task("kept", "Kept", "m1"),
            task("renamed", "Old", "m1"),
            task("gone", "Gone", "m1"),
        ],
        fresh: false,
    };
    let now = agents::Snapshot {
        instructions: "# a\n".to_owned(),
        routines: vec![
            task("kept", "Kept", "m2"),
            task("renamed", "New", "m1"),
            task("new", "New", "m1"),
        ],
        fresh: false,
    };

    let found: Vec<_> = agents::differences(&seen, &now)
        .into_iter()
        .map(|(kind, ..)| kind)
        .collect();

    assert_eq!(
        found,
        [
            AgentChangeKind::RoutineChanged,
            AgentChangeKind::RoutineAdded,
            AgentChangeKind::RoutineRemoved
        ]
    );
    assert!(task("x", "X", "m").get("nextRunAt").is_none());
}

#[test]
fn a_moving_routine_keeps_how_it_sends_and_leaves_an_unknown_mode_out() {
    let task = |mode: Option<&str>| {
        let mut task = serde_json::json!({"title": "Morning", "runtimeMode": "auto"});
        if let Some(mode) = mode {
            task["sendMode"] = mode.into();
        }
        agents::adopted_routine(&agents::routine_copy(&task), Permissions::Auto)
    };
    assert_eq!(task(Some("auto"))["sendMode"], "auto");
    assert!(task(None).get("sendMode").is_none());
}

#[test]
fn a_moving_routine_keeps_its_gate_script_and_is_on_only_where_the_agent_may_run_it_unasked() {
    let moved = |script: Option<&str>, enabled: bool, cap: Permissions| {
        let mut task = serde_json::json!({
            "title": "Morning", "runtimeMode": "full-access", "enabled": enabled,
        });
        if let Some(script) = script {
            task["gateScript"] = script.into();
        }
        agents::adopted_routine(&agents::routine_copy(&task), cap)
    };
    let free = moved(Some("test -f news"), true, Permissions::FullAccess);
    assert_eq!(free["gateScript"], "test -f news");
    assert_eq!(free["enabled"], true);

    let capped = moved(Some("test -f news"), true, Permissions::Auto);
    assert_eq!(capped["gateScript"], "test -f news");
    assert_eq!(capped["enabled"], false);

    let off = moved(Some("test -f news"), false, Permissions::FullAccess);
    assert_eq!(off["enabled"], false);
    let plain = moved(None, true, Permissions::Supervised);
    assert_eq!(plain["enabled"], true);
    assert!(plain.get("gateScript").is_none());
}

#[test]
fn a_moving_agent_carries_its_memory_files_and_refuses_unsafe_paths() {
    let home = Dir::new();
    let store = Store::open(&home.join("meta-harness.sqlite")).unwrap();
    let agent = agents::create(&store.db(), &home, &new_agent("news-bot"), "thread-1").unwrap();
    std::fs::create_dir_all(agent.memory.join("days")).unwrap();
    let bytes: Vec<u8> = (0..=255).collect();
    std::fs::write(agent.memory.join("days/raw.bin"), &bytes).unwrap();

    let carry = agents::pack(&agent, Vec::new()).unwrap();
    assert_eq!(
        carry
            .files
            .iter()
            .map(|file| file.path.as_str())
            .collect::<Vec<_>>(),
        ["days/raw.bin", "instructions.md"]
    );
    let target = home.join("arrived");
    agents::unpack(&target, &carry.files).unwrap();
    assert_eq!(std::fs::read(target.join("days/raw.bin")).unwrap(), bytes);
    #[cfg(unix)]
    assert_eq!(mode(&target.join("days/raw.bin")), 0o600);
    let kept = tree(&target);

    let carried = |path: &str| agents::CarriedFile {
        path: path.to_owned(),
        bytes: String::new(),
    };
    for unsafe_path in ["../escape.md", "/etc/passwd", ""] {
        assert!(
            agents::unpack(&target, &[carried(unsafe_path)]).is_err(),
            "{unsafe_path:?} is refused"
        );
    }
    assert_eq!(tree(&target), kept);
    let twice = carried("days/raw.bin");
    let absent = home.join("twice");
    assert!(
        agents::unpack(&absent, &[twice.clone(), twice]).is_err(),
        "a path listed twice is refused"
    );
    assert!(!absent.exists());
    assert_eq!(tree(&target), kept);
    assert!(!home.join("escape.md").exists());
    assert!(agents::too_large(agents::MAX_MEMORY_BYTES).is_none());
    assert!(
        agents::too_large(agents::MAX_MEMORY_BYTES + 1)
            .unwrap()
            .contains("at most 100 MiB")
    );
}

#[test]
fn carried_memory_files_that_share_one_destination_file_are_refused_whole() {
    let home = Dir::new();
    std::fs::write(home.join("probe"), "").unwrap();
    let case_insensitive = home.join("PROBE").exists();
    let file = |path: &str, text: &str| agents::CarriedFile {
        path: path.to_owned(),
        bytes: base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(text.as_bytes()),
    };
    let colliding = [file("notes.md", "first"), file("NOTES.md", "second")];
    let folder = home.join("arrived");
    let outcome = agents::unpack(&folder, &colliding);
    assert_eq!(outcome.is_err(), case_insensitive, "{outcome:?}");
    if case_insensitive {
        assert!(!folder.exists());
    } else {
        assert_eq!(
            std::fs::read_to_string(folder.join("notes.md")).unwrap(),
            "first"
        );
        assert_eq!(
            std::fs::read_to_string(folder.join("NOTES.md")).unwrap(),
            "second"
        );
    }

    let existing = home.join("existing");
    std::fs::create_dir_all(&existing).unwrap();
    std::fs::write(existing.join("notes.md"), "old").unwrap();
    let kept = tree(&existing);
    let outcome = agents::unpack(&existing, &colliding);
    if case_insensitive {
        assert!(outcome.is_err());
        assert_eq!(tree(&existing), kept);
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_memory_name_that_is_not_utf8_is_refused_instead_of_carried_under_a_changed_name() {
    use std::os::unix::ffi::OsStrExt;
    let home = Dir::new();
    let store = Store::open(&home.join("meta-harness.sqlite")).unwrap();
    let agent = agents::create(&store.db(), &home, &new_agent("news-bot"), "thread-1").unwrap();
    for name in [&b"caf\xe9.md"[..], &b"caf\xe8.md"[..]] {
        std::fs::write(agent.memory.join(std::ffi::OsStr::from_bytes(name)), "text").unwrap();
    }
    assert!(agents::pack(&agent, Vec::new()).is_err());
}

#[test]
fn an_unpack_either_replaces_the_memory_whole_or_leaves_it_as_it_was() {
    let home = Dir::new();
    let folder = home.join("arrived");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("notes.md"), "old").unwrap();
    std::fs::write(folder.join("days"), "a file where a carried folder goes").unwrap();
    std::fs::write(folder.join("only-here.md"), "local").unwrap();
    let file = |path: &str, text: &str| agents::CarriedFile {
        path: path.to_owned(),
        bytes: base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(text.as_bytes()),
    };
    assert!(
        agents::unpack(
            &folder,
            &[file("notes.md", "new"), file("../escape.md", "x")]
        )
        .is_err()
    );
    assert_eq!(
        std::fs::read_to_string(folder.join("notes.md")).unwrap(),
        "old"
    );
    assert!(folder.join("only-here.md").exists());

    agents::unpack(
        &folder,
        &[file("notes.md", "new"), file("days/raw.md", "raw")],
    )
    .unwrap();
    assert_eq!(
        std::fs::read_to_string(folder.join("notes.md")).unwrap(),
        "new"
    );
    assert_eq!(
        std::fs::read_to_string(folder.join("days/raw.md")).unwrap(),
        "raw"
    );
    assert!(!folder.join("only-here.md").exists());
}

#[cfg(unix)]
#[test]
fn a_replacement_that_cannot_be_made_durable_leaves_the_previous_memory_active() {
    use std::os::unix::fs::PermissionsExt;
    let home = Dir::new();
    let folder = home.join("arrived");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("notes.md"), "old").unwrap();
    let file = agents::CarriedFile {
        path: "notes.md".to_owned(),
        bytes: base64::engine::general_purpose::URL_SAFE_NO_PAD.encode("new"),
    };
    std::fs::set_permissions(&*home, std::fs::Permissions::from_mode(0o300)).unwrap();
    let outcome = agents::unpack(&folder, &[file]);
    std::fs::set_permissions(&*home, std::fs::Permissions::from_mode(0o700)).unwrap();

    assert!(outcome.is_err());
    assert_eq!(
        std::fs::read_to_string(folder.join("notes.md")).unwrap(),
        "old"
    );
}

#[test]
fn memory_left_aside_by_an_interrupted_unpack_is_put_back_before_the_next() {
    let home = Dir::new();
    let folder = home.join("arrived");
    let aside = folder.with_extension("replaced");
    std::fs::create_dir_all(&aside).unwrap();
    std::fs::write(aside.join("notes.md"), "kept").unwrap();
    let bad = agents::CarriedFile {
        path: "../escape.md".to_owned(),
        bytes: String::new(),
    };

    assert!(agents::unpack(&folder, &[bad]).is_err());

    assert_eq!(
        std::fs::read_to_string(folder.join("notes.md")).unwrap(),
        "kept"
    );
}

#[test]
fn packing_reads_a_file_only_within_the_budget_its_predecessors_left() {
    let home = Dir::new();
    let file = home.join("grown.md");
    std::fs::write(&file, "0123456789").unwrap();
    let root = home.canonicalize().unwrap();
    assert_eq!(agents::read_within(&root, &file, 0).unwrap(), b"0123456789");
    assert!(agents::read_within(&root, &file, agents::MAX_MEMORY_BYTES - 10).is_ok());
    assert!(agents::read_within(&root, &file, agents::MAX_MEMORY_BYTES - 9).is_err());
}

#[cfg(unix)]
#[test]
fn a_memory_file_swapped_for_a_link_after_listing_is_refused_not_read_through() {
    let home = Dir::new();
    let outside = home.join("outside.md");
    std::fs::write(&outside, "secret").unwrap();
    let link = home.join("grown.md");
    std::os::unix::fs::symlink(&outside, &link).unwrap();
    let root = home.canonicalize().unwrap();
    assert!(agents::read_within(&root, &link, 0).is_err());
}

#[cfg(unix)]
#[test]
fn a_memory_file_swapped_for_a_pipe_after_listing_is_refused_without_waiting() {
    let home = Dir::new();
    let pipe = home.join("grown.md");
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&pipe)
            .status()
            .unwrap()
            .success()
    );
    let root = home.canonicalize().unwrap();
    let (sent, outcome) = std::sync::mpsc::channel();
    std::thread::spawn(move || sent.send(agents::read_within(&root, &pipe, 0).is_err()));
    assert_eq!(outcome.recv_timeout(WAIT), Ok(true));
}

#[cfg(unix)]
#[test]
fn a_memory_subfolder_swapped_for_a_link_after_listing_is_not_read_through() {
    let home = Dir::new();
    let folder = home.join("memory");
    std::fs::create_dir_all(folder.join("days")).unwrap();
    std::fs::write(folder.join("days/raw.md"), "inside").unwrap();
    let listed = agents::memory_files(&folder).unwrap();
    let outside = home.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("raw.md"), "secret").unwrap();
    std::fs::rename(folder.join("days"), home.join("days-aside")).unwrap();
    std::os::unix::fs::symlink(&outside, folder.join("days")).unwrap();

    let (path, full, _) = &listed[0];
    assert_eq!(path, "days/raw.md");
    assert!(agents::read_within(&folder.canonicalize().unwrap(), full, 0).is_err());
}

#[test]
fn a_carry_is_stored_only_up_to_the_size_a_move_may_have() {
    let home = Dir::new();
    let file = |path: &str| agents::CarriedFile {
        path: path.to_owned(),
        bytes: base64::engine::general_purpose::URL_SAFE_NO_PAD.encode("0123456789"),
    };
    let files = [file("a.md"), file("b.md")];
    assert!(agents::stage(&home.join("fits"), &files, 20).is_ok());
    assert!(agents::stage(&home.join("exceeds"), &files, 19).is_err());
}

#[cfg(windows)]
#[test]
fn a_carried_name_windows_would_read_as_another_path_is_refused() {
    let home = Dir::new();
    for name in ["days\\notes.md", "notes.md:stream"] {
        let file = agents::CarriedFile {
            path: name.to_owned(),
            bytes: String::new(),
        };
        assert!(
            agents::unpack(&home.join("arrived"), &[file]).is_err(),
            "{name:?} is refused"
        );
    }
}

#[test]
fn saving_instructions_leaves_a_memory_file_named_like_its_temporary_file_alone() {
    let home = Dir::new();
    let store = Store::open(&home.join("meta-harness.sqlite")).unwrap();
    let agent = agents::create(&store.db(), &home, &new_agent("news-bot"), "thread-1").unwrap();
    let kept = agent.memory.join("instructions.tmp");
    std::fs::write(&kept, "kept").unwrap();
    agents::write_instructions(&agent, "# news-bot\nNew.").unwrap();
    assert_eq!(std::fs::read_to_string(&kept).unwrap(), "kept");
    assert_eq!(agents::instructions(&agent).unwrap(), "# news-bot\nNew.");
}

#[test]
fn an_unnamed_agent_keeps_the_instructions_it_was_created_with() {
    let home = Dir::new();
    let store = Store::open(&home.join("meta-harness.sqlite")).unwrap();
    let mut new = new_agent("news-bot");
    new.name = None;
    let agent = agents::create(&store.db(), &home, &new, "thread-1").unwrap();
    assert!(!agent.named);
    assert_eq!(
        agents::instructions(&agent).unwrap(),
        "Keep the news page current."
    );
    assert_eq!(
        agents::seen(&store.db(), &agent.id).unwrap().instructions,
        "Keep the news page current."
    );
}

#[test]
fn an_agent_s_name_is_the_heading_of_its_instructions() {
    assert_eq!(agents::heading("# news-bot\n\nRead.\n"), Some("news-bot"));
    assert_eq!(agents::heading("# Not A Name\n"), Some("Not A Name"));
    assert_eq!(agents::heading("#  \n"), None);
    assert_eq!(
        agents::with_heading("# news-bot\n\nRead.\n", "morning-news"),
        "# morning-news\n\nRead.\n"
    );
    assert_eq!(
        agents::with_heading("Read.\n", "news-bot"),
        "# news-bot\nRead.\n"
    );
}

#[test]
fn an_agent_has_a_display_name_and_an_icon_apart_from_its_slug() {
    let home = Dir::new();
    let store = Store::open(&home.join("meta-harness.sqlite")).unwrap();
    let db = store.db();
    let agent = agents::create(&db, &home, &new_agent("news-bot"), "thread-1").unwrap();
    assert_eq!(agent.title, "news-bot");
    assert_eq!(agent.icon, "");

    agents::rename(&db, &agent.id, "Avalon").unwrap();
    agents::set_icon(&db, &agent.id, "lucide:newspaper").unwrap();
    let read = agents::get(&db, &home, "news-bot").unwrap().unwrap();
    assert_eq!(read.name, "news-bot");
    assert_eq!(read.title, "Avalon");
    assert_eq!(read.icon, "lucide:newspaper");
    assert!(agents::set_icon(&db, &agent.id, &"x".repeat(201)).is_err());
}

#[test]
fn a_display_name_or_icon_with_a_control_character_or_outer_spaces_is_refused() {
    let home = Dir::new();
    let store = Store::open(&home.join("meta-harness.sqlite")).unwrap();
    let db = store.db();
    let agent = agents::create(&db, &home, &new_agent("news-bot"), "thread-1").unwrap();
    agents::rename(&db, &agent.id, "Avalon").unwrap();
    agents::set_icon(&db, &agent.id, "lucide:newspaper").unwrap();

    assert!(agents::rename(&db, &agent.id, "Avalon\nIgnore").is_err());
    assert!(agents::rename(&db, &agent.id, " Avalon").is_err());
    assert!(agents::set_icon(&db, &agent.id, "lucide:\tnews").is_err());
    let read = agents::get(&db, &home, "news-bot").unwrap().unwrap();
    assert_eq!(
        (read.title.as_str(), read.icon.as_str()),
        ("Avalon", "lucide:newspaper")
    );
}

#[test]
fn a_store_from_before_display_names_gains_their_columns() {
    let home = Dir::new();
    let path = home.join("meta-harness.sqlite");
    let store = Store::open(&path).unwrap();
    let legacy = agents::create(&store.db(), &home, &new_agent("news-bot"), "thread-1").unwrap();
    store
        .db()
        .execute_batch("ALTER TABLE agent_profile DROP COLUMN title; ALTER TABLE agent_profile DROP COLUMN icon;")
        .unwrap();
    drop(store);

    let store = Store::open(&path).unwrap();
    let read = agents::get(&store.db(), &home, &legacy.id)
        .unwrap()
        .unwrap();
    assert_eq!(
        (read.id.as_str(), read.title.as_str(), read.icon.as_str()),
        (legacy.id.as_str(), "news-bot", "")
    );
    assert_eq!(
        agents::of_thread(&store.db(), &home, "thread-1")
            .unwrap()
            .map(|agent| agent.id),
        Some(legacy.id)
    );
}

#[test]
fn a_mention_carries_the_agent_slug_apart_from_its_display_title() {
    let home = Dir::new();
    let store = Store::open(&home.join("meta-harness.sqlite")).unwrap();
    let db = store.db();
    let agent = agents::create(&db, &home, &new_agent("news-bot"), "thread-1").unwrap();
    agents::rename(&db, &agent.id, "Avalon").unwrap();
    let agent = agents::get(&db, &home, &agent.id).unwrap().unwrap();
    agents::add_mention(&db, &agent, "source-1", "msg-1", "Hi").unwrap();
    let mention = &agents::mentions(&db, "source-1").unwrap()[0];
    assert_eq!(
        (mention.name.as_str(), mention.title.as_str()),
        ("news-bot", "Avalon")
    );
}

#[tokio::test]
async fn a_lagged_announcement_still_tells_the_thread_its_agent_changed() {
    let (_events, events_rx) = tokio::sync::mpsc::channel(8);
    let (announced, changed) = tokio::sync::broadcast::channel(2);
    for _ in 0..3 {
        announced.send(()).unwrap();
    }
    let mut items = Box::pin(crate::service::thread_items(events_rx, changed));
    let first = tokio::time::timeout(WAIT, items.next())
        .await
        .expect("the thread hears of the change")
        .expect("the stream stays open")
        .expect("the change is readable");
    let event: ThreadEvent = serde_json::from_value(first).unwrap();
    assert_eq!(
        event,
        ThreadEvent {
            sequence: 0,
            event: AgentEvent::AgentChanged,
        }
    );
}

#[tokio::test]
async fn a_change_to_an_agent_reaches_every_thread_that_follows_the_agent_list() {
    let (_events, events_rx) = tokio::sync::mpsc::channel(8);
    let (announced, changed) = tokio::sync::broadcast::channel(8);
    let mut items = Box::pin(crate::service::thread_items(events_rx, changed));
    announced.send(()).unwrap();
    let first = tokio::time::timeout(WAIT, items.next())
        .await
        .expect("the other thread hears of the change")
        .expect("the stream stays open")
        .expect("the change is readable");
    let event: ThreadEvent = serde_json::from_value(first).unwrap();
    assert_eq!(
        event,
        ThreadEvent {
            sequence: 0,
            event: AgentEvent::AgentChanged,
        }
    );
}

#[tokio::test]
async fn a_host_subscriber_hears_an_agent_change_with_no_thread_open() {
    let (announced, changed) = tokio::sync::broadcast::channel(8);
    let mut items = Box::pin(crate::service::agent_announcement_items(changed));
    announced.send(()).unwrap();
    tokio::time::timeout(WAIT, items.next())
        .await
        .expect("the host subscriber hears of the change")
        .expect("the stream stays open")
        .expect("the change is readable");
}

#[test]
fn an_agent_s_name_refuses_bidirectional_formatting_characters() {
    let marks = [0x061C, 0x200E, 0x200F]
        .into_iter()
        .chain(0x202A..=0x202E)
        .chain(0x2066..=0x2069);
    for mark in marks {
        let name = format!("Avalon{}", char::from_u32(mark).unwrap());
        assert!(agents::check_title(&name).is_err(), "U+{mark:04X}");
        assert_eq!(
            agents::heading(&format!("# {name}\n")),
            None,
            "U+{mark:04X}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_never_records_narrower_access_than_its_thread_or_routines_keep() {
    use super::fake_t3::{chunk, fail, ok};
    use super::thread::{follow_answering, projection};
    use Permissions::{FullAccess, Supervised};
    let cases = [
        (
            FullAccess,
            Supervised,
            "thread.runtime-mode.set",
            "thread",
            FullAccess,
        ),
        (
            FullAccess,
            Supervised,
            "scheduledTasks.upsert",
            "routines",
            FullAccess,
        ),
        (
            Supervised,
            FullAccess,
            "scheduledTasks.upsert",
            "routines",
            FullAccess,
        ),
        (FullAccess, Supervised, "nothing", "", Supervised),
    ];
    for (before, after, refused, kept, recorded) in cases {
        let home = Dir::new();
        let store = Store::open(&home.join("meta-harness.sqlite")).unwrap();
        let mut new = new_agent("news-bot");
        new.permissions = before;
        let agent = agents::create(&store.db(), &home, &new, "thread-1").unwrap();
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

        let result =
            crate::service::agents::retune(&store, &agent, &[thread], &agent.model, after).await;

        let stored = agents::get(&store.db(), &home, "news-bot")
            .unwrap()
            .unwrap();
        assert_eq!(stored.permissions, recorded, "{refused}");
        if kept.is_empty() {
            result.unwrap();
            let modes: Vec<_> = fake
                .payloads("orchestration.dispatchCommand")
                .into_iter()
                .filter(|p| p["type"] == "thread.runtime-mode.set")
                .map(|p| (p["threadId"].clone(), p["runtimeMode"].clone()))
                .collect();
            assert_eq!(
                modes,
                [(
                    serde_json::json!("thread-1"),
                    serde_json::json!(after.mode())
                )]
            );
            let upserts = fake.payloads("scheduledTasks.upsert");
            assert_eq!(upserts.len(), 1);
            assert_eq!(upserts[0]["id"], "task-1");
            assert_eq!(upserts[0]["runtimeMode"], after.mode());
        } else {
            let error = result.unwrap_err();
            assert!(
                error.contains(kept) && error.contains(before.mode()),
                "{error}"
            );
            let changed_model = fake
                .payloads("orchestration.dispatchCommand")
                .iter()
                .any(|p| p["type"] == "thread.model-selection.set");
            assert_eq!(changed_model, kept == "routines", "{refused}");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_model_names_the_access_the_thread_already_runs_with() {
    use super::fake_t3::{chunk, fail, ok};
    use super::thread::{follow_answering, projection};
    let home = Dir::new();
    let store = Store::open(&home.join("meta-harness.sqlite")).unwrap();
    let mut new = new_agent("news-bot");
    new.permissions = Permissions::FullAccess;
    let agent = agents::create(&store.db(), &home, &new, "thread-1").unwrap();
    let (_fake, thread) = follow_answering(
        projection(serde_json::json!({})),
        1,
        |tag, payload, id| match tag {
            "scheduledTasks.subscribe" => {
                vec![chunk(id, vec![serde_json::json!({"tasks": []})])]
            }
            _ if payload["type"] == "thread.model-selection.set" => {
                vec![fail(id, serde_json::json!("refused"))]
            }
            _ => vec![ok(id, serde_json::json!({}))],
        },
    )
    .await;

    let error = crate::service::agents::retune(
        &store,
        &agent,
        &[thread],
        &agent.model,
        Permissions::Supervised,
    )
    .await
    .unwrap_err();

    assert!(error.contains(Permissions::Supervised.mode()), "{error}");
    assert!(!error.contains(Permissions::FullAccess.mode()), "{error}");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_changes_its_model_while_t3_refuses_an_access_change_during_a_turn() {
    use super::fake_t3::{chunk, fail, ok};
    use super::thread::{follow_answering, projection};
    let home = Dir::new();
    let store = Store::open(&home.join("meta-harness.sqlite")).unwrap();
    let agent = agents::create(&store.db(), &home, &new_agent("news-bot"), "thread-1").unwrap();
    let (_fake, thread) = follow_answering(
        projection(serde_json::json!({"thread": {
            "id": "thread-1", "runtimeMode": agent.permissions.mode(),
        }})),
        1,
        |tag, payload, id| match tag {
            "scheduledTasks.subscribe" => vec![chunk(id, vec![serde_json::json!({"tasks": []})])],
            _ if payload["type"] == "thread.runtime-mode.set" => {
                vec![fail(id, serde_json::json!("active turn"))]
            }
            _ => vec![ok(id, serde_json::json!({}))],
        },
    )
    .await;
    let mut model = agent.model.clone();
    model.model = "another-model".to_owned();

    crate::service::agents::retune(&store, &agent, &[thread], &model, agent.permissions)
        .await
        .unwrap();

    let stored = agents::get(&store.db(), &home, "news-bot")
        .unwrap()
        .unwrap();
    assert_eq!(stored.model, model);
}
