use super::{Dir, put};
use crate::Blocks;
use crate::instruction_sources::{find, record, since_start};
use crate::store::Store;

#[test]
fn a_source_that_did_not_exist_at_the_start_is_marked_as_changed() {
    let dir = Dir::new();
    let store = Store::open(&dir.join("meta-harness.sqlite")).unwrap();
    let found = || find(&Blocks::default(), &dir, None);
    record(&store.db(), "thread-1", "repo", &found()).unwrap();
    put(dir.join("AGENTS.md"), "Test first.");
    let sources = since_start(&store.db(), "thread-1", "repo", found()).unwrap();
    assert!(sources[0].changed);
}

#[cfg(unix)]
#[test]
fn a_repository_can_neither_block_nor_flood_the_host_with_its_instruction_files() {
    let dir = Dir::new();
    let (agents, claude) = (dir.join("AGENTS.md"), dir.join("CLAUDE.md"));
    let names = || {
        let (found, wait) = std::sync::mpsc::channel();
        let folder = dir.to_path_buf();
        std::thread::spawn(move || found.send(find(&Blocks::default(), &folder, None)));
        let found = wait.recv_timeout(std::time::Duration::from_secs(10));
        let shown = |found| serde_json::to_value(found).unwrap()["name"].clone();
        let found = found.expect("the files are read at once");
        found.iter().map(shown).collect::<Vec<_>>()
    };
    let made = std::process::Command::new("mkfifo").arg(&agents).status();
    assert!(made.unwrap().success());
    std::os::unix::fs::symlink("/dev/zero", &claude).unwrap();
    assert!(names().is_empty());

    std::fs::remove_file(&agents).unwrap();
    std::fs::remove_file(&claude).unwrap();
    put(&agents, "Test first.");
    std::os::unix::fs::symlink("AGENTS.md", &claude).unwrap();
    assert_eq!(names(), ["AGENTS.md", "CLAUDE.md"]);
    put(&agents, "x".repeat(1024 * 1024 + 1));
    assert!(names().is_empty());
}
