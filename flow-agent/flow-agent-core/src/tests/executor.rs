use crate::runtime::executor::ExecutorConfigStore;
use std::fs;
use std::{env, os::unix::fs::PermissionsExt as _};

fn private_workspace(label: &str) -> crate::tests::test_support::TempWorkspace {
    let root = crate::tests::helpers::empty_workspace(label);
    fs::set_permissions(&root, fs::Permissions::from_mode(0o700))
        .expect("synthetic workspace is private");
    root
}

mod conformance;
mod probe_lifecycle;

#[test]
fn protected_executor_override_has_private_directory_file_and_lock_modes() {
    let root = private_workspace("executor-config-private");
    let parent = root.join("flow-agent");
    let config = parent.join("executor.json");
    let lock = parent.join(".executor.lock");
    let store = ExecutorConfigStore::at(config.clone());
    let executable = env::current_exe().expect("test executable has an absolute path");

    store
        .configure(&executable)
        .expect("protected override is stored");

    for (path, expected) in [(&parent, 0o700), (&config, 0o600), (&lock, 0o600)] {
        let mode = fs::metadata(path)
            .expect("protected object has metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, expected, "{}", path.display());
    }

    fs::set_permissions(&config, fs::Permissions::from_mode(0o644))
        .expect("test weakens the configuration mode");
    assert!(
        store.read().is_err(),
        "a non-private override must fail closed"
    );
}

#[test]
fn executor_override_rejects_a_hard_linked_configuration_file() {
    let root = private_workspace("executor-config-hardlink");
    let target = root.join("target.json");
    let config = root.join("executor.json");
    fs::write(&target, b"{}\n").expect("target is staged");
    fs::set_permissions(&target, fs::Permissions::from_mode(0o600))
        .expect("hardlink target is otherwise private");
    fs::hard_link(&target, &config).expect("hard link is staged");
    let store = ExecutorConfigStore::at(config);

    let error = store
        .read()
        .expect_err("hard-linked configuration is rejected");

    assert!(error.to_string().contains("unsafe"), "{error}");
}
