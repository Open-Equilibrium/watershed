use super::opening::{Memory, Scripted};
use super::workspace::Folder;
use crate::api::private_text::LiquidPrivateText;
use crate::keys::{KEY_STORE, Keychain, Keys, private_text_key};

const NAME: &str = "recent-searches";

fn sealed(folder: &Folder) -> std::path::PathBuf {
    folder.0.join(format!("{NAME}.sealed"))
}

#[test]
fn private_texts_open_with_one_key_from_the_keychain_in_one_session_at_a_time() {
    let folder = Folder::new("private");
    let keys = Memory::default();
    let texts = LiquidPrivateText::open_with(&folder.0, &keys).unwrap();
    texts.write(NAME.into(), b"login".to_vec()).unwrap();
    let held = LiquidPrivateText::open_with(&folder.0, &keys).err();
    assert_eq!(
        held.as_deref(),
        Some("another Liquid session holds the private texts")
    );
    drop(texts);

    let texts = LiquidPrivateText::open_with(&folder.0, &keys).unwrap();
    assert_eq!(texts.names().unwrap(), [NAME]);
    let read = texts.read(NAME.into()).unwrap();
    assert_eq!(read.text.as_deref(), Some(b"login".as_slice()));
    assert_eq!(read.set_aside, None);
    drop(texts);

    let sealed = std::fs::read(sealed(&folder)).unwrap();
    let texts = LiquidPrivateText::open_with(&folder.0, &Memory::default()).unwrap();
    let read = texts.read(NAME.into()).unwrap();
    assert_eq!(read.text, None);
    assert_eq!(std::fs::read(read.set_aside.unwrap()).unwrap(), sealed);
    assert_eq!(texts.names().unwrap(), [""; 0]);
}

#[test]
fn a_locked_keychain_opens_no_store_and_changes_no_file() {
    let folder = Folder::new("private-locked");
    let keys = Memory::default();
    let texts = LiquidPrivateText::open_with(&folder.0, &keys).unwrap();
    texts.write(NAME.into(), b"login".to_vec()).unwrap();
    drop(texts);

    let locked = Scripted {
        inner: Some(&keys),
        unreadable: Some("private-text".into()),
        ..Scripted::default()
    };
    let refused = LiquidPrivateText::open_with(&folder.0, &locked).err();
    assert_eq!(refused.as_deref(), Some("the keychain is locked"));
    let unkept = Memory::default();
    let read_only = Scripted {
        inner: Some(&unkept),
        refuse_write: true,
        ..Scripted::default()
    };
    let refused = LiquidPrivateText::open_with(&folder.0, &read_only).err();
    assert_eq!(refused.as_deref(), Some("the keychain refused the write"));
    let forgetful = LiquidPrivateText::open_with(&folder.0, &Scripted::default()).err();
    assert_eq!(
        forgetful.as_deref(),
        Some(format!("the {KEY_STORE} did not keep the key").as_str())
    );
    assert!(sealed(&folder).exists());
    let texts = LiquidPrivateText::open_with(&folder.0, &keys).unwrap();
    assert!(texts.read(NAME.into()).unwrap().text.is_some());
}

#[test]
fn a_computer_without_a_keyring_is_told_to_set_one_up() {
    let told = crate::keys::refused(keyring::Error::NoDefaultStore);
    assert!(told.contains("Set up GNOME Keyring or KWallet"));
}

#[cfg(unix)]
#[test]
fn only_the_owner_may_enter_the_folder_also_one_that_was_open_before() {
    use std::os::unix::fs::PermissionsExt;

    let folder = Folder::new("private-owner");
    std::fs::create_dir_all(&folder.0).unwrap();
    std::fs::set_permissions(&folder.0, std::fs::Permissions::from_mode(0o755)).unwrap();
    drop(LiquidPrivateText::open_with(&folder.0, &Memory::default()).unwrap());
    let mode = std::fs::metadata(&folder.0).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
}

#[test]
#[ignore = "needs the operating system's keychain"]
fn the_keychain_keeps_the_private_text_key() {
    let service = format!("Liquid bridge test {}", std::process::id());
    let keychain = Keychain(service.leak());
    keychain.delete("private-text").unwrap();
    let key = private_text_key(&keychain).unwrap();
    assert_eq!(private_text_key(&keychain), Ok(key));
    keychain.delete("private-text").unwrap();
}
