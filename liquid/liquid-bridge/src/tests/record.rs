use meta_harness_core::FileContents;
use std::path::Path;

use super::workspace::Folder;
use crate::api::browser::{BridgeBrowserUpload, keep_file, uploads};
use crate::api::files::{download_name, save_contents, save_download, save_in};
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
    assert!(write_folder(&missing, "Demo", copy).is_err());
    assert!(!missing.exists());
}

#[test]
fn a_saved_file_takes_a_free_name_and_a_truncated_one_is_refused() {
    let downloads = downloads("save");
    let contents = |text: &str, truncated| FileContents {
        path: "notes.md".into(),
        text: text.into(),
        truncated,
        read_only: false,
        exists: None,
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
fn a_downloads_name_stays_in_its_folder_and_shows_every_character() {
    for (name, expected) in [
        ("report.pdf", "report.pdf"),
        ("../../.ssh/config", "config"),
        ("C:\\Users\\ana\\a.txt", "a.txt"),
        ("..", "download"),
        (" .bashrc ", "bashrc"),
        ("", "download"),
        ("invoice\u{202E}fdp.exe", "invoice<U+202E>fdp.exe"),
        ("a:b\n.txt", "a-b<U+000A>.txt"),
        ("notes.txt. ", "notes.txt"),
    ] {
        assert_eq!(download_name(name), expected);
    }
    let long = download_name(&format!("{}.tar.gz", "語".repeat(200)));
    assert!(
        long.len() <= 200 && long.starts_with('語') && long.ends_with(".gz"),
        "{long}"
    );
    let odd = download_name(&format!("a.{}", "b".repeat(400)));
    assert!(odd.len() <= 200, "{odd}");
}

#[test]
fn a_download_never_replaces_a_file_and_says_that_it_came_from_outside() {
    let downloads = downloads("download");
    std::fs::write(downloads.0.join("tool.command"), "mine").unwrap();
    let saved = save_download(&downloads.0, "../tool.command", &b"theirs"[..]).unwrap();
    assert_eq!(saved, downloads.0.join("tool 2.command"));
    assert_eq!(std::fs::read(&saved).unwrap(), b"theirs");
    let mine = std::fs::read(downloads.0.join("tool.command")).unwrap();
    assert_eq!(mine, b"mine");
    let unreadable = std::fs::File::open(&downloads.0).unwrap();
    assert!(save_download(&downloads.0, "broken.txt", unreadable).is_err());
    assert!(!downloads.0.join("broken.txt").exists());
    #[cfg(target_os = "macos")]
    {
        let mut mark = [0_u8; 128];
        let size = rustix::fs::getxattr(&saved, "com.apple.quarantine", &mut mark).unwrap();
        assert!(mark[..size].starts_with(b"0081;"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&saved).unwrap().permissions().mode();
        assert_eq!(mode & 0o111, 0);
    }
}

#[test]
fn a_download_that_breaks_off_removes_only_what_it_wrote() {
    struct Broken(std::path::PathBuf);
    impl std::io::Read for Broken {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            let names = std::fs::read_dir(self.0.parent().unwrap()).unwrap();
            let unfinished = |name: &std::ffi::OsStr| name.to_string_lossy().ends_with(".partial");
            assert!(
                names
                    .map(|entry| entry.unwrap().file_name())
                    .all(|name| unfinished(&name))
            );
            std::fs::write(&self.0, "mine").unwrap();
            Err(std::io::Error::other("the line broke"))
        }
    }
    let downloads = downloads("broken");
    let path = downloads.0.join("a.txt");
    let failed = save_download(&downloads.0, "a.txt", Broken(path.clone())).unwrap_err();
    assert!(failed.contains("the line broke"), "{failed}");
    assert_eq!(std::fs::read(&path).unwrap(), b"mine");
    assert_eq!(std::fs::read_dir(&downloads.0).unwrap().count(), 1);
}

#[test]
fn a_download_creates_its_missing_folder() {
    let folder = downloads("missing-downloads");
    let received = folder.0.join("received");
    std::fs::write(&received, "one").unwrap();
    let target = folder.0.join("Downloads");
    let saved = keep_file(&target, received.to_str().unwrap(), "a.txt").unwrap();
    assert_eq!(std::fs::read(saved).unwrap(), b"one");
}

#[test]
fn a_received_file_is_removed_only_once_it_is_saved() {
    let folder = downloads("received");
    let received = folder.0.join("received");
    std::fs::write(&received, "one").unwrap();
    let file = received.to_string_lossy().into_owned();
    let failed = keep_file(&received, &file, "a.txt").unwrap_err();
    assert!(failed.contains(&file), "{failed}");
    assert_eq!(std::fs::read(&received).unwrap(), b"one");
    let saved = keep_file(&folder.0, &file, "a.txt").unwrap();
    assert_eq!(std::fs::read(saved).unwrap(), b"one");
    assert!(!received.exists());
}

#[test]
fn a_page_gets_only_the_chosen_files_by_their_names() {
    let folder = downloads("upload");
    let chosen = |name: &str| BridgeBrowserUpload {
        path: folder.0.join(name).to_string_lossy().into_owned(),
        mime_type: "text/plain".into(),
    };
    std::fs::write(folder.0.join("a.txt"), "one").unwrap();
    let files = uploads(&[chosen("a.txt")]).unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(
        (&*files[0].name, &*files[0].mime_type, &*files[0].bytes),
        ("a.txt", "text/plain", &b"one"[..])
    );
    assert!(uploads(&[chosen("gone.txt")]).is_err());
    let itself = uploads(&[chosen(".")]).unwrap_err();
    assert!(itself.contains("is not a file"), "{itself}");
    let large = std::fs::File::create(folder.0.join("large.bin")).unwrap();
    large.set_len(200 * 1024 * 1024).unwrap();
    let refusal = uploads(&[chosen("large.bin")]).unwrap_err();
    assert!(refusal.contains("100 MB"), "{refusal}");
}

#[test]
fn a_record_is_named_by_its_title_without_hidden_characters_or_by_its_day() {
    let name = |title: &str| record_name(title, "2026-11-15");
    assert!(format!(".{}.partial", name(&"語".repeat(80))).len() <= 255);
    for (title, expected) in [
        (" . ", "Untitled session – record 2026-11-15"),
        (
            "Trip\u{200B}\u{202E}\u{2028}Plan\u{FEFF}\u{E0001}",
            "TripPlan – record 2026-11-15",
        ),
        (
            "Trip\u{FE0F}\u{0301}👩\u{200D}💻",
            "Trip\u{FE0F}\u{0301}👩\u{200D}💻 – record 2026-11-15",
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

#[cfg(target_os = "linux")]
#[test]
fn failed_publication_leaves_the_name_free() {
    let folder = downloads("publish");
    let path = folder.0.join("file");
    assert!(crate::api::files::publish(&folder.0, &path).is_err());
    assert!(!path.exists());
}
