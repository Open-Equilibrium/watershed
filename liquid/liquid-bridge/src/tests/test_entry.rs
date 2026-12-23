use std::path::Path;

use serde_json::{Value, json};

use super::workspace::Folder;
use crate::harness::flutter::{
    liquid_test_ask, liquid_test_free, liquid_test_open, liquid_test_port, liquid_test_take,
};

fn answer(port: i64) -> Value {
    let parcel = liquid_test_take(port, 0);
    assert!(!parcel.is_null(), "an answer");
    let bytes = unsafe {
        let length = parcel.cast::<u64>().read_unaligned() as usize;
        std::slice::from_raw_parts(parcel.add(size_of::<u64>()), length).to_vec()
    };
    unsafe { liquid_test_free(parcel) };
    serde_json::from_slice(&bytes).unwrap_or_else(|_| json!(String::from_utf8(bytes).unwrap()))
}

fn asked(port: i64, asked: Value) -> Value {
    let asked = asked.to_string();
    unsafe { liquid_test_ask(port, asked.as_ptr(), asked.len()) };
    answer(port)
}

fn opened(folder: &Path, key: [u8; 32]) -> (i64, usize) {
    let folder = folder.to_str().unwrap();
    let port = liquid_test_port();
    let opened = unsafe { liquid_test_open(port, folder.as_ptr(), folder.len(), &key) };
    (port, opened)
}

#[test]
fn a_folder_opens_with_its_key_and_answers_the_person_and_the_agent() {
    let folder = Folder::new("entry");
    std::fs::create_dir_all(&folder.0).unwrap();
    let (port, workspace) = opened(&folder.0, [7; 32]);
    assert_ne!(workspace, 0);
    assert!(liquid_test_take(port, 0).is_null());

    let area = json!({"person": {"CreateArea": {"id": null, "name": "Home"}}});
    let made = &asked(port, area)["answer"];
    assert!(made["action"].is_string() && made["row"].is_null());
    let pages = json!({"agent": {"thread": "t", "command": "pages"}});
    assert_eq!(
        asked(port, pages)["error"],
        "Allow this thread in Liquid's Chat first."
    );
    for odd in [json!([]), json!("pages"), json!(7), json!(null)] {
        let error = &asked(port, odd)["error"];
        assert!(error.as_str().unwrap().contains("expected a map"));
    }
    assert_eq!(
        asked(port - 1000, json!({}))["error"],
        "the Workspace is closed"
    );

    let (second, refused) = opened(&folder.0, [8; 32]);
    assert_eq!(refused, 0);
    assert!(answer(second).as_str().unwrap().contains("this replica"));
}
