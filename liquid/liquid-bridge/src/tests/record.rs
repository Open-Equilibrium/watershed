use std::path::Path;

use super::workspace::Folder;
use crate::api::files::{BridgeFileContents, save_contents, save_in};
use crate::api::record::{download_dir_in, record_name, write_folder};

fn downloads(name: &str) -> Folder {
    let downloads = Folder::new(name);
    std::fs::create_dir_all(&downloads.0).unwrap();
    downloads
}

fn copy(folder: &Path) -> Result<(), String> {
    std::fs::write(folder.join("thread.json"), "copy").map_err(|error| error.to_string())
}

#[test]
fn an_export_takes_a_free_name_and_never_deletes_what_it_did_not_create() {
    let downloads = downloads("export");
    let foreign = downloads.0.join(".Other.partial");
    std::fs::create_dir(&foreign).unwrap();
    std::fs::write(foreign.join("keep.txt"), "not ours").unwrap();
    assert!(write_folder(&downloads.0, "Other", copy).is_err());
    for name in ["Demo", "Demo 2"] {
        let folder = write_folder(&downloads.0, "Demo", copy).unwrap();
        assert_eq!(folder.file_name().unwrap(), name);
        assert!(folder.join("thread.json").is_file());
    }
    assert!(foreign.join("keep.txt").is_file());
}

#[test]
fn a_failed_export_leaves_nothing_behind() {
    let downloads = downloads("failed");
    let failed = write_folder(&downloads.0, "Broken", |folder| {
        copy(folder).and(Err("disk full".to_owned()))
    });
    assert_eq!(failed, Err("disk full".to_owned()));
    assert_eq!(std::fs::read_dir(&downloads.0).unwrap().count(), 0);
    let missing = downloads.0.join("missing");
    let failed = write_folder(&missing, "Demo", copy).unwrap_err();
    assert!(failed.starts_with("could not create "), "{failed}");
    assert!(!missing.exists());
}

#[test]
fn a_saved_file_takes_a_free_name_and_a_truncated_one_is_refused() {
    let downloads = downloads("save");
    let contents = |text: &str, truncated| BridgeFileContents {
        path: "notes.md".into(),
        text: text.into(),
        truncated,
        read_only: false,
    };
    for (name, text) in [("notes.md", "one"), ("notes 2.md", "two")] {
        let saved = save_contents(&downloads.0, "notes.md", &contents(text, false)).unwrap();
        assert_eq!(saved.file_name().unwrap(), name);
        assert_eq!(std::fs::read_to_string(&saved).unwrap(), text);
    }
    let outside = save_in(&downloads.0, "../../escape.txt", b"three").unwrap();
    assert_eq!(outside, downloads.0.join("escape.txt"));
    let cut = save_contents(&downloads.0, "big.log", &contents("first part", true));
    let refusal = cut.unwrap_err();
    assert!(refusal.contains("big.log") && refusal.contains("nothing was saved"));
    assert_eq!(std::fs::read_dir(&downloads.0).unwrap().count(), 3);
}

#[test]
fn a_record_is_named_by_its_title_without_hidden_characters_or_by_its_day() {
    let name = |title: &str| record_name(title, "2026-11-15");
    assert!(format!(".{}.partial", name(&"語".repeat(80))).len() <= 255);
    for (title, expected) in [
        (" . ", "Untitled session – record 2026-11-15"),
        (
            "Trip\u{200B}\u{202E}Plan\u{FEFF}\u{E0001}",
            "TripPlan – record 2026-11-15",
        ),
        (
            "Trip\u{FE0F}\u{0301}",
            "Trip\u{FE0F}\u{0301} – record 2026-11-15",
        ),
    ] {
        assert_eq!(name(title), expected);
    }
}

#[test]
fn downloads_go_where_the_desktop_keeps_them() {
    let home = Path::new("/home/ana");
    for (user_dirs, expected) in [
        (None, "/home/ana/Downloads"),
        (Some("XDG_DOWNLOAD_DIR=\"$HOME/Get\\$\""), "/home/ana/Get$"),
        (Some("XDG_DOWNLOAD_DIR=\"/data/in\""), "/data/in"),
        (Some("XDG_DOWNLOAD_DIR=\"in\""), "/home/ana/Downloads"),
    ] {
        assert_eq!(download_dir_in(home, user_dirs), Path::new(expected));
    }
}
