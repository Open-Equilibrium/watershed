use super::super::super::helpers::{empty_workspace, workspace_session_dir};
use super::super::{FLOW_HASH, REGISTRY_HASH, create_review_run};
use crate::runtime::{
    conversations::{
        StatusTransactionCrashPoint, conversation_status_page, create_conversation_run,
        create_unpublished_productive_conversation_run, reclaim_unpublished_productive_run,
        set_status_transaction_crash_point,
    },
    fs_guards::{
        start_directory_sync_trace_for_test, take_directory_sync_trace_for_test, test_path_key,
    },
};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn transaction_path(workspace: &Path) -> PathBuf {
    workspace_session_dir(workspace).join("review/.status-transaction.json")
}

fn run_dir(workspace: &Path, run_id: &str) -> PathBuf {
    workspace_session_dir(workspace)
        .join("review/runs")
        .join(run_id)
}

fn assert_run_creation_crashes(workspace: &Path, run_id: &str, point: StatusTransactionCrashPoint) {
    set_status_transaction_crash_point(point);
    let crash = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        create_conversation_run(
            workspace,
            "review",
            run_id,
            "review-flow",
            REGISTRY_HASH,
            FLOW_HASH,
        )
    }));
    assert!(crash.is_err(), "{point:?}");
}

fn assert_run_reclamation_crashes(workspace: &Path, point: StatusTransactionCrashPoint) {
    set_status_transaction_crash_point(point);
    let crash = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        reclaim_unpublished_productive_run(workspace, "review", "review-2")
    }));
    assert!(crash.is_err(), "{point:?}");
}

fn create_reclaimable_review_run(workspace: &Path) {
    create_review_run(workspace);
    create_unpublished_productive_conversation_run(
        workspace,
        "review",
        "review-2",
        "review-flow",
        REGISTRY_HASH,
        FLOW_HASH,
    )
    .expect("unpublished Run is created");
}

fn assert_runs_synced_before_transaction_clear(workspace: &Path, label: &str) {
    let trace = take_directory_sync_trace_for_test();
    let conversation = test_path_key(&workspace_session_dir(workspace).join("review"));
    let runs = test_path_key(&workspace_session_dir(workspace).join("review/runs"));
    let runs_sync = trace
        .iter()
        .position(|path| path == &runs)
        .unwrap_or_else(|| panic!("{label}: missing runs sync: {trace:?}"));
    let transaction_clear = trace
        .iter()
        .position(|path| path == &conversation)
        .unwrap_or_else(|| panic!("{label}: missing transaction clear: {trace:?}"));
    assert!(runs_sync < transaction_clear, "{label}: {trace:?}");
}

#[test]
fn conversation_status_recovers_run_creation_before_and_after_publication() {
    for continuation in [false, true] {
        for (point, published) in [
            (StatusTransactionCrashPoint::RunCreationRecorded, false),
            (StatusTransactionCrashPoint::RunCreationStageCreated, false),
            (
                StatusTransactionCrashPoint::RunCreationStagePopulated,
                false,
            ),
            (StatusTransactionCrashPoint::RunCreationPublished, true),
            (StatusTransactionCrashPoint::RunCreationApplied, true),
        ] {
            let workspace = empty_workspace(&format!(
                "conversation-run-create-crash-{continuation}-{point:?}"
            ));
            if continuation {
                create_review_run(&workspace);
            }
            assert_run_creation_crashes(
                &workspace,
                if continuation { "review-2" } else { "review-1" },
                point,
            );

            start_directory_sync_trace_for_test();
            for _ in 0..2 {
                let page = conversation_status_page(&workspace, None)
                    .expect("run-creation status transaction recovers idempotently");
                let prior_runs = usize::from(continuation);
                assert_eq!(
                    page.conversations[0].run_count,
                    prior_runs + usize::from(published),
                    "{continuation} {point:?}"
                );
            }
            assert_runs_synced_before_transaction_clear(
                &workspace,
                &format!("{continuation} {point:?}"),
            );
            assert!(
                !transaction_path(&workspace).exists(),
                "{continuation} {point:?}"
            );
        }
    }
}

#[test]
fn conversation_status_rejects_a_published_run_with_a_broken_identity_or_definition() {
    type Corruption = fn(&Path);
    let cases: [(&str, Corruption, &str); 3] = [
        (
            "missing-identity-marker",
            |run| {
                let marker = fs::read_dir(run)
                    .expect("published Run reads")
                    .map(|entry| entry.expect("published Run entry reads"))
                    .find(|entry| {
                        entry
                            .file_name()
                            .to_string_lossy()
                            .starts_with(".run-creation-identity-")
                    })
                    .expect("published Run retains its identity marker")
                    .path();
                fs::remove_file(&marker).expect("identity marker is removed for the fixture");
            },
            "identity marker",
        ),
        (
            "foreign-definition",
            |run| {
                fs::write(run.join("run-log.jsonl"), b"foreign definition bytes\n")
                    .expect("foreign definition writes");
            },
            "definition differs from its transaction",
        ),
        (
            "empty-definition",
            |run| {
                fs::write(run.join("run-log.jsonl"), b"").expect("published definition is emptied");
            },
            "definition is incomplete",
        ),
    ];

    for (name, corrupt, expected) in cases {
        let workspace = empty_workspace(&format!("conversation-run-create-published-{name}"));
        assert_run_creation_crashes(
            &workspace,
            "review-1",
            StatusTransactionCrashPoint::RunCreationPublished,
        );
        corrupt(&run_dir(&workspace, "review-1"));

        let error = conversation_status_page(&workspace, None)
            .expect_err("a published Run must fail closed");
        assert!(error.to_string().contains(expected), "{name}: {error}");
        assert!(
            transaction_path(&workspace).is_file(),
            "{name}: unresolved transaction must remain"
        );
    }
}

#[test]
fn conversation_status_recovers_run_reclamation_before_and_after_removal() {
    for point in [
        StatusTransactionCrashPoint::RunReclamationRecorded,
        StatusTransactionCrashPoint::RunReclamationApplied,
    ] {
        let workspace = empty_workspace(&format!("conversation-run-reclaim-crash-{point:?}"));
        create_reclaimable_review_run(&workspace);
        assert_run_reclamation_crashes(&workspace, point);

        start_directory_sync_trace_for_test();
        let page = conversation_status_page(&workspace, None)
            .expect("run-reclamation status transaction recovers");
        assert_eq!(page.conversations[0].run_count, 1, "{point:?}");
        assert_runs_synced_before_transaction_clear(&workspace, &format!("{point:?}"));
        assert!(!transaction_path(&workspace).exists(), "{point:?}");
    }
}
