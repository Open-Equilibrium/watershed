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

fn start(threads: &DeviceThreads, thread: &str, device: Pairing) {
    drop(threads.begin(thread, Some(device)).unwrap());
}

#[test]
fn a_thread_stays_with_the_device_that_started_it_and_liq_reads_it_from_the_file() {
    let dir = Dir::new();
    let threads = threads(&dir);
    assert_eq!(threads.calls("plain"), Ok(Some(Calls::Here)));
    assert!(threads.begin("plain", None).unwrap().is_none());
    assert!(!dir.join("device-threads.json").exists());

    start(&threads, "thread", phone(1));
    start(&threads, "thread", phone(1));
    for other in [
        phone(2),
        Pairing {
            client: "laptop".to_owned(),
            since_ms: 1,
        },
    ] {
        assert!(threads.begin("thread", Some(other)).is_err());
    }
    assert_eq!(threads.calls("plain"), Ok(None));
    assert_eq!(
        threads.settle("plain", Calls::Here),
        Ok(Calls::Here),
        "nothing leads to a device"
    );
    threads.refuse("arrived").unwrap();
    start(&threads, "left", phone(1));
    threads.moved("left").unwrap();
    threads.moved("plain").unwrap();
    let device = json!({"device": {"client": "phone", "since_ms": 1}});
    assert_eq!(
        kept(&dir),
        json!({"meta": "/opt/mh/bin/meta", "threads": {
            "thread": device, "plain": "here", "arrived": "refused", "left": "moved"}})
    );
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
fn a_failed_start_leaves_the_earlier_state() {
    let dir = Dir::new();
    let threads = threads(&dir);
    start(&threads, "phones", phone(1));
    threads.settle("known", Calls::Here).unwrap();
    for (thread, earlier) in [
        ("phones", Some(Calls::Device(phone(1)))),
        ("known", Some(Calls::Here)),
        ("new", None),
    ] {
        let starting = threads.begin(thread, Some(phone(1))).unwrap().unwrap();
        let twice = threads.begin(thread, Some(phone(1)));
        assert!(twice.is_err(), "one start at a time");
        starting.undo().unwrap();
        assert_eq!(threads.calls(thread), Ok(earlier), "{thread}");
        start(&threads, thread, phone(1));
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
    std::fs::write(&file, full.to_string()).unwrap();
    threads.settle("plain", Calls::Here).unwrap();
    let listed = kept(&dir)["threads"].as_object().unwrap().len();
    assert_eq!(listed, 2, "the noted threads of this host are bounded");
    assert_eq!(threads.calls("thread"), Ok(Some(Calls::Device(phone(1)))));

    std::fs::write(&file, "{").unwrap();
    assert!(threads.calls("plain").is_err());
    assert!(threads.settle("plain", Calls::Here).is_err());
    assert!(threads.begin("thread", Some(phone(1))).is_err());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{");
}
