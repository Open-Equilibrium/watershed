use super::super::helpers::empty_workspace;
use super::super::support::run_isolated_test;
#[cfg(target_os = "macos")]
use super::support::unix_mode;
use super::support::{credential, set_unix_mode};
use crate::runtime::credential_store::CredentialStore;
#[cfg(target_os = "macos")]
use crate::runtime::credential_store::macos_credential_path_has_acl_entries_for_test;
use std::fs;
#[cfg(target_os = "macos")]
use std::path::Path;
#[cfg(target_os = "macos")]
use std::process::Command;

#[cfg(target_os = "macos")]
fn add_macos_acl(path: &Path, entry: &str) {
    let status = Command::new("/bin/chmod")
        .args(["+a", entry])
        .arg(path)
        .status()
        .expect("macOS chmod runs");
    assert!(status.success(), "macOS extended ACL is installed");
}

#[cfg(target_os = "macos")]
#[test]
fn protected_credential_store_rejects_an_extended_acl_on_the_file_or_its_parent() {
    for (leaf, entry, mode) in [
        ("private/credentials.json", "everyone allow read", 0o600),
        ("private", "everyone allow list,search", 0o700),
    ] {
        let workspace = empty_workspace("credential-store-extended-acl");
        let parent = workspace.join("private");
        let path = parent.join("credentials.json");
        let store = CredentialStore::at(path.clone());
        store
            .replace(&credential(900_000))
            .expect("private credential stores");
        let target = workspace.join(leaf);
        add_macos_acl(&target, entry);
        assert_eq!(unix_mode(&target), mode, "{leaf} keeps its mode bits");
        assert!(
            macos_credential_path_has_acl_entries_for_test(&target).expect("ACL reads"),
            "{leaf}"
        );

        assert!(store.read().is_err(), "{leaf}");
        assert!(store.replace(&credential(1_000_000)).is_err(), "{leaf}");
    }
}

#[test]
fn platform_credential_store_rejects_an_untrusted_writable_configuration_ancestor() {
    const CHILD_ENV: &str = "FLOW_AGENT_TEST_UNTRUSTED_CREDENTIAL_ANCESTOR";
    if run_isolated_test(CHILD_ENV) {
        return;
    }

    let workspace = empty_workspace("credential-store-untrusted-ancestor");
    let untrusted = workspace.join("untrusted");
    fs::create_dir(&untrusted).expect("untrusted ancestor creates");
    set_unix_mode(&untrusted, 0o777);
    #[cfg(target_os = "macos")]
    let configuration = {
        unsafe { std::env::set_var("HOME", &untrusted) };
        untrusted.join("Library").join("Application Support")
    };
    #[cfg(not(target_os = "macos"))]
    let configuration = untrusted.join("configuration");
    #[cfg(not(target_os = "macos"))]
    unsafe {
        std::env::set_var("XDG_CONFIG_HOME", &configuration)
    };

    let store = CredentialStore::platform_default().expect("credential path resolves");
    assert!(store.replace(&credential(900_000)).is_err());
    assert!(!configuration.join("flow-agent").exists());
}
