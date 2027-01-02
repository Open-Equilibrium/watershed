use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use liquid_core::{AttachmentId, Document, Store, Write};
use liquid_storage::Sqlite;

use super::space::{mutation, query};
use super::workspace::Folder;
use crate::api::replica::{BridgeCleanup, BridgeUnopened, BridgeUnopenedWhy, LiquidWorkspace};
use crate::keys::{KEY_NAME_FILE, Keys, replica_key};

#[derive(Default)]
pub(super) struct Memory(Mutex<HashMap<String, [u8; 32]>>);

impl Memory {
    pub(super) fn only(&self) -> Option<[u8; 32]> {
        let keys = self.0.lock().unwrap();
        (keys.len() == 1).then(|| *keys.values().next().unwrap())
    }
}

#[derive(Default)]
pub(super) struct Scripted<'a> {
    pub(super) inner: Option<&'a Memory>,
    pub(super) key: Option<[u8; 32]>,
    pub(super) refuse_write: bool,
    pub(super) unreadable: Option<String>,
}

impl Keys for Scripted<'_> {
    fn read(&self, name: &str) -> Result<Option<[u8; 32]>, String> {
        if self.unreadable.as_deref() == Some(name) {
            return Err("the keychain is locked".into());
        }
        match (self.key, self.inner) {
            (Some(key), _) => Ok(Some(key)),
            (None, Some(inner)) => inner.read(name),
            (None, None) => Ok(None),
        }
    }

    fn write(&self, name: &str, key: &[u8; 32]) -> Result<(), String> {
        if self.refuse_write {
            return Err("the keychain refused the write".into());
        }
        self.inner.map_or(Ok(()), |inner| inner.write(name, key))
    }

    fn delete(&self, name: &str) -> Result<(), String> {
        self.write(name, &[0; 32])
    }
}

impl Keys for Memory {
    fn read(&self, name: &str) -> Result<Option<[u8; 32]>, String> {
        Ok(self.0.lock().unwrap().get(name).copied())
    }

    fn write(&self, name: &str, key: &[u8; 32]) -> Result<(), String> {
        self.0.lock().unwrap().insert(name.into(), *key);
        Ok(())
    }

    fn delete(&self, name: &str) -> Result<(), String> {
        self.0.lock().unwrap().remove(name);
        Ok(())
    }
}

fn finish(
    step: impl Fn(Option<&BridgeCleanup>) -> Result<Option<BridgeCleanup>, String>,
) -> Result<(), String> {
    if let Some(todo) = step(None)? {
        assert!(step(Some(&todo))?.is_none());
    }
    Ok(())
}

fn reopen(folder: &Folder, keys: &dyn Keys) -> Result<i64, BridgeUnopened> {
    let workspace = LiquidWorkspace::open_with(&folder.0, keys)?;
    Ok(workspace.find(query!(Areas)).count)
}

fn seeded(name: &str) -> (Folder, Memory) {
    let folder = Folder::new(name);
    let keys = Memory::default();
    let workspace = LiquidWorkspace::open_with(&folder.0, &keys).unwrap();
    workspace.make(mutation!(CreateArea, text = "Trips"));
    (folder, keys)
}

fn is_missing(folder: &Folder, keys: &Memory) -> bool {
    let opened = LiquidWorkspace::open_with(&folder.0, keys);
    opened.is_err_and(|refused| refused.why == BridgeUnopenedWhy::Missing)
}

#[test]
fn a_replica_opens_with_its_own_key_in_one_session_at_a_time() {
    let (folder, keys) = seeded("key");
    let refused = |keys: &dyn Keys| reopen(&folder, keys).unwrap_err();
    let told = |refused: BridgeUnopened| (refused.why, refused.untouched);
    assert_eq!(
        told(refused(&Memory::default())),
        (BridgeUnopenedWhy::NoKey, true)
    );
    let wrong = refused(&Scripted {
        key: Some([9; 32]),
        ..Scripted::default()
    });
    assert_eq!(told(wrong), (BridgeUnopenedWhy::WrongKey, true));

    let session = LiquidWorkspace::open_with(&folder.0, &keys).unwrap();
    assert_eq!(told(refused(&keys)), (BridgeUnopenedWhy::Held, false));
    drop(session);
    assert_eq!(reopen(&folder, &keys), Ok(1));

    std::fs::write(folder.0.join(KEY_NAME_FILE), "not a key name").unwrap();
    let odd = refused(&keys);
    assert!(odd.text.contains("malformed"));
    assert_eq!(told(odd), (BridgeUnopenedWhy::Other, true));
}

#[cfg(unix)]
#[test]
fn a_key_name_that_is_no_regular_file_is_refused_without_waiting_for_a_writer() {
    let (folder, _) = seeded("key-name-pipe");
    let name = folder.0.join(KEY_NAME_FILE);
    let pipe = folder.0.join("pipe");
    let made = std::process::Command::new("mkfifo").arg(&pipe).status();
    assert!(made.unwrap().success());
    let refused = |dir: PathBuf| {
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(LiquidWorkspace::open_with(&dir, &Memory::default()).err());
        });
        let answer = receiver.recv_timeout(std::time::Duration::from_secs(5));
        let error = answer.expect("the open returns").expect("it is refused");
        assert!(error.text.contains("no plain file"), "{error:?}");
    };
    std::fs::remove_file(&name).unwrap();
    std::os::unix::fs::symlink(&pipe, &name).unwrap();
    refused(folder.0.clone());
    std::fs::remove_file(&name).unwrap();
    std::fs::rename(&pipe, &name).unwrap();
    refused(folder.0.clone());
}

