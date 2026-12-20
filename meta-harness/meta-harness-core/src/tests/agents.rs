use super::{Dir, WAIT};
use crate::agents::{self, AgentChangeKind, CarriedFile, NewAgent};
use crate::store::Store;
use crate::{AgentEvent, ModelChoice, Permissions, ThreadEvent};
use base64::Engine as _;
use futures_util::StreamExt as _;

fn new_agent(permissions: Permissions) -> NewAgent {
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
    }
}

fn file(path: &str, text: &str) -> CarriedFile {
    CarriedFile {
        path: path.to_owned(),
        bytes: base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(text),
    }
}

fn text(path: std::path::PathBuf) -> String {
    std::fs::read_to_string(path).unwrap()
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
    let mut unsafe_paths = vec!["../escape.md", "/etc/passwd", ""];
    if cfg!(windows) {
        unsafe_paths.extend(["days\\notes.md", "notes.md:stream"]);
    }
    for path in unsafe_paths {
        let refused = agents::unpack(&target, &[file("notes.md", "new"), file(path, "x")]);
        assert!(refused.is_err(), "{path:?}");
        assert_eq!(text(target.join("notes.md")), "kept");
    }
    let twice = [file("a.md", "1"), file("a.md", "2")];
    assert!(agents::unpack(&target, &twice).is_err());
    assert!(agents::stage(&home.join("fits"), &[file("a.md", "0123456789")], 10).is_ok());
    assert!(agents::stage(&home.join("over"), &[file("a.md", "0123456789")], 9).is_err());

    agents::unpack(&target, &carry.files).unwrap();
    assert_eq!(text(target.join("days/raw.md")), "raw");
    assert!(!target.join("notes.md").exists());
    #[cfg(unix)]
    assert_eq!(
        std::os::unix::fs::PermissionsExt::mode(
            &target.join("days/raw.md").metadata().unwrap().permissions()
        ) & 0o777,
        0o600
    );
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
    let (_events, events_rx) = tokio::sync::mpsc::channel(8);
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
        (
            FullAccess,
            Supervised,
            "thread.runtime-mode.set",
            FullAccess,
        ),
        (FullAccess, Supervised, "scheduledTasks.upsert", FullAccess),
        (Supervised, FullAccess, "scheduledTasks.upsert", FullAccess),
        (FullAccess, Supervised, "nothing", Supervised),
    ];
    for (before, after, refused, recorded) in cases {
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
        let result =
            crate::service::agents::retune(&store, &agent, &[thread], &agent.model, after).await;
        let stored = agents::get(&store.db(), &home, "news-bot")
            .unwrap()
            .unwrap();
        assert_eq!(stored.permissions, recorded, "{refused}");
        assert_eq!(result.is_ok(), refused == "nothing", "{result:?}");
        if refused == "nothing" {
            let upserts = fake.payloads("scheduledTasks.upsert");
            assert_eq!(upserts[0]["runtimeMode"], after.mode());
        }
    }
}
