use super::super::helpers::empty_workspace;
use super::support::{credential, endpoint_credential, resolve, set_unix_mode};
use crate::runtime::credential_store::CredentialStore;
use crate::tests::test_support::TempWorkspace;
use std::{fs, path::PathBuf, time::Duration};

#[test]
fn credential_store_keeps_each_provider_slot_through_every_write() {
    let workspace = empty_workspace("credential-store-provider-slots");
    let store = CredentialStore::at(workspace.join("private/credentials.json"));
    let subscription = credential(300_000);
    let endpoint = endpoint_credential("https://models.example.test/v1", "sk-slot-fixture");
    store
        .replace(&subscription)
        .expect("subscription credential stores");
    store
        .replace_endpoint_with_clock(&endpoint, || Duration::ZERO, |_| {})
        .expect("endpoint credential stores beside it");
    assert_eq!(
        store.read().expect("subscription reads"),
        Some(subscription)
    );
    assert_eq!(
        store.read_endpoint().expect("endpoint reads"),
        Some(endpoint.clone())
    );

    resolve(&store, |_| Ok(credential(900_000))).expect("subscription refreshes");
    assert_eq!(
        store.read_endpoint().expect("refresh keeps the endpoint"),
        Some(endpoint.clone())
    );

    assert!(store.logout().expect("subscription logs out"));
    assert_eq!(store.read().expect("subscription is gone"), None);
    assert_eq!(
        store
            .read_endpoint()
            .expect("subscription logout keeps the endpoint"),
        Some(endpoint)
    );

    assert!(
        store
            .logout_endpoint_with_clock(|| Duration::ZERO, |_| {})
            .expect("endpoint logs out")
    );
    assert_eq!(store.read_endpoint().expect("endpoint is gone"), None);
}

const RECORD_WITHOUT_ROUTING: &[u8] =
    br#"{"openai-codex":{"type":"oauth","access":"a","refresh":"r","expires":1,"accountId":"x"}}"#;

fn store_with_undecodable_record(name: &str) -> (TempWorkspace, CredentialStore, PathBuf) {
    let workspace = empty_workspace(name);
    let path = workspace.join("private/credentials.json");
    let store = CredentialStore::at(path.clone());
    store.logout().expect("private empty document initializes");
    fs::write(&path, RECORD_WITHOUT_ROUTING).expect("undecodable record writes");
    assert!(store.read().is_err());
    (workspace, store, path)
}

#[test]
fn reauthentication_and_logout_replace_an_undecodable_record() {
    let (_workspace, store, _) = store_with_undecodable_record("credential-undecodable-replace");
    let replacement = credential(900_000);
    store
        .replace(&replacement)
        .expect("login replaces an undecodable record");
    assert_eq!(store.read().expect("replacement reads"), Some(replacement));

    let (_workspace, store, _) = store_with_undecodable_record("credential-undecodable-logout");
    assert!(
        store
            .logout()
            .expect("logout removes an undecodable record")
    );
    assert_eq!(store.read().expect("logged-out store reads"), None);
}

#[test]
fn credential_mutation_fails_closed_for_an_unsafe_document() {
    use std::os::unix::fs::symlink;

    let (_workspace, store, path) = store_with_undecodable_record("credential-unsafe-mode");
    set_unix_mode(&path, 0o644);
    assert!(store.replace(&credential(900_000)).is_err());
    assert!(store.logout().is_err());
    assert_eq!(
        fs::read(&path).expect("unsafe document remains"),
        RECORD_WITHOUT_ROUTING
    );
    store
        .acquire_lock_for_test(|| Duration::ZERO, |_| {})
        .expect("failed mutations release the credential lock");

    let (_workspace, store, path) = store_with_undecodable_record("credential-unsafe-symlink");
    let target = path.with_file_name("target.json");
    fs::rename(&path, &target).expect("symlink target moves");
    symlink(&target, &path).expect("credential symlink creates");
    assert!(store.replace(&credential(900_000)).is_err());
    assert!(store.logout().is_err());
    assert_eq!(
        fs::read(&target).expect("symlink target remains"),
        RECORD_WITHOUT_ROUTING
    );
    assert!(
        fs::symlink_metadata(&path)
            .expect("credential symlink remains")
            .file_type()
            .is_symlink()
    );
}