#[test]
fn a_missing_replica_is_reported_and_takes_only_its_own_closed_file() {
    let (folder, keys) = seeded("adopt");
    let replica = folder.0.join("replica.db");
    let fresh = Folder::new("adopt-fresh");
    assert!(!is_missing(&fresh, &Memory::default()));
    let live = Folder::new("adopt-live");
    std::fs::create_dir_all(&live.0).unwrap();
    for name in ["replica.db", KEY_NAME_FILE] {
        std::fs::copy(folder.0.join(name), live.0.join(name)).unwrap();
    }
    std::fs::write(&replica, b"").unwrap();
    assert!(reopen(&folder, &keys).is_err());
    assert!(
        is_missing(&folder, &keys),
        "an empty file counts as missing"
    );
    std::fs::remove_file(&replica).unwrap();

    let refused = |file: &Path| {
        assert!(LiquidWorkspace::adopt_with(&folder.0, file, &keys).is_err());
        assert!(!replica.exists() && is_missing(&folder, &keys));
    };
    let (other, _) = seeded("adopt-other");
    refused(&other.0.join("replica.db"));
    let chosen = live.0.join("replica.db");
    let session = LiquidWorkspace::open_with(&live.0, &keys).unwrap();
    refused(&chosen);
    drop(session);
    LiquidWorkspace::adopt_with(&folder.0, &chosen, &keys).unwrap();
    assert_eq!(reopen(&folder, &keys), Ok(1));
}

#[test]
fn a_creation_cut_off_before_the_workspace_file_existed_is_finished_by_the_next_open() {
    let folder = Folder::new("cut-off");
    std::fs::create_dir_all(&folder.0).unwrap();
    let keys = Memory::default();
    let refusing = Scripted {
        inner: Some(&keys),
        refuse_write: true,
        ..Scripted::default()
    };
    assert!(LiquidWorkspace::open_local(&folder.0, &refusing, true).is_err());
    let refused = LiquidWorkspace::open_local(&folder.0, &keys, false)
        .err()
        .unwrap();
    assert_eq!(refused.why, BridgeUnopenedWhy::Missing);
    assert!(!folder.0.join("replica.db").exists());
    let made = replica_key(&folder.0, &keys, false).unwrap();
    assert!(!is_missing(&folder, &keys), "nothing was in it yet");
    assert_eq!(reopen(&folder, &keys), Ok(0));
    assert_eq!(keys.only(), Some(made));

    std::fs::remove_file(folder.0.join("replica.db")).unwrap();
    assert!(is_missing(&folder, &keys));
}

#[test]
fn no_new_workspace_is_made_beside_what_is_left_of_a_damaged_one() {
    let folder = Folder::new("lost-root");
    std::fs::create_dir_all(&folder.0).unwrap();
    let keys = Memory::default();
    let key = replica_key(&folder.0, &keys, false).unwrap();
    let file = folder.0.join("replica.db");
    let store = || Sqlite::open(&file, &key).unwrap();
    drop(store());
    assert_eq!(reopen(&folder, &keys), Ok(0), "cut off after the tables");

    let document = Document::Workspace;
    store().migrate(&[Write::Remove { document }]).unwrap();
    let before = std::fs::read(&file).unwrap();
    let refused = reopen(&folder, &keys).unwrap_err();
    assert_eq!(
        (refused.why, refused.untouched),
        (BridgeUnopenedWhy::WrongKey, true)
    );
    assert!(std::fs::read(&file).unwrap() == before);
}

#[test]
fn a_workspace_of_an_older_liquid_is_refused_unchanged_and_not_begun_anew() {
    let (folder, keys) = seeded("older");
    let file = folder.0.join("replica.db");
    let store = Sqlite::open(&file, &keys.only().unwrap()).unwrap();
    store.saved_by_another_liquid(false).unwrap();
    let files = || {
        let entries = std::fs::read_dir(&folder.0).unwrap();
        let mut files: Vec<_> = entries
            .map(|entry| entry.unwrap().path())
            .map(|path| (path.clone(), std::fs::read(path).unwrap()))
            .collect();
        files.sort();
        files
    };
    let before = files();
    for _ in 0..2 {
        let refused = reopen(&folder, &keys).unwrap_err();
        assert_eq!(
            (refused.why, refused.untouched),
            (BridgeUnopenedWhy::Older, true)
        );
        assert!(
            refused.text.contains("older version of Liquid")
                && refused.text.contains(&folder.0.display().to_string()),
            "{refused:?}"
        );
        assert!(files() == before);
    }
    let chosen = folder.0.join("copy.db");
    std::fs::rename(&file, &chosen).unwrap();
    let refused = LiquidWorkspace::adopt_with(&folder.0, &chosen, &keys).unwrap_err();
    assert!(refused.contains("older"), "{refused}");
    assert!(chosen.exists() && !file.exists());
}

