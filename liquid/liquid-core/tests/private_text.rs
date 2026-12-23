use std::path::PathBuf;
use std::time::UNIX_EPOCH;

use liquid_core::{MAX_PRIVATE_TEXT, PrivateText, PrivateTextStore};

const KEY: [u8; 32] = [7; 32];
const TEXT: &[u8] = b"Plan the release";
const SEALED_BY_AWS_LC_5_12: &[u8] = b"LQPRIV01\
    \x1a\xd9\x87\x86\x70\x4d\x07\xf8\xf7\x35\x30\x93\x01\xfe\x4f\x08\x39\x53\x41\xbb\
    \x85\xa3\x02\x09\xbc\x03\xed\xcc\x78\x78\x3c\x59\x87\xcf\xe8\x1c\x86\xda\x7e\xc8\
    \x4a\xfd\x08\xcd";

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "liquid-private-{name}-{}-{}",
            std::process::id(),
            UNIX_EPOCH.elapsed().expect("a clock").as_nanos()
        ));
        std::fs::create_dir(&path).expect("a folder of its own");
        Self(path)
    }

    fn open(&self) -> PrivateTextStore {
        PrivateTextStore::open(&self.0, &KEY).expect("the store opens")
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(format!("{name}.sealed"))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn kept(store: &PrivateTextStore, name: &str) -> Option<Vec<u8>> {
    match store.read(name).expect("the text reads") {
        PrivateText::Kept(text) => Some(text),
        PrivateText::Missing => None,
        PrivateText::SetAside(path) => panic!("set aside: {}", path.display()),
    }
}

fn aside(store: &PrivateTextStore, name: &str) -> PathBuf {
    match store.read(name).expect("the text reads") {
        PrivateText::SetAside(path) => path,
        _ => panic!("{name} was not set aside"),
    }
}

#[test]
fn a_private_text_comes_back_after_a_restart_and_is_never_readable_on_disk() {
    let folder = Folder::new("restart");
    let store = folder.open();
    assert_eq!(kept(&store, "stash-1"), None);
    store.write("stash-1", TEXT.to_vec()).unwrap();
    let first = std::fs::read(folder.file("stash-1")).unwrap();
    store.write("stash-1", TEXT.to_vec()).unwrap();
    let second = std::fs::read(folder.file("stash-1")).unwrap();
    assert_ne!(first[8..20], second[8..20]);
    assert_ne!(first[20..], second[20..]);
    assert!(!second.windows(7).any(|part| part == b"release"));

    store.write("recent-searches", b"login".to_vec()).unwrap();
    drop(store);
    let store = folder.open();
    assert_eq!(kept(&store, "stash-1").as_deref(), Some(TEXT));
    let mut names = store.names().unwrap();
    names.sort();
    assert_eq!(names, ["recent-searches", "stash-1"]);

    store.remove("stash-1").unwrap();
    store.remove("stash-1").unwrap();
    assert_eq!(kept(&store, "stash-1"), None);
    assert_eq!(store.names().unwrap(), ["recent-searches"]);
}

#[test]
fn a_file_sealed_with_an_earlier_aws_lc_still_opens() {
    let folder = Folder::new("earlier");
    std::fs::write(folder.file("stash-1"), SEALED_BY_AWS_LC_5_12).unwrap();
    assert_eq!(kept(&folder.open(), "stash-1").as_deref(), Some(TEXT));
}

#[test]
fn a_changed_or_foreign_file_is_kept_aside_whole_and_the_text_starts_empty() {
    let folder = Folder::new("changed");
    let store = folder.open();
    store.write("other", b"another text".to_vec()).unwrap();
    let foreign = std::fs::read(folder.file("other")).unwrap();
    store.write("stash-1", TEXT.to_vec()).unwrap();
    let sealed = std::fs::read(folder.file("stash-1")).unwrap();
    let flipped = |at: usize| {
        let mut bytes = sealed.clone();
        bytes[at] ^= 1;
        bytes
    };
    let cases = [
        flipped(0),
        flipped(8),
        flipped(20),
        flipped(sealed.len() - 1),
        sealed[..sealed.len() - 1].to_vec(),
        [sealed.as_slice(), b"x"].concat(),
        sealed[..10].to_vec(),
        Vec::new(),
        TEXT.to_vec(),
        foreign,
    ];
    let mut set_aside = Vec::new();
    for bytes in cases {
        std::fs::write(folder.file("stash-1"), &bytes).unwrap();
        let path = aside(&store, "stash-1");
        set_aside.push((path, bytes));
        assert_eq!(kept(&store, "stash-1"), None);
    }
    for (path, bytes) in set_aside {
        assert_eq!(std::fs::read(path).unwrap(), bytes);
    }
    assert_eq!(store.names().unwrap(), ["other"]);

    let other = PrivateTextStore::open(&folder.0, &[8; 32]).unwrap();
    aside(&other, "other");
    other.write("other", TEXT.to_vec()).unwrap();
    assert_eq!(kept(&other, "other").as_deref(), Some(TEXT));
}

#[test]
fn an_interrupted_write_leaves_the_last_text() {
    let folder = Folder::new("interrupted");
    let store = folder.open();
    store.write("stash-1", TEXT.to_vec()).unwrap();
    drop(store);
    let pending = folder.0.join("stash-1.pending");
    std::fs::write(&pending, "half").unwrap();
    let foreign = folder.0.join("Not ours.pending");
    std::fs::write(&foreign, "another program's").unwrap();
    let store = folder.open();
    assert!(foreign.exists());
    assert!(!pending.exists());
    assert_eq!(kept(&store, "stash-1").as_deref(), Some(TEXT));

    let blocked = pending.join("in the way");
    std::fs::create_dir_all(blocked).unwrap();
    store.write("stash-1", b"next".to_vec()).unwrap_err();
    assert_eq!(kept(&store, "stash-1").as_deref(), Some(TEXT));
}

#[test]
fn a_name_that_leaves_the_folder_and_a_text_over_the_limit_are_refused() {
    let folder = Folder::new("refused");
    let store = folder.open();
    for name in ["", "../stash", "a/b", "A", "a.b", &"a".repeat(65)] {
        store.write(name, TEXT.to_vec()).unwrap_err();
        assert!(store.read(name).is_err());
        store.remove(name).unwrap_err();
        store.set_aside(name).unwrap_err();
    }
    store
        .write("stash-1", vec![0; MAX_PRIVATE_TEXT + 1])
        .unwrap_err();
    assert_eq!(store.names().unwrap(), [""; 0]);
}

#[cfg(unix)]
#[test]
fn only_the_owner_may_open_a_file_and_a_link_is_not_followed() {
    use std::os::unix::fs::PermissionsExt;

    let folder = Folder::new("owner");
    let store = folder.open();
    store.write("stash-1", TEXT.to_vec()).unwrap();
    let file = std::fs::metadata(folder.file("stash-1")).unwrap();
    assert_eq!(file.permissions().mode() & 0o777, 0o600);

    let elsewhere = folder.0.join("elsewhere");
    std::fs::rename(folder.file("stash-1"), &elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, folder.file("stash-1")).unwrap();
    aside(&store, "stash-1");
    assert!(elsewhere.exists());
}
