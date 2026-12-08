use super::super::super::helpers::empty_workspace;
use super::super::recovery_fixtures::{
    published_productive_recovery_fixture, unpublished_productive_run_fixture,
};
use super::super::{FLOW_HASH, REGISTRY_HASH};
use crate::runtime::{
    conversations::{
        StatusTransactionCrashPoint, canonical_json, create_conversation_run,
        reclaim_productive_run_creation, reclaim_unpublished_productive_run,
        set_conversation_lifecycle_cleanup_observer, set_status_transaction_crash_point,
    },
    fs_guards::set_directory_sync_error_for_path_for_test,
};
use std::{fs, io, path::Path};

fn conversation_dir(workspace: &Path) -> std::path::PathBuf {
    crate::tests::helpers::workspace_session_dir(workspace).join("review")
}

fn directory_has_entry_prefix(path: &Path, prefix: &str) -> bool {
    fs::read_dir(path).expect("directory reads").any(|entry| {
        entry
            .expect("directory entry reads")
            .file_name()
            .to_string_lossy()
            .starts_with(prefix)
    })
}

fn crash_root_construction(workspace: &Path) {
    set_status_transaction_crash_point(StatusTransactionCrashPoint::RunCreationStagePopulated);
    let crash = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        create_conversation_run(
            workspace,
            "review",
            "review",
            "review",
            REGISTRY_HASH,
            FLOW_HASH,
        )
    }));
    assert!(crash.is_err(), "construction stops at the injected crash");
}

#[test]
fn productive_run_creation_reclamation_refuses_foreign_published_state() {
    let (workspace, run, expected) =
        published_productive_recovery_fixture("productive-run-creation-foreign-refusal");
    let line = canonical_json(&expected).expect("recovery header canonicalizes");
    fs::write(run.join("recovery.jsonl"), format!("{line}\n{line}\n"))
        .expect("foreign recovery record appends");

    assert!(
        reclaim_productive_run_creation(&workspace, "review", "review", &expected).is_err(),
        "foreign published state must be refused"
    );
    assert!(run.is_dir());
    assert!(run.join("recovery.jsonl").is_file());
}

#[test]
fn unpublished_reclamation_retains_every_run_it_cannot_prove_unpublished() {
    type Mutation = fn(&Path);
    let cases: [(&str, Mutation, bool); 7] = [
        (
            "published",
            |run| {
                fs::write(run.join("recovery.jsonl"), b"published\n")
                    .expect("published recovery fixture writes");
            },
            true,
        ),
        (
            "marker-absent",
            |run| {
                fs::remove_file(run.join(".unpublished-productive-run"))
                    .expect("unpublished marker removes");
            },
            true,
        ),
        (
            "marker-directory",
            |run| {
                let marker = run.join(".unpublished-productive-run");
                fs::remove_file(&marker).expect("marker file removes");
                fs::create_dir(&marker).expect("malformed marker directory creates");
            },
            false,
        ),
        (
            "committed-events",
            |run| {
                fs::write(run.join("events.jsonl"), b"committed\n")
                    .expect("committed event fixture writes");
            },
            false,
        ),
        (
            "unknown-entry",
            |run| {
                fs::write(run.join("unexpected"), b"").expect("unknown entry writes");
            },
            false,
        ),
        (
            "incomplete",
            |run| {
                fs::remove_file(run.join("session.lock")).expect("required entry removes");
            },
            false,
        ),
        (
            "invalid-object",
            |run| {
                fs::write(run.join("objects/not-a-digest"), b"object")
                    .expect("invalid object fixture writes");
            },
            false,
        ),
    ];

    for (name, mutate, reclaims) in cases {
        let (workspace, run) =
            unpublished_productive_run_fixture(&format!("unpublished-reclamation-{name}"));
        mutate(&run);

        let result = reclaim_unpublished_productive_run(&workspace, "review", "review");

        assert_eq!(result.is_ok(), reclaims, "{name}: {result:?}");
        assert!(run.is_dir(), "{name}: the run is retained");
    }
}

#[test]
fn conversation_lifecycle_retry_survives_crash_during_run_cleanup() {
    let workspace = empty_workspace("conversation-lifecycle-run-cleanup-crash");
    crash_root_construction(&workspace);
    let conversation = conversation_dir(&workspace);
    set_conversation_lifecycle_cleanup_observer(|_| panic!("injected lifecycle cleanup crash"));

    let cleanup_crash = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        reclaim_unpublished_productive_run(&workspace, "review", "review")
    }));
    assert!(
        cleanup_crash.is_err(),
        "cleanup stops after its first Run-file removal"
    );
    let partial_run = fs::read_dir(conversation.join("runs"))
        .expect("partial runs directory reads")
        .next()
        .expect("partial Run remains")
        .expect("partial Run entry reads")
        .path();
    assert!(
        directory_has_entry_prefix(&partial_run, ".run-creation-identity-"),
        "the identity marker remains until all other Run leaves are removed"
    );

    set_directory_sync_error_for_path_for_test(&partial_run, io::ErrorKind::Other);
    let error = reclaim_unpublished_productive_run(&workspace, "review", "review")
        .expect_err("the Run must sync before its identity marker is removed");
    assert!(
        error
            .to_string()
            .contains("directory synchronization failure"),
        "{error}"
    );
    assert!(
        directory_has_entry_prefix(&partial_run, ".run-creation-identity-"),
        "failed Run durability must retain recovery authority"
    );

    reclaim_unpublished_productive_run(&workspace, "review", "review")
        .expect("retry finishes the marker-bound cleanup prefix");

    assert!(!conversation.exists());
}