struct Older {
    root: Folder,
    dir: PathBuf,
    keys: Memory,
}

fn older(name: &str) -> Older {
    let root = Folder::new(name);
    let dir = root.0.join("Workspace");
    let keys = Memory::default();
    drop(LiquidWorkspace::open_with(&dir, &keys).unwrap());
    save_by_another(&dir, &keys, false);
    Older { root, dir, keys }
}

fn save_by_another(dir: &Path, keys: &Memory, newer: bool) {
    let store = Sqlite::open(&dir.join("replica.db"), &keys.only().unwrap()).unwrap();
    store.saved_by_another_liquid(newer).unwrap();
}

fn names(dir: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(dir).unwrap();
    let mut names: Vec<_> = entries
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn an_older_workspace_is_deleted_with_its_key_and_a_deletion_cut_off_is_finished() {
    let Older { root, dir, keys } = older("delete");
    let own_key = keys.only();
    let next = root.0.join("Workspace-next");
    drop(LiquidWorkspace::open_with(&next, &keys).unwrap());
    let before = names(&next);
    std::fs::create_dir(dir.join("replica.db.set-aside")).unwrap();
    #[cfg(unix)]
    for link in ["replica.linked", "replica.db.set-aside/linked"] {
        std::os::unix::fs::symlink(&next, dir.join(link)).unwrap();
    }

    let locked = Scripted {
        inner: Some(&keys),
        refuse_write: true,
        ..Scripted::default()
    };
    assert!(finish(|done| LiquidWorkspace::delete_older_with(&dir, &locked, done)).is_err());
    let why = |dir: &Path| LiquidWorkspace::open_with(dir, &keys).err().unwrap().why;
    assert_eq!(why(&dir), BridgeUnopenedWhy::Deleting);

    for _ in 0..2 {
        finish(|done| LiquidWorkspace::delete_older_with(&dir, &keys, done)).unwrap();
        assert_eq!(names(&dir), ["replica.deleting", "replica.lock"]);
        assert_eq!(why(&dir), BridgeUnopenedWhy::Deleting);
    }
    assert!(keys.only().is_some() && keys.only() != own_key);
    assert_eq!(names(&next), before);
    LiquidWorkspace::open_with(&next, &keys).unwrap();
}

#[test]
fn a_deletion_cut_off_after_any_step_is_finished_and_what_a_person_put_there_stays() {
    for step in 0..=4 {
        let Older {
            root: _root,
            dir,
            keys,
        } = older(&format!("delete-cut-{step}"));
        let name = std::fs::read_to_string(dir.join(KEY_NAME_FILE)).unwrap();
        std::fs::write(dir.join("notes.txt"), "mine").unwrap();
        for done in 0..step {
            match done {
                0 => std::fs::write(dir.join("replica.deleting"), &name).unwrap(),
                1 => std::fs::remove_file(dir.join("replica.db")).unwrap(),
                2 => keys.delete(&name).unwrap(),
                _ => std::fs::remove_file(dir.join(KEY_NAME_FILE)).unwrap(),
            }
        }
        let refused = LiquidWorkspace::open_with(&dir, &keys).err().unwrap();
        let deleting = step > 1;
        assert_eq!(refused.why == BridgeUnopenedWhy::Deleting, deleting);
        assert_eq!(refused.why == BridgeUnopenedWhy::Older, !deleting);
        assert_eq!(refused.untouched, !deleting);
        finish(|done| LiquidWorkspace::delete_older_with(&dir, &keys, done)).unwrap();
        assert!(keys.0.lock().unwrap().is_empty());
        assert_eq!(
            names(&dir),
            ["notes.txt", "replica.deleting", "replica.lock"]
        );
    }
}

#[test]
fn a_mark_in_a_workspace_this_liquid_can_open_deletes_nothing_and_goes() {
    let (folder, keys) = seeded("delete-marked");
    let dir = &folder.0;
    let mark = dir.join("replica.deleting");
    let own = std::fs::read_to_string(dir.join(KEY_NAME_FILE)).unwrap();
    let file = dir.join("replica.db");
    let away = dir.join("away");
    for name in ["", "0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a", &own] {
        std::fs::write(&mark, name).unwrap();
        let told = LiquidWorkspace::delete_older_with(dir, &keys, None).unwrap_err();
        assert!(told.contains("can open it"), "{told}");
        assert_eq!(reopen(&folder, &keys), Ok(1));
        assert!(!mark.exists());
        std::fs::rename(&file, &away).unwrap();
        if name != own {
            std::fs::write(&mark, name).unwrap();
        }
        assert!(finish(|done| LiquidWorkspace::delete_older_with(dir, &keys, done)).is_err());
        assert!(is_missing(&folder, &keys) && keys.only().is_some());
        std::fs::rename(&away, &file).unwrap();
    }
}

#[cfg(unix)]
struct Swapping<'a> {
    keys: &'a Memory,
    dir: &'a Path,
    other: &'a Path,
}

