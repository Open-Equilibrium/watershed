use super::opening::{Memory, Scripted};
use super::workspace::Folder;
use crate::api::private_text::LiquidPrivateText;
use crate::keys::{Keychain, Keys, private_text_key};

const NAME: &str = "recent-searches";

fn sealed(folder: &Folder) -> bool {
    folder.0.join(format!("{NAME}.sealed")).exists()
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

    let texts = LiquidPrivateText::open_with(&folder.0, &Memory::default()).unwrap();
    let read = texts.read(NAME.into()).unwrap();
    assert_eq!(read.text, None);
    assert!(std::path::Path::new(&read.set_aside.unwrap()).exists());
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
        Some("the keychain did not keep the key")
    );
    assert!(sealed(&folder));
    let texts = LiquidPrivateText::open_with(&folder.0, &keys).unwrap();
    assert!(texts.read(NAME.into()).unwrap().text.is_some());
}

#[test]
#[ignore = "needs the operating system's keychain"]
fn the_keychain_keeps_the_private_text_key() {
    let keychain = Keychain("Liquid bridge test");
    keychain.delete("private-text").unwrap();
    let key = private_text_key(&keychain).unwrap();
    assert_eq!(private_text_key(&keychain), Ok(key));
    keychain.delete("private-text").unwrap();
}
