use super::super::helpers::{empty_workspace, workspace_session_dir};
use super::create_review_run;
use crate::runtime::{
    context::ContextObject,
    conversations::{
        RunObjectReadStage, RunObjectStore, RunObjectUsageSnapshot,
        set_conversation_file_sync_error_for_path_for_test, with_run_object_read_observer_for_test,
    },
    digest::sha256_hex,
    types::MAX_SESSION_OBJECT_BYTES,
};
use std::{
    cell::Cell,
    fs::{self},
    io::Write,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, Barrier},
    thread,
};

fn context_object(bytes: &[u8]) -> ContextObject {
    ContextObject {
        digest: sha256_hex(bytes),
        bytes: bytes.to_vec(),
    }
}

fn object_uri(digest: &str) -> String {
    format!("session-object:sha256:{digest}")
}

fn objects_dir(workspace: &Path) -> PathBuf {
    workspace_session_dir(workspace).join("review/runs/review-1/objects")
}

#[test]
fn shared_run_object_store_admits_only_one_final_slot() {
    let workspace = empty_workspace("run-object-store-final-slot");
    create_review_run(&workspace);
    let store =
        RunObjectStore::open_with_object_limit_for_test(&workspace, "review", "review-1", 1)
            .expect("single-slot object store opens");
    let barrier = Arc::new(Barrier::new(2));
    let attempts = [b"first".to_vec(), b"second".to_vec()]
        .into_iter()
        .map(|bytes| {
            let store = store.clone();
            let barrier = Arc::clone(&barrier);
            thread::spawn(move || {
                let object = context_object(&bytes);
                barrier.wait();
                store.persist(&[object]).map_err(|error| error.to_string())
            })
        })
        .collect::<Vec<_>>();
    let results = attempts
        .into_iter()
        .map(|attempt| attempt.join().expect("object owner joins"))
        .collect::<Vec<_>>();

    assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
    assert_eq!(
        results
            .iter()
            .filter_map(|result| result.as_ref().err())
            .filter(|error| error.contains("run object count exceeds its limit"))
            .count(),
        1
    );
    assert_eq!(
        fs::read_dir(objects_dir(&workspace))
            .expect("object directory reads")
            .count(),
        1
    );
}

#[test]
fn failed_prefix_repair_sync_closes_the_object_store() {
    let workspace = empty_workspace("run-object-prefix-sync-failure");
    create_review_run(&workspace);
    let object = context_object(b"durable object");
    let uri = object_uri(&object.digest);
    let object_path = objects_dir(&workspace).join(&object.digest);
    fs::write(&object_path, &object.bytes[..7]).expect("fixture leaves an interrupted prefix");
    let store =
        RunObjectStore::open(&workspace, "review", "review-1").expect("the object store opens");
    set_conversation_file_sync_error_for_path_for_test(&object_path, std::io::ErrorKind::Other);

    let error = store
        .persist(std::slice::from_ref(&object))
        .expect_err("a failed prefix repair synchronization fails the write");
    assert!(
        error
            .to_string()
            .contains("injected conversation file synchronization failure"),
        "{error}"
    );
    let unpublished = context_object(b"unpublished object");
    assert!(
        store
            .persist(std::slice::from_ref(&unpublished))
            .expect_err("a failed prefix repair closes persistence")
            .to_string()
            .contains("closed")
    );
    assert!(
        store
            .read(&uri)
            .expect_err("a failed prefix repair closes reads")
            .to_string()
            .contains("closed")
    );
    assert!(
        store.usage_snapshot().is_err(),
        "a failed prefix repair closes usage reporting"
    );
    let reopened = RunObjectStore::open(&workspace, "review", "review-1")
        .expect("the store reopens from its on-disk inventory");
    assert_eq!(
        reopened.usage_snapshot().expect("reopened usage reads"),
        RunObjectUsageSnapshot {
            object_bytes: u64::try_from(object.bytes.len()).expect("object length fits"),
            object_count: 1,
        }
    );
}