#[cfg(unix)]
impl Keys for Swapping<'_> {
    fn read(&self, name: &str) -> Result<Option<[u8; 32]>, String> {
        self.keys.read(name)
    }

    fn write(&self, name: &str, key: &[u8; 32]) -> Result<(), String> {
        self.keys.write(name, key)
    }

    fn delete(&self, name: &str) -> Result<(), String> {
        self.keys.delete(name)?;
        std::fs::rename(self.dir, self.dir.with_extension("moved")).unwrap();
        std::os::unix::fs::symlink(self.other, self.dir).unwrap();
        Ok(())
    }
}

#[cfg(unix)]
#[test]
fn a_folder_replaced_by_a_link_while_it_is_deleted_leaves_the_other_whole() {
    let Older { root, dir, keys } = older("delete-swapped");
    let other = root.0.join("Workspace-other");
    drop(LiquidWorkspace::open_with(&other, &keys).unwrap());
    let before = names(&other);
    let swapping = Swapping {
        keys: &keys,
        dir: &dir,
        other: &other,
    };
    let told = finish(|done| LiquidWorkspace::delete_older_with(&dir, &swapping, done));
    assert_eq!(names(&other), before);
    assert!(told.unwrap_err().contains("was replaced"));
}

#[test]
fn a_key_that_a_copied_workspace_still_needs_is_kept() {
    let Older { root, dir, keys } = older("delete-copied");
    let copy = root.0.join("Workspace-copy");
    std::fs::create_dir(&copy).unwrap();
    for name in ["replica.db", KEY_NAME_FILE] {
        std::fs::copy(dir.join(name), copy.join(name)).unwrap();
    }
    finish(|done| LiquidWorkspace::delete_older_with(&dir, &keys, done)).unwrap();
    assert!(keys.only().is_some());
    finish(|done| LiquidWorkspace::delete_older_with(&copy, &keys, done)).unwrap();
    assert_eq!(keys.only(), None);
}

#[cfg(unix)]
#[test]
fn a_key_is_kept_while_a_linked_folder_cannot_be_reached() {
    let Older { root, dir, keys } = older("delete-unreachable");
    let gone = root.0.join("unplugged/Workspace");
    std::os::unix::fs::symlink(gone, root.0.join("Workspace-linked")).unwrap();
    finish(|done| LiquidWorkspace::delete_older_with(&dir, &keys, done)).unwrap();
    assert!(keys.only().is_some());
}

#[test]
fn only_a_closed_workspace_of_an_older_liquid_in_its_own_folder_is_deleted() {
    let Older { root, dir, keys } = older("delete-refused");
    let name = std::fs::read_to_string(dir.join(KEY_NAME_FILE)).unwrap();
    let file = dir.join("replica.db");
    let refused = |dir: &Path, by: &dyn Keys, why: &str| {
        let before = (names(dir), std::fs::read(&file).unwrap());
        let told = LiquidWorkspace::delete_older_with(dir, by, None).unwrap_err();
        assert!(told.contains(why), "{told}");
        assert_eq!((names(dir), std::fs::read(&file).unwrap()), before);
        assert!(keys.only().is_some());
    };
    let wrong = Scripted {
        key: Some([9; 32]),
        ..Scripted::default()
    };
    refused(&dir, &wrong, "wrong key");
    let locked = Scripted {
        unreadable: Some(name),
        ..Scripted::default()
    };
    refused(&dir, &locked, "locked");
    refused(&dir, &Memory::default(), "holds no key");
    #[cfg(unix)]
    {
        let link = root.0.join("Workspace-link");
        std::os::unix::fs::symlink(&dir, &link).unwrap();
        refused(&link, &keys, "not what Liquid put there");
        let linking = root.0.join("Workspace-linking");
        std::fs::create_dir(&linking).unwrap();
        std::fs::write(linking.join("replica.lock"), "").unwrap();
        for name in ["replica.db", KEY_NAME_FILE] {
            std::os::unix::fs::symlink(dir.join(name), linking.join(name)).unwrap();
        }
        refused(&linking, &keys, "not what Liquid put there");
    }

    let current = root.0.join("Workspace-current");
    let own = Memory::default();
    let session = LiquidWorkspace::open_with(&current, &own).unwrap();
    let refused = |why: &str| {
        let told = LiquidWorkspace::delete_older_with(&current, &own, None).unwrap_err();
        assert!(told.contains(why), "{told}");
        assert!(own.only().is_some() && current.join("replica.db").exists());
    };
    refused("another Liquid");
    drop(session);
    refused("can open it");
    save_by_another(&current, &own, true);
    refused("newer");
}

