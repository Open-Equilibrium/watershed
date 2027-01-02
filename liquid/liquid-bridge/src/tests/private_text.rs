use super::opening::{Memory, Scripted};
use super::workspace::Folder;
use crate::api::private_text::LiquidPrivateText;
use crate::keys::{KEY_STORE, Keychain, Keys, private_text_store};

const NAME: &str = "recent-searches";

fn sealed(folder: &Folder) -> std::path::PathBuf {
    let active = std::fs::read_to_string(folder.0.join("private-text.active")).unwrap_or_default();
    folder.0.join(active).join(format!("{NAME}.sealed"))
}

#[test]
fn private_texts_open_with_one_key_from_the_keychain_in_one_session_at_a_time() {
    let folder = Folder::new("private");
    let keys = Memory::default();
    keys.write("private-text", &[1; 32]).unwrap();
    let texts = LiquidPrivateText::open_with(&folder.0, &keys, false)
        .unwrap()
        .unwrap();
    texts.write(NAME.into(), b"login".to_vec()).unwrap();
    let held = LiquidPrivateText::open_with(&folder.0, &keys, false).err();
    assert!(held.unwrap().contains("another Liquid session"));
    drop(texts);

    let texts = LiquidPrivateText::open_with(&folder.0, &keys, false)
        .unwrap()
        .unwrap();
    assert_eq!(texts.names().unwrap(), [NAME]);
    let read = texts.read(NAME.into()).unwrap();
    assert_eq!(read.text.as_deref(), Some(b"login".as_slice()));
    assert_eq!(read.set_aside, None);
    drop(texts);

    let original = sealed(&folder);
    let before = std::fs::read(&original).unwrap();
    let missing = Memory::default();
    assert!(
        LiquidPrivateText::open_with(&folder.0, &missing, false)
            .unwrap()
            .is_none()
    );
    assert!(missing.only().is_none());
    assert_eq!(std::fs::read(sealed(&folder)).unwrap(), before);
    let restored = LiquidPrivateText::open_with(&folder.0, &keys, true)
        .unwrap()
        .unwrap();
    assert_eq!(restored.read(NAME.into()).unwrap().text.unwrap(), b"login");
    drop(restored);
    let texts = LiquidPrivateText::open_with(&folder.0, &missing, true)
        .unwrap()
        .unwrap();
    assert!(missing.only().is_some());
    assert_eq!(std::fs::read(original).unwrap(), before);
    assert!(texts.names().unwrap().is_empty());
}

#[test]
fn a_locked_keychain_opens_no_store_and_changes_no_file() {
    let folder = Folder::new("private-locked");
    let keys = Memory::default();
    keys.write("private-text", &[1; 32]).unwrap();
    let texts = LiquidPrivateText::open_with(&folder.0, &keys, false)
        .unwrap()
        .unwrap();
    texts.write(NAME.into(), b"login".to_vec()).unwrap();
    drop(texts);

    let locked = Scripted {
        inner: Some(&keys),
        unreadable: Some("private-text".into()),
        ..Scripted::default()
    };
    let refused = LiquidPrivateText::open_with(&folder.0, &locked, false).err();
    assert!(refused.unwrap().contains("locked"));
    let empty = Folder::new("private-empty");
    let unkept = Memory::default();
    let read_only = Scripted {
        inner: Some(&unkept),
        refuse_write: true,
        ..Scripted::default()
    };
    let refused = LiquidPrivateText::open_with(&empty.0, &read_only, false).err();
    assert!(refused.unwrap().contains("write"));
    let forgetful = LiquidPrivateText::open_with(&empty.0, &Scripted::default(), false).err();
    let reason = forgetful.unwrap();
    assert!(reason.contains(KEY_STORE) && reason.contains("did not keep"));
    assert!(sealed(&folder).exists());
    let texts = LiquidPrivateText::open_with(&folder.0, &keys, false)
        .unwrap()
        .unwrap();
    assert!(texts.read(NAME.into()).unwrap().text.is_some());
}

#[test]
fn a_computer_without_a_keyring_is_told_to_set_one_up() {
    let told = crate::keys::refused(keyring::Error::NoDefaultStore);
    assert!(told.contains("GNOME Keyring") && told.contains("KWallet"));
}

#[cfg(unix)]
#[test]
fn only_the_owner_may_enter_the_folder_also_one_that_was_open_before() {
    use std::os::unix::fs::PermissionsExt;

    let folder = Folder::new("private-owner");
    std::fs::create_dir_all(&folder.0).unwrap();
    std::fs::set_permissions(&folder.0, std::fs::Permissions::from_mode(0o755)).unwrap();
    drop(
        LiquidPrivateText::open_with(&folder.0, &Memory::default(), false)
            .unwrap()
            .unwrap(),
    );
    let mode = std::fs::metadata(&folder.0).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
}

