use super::super::helpers::empty_workspace;
use super::support::{
    assert_no_credential_staging_files, credential, resolve, };
use crate::runtime::{
    credential_store::{
        CREDENTIAL_LOCK_DEADLINE, CredentialStore, },
    fs_guards::{
        set_directory_sync_error_for_path_for_test, start_directory_sync_trace_for_test,
        take_directory_sync_trace_for_test,
    },
    types::RuntimeError,
};
use std::{
    cell::Cell,
    fs, io,
    os::unix::fs::MetadataExt as _,
    time::Duration,
};

#[test]
fn published_credential_finalization_is_retried_by_a_locked_refresh_that_writes_nothing() {
    let workspace = empty_workspace("credential-published-locked-retry");
    let parent = workspace.join("private");
    let path = parent.join("credentials.json");
    let store = CredentialStore::at(path.clone());
    store
        .replace(&credential(300_000))
        .expect("near-expiry credential stores");
    let replacement = credential(200_000);
    let refreshes = Cell::new(0usize);
    resolve(&store, |_| {
        refreshes.set(refreshes.get() + 1);
        set_directory_sync_error_for_path_for_test(&parent, io::ErrorKind::Other);
        Ok(replacement.clone())
    })
    .expect_err("published finalization failure is reported");
    let published_identity = fs::metadata(&path).expect("replacement is published").ino();

    start_directory_sync_trace_for_test();
    let error = resolve(&store, |_| {
        refreshes.set(refreshes.get() + 1);
        Err(RuntimeError::Protocol("refresh is unavailable".to_owned()))
    })
    .expect_err("the failed refresh is reported");
    let trace = take_directory_sync_trace_for_test();

    assert!(matches!(error, RuntimeError::Protocol(_)));
    assert_eq!(refreshes.get(), 2, "the locked resolve reached its refresh");
    assert!(
        trace.iter().any(|synced| synced == &parent),
        "the locked resolve did not retry the parent finalization: {trace:?}"
    );
    assert_eq!(
        fs::metadata(&path).expect("replacement remains").ino(),
        published_identity,
        "a refresh that fails must not write a new replacement"
    );
    assert_eq!(
        store.read().expect("published replacement reads"),
        Some(replacement)
    );
}

#[test]
fn failed_credential_refresh_removes_its_atomic_staging_file() {
    let workspace = empty_workspace("credential-store-staging-cleanup");
    let parent = workspace.join("private");
    let path = parent.join("credentials.json");
    let store = CredentialStore::at(path.clone());
    store
        .replace(&credential(300_000))
        .expect("near-expiry credential stores");

    let result = resolve(&store, |_| {
        fs::remove_file(&path).expect("credential file removes for conflict fixture");
        fs::create_dir(&path).expect("conflicting destination directory creates");
        Ok(credential(900_000))
    });

    assert!(result.is_err());
    assert_no_credential_staging_files(&parent);
}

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