#[test]
fn a_good_copy_replaces_a_damaged_file_moved_aside_and_no_old_log_reaches_it() {
    for (moved, emptied) in [
        (&["", "-wal", "-shm"][..], false),
        (&[""], false),
        (&[""], true),
    ] {
        let (folder, keys) = seeded("replace-damaged");
        let session = LiquidWorkspace::open_with(&folder.0, &keys).unwrap();
        let picture = session.add_bytes(b"tram".to_vec()).unwrap();
        drop(session);
        let file = folder.0.join("replica.db");
        let at = |dir: &Path, end| dir.join(format!("replica.db{end}"));
        let apart = Folder::new("replace-damaged-apart");
        std::fs::create_dir_all(&apart.0).unwrap();
        let copy = apart.0.join("good copy");
        std::fs::copy(&file, &copy).unwrap();

        let mut store = Sqlite::open(&file, &keys.only().unwrap()).unwrap();
        store
            .forget(&AttachmentId::parse(&picture).unwrap())
            .unwrap();
        let document = Document::Workspace;
        store.migrate(&[Write::Remove { document }]).unwrap();
        let mut log = std::fs::read(at(&folder.0, "-wal")).unwrap();
        assert!(!log.is_empty());
        if emptied {
            log.clear();
        }
        drop(store);
        std::fs::write(at(&folder.0, "-wal"), &log).unwrap();
        std::fs::write(at(&folder.0, "-shm"), b"left").unwrap();
        std::fs::write(folder.0.join("replica.creating"), "").unwrap();
        let refused = reopen(&folder, &keys).unwrap_err();
        let path = file.display().to_string();
        assert_eq!(
            (refused.why, refused.text),
            (BridgeUnopenedWhy::WrongKey, path)
        );

        for end in moved {
            std::fs::rename(at(&folder.0, end), at(&apart.0, end)).unwrap();
        }
        assert!(is_missing(&folder, &keys));
        LiquidWorkspace::adopt_with(&folder.0, &copy, &keys).unwrap();
        let session = LiquidWorkspace::open_with(&folder.0, &keys).unwrap();
        assert_eq!(session.find(query!(Areas)).count, 1);
        assert_eq!(session.read_attachment(picture).unwrap(), b"tram");

        let entries = std::fs::read_dir(&folder.0).unwrap();
        let mut aside = entries.map(|entry| entry.unwrap().path());
        let aside = aside.find(|path| path.is_dir());
        let kept = aside.as_ref().unwrap_or(&apart.0);
        assert_eq!(aside.is_some(), moved.len() == 1);
        assert!(std::fs::read(at(kept, "-wal")).unwrap() == log);
        assert_eq!(std::fs::read(at(kept, "-shm")).unwrap(), b"left");
    }
}

#[test]
fn adopting_a_file_at_the_old_staging_path_keeps_it_and_its_log() {
    let folder = Folder::new("adopt-staged");
    let keys = Memory::default();
    let session = LiquidWorkspace::open_with(&folder.0, &keys).unwrap();
    session.make(mutation!(CreateArea, text = "Trips"));
    let chosen = folder.0.join("replica.db.chosen");
    let log = folder.0.join("replica.db.chosen-wal");
    std::fs::copy(folder.0.join("replica.db"), &chosen).unwrap();
    std::fs::copy(folder.0.join("replica.db-wal"), &log).unwrap();
    drop(session);
    for name in ["replica.db", "replica.db-wal", "replica.db-shm"] {
        let _ = std::fs::remove_file(folder.0.join(name));
    }
    let bytes = || [&chosen, &log].map(|path| std::fs::read(path).unwrap());
    let before = bytes();
    assert!(!before[1].is_empty());
    LiquidWorkspace::adopt_with(&folder.0, &chosen, &keys).unwrap();
    assert_eq!(bytes(), before);
    assert_eq!(reopen(&folder, &keys), Ok(1));
}

#[test]
fn a_staging_folder_a_crashed_adoption_left_is_removed_once_no_session_holds_the_replica() {
    let (folder, keys) = seeded("adopt-crashed");
    let replica = folder.0.join("replica.db");
    let session = LiquidWorkspace::open_with(&folder.0, &keys).unwrap();
    let staging = |digits| format!("replica.db.chosen-{}", "0f".repeat(digits));
    let stale = folder.0.join(staging(16));
    let unlike = folder.0.join(staging(15));
    let leave = |dir: &Path| {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::copy(&replica, dir.join("replica.db")).unwrap();
    };
    leave(&stale);
    leave(&unlike);
    assert!(reopen(&folder, &keys).is_err());
    assert!(stale.exists(), "the session may be adopting");
    drop(session);
    assert_eq!(reopen(&folder, &keys), Ok(1));
    assert!(!stale.exists());

    leave(&stale);
    std::fs::remove_file(&replica).unwrap();
    LiquidWorkspace::adopt_with(&folder.0, &stale.join("replica.db"), &keys).unwrap();
    assert_eq!(reopen(&folder, &keys), Ok(1), "a leftover can be chosen");
    assert!(unlike.join("replica.db").exists());
}

#[test]
#[ignore = "needs the operating system's keychain"]
fn the_keychain_keeps_a_replica_key() {
    let keychain = crate::keys::REPLICA_KEYS;
    let name = "liquid-bridge-test";
    keychain.delete(name).unwrap();
    assert_eq!(keychain.read(name).unwrap(), None);
    keychain.write(name, &[5; 32]).unwrap();
    assert_eq!(keychain.read(name).unwrap(), Some([5; 32]));
    keychain.delete(name).unwrap();
    assert_eq!(keychain.read(name).unwrap(), None);

    let folder = Folder::new("keychain");
    let dir = folder.0.display().to_string();
    drop(LiquidWorkspace::open(dir.clone(), 0, true).unwrap());
    LiquidWorkspace::open(dir, 0, true).unwrap();
    let key_name = std::fs::read_to_string(folder.0.join(KEY_NAME_FILE)).unwrap();
    keychain.delete(&key_name).unwrap();
}

