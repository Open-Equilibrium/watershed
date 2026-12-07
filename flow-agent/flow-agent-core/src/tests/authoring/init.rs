use super::super::test_support::session_home_path;
use crate::initialize_global_config;
use crate::runtime::authoring::set_init_serialization_observer;
use crate::runtime::types::RuntimeError;
use std::{
    fs,
    path::PathBuf,
    sync::{Arc, Barrier},
    thread,
};

const INIT_MARKER: &str =
    "{\"version\":\"flow-authoring-init-v1\",\"registry_root\":\"registry\"}\n";

fn empty_global_home() -> PathBuf {
    let home = session_home_path();
    if home.exists() {
        fs::remove_dir_all(&home).expect("prior isolated global home removes");
    }
    initialize_global_config(None).expect("private global home initializes for staging");
    fs::remove_file(home.join("config.yaml")).expect("staged config removes");
    fs::remove_dir_all(home.join("registry")).expect("staged registry removes");
    home
}

#[test]
fn concurrent_authoring_init_cannot_publish_a_stale_transaction() {
    let workspace = empty_global_home();
    let preflight_reached = Arc::new(Barrier::new(2));
    let resume_competing_init = Arc::new(Barrier::new(2));
    let competing_preflight_reached = Arc::clone(&preflight_reached);
    let competing_resume = Arc::clone(&resume_competing_init);
    let competing = thread::spawn(move || {
        set_init_serialization_observer(move || {
            competing_preflight_reached.wait();
            competing_resume.wait();
        });
        initialize_global_config(Some("registry-b"))
    });

    preflight_reached.wait();
    initialize_global_config(Some("registry-a")).expect("the serialized initialization completes");
    resume_competing_init.wait();
    let error = competing
        .join()
        .expect("the competing initialization thread does not panic")
        .expect_err("the stale competing initialization is rejected");

    assert_eq!(error.exit_code(), 65);
    assert!(!workspace.join(".flow-init.json").exists());
    assert!(!workspace.join("registry-b").exists());
    assert_eq!(
        fs::read_to_string(workspace.join("config.yaml"))
            .expect("the authoritative config is readable"),
        "registry_root: \"registry-a\"\n"
    );
    let retry = initialize_global_config(Some("registry-a"))
        .expect_err("the committed workspace remains retry-diagnosable");
    assert!(matches!(
        retry,
        RuntimeError::GlobalConfigAlreadyInitialized { .. }
    ));
}

#[test]
fn authoring_init_rejects_conflicting_and_foreign_transactions() {
    for conflict in ["config.yaml", "registry"] {
        let workspace = empty_global_home();
        fs::create_dir(workspace.join(conflict)).expect("conflict is staged");
        let error =
            initialize_global_config(None).expect_err("existing authoring state is never replaced");
        assert_eq!(error.exit_code(), 65);
        assert!(matches!(
            error,
            RuntimeError::GlobalConfigAlreadyInitialized { .. }
        ));
    }

    let workspace = empty_global_home();
    fs::write(workspace.join(".flow-init.json"), "not-json\n")
        .expect("malformed transaction is staged");
    let error = initialize_global_config(None).expect_err("malformed transaction is rejected");
    assert!(
        error.to_string().contains("valid init transaction"),
        "{error}"
    );

    let workspace = empty_global_home();
    fs::write(
        workspace.join(".flow-init.json"),
        "{\"version\":\"flow-authoring-init-v1\",\"registry_root\":\"other\"}\n",
    )
    .expect("foreign transaction is staged");
    let error = initialize_global_config(None).expect_err("foreign transaction is rejected");
    assert!(matches!(
        error,
        RuntimeError::GlobalConfigAlreadyInitialized { .. }
    ));

    let workspace = empty_global_home();
    fs::write(workspace.join(".flow-init.json"), INIT_MARKER)
        .expect("transaction marker is staged");
    fs::write(workspace.join("config.yaml"), "registry_root: other\n")
        .expect("mismatched config is staged");
    let error =
        initialize_global_config(None).expect_err("mismatched recovered config is rejected");
    assert!(error.to_string().contains("does not match"), "{error}");
}

#[test]
fn authoring_init_transaction() {
    let transitions = [
        None,
        Some("registry"),
        Some("registry/tools"),
        Some("registry/instructions"),
        Some("registry/phases"),
        Some("registry/flows"),
        Some("config.yaml"),
    ];

    for transition in transitions {
        let workspace = empty_global_home();
        fs::write(workspace.join(".flow-init.json"), INIT_MARKER)
            .expect("transaction marker is staged");
        if let Some(transition) = transition {
            let path = workspace.join(transition);
            if transition.ends_with("config.yaml") {
                fs::create_dir_all(path.parent().expect("config has a parent"))
                    .expect("config parent is staged");
                fs::write(path, "registry_root: \"registry\"\n").expect("config is staged");
            } else {
                fs::create_dir_all(path).expect("directory transition is staged");
            }
        }

        initialize_global_config(None)
            .expect("an identity-bound partial initialization is recovered");

        assert!(!workspace.join(".flow-init.json").exists());
        assert_eq!(
            fs::read_to_string(workspace.join("config.yaml")).expect("durable config is readable"),
            "registry_root: \"registry\"\n"
        );
        for leaf in ["tools", "instructions", "phases", "flows"] {
            assert!(workspace.join("registry").join(leaf).is_dir());
        }
    }
}