fn read_with_object_growth<T>(
    object_path: &Path,
    appended: &'static [u8],
    operation: impl FnOnce() -> T,
) -> (T, usize) {
    let object_path = fs::canonicalize(object_path).expect("the fixture object path resolves");
    let admitted = Rc::new(Cell::new(false));
    let retained = Rc::new(Cell::new(None));
    let result = with_run_object_read_observer_for_test(
        {
            let admitted = Rc::clone(&admitted);
            let retained = Rc::clone(&retained);
            move |path, stage| {
                assert_eq!(path, object_path);
                match stage {
                    RunObjectReadStage::Admitted => {
                        assert!(!admitted.replace(true), "the read is admitted once");
                        fs::OpenOptions::new()
                            .append(true)
                            .open(path)
                            .expect("the admitted fixture object opens")
                            .write_all(appended)
                            .expect("the opened fixture object grows");
                    }
                    RunObjectReadStage::Retained(bytes) => {
                        assert!(retained.replace(Some(bytes)).is_none());
                    }
                }
            }
        },
        operation,
    );
    assert!(admitted.get(), "growth occurs after read admission");
    (
        result,
        retained
            .get()
            .expect("the owner observes its retained bytes"),
    )
}

#[test]
fn run_object_reader_rejects_growth_sentinel_and_remains_retryable() {
    let workspace = empty_workspace("run-object-read-growth");
    create_review_run(&workspace);
    let limit = usize::try_from(MAX_SESSION_OBJECT_BYTES).expect("the object bound fits usize");
    let boundary = context_object(&vec![b'x'; limit]);
    let boundary_uri = object_uri(&boundary.digest);
    let store =
        RunObjectStore::open(&workspace, "review", "review-1").expect("the object store opens");
    store
        .persist(std::slice::from_ref(&boundary))
        .expect("the exact-limit object persists");
    assert!(
        store
            .read(&boundary_uri)
            .expect("the exact-limit object reads")
            == boundary.bytes
    );
    drop(store);
    let mut future_bytes = boundary.bytes.clone();
    future_bytes.push(b'!');
    let future_digest = sha256_hex(&future_bytes);
    drop(future_bytes);
    let future_uri = object_uri(&future_digest);
    let future_path = objects_dir(&workspace).join(&future_digest);
    fs::write(&future_path, &boundary.bytes)
        .expect("the future-digest fixture is short during metadata admission");
    let store = RunObjectStore::open(&workspace, "review", "review-1")
        .expect("the bounded metadata inventory opens");
    let before = store.usage_snapshot().expect("initial reader usage reads");

    let (result, retained) =
        read_with_object_growth(&future_path, b"!", || store.read(&future_uri));

    assert_eq!(
        retained,
        limit + 1,
        "the owner retains only its overflow sentinel"
    );
    let Err(error) = result else {
        panic!("matching oversized content must fail byte admission");
    };
    assert!(error.to_string().contains("exceeds its byte limit"));
    assert_eq!(
        store
            .usage_snapshot()
            .expect("read failure leaves the writer open"),
        before
    );
    fs::write(&future_path, &boundary.bytes).expect("the fixture restores admitted length");
    let Err(error) = store.read(&future_uri) else {
        panic!("equal-size wrong-digest content fails");
    };
    assert!(error.to_string().contains("does not match its URI digest"));
    assert!(
        store
            .read(&boundary_uri)
            .expect("a valid read still succeeds")
            == boundary.bytes
    );
    let retry = context_object(b"retry");
    store
        .persist(std::slice::from_ref(&retry))
        .expect("read failures do not close persistence");
    assert_eq!(
        store.usage_snapshot().expect("retry usage reads"),
        RunObjectUsageSnapshot {
            object_bytes: before.object_bytes + u64::try_from(retry.bytes.len()).unwrap(),
            object_count: before.object_count + 1,
        }
    );
}