#[test]
#[ignore = "needs the operating system's keychain"]
fn the_keychain_keeps_the_private_text_key() {
    let service = format!("Liquid bridge test {}", std::process::id());
    let keychain = Keychain(service.leak());
    let folder = Folder::new("private-key");
    std::fs::create_dir_all(&folder.0).unwrap();
    let open = || {
        private_text_store(&folder.0, &keychain, false)
            .unwrap()
            .unwrap()
    };
    open().write(NAME, b"draft".to_vec()).unwrap();
    assert_eq!(open().names().unwrap(), [NAME]);
    let name = std::fs::read_to_string(folder.0.join("private-text.active")).unwrap();
    keychain.delete(&name).unwrap();
}

#[test]
fn start_empty_does_not_replace_a_key_that_has_returned() {
    struct Returning(Memory, std::cell::Cell<u8>);
    impl Keys for Returning {
        fn read(&self, name: &str) -> Result<Option<[u8; 32]>, String> {
            if self.1.get() > 0 {
                self.1.set(self.1.get() - 1);
                return Ok(None);
            }
            self.0.read(name)
        }
        fn write(&self, name: &str, key: &[u8; 32]) -> Result<(), String> {
            self.0.write(name, key)
        }
        fn delete(&self, name: &str) -> Result<(), String> {
            self.0.delete(name)
        }
    }
    let folder = Folder::new("review-return");
    let keys = Returning(Memory::default(), 0.into());
    let open = |start| LiquidPrivateText::open_with(&folder.0, &keys, start).unwrap();
    open(false)
        .unwrap()
        .write(NAME.into(), b"draft".to_vec())
        .unwrap();
    keys.1.set(1);
    assert!(open(false).is_none());
    keys.1.set(1);
    let after = open(true).unwrap();
    assert!(after.read(NAME.into()).unwrap().text.is_some());
    drop(after);
    let previous = std::fs::read_to_string(folder.0.join("private-text.active")).unwrap();
    keys.1.set(2);
    assert!(open(true).unwrap().names().unwrap().is_empty());
    let original = liquid_core::PrivateTextStore::open(
        &folder.0.join(&previous),
        &keys.read(&previous).unwrap().unwrap(),
    )
    .unwrap();
    assert!(
        matches!(original.read(NAME).unwrap(), liquid_core::PrivateText::Kept(text) if text == b"draft")
    );
}

#[test]
fn failed_start_empty_leaves_texts_available_after_unlock() {
    let folder = Folder::new("review-write");
    let keys = Memory::default();
    let open = || {
        LiquidPrivateText::open_with(&folder.0, &keys, false)
            .unwrap()
            .unwrap()
    };
    open().write(NAME.into(), b"draft".to_vec()).unwrap();
    let locked = Scripted {
        refuse_write: true,
        ..Scripted::default()
    };
    for unavailable in [locked, Scripted::default()] {
        assert!(LiquidPrivateText::open_with(&folder.0, &unavailable, true).is_err());
        assert!(open().read(NAME.into()).unwrap().text.is_some());
    }
}

#[cfg(unix)]
#[test]
fn start_empty_keeps_the_previous_folder_when_the_parent_cannot_sync_or_write() {
    for mode in [0o300, 0o500] {
        use std::os::unix::fs::PermissionsExt;
        let root = Folder::new("audit-reset");
        let dir = &root.0;
        let keys = Memory::default();
        let read = || {
            LiquidPrivateText::open_with(dir, &keys, false)
                .unwrap()
                .unwrap()
        };
        read().write(NAME.into(), b"original".to_vec()).unwrap();
        let active = dir.join("private-text.active");
        let before = std::fs::read_to_string(&active).unwrap();
        struct During<'a>(&'a Memory, &'a str, &'a std::path::Path, u32);
        impl Keys for During<'_> {
            fn read(&self, name: &str) -> Result<Option<[u8; 32]>, String> {
                if name == self.1 {
                    return Ok(None);
                }
                std::fs::set_permissions(self.2, std::fs::Permissions::from_mode(self.3)).unwrap();
                self.0.read(name)
            }
            fn write(&self, name: &str, key: &[u8; 32]) -> Result<(), String> {
                assert_ne!(name, self.1);
                self.0.write(name, key)
            }
            fn delete(&self, _: &str) -> Result<(), String> {
                panic!("unexpected deletion")
            }
        }
        let unavailable = During(&keys, &before, dir, mode);
        let attempt = LiquidPrivateText::open_with(dir, &unavailable, true);
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(attempt.is_err());
        assert!(dir.join(&before).join(format!("{NAME}.sealed")).exists());
        let unchanged = std::fs::read_to_string(active).unwrap() == before;
        let reopened = read().read(NAME.into()).unwrap().text;
        assert_eq!((unchanged, reopened.is_some()), (true, true));
    }
}
