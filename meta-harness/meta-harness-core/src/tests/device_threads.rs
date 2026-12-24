use std::collections::HashMap;

use serde_json::{Value, json};

use super::Dir;
use crate::device_threads::{Calls, DeviceThreads, Pairing};

fn phone(since_ms: i64) -> Pairing {
    Pairing {
        client: "phone".to_owned(),
        since_ms,
    }
}

fn threads(dir: &Dir) -> DeviceThreads {
    DeviceThreads::new(dir, "/opt/mh/bin/meta".into())
}

fn kept(dir: &Dir) -> Value {
    let text = std::fs::read(dir.join("device-threads.json")).unwrap();
    serde_json::from_slice(&text).unwrap()
}

fn tie(threads: &DeviceThreads, thread: &str, device: Option<Pairing>, exists: bool) -> bool {
    threads.reserve(thread).unwrap().tie(device, exists).is_ok()
}

fn start(threads: &DeviceThreads, thread: &str, device: Pairing) {
    assert!(tie(threads, thread, Some(device), false), "{thread}");
}

fn departed(thread: &str, handoff: &str) -> HashMap<String, String> {
    [(thread.to_owned(), handoff.to_owned())].into()
}

#[test]
fn a_thread_stays_with_the_device_that_started_it_and_liq_reads_it_from_the_file() {
    let dir = Dir::new();
    let threads = threads(&dir);
    assert_eq!(threads.calls("plain"), Ok(Some(Calls::Here)));
    assert!(tie(&threads, "plain", None, true));
    assert!(!dir.join("device-threads.json").exists());

    start(&threads, "thread", phone(1));
    for exists in [false, true] {
        assert!(tie(&threads, "thread", Some(phone(1)), exists), "again");
        let laptop = Pairing {
            client: "laptop".to_owned(),
            since_ms: 1,
        };
        for other in [Some(phone(2)), Some(laptop), None] {
            assert!(!tie(&threads, "thread", other, exists));
        }
    }
    assert_eq!(threads.calls("plain"), Ok(None));
    assert_eq!(
        threads.settle("plain", Calls::Here),
        Ok(Calls::Here),
        "nothing leads to a device"
    );
    let device = json!({"device": {"client": "phone", "since_ms": 1}});
    let known = kept(&dir);
    assert_eq!(known["meta"], "/opt/mh/bin/meta");
    assert_eq!(known["threads"], json!({"thread": device, "plain": "here"}));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let file = dir.join("device-threads.json");
        assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    }

    let updated = DeviceThreads::new(&dir, "/new/meta".into());
    updated.renew().unwrap();
    assert_eq!(kept(&dir)["meta"], "/new/meta");
    assert_eq!(updated.calls("thread"), Ok(Some(Calls::Device(phone(1)))));
}

#[test]
fn a_device_ties_only_a_thread_that_nobody_knows_yet() {
    let dir = Dir::new();
    let threads = threads(&dir);
    start(&threads, "phones", phone(1));
    threads.settle("known", Calls::Here).unwrap();
    threads.settle("refused", Calls::Refused).unwrap();
    threads.free("arrived").unwrap();
    for thread in ["known", "refused", "arrived"] {
        for exists in [false, true] {
            let tied = tie(&threads, thread, Some(phone(1)), exists);
            assert!(!tied, "{thread}");
        }
        assert!(tie(&threads, thread, None, true), "{thread} starts here");
    }
    assert!(!tie(&threads, "exists", Some(phone(1)), true));
    assert_eq!(threads.calls("exists"), Ok(None));

    let here = threads.reserve("new").unwrap();
    assert!(threads.reserve("new").is_err(), "one start at a time");
    drop(here);
    start(&threads, "new", phone(1));
}

#[test]
fn a_start_that_never_ran_leaves_what_others_decided_meanwhile() {
    let dir = Dir::new();
    let threads = threads(&dir);
    start(&threads, "phones", phone(1));
    for (thread, left) in [("phones", Some(Calls::Device(phone(1)))), ("new", None)] {
        let mut starting = threads.reserve(thread).unwrap();
        starting.tie(Some(phone(1)), thread == "phones").unwrap();
        starting.undo().unwrap();
        drop(starting);
        assert_eq!(threads.calls(thread), Ok(left), "{thread}");
    }
    let mut starting = threads.reserve("leaves").unwrap();
    starting.tie(Some(phone(1)), false).unwrap();
    threads.untold(&departed("leaves", "move")).unwrap();
    starting.undo().unwrap();
    assert_eq!(threads.calls("leaves"), Ok(Some(Calls::Refused)));
}