#[test]
fn damage_while_loading_shows_the_path_without_promising_nothing_changed() {
    let (folder, keys) = seeded("damaged-core");
    let file = folder.0.join("replica.db");
    Sqlite::open(&file, &keys.only().unwrap())
        .unwrap()
        .migrate(&[Write::Replace {
            document: Document::Workspace,
            snapshot: vec![1, 2, 3],
        }])
        .unwrap();
    let refused = reopen(&folder, &keys).unwrap_err();
    assert_eq!(
        (refused.why, refused.untouched),
        (BridgeUnopenedWhy::WrongKey, false)
    );
    assert_eq!(refused.text, file.display().to_string());
}

#[test]
fn trash_moves_only_closed_workspaces_and_never_replaces_a_folder() {
    let home = Folder::new("trash");
    let keys = Memory::default();
    let dir = home.0.join("Workspace");
    let workspace = LiquidWorkspace::open_with(&dir, &keys).unwrap();
    workspace.make(mutation!(CreateArea, text = "Trips"));
    let bin = home.0.join("Trash-123-Workspace");
    assert!(LiquidWorkspace::open_with(&dir, &keys).is_err());
    workspace.move_open(&dir, &bin).unwrap();
    assert!(LiquidWorkspace::restore_folder(&bin, &dir).is_err());
    drop(workspace);
    assert!(LiquidWorkspace::open_with(&bin, &keys).is_err());
    assert!(LiquidWorkspace::open_with(&dir, &keys).is_err());
    assert!(!dir.exists());
    std::fs::create_dir(&dir).unwrap();
    assert!(LiquidWorkspace::restore_folder(&bin, &dir).is_err());
    std::fs::remove_dir(&dir).unwrap();
    LiquidWorkspace::restore_folder(&bin, &dir).unwrap();
    let restored = LiquidWorkspace::open_with(&dir, &keys).unwrap();
    assert_eq!(restored.find(query!(Areas)).count, 1);
    restored.move_open(&dir, &bin).unwrap();
    drop(restored);
    let extra = bin.join("replica.notes");
    std::fs::write(&extra, "keep").unwrap();
    assert!(finish(|done| LiquidWorkspace::empty_trashed(&bin, &keys, false, done)).is_err());
    assert_eq!(std::fs::read_to_string(&extra).unwrap(), "keep");
    std::fs::remove_file(extra).unwrap();
    let wrong = Scripted {
        key: Some([9; 32]),
        ..Scripted::default()
    };
    for unavailable in [
        Scripted::default(),
        Scripted {
            unreadable: crate::keys::read_key_name(&bin).unwrap(),
            ..Scripted::default()
        },
    ] {
        assert!(LiquidWorkspace::trash_key_unavailable(&bin, &unavailable));
        assert!(
            finish(|done| LiquidWorkspace::empty_trashed(&bin, &unavailable, false, done)).is_err()
        );
        assert!(!bin.join(crate::keys::DELETING_FILE).exists());
    }
    assert!(!LiquidWorkspace::trash_key_unavailable(&bin, &keys));
    assert!(!LiquidWorkspace::trash_key_unavailable(&bin, &wrong));
    assert!(finish(|done| LiquidWorkspace::empty_trashed(&bin, &wrong, false, done)).is_err());
    assert!(bin.join(crate::keys::DATABASE_FILE).exists());
    let locked = Scripted {
        inner: Some(&keys),
        refuse_write: true,
        ..Scripted::default()
    };
    assert!(finish(|done| LiquidWorkspace::empty_trashed(&bin, &locked, false, done)).is_err());
    assert!(!bin.join(crate::keys::DATABASE_FILE).exists());
    assert!(keys.only().is_some());
    assert!(LiquidWorkspace::restore_folder(&bin, &dir).is_err());
    finish(|done| LiquidWorkspace::empty_trashed(&bin, &keys, true, done)).unwrap();
    assert!(!bin.exists());
    assert!(keys.only().is_none());
}

fn binned(name: &str, keys: &Memory) -> (Folder, std::path::PathBuf, std::path::PathBuf) {
    let home = Folder::new(name);
    let dir = home.0.join("Workspace");
    let bin = home.0.join("Trash-123-Workspace");
    let workspace = LiquidWorkspace::open_with(&dir, keys).unwrap();
    workspace.move_open(&dir, &bin).unwrap();
    drop(workspace);
    (home, dir, bin)
}

#[test]
fn web_sign_ins_follow_a_workspace_even_after_the_database_is_gone() {
    let keys = Memory::default();
    let (_home, dir, bin) = binned("web-trash", &keys);
    LiquidWorkspace::restore_folder(&bin, &dir).unwrap();
    let workspace = LiquidWorkspace::open_with(&dir, &keys).unwrap();
    let cleanup = BridgeCleanup {
        workspace: workspace.local_id().unwrap(),
        store: Some(workspace.web_store().unwrap()),
    };
    workspace.move_open(&dir, &bin).unwrap();
    drop(workspace);
    for resume in [false, true] {
        assert_eq!(
            LiquidWorkspace::empty_trashed(&bin, &keys, resume, None).unwrap(),
            Some(cleanup.clone())
        );
        assert!(!bin.join("replica.db").exists());
    }
    assert!(
        LiquidWorkspace::empty_trashed(&bin, &keys, true, Some(&cleanup))
            .unwrap()
            .is_none()
    );
    assert!(!bin.exists());
}

