use std::path::Path;
use std::sync::Arc;

use flutter_rust_bridge::for_generated::{
    Dart2RustMessageSse, SseDeserializer, into_leak_vec_ptr, rust_auto_opaque_decode_owned,
};
use serde_json::{Value, json};

use super::workspace::Folder;
use crate::api::local_model::BridgeModelStage;
use crate::api::replica::{BridgeUnopened, BridgeUnopenedWhy, LiquidWorkspace};
use crate::frb_generated::{MoiArc, RustOpaqueMoi, SseDecode};
use crate::harness::flutter::{
    liquid_test_ask, liquid_test_free, liquid_test_open, liquid_test_port, liquid_test_take,
};

fn answer(port: i64) -> Vec<u8> {
    let parcel = liquid_test_take(port, 0);
    assert!(!parcel.is_null(), "an answer");
    let bytes = unsafe {
        let length = parcel.cast::<u64>().read_unaligned() as usize;
        std::slice::from_raw_parts(parcel.add(size_of::<u64>()), length).to_vec()
    };
    unsafe { liquid_test_free(parcel) };
    bytes
}

fn asked(port: i64, asked: Value) -> Value {
    let asked = asked.to_string();
    unsafe { liquid_test_ask(port, asked.as_ptr(), asked.len()) };
    serde_json::from_slice(&answer(port)).unwrap()
}

fn open(port: i64, folder: &Path, key: [u8; 32]) -> Result<LiquidWorkspace, BridgeUnopened> {
    let folder = folder.to_str().unwrap();
    let opened = unsafe { liquid_test_open(port, folder.as_ptr(), folder.len(), &key, true) };
    if opened == 0 {
        let (ptr, len) = into_leak_vec_ptr(answer(port));
        let message = unsafe { Dart2RustMessageSse::from_wire(ptr, len, len) };
        let mut decoder = SseDeserializer::new(message);
        let error = BridgeUnopened::sse_decode(&mut decoder);
        decoder.end();
        return Err(error);
    }
    let handle = RustOpaqueMoi::from_arc(MoiArc::from_raw(opened));
    Ok(rust_auto_opaque_decode_owned(handle))
}

#[test]
fn a_folder_opens_with_its_key_and_answers_the_person_and_the_agent() {
    let folder = Folder::new("entry");
    std::fs::create_dir_all(&folder.0).unwrap();
    let port = liquid_test_port();
    let workspace = open(port, &folder.0, [7; 32]).unwrap();
    assert!(liquid_test_take(port, 0).is_null());

    let area = json!({"person": {"CreateArea": {"id": null, "name": "Home"}}});
    let made = &asked(port, area)["answer"];
    assert!(made["action"].is_string() && made["row"].is_null());
    let pages = json!({"agent": {"thread": "t", "command": "pages"}});
    assert_eq!(
        asked(port, pages.clone())["error"],
        "Allow this thread in Liquid's Chat first."
    );
    for odd in [json!([]), json!("pages"), json!(7), json!(null)] {
        let error = &asked(port, odd)["error"];
        assert!(error.as_str().unwrap().contains("expected a map"));
    }

    let refused = |why, untouched, message: &str| {
        let Err(error) = open(liquid_test_port(), &folder.0, [8; 32]) else {
            panic!("opened with the wrong key");
        };
        assert_eq!((error.why, error.untouched), (why, untouched));
        assert!(error.text.contains(message), "{error:?}");
    };
    refused(BridgeUnopenedWhy::Held, false, "this replica");

    let tidying = Arc::clone(&workspace.inner);
    drop(workspace);
    assert!(
        asked(port, pages)["error"]
            .as_str()
            .unwrap()
            .contains("closed")
    );
    drop(tidying);
    refused(BridgeUnopenedWhy::WrongKey, true, "wrong key");
}

#[test]
fn the_model_follows_its_port_until_the_workspace_closes() {
    let folder = Folder::new("entry-model");
    std::fs::create_dir_all(&folder.0).unwrap();
    let port = liquid_test_port();
    let tell = |model: Value| asked(port, json!({"model": model}));
    let loading = json!({"stage": "loading", "loaded": 25, "total": 100, "seconds_left": 9});
    assert_eq!(tell(loading), json!({"answer": null}));
    let workspace = open(port, &folder.0, [7; 32]).unwrap();
    let model = workspace.local_model().unwrap();
    assert_eq!(model.stage, BridgeModelStage::Loading);
    assert_eq!(
        (model.loaded, model.total, model.seconds_left),
        (25, 100, Some(9))
    );

    let full = json!({"stage": "noSpace", "needs": 75, "has": 42});
    assert_eq!(tell(full), json!({"answer": null}));
    let model = workspace.local_model().unwrap();
    assert_eq!(model.stage, BridgeModelStage::NoSpace);
    assert_eq!((model.needs, model.has), (75, 42));
    assert_eq!(
        tell(json!({"stage": "ready", "sure": 101}))["error"],
        "the model is at most 100 % sure"
    );
    assert_eq!(workspace.local_model().unwrap(), model);
    assert_eq!(
        tell(json!({"stage": "ready", "sure": 100})),
        json!({"answer": null})
    );
    assert_eq!(
        workspace.local_model().unwrap().stage,
        BridgeModelStage::Ready
    );
    let original = Arc::downgrade(workspace.model.as_ref().unwrap());
    let tidying = Arc::clone(&workspace.inner);
    drop(workspace);
    assert!(original.upgrade().is_none());

    let next = liquid_test_port();
    let reopened = open(next, &folder.0, [7; 32]).unwrap();
    assert_eq!(
        asked(next, json!({"model": {"stage": "ready"}}))["error"],
        "the Workspace opened without a model"
    );
    assert!(reopened.local_model().is_none());
    drop(tidying);
}