#[test]
fn a_thread_that_left_is_told_to_be_free_once_and_never_when_a_device_started_it() {
    let dir = Dir::new();
    let threads = threads(&dir);
    start(&threads, "phones", phone(1));
    threads.settle("plain", Calls::Here).unwrap();
    let mut left = departed("plain", "first");
    left.extend(departed("phones", "other"));
    for _ in 0..2 {
        let untold = threads.untold(&left).unwrap();
        assert_eq!(untold, ["plain".to_owned()].into());
    }
    assert_eq!(threads.calls("phones"), Ok(Some(Calls::Refused)));
    threads.told("plain", "first").unwrap();
    assert!(threads.untold(&left).unwrap().is_empty());
    assert_eq!(threads.calls("plain"), Ok(Some(Calls::Here)));
    let again = threads.untold(&departed("plain", "second")).unwrap();
    assert_eq!(again, ["plain".to_owned()].into(), "a later move");
    assert_eq!(
        kept(&dir)["told"],
        json!({}),
        "only moves that last are kept"
    );
}

#[test]
fn on_a_linked_host_an_unknown_thread_never_counts_as_its_own() {
    let dir = Dir::new();
    let threads = threads(&dir);
    threads.told("plain", "move").unwrap();
    assert_eq!(threads.calls("arrived"), Ok(Some(Calls::Here)));
    threads.linked().unwrap();
    assert_eq!(kept(&dir)["linked"], true);
    assert_eq!(threads.calls("arrived"), Ok(None));
    threads.free("arrived").unwrap();
    threads.settle("arrived", Calls::Refused).unwrap();
    assert_eq!(threads.calls("arrived"), Ok(Some(Calls::Freed)));
    start(&threads, "phones", phone(1));
    threads.settle("refused", Calls::Refused).unwrap();
    for thread in ["phones", "refused"] {
        let before = threads.calls(thread);
        threads.free(thread).unwrap();
        assert_eq!(threads.calls(thread), before, "{thread}");
    }
}

#[test]
fn only_a_fork_by_the_same_device_stays_with_it() {
    let dir = Dir::new();
    let threads = threads(&dir);
    start(&threads, "thread", phone(1));
    threads.branch("thread", "mine", Some(phone(1))).unwrap();
    threads.branch("thread", "local", None).unwrap();
    threads.branch("thread", "again", Some(phone(2))).unwrap();
    threads.branch("plain", "other", Some(phone(1))).unwrap();
    assert_eq!(threads.calls("mine"), Ok(Some(Calls::Device(phone(1)))));
    for fork in ["local", "again", "other"] {
        assert_eq!(threads.calls(fork), Ok(None), "{fork}");
    }
}

#[test]
fn what_cannot_be_read_never_counts_as_a_thread_of_this_host() {
    let dir = Dir::new();
    let threads = threads(&dir);
    start(&threads, "thread", phone(1));
    let file = dir.join("device-threads.json");
    let mut full = kept(&dir);
    for at in 0..1000 {
        full["threads"][format!("plain-{at}")] = json!("here");
    }
    full["threads"]["arrived"] = json!("freed");
    std::fs::write(&file, full.to_string()).unwrap();
    threads.settle("plain", Calls::Here).unwrap();
    let listed = kept(&dir)["threads"].as_object().unwrap().len();
    assert_eq!(listed, 3, "the noted threads of this host are bounded");
    assert_eq!(threads.calls("arrived"), Ok(Some(Calls::Freed)));
    assert_eq!(threads.calls("thread"), Ok(Some(Calls::Device(phone(1)))));

    std::fs::write(&file, "{").unwrap();
    assert!(threads.calls("plain").is_err());
    assert!(threads.settle("plain", Calls::Here).is_err());
    assert!(!tie(&threads, "thread", Some(phone(1)), true));
    assert!(tie(&threads, "own", None, false), "own threads still start");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{");
}