#[test]
fn an_older_workspace_keeps_its_store_name_until_webkit_finishes() {
    let folder = Folder::new("old-web");
    let keys = Memory::default();
    let dir = &folder.0.join("Workspace");
    let workspace = LiquidWorkspace::open_with(dir, &keys).unwrap();
    let id = workspace.web_store().unwrap();
    assert_eq!(workspace.web_store().unwrap(), id);
    drop(workspace);
    save_by_another(dir, &keys, false);
    let cleanup = BridgeCleanup {
        workspace: crate::opening::local_id(dir).unwrap(),
        store: Some(id),
    };
    for _ in 0..2 {
        assert_eq!(
            LiquidWorkspace::delete_older_with(dir, &keys, None).unwrap(),
            Some(cleanup.clone())
        );
        assert!(!dir.join("replica.db").exists());
    }
    assert!(
        LiquidWorkspace::delete_older_with(dir, &keys, Some(&cleanup))
            .unwrap()
            .is_none()
    );
    assert_eq!(names(dir), ["replica.deleting", "replica.lock"]);
}

#[test]
fn trash_can_restore_after_the_mark_and_remove_the_last_empty_folder() {
    let keys = Memory::default();
    let (_home, dir, bin) = binned("trash-interrupted", &keys);
    std::fs::copy(
        bin.join(KEY_NAME_FILE),
        bin.join(crate::keys::DELETING_FILE),
    )
    .unwrap();
    assert!(finish(|done| LiquidWorkspace::empty_trashed(&bin, &keys, true, done)).is_err());
    LiquidWorkspace::restore_folder(&bin, &dir).unwrap();
    let workspace = LiquidWorkspace::open_with(&dir, &keys).unwrap();
    workspace.move_open(&dir, &bin).unwrap();
    drop(workspace);
    finish(|done| LiquidWorkspace::empty_trashed(&bin, &keys, false, done)).unwrap();
    std::fs::create_dir(&bin).unwrap();
    finish(|done| LiquidWorkspace::empty_trashed(&bin, &keys, false, done)).unwrap();
    assert!(!bin.exists());
}

#[test]
fn trash_removes_set_aside_logs_but_keeps_the_key_for_a_copy() {
    let keys = Memory::default();
    let (home, _, bin) = binned("trash-copy", &keys);
    let copy = home.0.join("Workspace-0123456789abcdef0123456789abcdef");
    std::fs::create_dir(&copy).unwrap();
    for entry in std::fs::read_dir(&bin).unwrap() {
        let entry = entry.unwrap();
        std::fs::copy(entry.path(), copy.join(entry.file_name())).unwrap();
    }
    let aside = bin.join("replica.db.set-aside-0123456789abcdef0123456789abcdef");
    std::fs::create_dir(&aside).unwrap();
    std::fs::write(aside.join("replica.db-wal"), "old").unwrap();
    std::fs::write(bin.join(".DS_Store"), "metadata").unwrap();
    finish(|done| LiquidWorkspace::empty_trashed(&bin, &keys, false, done)).unwrap();
    assert!(!bin.exists());
    assert!(LiquidWorkspace::open_with(&copy, &keys).is_ok());
}

#[test]
fn trash_names_and_preserves_foreign_files_even_inside_a_sidecar_folder() {
    let keys = Memory::default();
    let (_home, _, bin) = binned("trash-foreign", &keys);
    let aside = bin.join("replica.db.set-aside-0123456789abcdef0123456789abcdef");
    std::fs::create_dir(&aside).unwrap();
    for file in [bin.join("sidebar.json.notes"), aside.join("notes")] {
        std::fs::write(&file, "keep").unwrap();
        let problem = LiquidWorkspace::empty_trashed(&bin, &keys, false, None).unwrap_err();
        assert!(problem.contains("notes"));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "keep");
        assert!(bin.join(crate::keys::DATABASE_FILE).exists());
        std::fs::remove_file(file).unwrap();
    }
}

#[test]
fn a_workspace_moved_to_trash_during_an_upload_can_be_deleted_for_good() {
    let home = Folder::new("trash-upload");
    let keys = Memory::default();
    let dir = home.0.join("Workspace");
    let bin = home.0.join("Trash-123-Workspace");
    let workspace = LiquidWorkspace::open_with(&dir, &keys).unwrap();
    let bytes = vec![1; 3 * liquid_core::PART];
    let mut moved = false;
    let sent = workspace
        .door()
        .upload_with("film", bytes.len() as u64, &mut &bytes[..], |step| {
            if !moved && step.written >= 2 * liquid_core::PART as i64 {
                workspace.move_open(&dir, &bin).unwrap();
                moved = true;
            }
            true
        });
    assert!(moved && sent.is_err());
    drop(workspace);
    finish(|done| LiquidWorkspace::empty_trashed(&bin, &keys, false, done)).unwrap();
    assert!(!bin.exists());
}

