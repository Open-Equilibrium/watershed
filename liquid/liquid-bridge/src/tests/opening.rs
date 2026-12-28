use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use liquid_core::{AttachmentId, Document, KeptKind, Store, Write};
use liquid_storage::Sqlite;

use super::space::{mutation, query};
use super::workspace::Folder;
use crate::api::replica::{BridgeUnopened, BridgeUnopenedWhy, LiquidWorkspace};
use crate::keys::{KEY_NAME_FILE, Keys, path_name, replica_key};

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
    pub(super) refuse_delete: bool,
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
        if self.refuse_delete {
            return Err("the keychain refused the delete".into());
        }
        self.inner.map_or(Ok(()), |inner| inner.delete(name))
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
fn a_key_filed_under_the_folder_path_moves_to_a_key_name_once() {
    let (folder, keys) = seeded("migrate");
    let path = path_name(&folder.0).unwrap();
    let unreadable = Scripted {
        inner: Some(&keys),
        unreadable: Some(path.clone()),
        ..Scripted::default()
    };
    assert_eq!(
        reopen(&folder, &unreadable),
        Ok(1),
        "the named key opens it"
    );

    std::fs::remove_file(folder.0.join(KEY_NAME_FILE)).unwrap();
    let filed = Memory::default();
    filed.write(&path, &keys.only().unwrap()).unwrap();
    let refusing = |refuse_write, refuse_delete| Scripted {
        inner: Some(&filed),
        refuse_write,
        refuse_delete,
        ..Scripted::default()
    };
    assert!(reopen(&folder, &refusing(true, false)).is_err());
    let kept = filed.read(&path).unwrap();
    assert!(kept.is_some(), "a failed move keeps the old key");
    assert_eq!(reopen(&folder, &refusing(false, true)), Ok(1));
    std::fs::remove_file(folder.0.join(KEY_NAME_FILE)).unwrap();
    assert_eq!(reopen(&folder, &filed), Ok(1));
    assert_eq!(filed.read(&path).unwrap(), None);
    assert!(folder.0.join(KEY_NAME_FILE).is_file());
    assert_eq!(reopen(&folder, &filed), Ok(1));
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
    assert!(replica_key(&folder.0, &refusing, false).is_err());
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
fn every_new_workspace_is_marked_as_converted_and_opening_marks_no_other() {
    let keys = Memory::default();
    for name in ["marked-first", "marked-further"] {
        let folder = Folder::new(name);
        let store = || {
            let named = std::fs::read_to_string(folder.0.join(KEY_NAME_FILE)).unwrap();
            let key = keys.read(&named).unwrap().unwrap();
            Sqlite::open(&folder.0.join("replica.db"), &key).unwrap()
        };
        let is_marked = || store().kept(KeptKind::Converted, "all").unwrap().is_some();
        for time in ["created", "opened again"] {
            assert_eq!(reopen(&folder, &keys), Ok(0));
            assert!(is_marked(), "{name}: {time}");
        }
        let unmark = Write::Keep {
            kind: KeptKind::Converted,
            id: "all".into(),
            value: None,
        };
        store().migrate(&[unmark]).unwrap();
        assert_eq!(reopen(&folder, &keys), Ok(0));
        assert!(!is_marked(), "{name}: not converted");
    }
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
    drop(LiquidWorkspace::open(dir.clone(), 0).unwrap());
    LiquidWorkspace::open(dir, 0).unwrap();
    let key_name = std::fs::read_to_string(folder.0.join(KEY_NAME_FILE)).unwrap();
    keychain.delete(&key_name).unwrap();
}
