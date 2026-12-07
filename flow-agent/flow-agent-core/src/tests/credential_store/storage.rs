use super::super::helpers::empty_workspace;
use super::support::credential;
use crate::runtime::credential_store::{CREDENTIAL_LOCK_DEADLINE, CredentialStore};
use std::{cell::Cell, fs, time::Duration};

#[test]
fn credential_lock_deadline() {
    assert_eq!(CREDENTIAL_LOCK_DEADLINE, Duration::from_secs(5));

    let workspace = empty_workspace("credential-lock-deadline");
    let path = workspace.join("private/credentials.json");
    let store = CredentialStore::at(path.clone());
    let prior = credential(100);
    store.replace(&prior).expect("initial credential");
    let held = store
        .acquire_lock_for_test(|| Duration::ZERO, |_| {})
        .expect("first mutation lock acquires");

    let calls = Cell::new(0usize);
    let result = store.replace_with_clock(
        &credential(200),
        || {
            let call = calls.get();
            calls.set(call + 1);
            match call {
                0 => Duration::ZERO,
                1 => CREDENTIAL_LOCK_DEADLINE - Duration::from_nanos(1),
                _ => CREDENTIAL_LOCK_DEADLINE,
            }
        },
        |_| {},
    );
    assert!(result.is_err());
    assert_eq!(store.read().expect("prior remains"), Some(prior));
    drop(held);

    fs::write(path.with_extension("lock"), b"abandoned").expect("abandoned lock file is staged");
    store
        .acquire_lock_for_test(|| Duration::ZERO, |_| {})
        .expect("a stale lock file does not block authentication");
}