#[test]
fn trash_offers_the_folder_for_a_malformed_key_name() {
    let keys = Memory::default();
    let (_home, _, bin) = binned("trash-invalid-name", &keys);
    std::fs::write(bin.join(KEY_NAME_FILE), "not a key name").unwrap();
    assert!(LiquidWorkspace::trash_key_unavailable(&bin, &keys));
}

#[test]
fn trash_cleanup_keeps_the_key_for_a_copy_still_arriving() {
    let keys = Memory::default();
    let (home, live, bin) = binned("incomplete-copy", &keys);
    std::fs::create_dir(&live).unwrap();
    let db = crate::keys::DATABASE_FILE;
    let pending = home.0.join("pending-name");
    std::fs::rename(bin.join(db), live.join(db)).unwrap();
    std::fs::copy(bin.join(KEY_NAME_FILE), &pending).unwrap();
    std::fs::copy(&pending, bin.join(crate::keys::DELETING_FILE)).unwrap();
    finish(|done| LiquidWorkspace::empty_trashed(&bin, &keys, true, done)).unwrap();
    std::fs::rename(pending, live.join(KEY_NAME_FILE)).unwrap();
    LiquidWorkspace::open_with(&live, &keys).unwrap();
}

#[test]
fn deleting_a_copy_does_not_remove_the_live_website_store() {
    let keys = Memory::default();
    let (home, dir, bin) = binned("review-web-copy", &keys);
    LiquidWorkspace::restore_folder(&bin, &dir).unwrap();
    let live = LiquidWorkspace::open_with(&dir, &keys).unwrap();
    let remembered = "6C697175-6964-7765-abcd-0123456789ab";
    live.remember("web store".into(), Some(remembered.into()))
        .unwrap();
    drop(live);
    let copy = home.0.join("Workspace-0123456789abcdef0123456789abcdef");
    let trash = home
        .0
        .join("Trash-456-Workspace-0123456789abcdef0123456789abcdef");
    for (bound, use_web) in [(false, false), (true, false), (true, true)] {
        assert_eq!(dir.join("replica.web").exists(), bound);
        std::fs::create_dir(&copy).unwrap();
        for file in std::fs::read_dir(&dir).unwrap() {
            let file = file.unwrap();
            std::fs::copy(file.path(), copy.join(file.file_name())).unwrap();
        }
        let live = LiquidWorkspace::open_with(&dir, &keys).unwrap();
        let store = live.web_store().unwrap();
        assert_ne!(store, remembered);
        assert_eq!(
            live.remembered("web store".into()).unwrap().as_deref(),
            Some(remembered)
        );
        let other = LiquidWorkspace::open_with(&copy, &keys).unwrap();
        let own = use_web.then(|| other.web_store().unwrap());
        assert_ne!(own.as_ref(), Some(&store));
        other.move_open(&copy, &trash).unwrap();
        drop(other);
        let step = |done: Option<&BridgeCleanup>| {
            LiquidWorkspace::empty_trashed(&trash, &keys, false, done).unwrap()
        };
        let requested = step(None).unwrap();
        assert_eq!(live.web_store().unwrap(), store);
        assert_eq!(requested.store, own);
        assert!(step(Some(&requested)).is_none());
    }
}

#[test]
fn a_listed_workspace_never_initializes_an_empty_mount_or_missing_folder() {
    let home = Folder::new("must-exist");
    let keys = Memory::default();
    let dir = home.0.join("Workspace");
    for present in [false, true] {
        if present {
            std::fs::create_dir_all(&dir).unwrap();
        }
        let refused = LiquidWorkspace::open_local(&dir, &keys, false)
            .err()
            .unwrap();
        assert_eq!(refused.why, BridgeUnopenedWhy::Missing);
        assert_eq!(dir.exists(), present);
        if present {
            assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        }
        assert!(keys.only().is_none());
    }
}

#[test]
fn an_invalid_website_record_does_not_hide_the_workspace() {
    let folder = Folder::new("web-damaged");
    let dir = folder.0.join("Workspace");
    let keys = Memory::default();
    let open = || LiquidWorkspace::open_with(&dir, &keys).unwrap();
    let store = open().web_store().unwrap();
    let record = dir.join("replica.web");
    std::fs::write(&record, [0xff]).unwrap();
    assert_ne!(open().web_store().unwrap(), store);
    std::fs::remove_file(&record).unwrap();
    std::fs::create_dir(&record).unwrap();
    drop(open());
}

#[test]
fn deletion_leaves_a_store_that_another_workspace_still_records() {
    let keys = Memory::default();
    let (home, dir, bin) = binned("shared-web", &keys);
    LiquidWorkspace::restore_folder(&bin, &dir).unwrap();
    let workspace = LiquidWorkspace::open_with(&dir, &keys).unwrap();
    workspace.web_store().unwrap();
    let other = home.0.join("Workspace-other");
    std::fs::create_dir(&other).unwrap();
    std::fs::copy(dir.join("replica.web"), other.join("replica.web")).unwrap();
    workspace.move_open(&dir, &bin).unwrap();
    drop(workspace);
    for resume in [false, true] {
        let task = LiquidWorkspace::empty_trashed(&bin, &keys, resume, None)
            .unwrap()
            .unwrap();
        assert!(task.store.is_none());
    }
}
