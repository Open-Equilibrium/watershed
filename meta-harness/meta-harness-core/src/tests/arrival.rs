use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;

use super::Dir;
use crate::agents::{self, CarriedFile};
use crate::arrival;
use crate::store::Store;

fn files(paths: &[&str], text: &str) -> Vec<CarriedFile> {
    let file = |path: &&str| CarriedFile {
        path: (*path).to_owned(),
        bytes: URL_SAFE_NO_PAD.encode(text),
    };
    paths.iter().map(file).collect()
}

#[cfg(unix)]
#[test]
fn a_memory_whose_removal_was_cut_short_is_not_taken_for_an_edited_one() {
    use std::os::unix::fs::PermissionsExt;
    let home = Dir::new();
    let store = Store::open(&home.join("meta-harness.sqlite")).unwrap();
    let id = arrival::begin(&store.db(), "thread-1").unwrap();
    let paths = ["a.md", "b.md", "days/monday.md", "c.md", "instructions.md"];
    let first = files(&paths, "first");
    arrival::place_memory(&store, &home, &id, &first).unwrap();
    let folder = agents::memory(&home, &id);
    let days = |folder: &std::path::Path, mode| {
        let mode = std::fs::Permissions::from_mode(mode);
        std::fs::set_permissions(folder.join("days"), mode)
    };
    days(&folder, 0o500).unwrap();
    assert!(arrival::discard_memory(&store, &home, &id).is_err());
    for entry in std::fs::read_dir(folder.parent().unwrap()).unwrap() {
        let _ = days(&entry.unwrap().path(), 0o700);
    }
    let _ = std::fs::remove_file(folder.join("a.md"));

    let second = files(&["instructions.md"], "second");
    let instructions = arrival::place_memory(&store, &home, &id, &second).unwrap();
    assert_eq!(instructions, "second");
    let instructions = folder.join("instructions.md");
    let kept = || std::fs::read_to_string(&instructions).unwrap();
    std::fs::write(&instructions, "mine").unwrap();
    assert!(arrival::discard_memory(&store, &home, &id).is_err());
    assert_eq!(kept(), "mine");
    assert!(arrival::place_memory(&store, &home, &id, &second).is_err());
    assert_eq!(kept(), "mine");
    std::fs::write(&instructions, "second").unwrap();
    arrival::discard_memory(&store, &home, &id).unwrap();
    assert!(!folder.parent().unwrap().exists());
}

#[test]
fn a_memory_edited_while_the_next_version_is_written_keeps_the_edit() {
    let home = Dir::new();
    let store = Store::open(&home.join("meta-harness.sqlite")).unwrap();
    let id = arrival::begin(&store.db(), "thread-1").unwrap();
    let paths: Vec<_> = (0..200).map(|number| format!("days/{number}.md")).collect();
    let mut paths: Vec<_> = paths.iter().map(String::as_str).collect();
    paths.push("instructions.md");
    arrival::place_memory(&store, &home, &id, &files(&paths, "first")).unwrap();
    let folder = agents::memory(&home, &id);
    let instructions = folder.join("instructions.md");
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let staging = folder.with_extension("unpacking");
            let end = std::time::Instant::now() + super::WAIT;
            while !staging.exists() && std::time::Instant::now() < end {
                std::thread::yield_now();
            }
            while std::fs::write(&instructions, "mine").is_err() {
                std::thread::yield_now();
            }
        });
        let _ = arrival::place_memory(&store, &home, &id, &files(&paths, "second"));
    });
    assert_eq!(std::fs::read_to_string(&instructions).unwrap(), "mine");
}

#[test]
fn discarding_an_arrival_leaves_other_files_beside_its_memory() {
    let home = Dir::new();
    let store = Store::open(&home.join("meta-harness.sqlite")).unwrap();
    let id = arrival::begin(&store.db(), "thread-1").unwrap();
    let copied = files(&["instructions.md"], "copied");
    arrival::place_memory(&store, &home, &id, &copied).unwrap();
    let folder = agents::memory(&home, &id);
    let saved = folder.with_file_name("saved");
    std::fs::rename(&folder, &saved).unwrap();
    for _ in 0..2 {
        arrival::discard_memory(&store, &home, &id).unwrap();
        assert!(!folder.exists());
        let kept = std::fs::read_to_string(saved.join("instructions.md"));
        assert_eq!(kept.unwrap(), "copied");
        arrival::place_memory(&store, &home, &id, &copied).unwrap();
    }
}

#[test]
fn a_move_that_arrived_is_known_after_its_agent_left_until_too_many_did() {
    let home = Dir::new();
    let store = Store::open(&home.join("meta-harness.sqlite")).unwrap();
    let db = store.db();
    let leave = |thread: &str| {
        let new = super::agents::new_agent(crate::Permissions::Auto);
        let id = agents::create(&db, &home, &new, thread).unwrap().id;
        agents::set_mark(&db, &id, agents::Mark::Carried, Some("move")).unwrap();
        agents::remove(&db, &id).unwrap();
    };
    let acknowledged = |thread, handoff| arrival::acknowledged(&db, thread, handoff).unwrap();
    let forgotten = |thread| arrival::may_be_forgotten(&db, thread).unwrap();
    leave("thread-1");
    assert!(acknowledged("thread-1", "move"));
    assert!(!acknowledged("thread-1", "other") && forgotten("thread-1"));
    assert!(!acknowledged("thread-2", "move") && !forgotten("thread-2"));

    let fill = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?1)
                INSERT INTO agent_arrived SELECT 'full-' || i, 'move' FROM n";
    db.execute(fill, [arrival::MAX_ARRIVED]).unwrap();
    leave("thread-3");
    let count = "SELECT count(*) FROM agent_arrived";
    let count: i64 = db.query_row(count, [], |row| row.get(0)).unwrap();
    assert_eq!(count, arrival::MAX_ARRIVED);
    assert!(acknowledged("thread-3", "move"));
    assert!(!acknowledged("thread-1", "move") && forgotten("thread-1"));
}
