use super::super::{
    super::helpers::{empty_workspace, workspace_session_dir},
    super::test_support::TempWorkspace,
    create_review_run, entry,
};
use super::commit_review_event;
use crate::runtime::conversations::{
    StatusTransactionCrashPoint, append_conversation_entry, canonical_json,
    conversation_status_page, set_status_transaction_crash_point,
};
use std::{
    fs,
    path::{Path, PathBuf},
};

const RUN_CREATION_MARKER: &str = ".run-creation-identity-0000000000000001-0000000000000001";

fn conversation_dir(workspace: &Path) -> PathBuf {
    workspace_session_dir(workspace).join("review")
}

fn transaction_path(workspace: &Path) -> PathBuf {
    conversation_dir(workspace).join(".status-transaction.json")
}

fn review_with_committed_event(label: &str) -> TempWorkspace {
    let workspace = empty_workspace(label);
    create_review_run(&workspace);
    commit_review_event(&workspace);
    workspace
}

fn crash_root_append(workspace: &Path, point: StatusTransactionCrashPoint) {
    set_status_transaction_crash_point(point);
    append_conversation_entry(workspace, "review", &entry("root", None, "review-1", 1))
        .expect_err("the crashed append remains pending");
}

fn rewrite_transaction(path: &Path, mutate: impl FnOnce(&mut serde_json::Value)) {
    let mut transaction: serde_json::Value =
        serde_json::from_slice(&fs::read(path).expect("transaction reads"))
            .expect("transaction parses");
    mutate(&mut transaction);
    fs::write(
        path,
        format!(
            "{}\n",
            canonical_json(&transaction).expect("mutated transaction canonicalizes")
        ),
    )
    .expect("mutated transaction writes");
}

fn run_created_mutation(staging_identity: &str, run_identity_marker: &str) -> serde_json::Value {
    serde_json::json!({
        "mutation_type": "run-created",
        "run_session_id": "review-1",
        "staging_name": format!(".run-review-1-{staging_identity}.staged"),
        "staging_identity": staging_identity,
        "run_identity_marker": run_identity_marker,
        "run_log_sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        "unpublished_productive_run": false
    })
}

type StatusTransactionMutation = fn(&mut serde_json::Value);

#[test]
fn conversation_status_rejects_inconsistent_transaction_mutations() {
    let cases: [(&str, StatusTransactionMutation, &str); 12] = [
        (
            "wrong-conversation",
            |transaction| transaction["conversation_id"] = "other".into(),
            "wrong conversation id",
        ),
        (
            "invalid-append-boundary",
            |transaction| transaction["mutation"]["appended_bytes"] = 0.into(),
            "append boundary is invalid",
        ),
        (
            "invalid-append-hash",
            |transaction| transaction["mutation"]["appended_sha256"] = "sha256:ABC".into(),
            "append hash",
        ),
        (
            "inconsistent-history",
            |transaction| transaction["mutation"]["run_session_id"] = "review-1".into(),
            "history transaction is inconsistent",
        ),
        (
            "intent-without-run",
            |transaction| transaction["mutation"]["kind"] = "attempt-intent".into(),
            "intent transaction lacks a Run id",
        ),
        (
            "inconsistent-intent",
            |transaction| {
                transaction["mutation"]["kind"] = "attempt-intent".into();
                transaction["mutation"]["run_session_id"] = "review-1".into();
            },
            "intent transaction is inconsistent",
        ),
        (
            "result-without-run",
            |transaction| transaction["mutation"]["kind"] = "attempt-result".into(),
            "result transaction lacks a Run id",
        ),
        (
            "inconsistent-result",
            |transaction| {
                transaction["mutation"]["kind"] = "attempt-result".into();
                transaction["mutation"]["run_session_id"] = "review-1".into();
            },
            "result transaction is inconsistent",
        ),
        (
            "invalid-run-creation-stage",
            |transaction| {
                transaction["mutation"] =
                    run_created_mutation(&"A".repeat(64), RUN_CREATION_MARKER);
            },
            "run-creation staging identity is invalid",
        ),
        (
            "invalid-run-creation-identity",
            |transaction| {
                transaction["mutation"] =
                    run_created_mutation(&"a".repeat(64), ".run-creation-identity-invalid");
            },
            "identity marker name is invalid",
        ),
        (
            "inconsistent-run-creation",
            |transaction| {
                transaction["mutation"] =
                    run_created_mutation(&"a".repeat(64), RUN_CREATION_MARKER);
            },
            "run-creation transaction is inconsistent",
        ),
        (
            "inconsistent-run-reclamation",
            |transaction| {
                transaction["mutation"] = serde_json::json!({
                    "mutation_type": "run-reclaimed",
                    "run_session_id": "review-1",
                    "run_identity_marker": RUN_CREATION_MARKER
                });
            },
            "run-reclamation transaction is inconsistent",
        ),
    ];

    for (label, mutate, expected) in cases {
        let workspace =
            review_with_committed_event(&format!("conversation-status-mutation-{label}"));
        crash_root_append(&workspace, StatusTransactionCrashPoint::TransactionRecorded);
        rewrite_transaction(&transaction_path(&workspace), |transaction| {
            mutate(transaction)
        });

        let error = conversation_status_page(&workspace, None)
            .expect_err("inconsistent transaction must fail closed");
        assert!(error.to_string().contains(expected), "{label}: {error}");
    }
}

#[test]
fn conversation_status_rejects_a_summary_that_contradicts_its_transaction() {
    let workspace = review_with_committed_event("conversation-status-contradictory-transaction");
    crash_root_append(&workspace, StatusTransactionCrashPoint::TransactionRecorded);
    let summary = conversation_dir(&workspace).join("status.json");
    let contradictory = fs::read_to_string(&summary)
        .expect("summary reads")
        .replace("\"run_count\":1", "\"run_count\":2");
    fs::write(&summary, contradictory).expect("contradictory summary writes");

    let error = conversation_status_page(&workspace, None)
        .expect_err("a contradictory summary must fail closed");
    assert!(
        error
            .to_string()
            .contains("status summary does not match its transaction"),
        "{error}"
    );
}
