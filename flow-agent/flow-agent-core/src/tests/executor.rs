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
fn executor_override_rejects_unsafe_file_and_parent_objects_without_replacing_them() {
    let root = private_workspace("executor-config-unsafe-objects");
    let executable = env::current_exe().expect("test executable has an absolute path");

    let file_parent = root.join("file-parent");
    fs::write(&file_parent, b"retain parent").expect("unsafe parent is staged");
    let error = ExecutorConfigStore::at(file_parent.join("executor.json"))
        .configure(&executable)
        .expect_err("non-directory parent is rejected");
    assert!(error.to_string().contains("parent is unsafe"), "{error}");
    assert_eq!(
        fs::read(&file_parent).expect("unsafe parent remains readable"),
        b"retain parent"
    );

    let directory_target = root.join("directory-target");
    fs::create_dir(&directory_target).expect("unsafe target is staged");
    let error = ExecutorConfigStore::at(directory_target.clone())
        .configure(&executable)
        .expect_err("directory target is rejected");
    assert!(error.to_string().contains("configuration is unsafe"));
    assert!(directory_target.is_dir());

    let error = ExecutorConfigStore::at(directory_target.clone())
        .configure_default()
        .expect_err("unsafe target is not removed by reset");
    assert!(
        error.to_string().contains("configuration is unsafe"),
        "{error}"
    );
    assert!(directory_target.is_dir());
}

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
fn executor_override_rejects_a_linked_configuration_file() {
    use std::os::unix::fs::symlink;

    let root = private_workspace("executor-config-symlink");
    let target = root.join("target.json");
    let config = root.join("executor.json");
    fs::write(&target, b"{}").expect("target is staged");
    fs::set_permissions(&target, fs::Permissions::from_mode(0o600))
        .expect("link target is otherwise private");
    symlink(&target, &config).expect("link is staged");
    let store = ExecutorConfigStore::at(config);

    let error = store.read().expect_err("linked configuration is rejected");

    assert!(error.to_string().contains("unsafe"), "{error}");
    let executable = env::current_exe().expect("test executable has an absolute path");
    let error = store
        .configure(&executable)
        .expect_err("linked configuration is not replaced");
    assert!(error.to_string().contains("unsafe"), "{error}");
    assert_eq!(fs::read(&target).expect("link target remains"), b"{}");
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
