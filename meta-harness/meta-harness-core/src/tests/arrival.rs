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
    std::fs::write(folder.join("instructions.md"), "mine").unwrap();
    assert!(arrival::discard_memory(&store, &home, &id).is_err());
    assert!(arrival::place_memory(&store, &home, &id, &second).is_err());
    std::fs::write(folder.join("instructions.md"), "second").unwrap();
    arrival::discard_memory(&store, &home, &id).unwrap();
    assert!(!folder.parent().unwrap().exists());
}
