use super::super::{
    super::helpers::{empty_workspace, workspace_session_dir},
    super::test_support::TempWorkspace,
    REQUEST_HASH, create_review_run, entry,
};
use super::commit_review_event;
use crate::runtime::{
    conversations::{
        StatusTransactionCrashPoint, append_conversation_entry, append_run_attempt_intent,
        canonical_json, conversation_status_page,
        set_conversation_file_sync_error_for_path_for_test, set_status_transaction_crash_point,
    },
    run_attempts::{RunAttemptIntent, RunAttemptKind},
};
use std::{
    fs,
    fs::OpenOptions,
    io,
    io::Write,
    path::{Path, PathBuf},
};

const RUN_CREATION_MARKER: &str = ".run-creation-identity-0000000000000001-0000000000000001";

fn conversation_dir(workspace: &Path) -> PathBuf {
    workspace_session_dir(workspace).join("review")
}

fn transaction_path(workspace: &Path) -> PathBuf {
    conversation_dir(workspace).join(".status-transaction.json")
}

fn history_path(workspace: &Path) -> PathBuf {
    conversation_dir(workspace).join("history.jsonl")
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
fn conversation_status_recovery_rejects_a_forged_applied_transaction() {
    type Setup = fn(&Path);
    let cases: [(&str, Setup, StatusTransactionMutation, &str); 2] = [
        (
            "latest-entry",
            |workspace| {
                create_review_run(workspace);
                commit_review_event(workspace);
                crash_root_append(
                    workspace,
                    StatusTransactionCrashPoint::CanonicalMutationApplied,
                );
            },
            |value| value["after"]["latest_entry_id"] = "forged-root".into(),
            "history entry does not match its status summary",
        ),
        (
            "relabelled-attempt",
            |workspace| {
                create_review_run(workspace);
                append_run_attempt_intent(
                    workspace,
                    "review",
                    "review-1",
                    &provider_intent("provider-001"),
                )
                .expect("the first intent is durable");
                set_status_transaction_crash_point(
                    StatusTransactionCrashPoint::CanonicalMutationApplied,
                );
                append_run_attempt_intent(
                    workspace,
                    "review",
                    "review-1",
                    &provider_intent("provider-002"),
                )
                .expect_err("the crash point leaves the second intent's transaction recorded");
            },
            |value| {
                value["mutation"]["kind"] = "attempt-result".into();
                value["after"]["uncertain_attempts"] = 0.into();
            },
            "does not match its transaction kind",
        ),
    ];

    for (label, setup, mutate, expected) in cases {
        let workspace = empty_workspace(&format!("conversation-status-forged-{label}"));
        setup(&workspace);
        let transaction = transaction_path(&workspace);
        let summary_path = conversation_dir(&workspace).join("status.json");
        let prior_summary = fs::read(&summary_path).expect("prior summary reads");
        rewrite_transaction(&transaction, mutate);

        let error = conversation_status_page(&workspace, None)
            .expect_err("recovery rejects a forged applied transaction");

        assert!(error.to_string().contains(expected), "{label}: {error}");
        assert_eq!(
            fs::read(&summary_path).expect("prior summary remains readable"),
            prior_summary,
            "{label}"
        );
        assert!(
            transaction.is_file(),
            "{label}: the inconsistent transaction remains for diagnosis"
        );
    }
}

fn provider_intent(attempt_id: &str) -> RunAttemptIntent {
    RunAttemptIntent {
        attempt_id: attempt_id.to_owned(),
        attempt_kind: RunAttemptKind::Provider,
        expected_enforcement: None,
        request_hash: REQUEST_HASH.to_owned(),
        tool_id: None,
        timestamp: "2026-07-30T12:00:00Z".to_owned(),
    }
}

#[test]
fn conversation_status_recovery_resyncs_an_applied_append_before_promotion() {
    let workspace = review_with_committed_event("conversation-status-applied-append-sync");
    crash_root_append(
        &workspace,
        StatusTransactionCrashPoint::CanonicalMutationApplied,
    );

    let conversation = conversation_dir(&workspace);
    let target = conversation.join("history.jsonl");
    let transaction = transaction_path(&workspace);
    let summary = conversation.join("status.json");
    let transaction_before = fs::read(&transaction).expect("pending transaction reads");
    let summary_before = fs::read(&summary).expect("pending summary reads");
    set_conversation_file_sync_error_for_path_for_test(&target, io::ErrorKind::Other);

    conversation_status_page(&workspace, None)
        .expect_err("an applied append must be re-synchronized before promotion");
    assert_eq!(
        fs::read(&transaction).expect("pending transaction remains readable"),
        transaction_before
    );
    assert_eq!(
        fs::read(&summary).expect("pending summary remains readable"),
        summary_before
    );

    let page = conversation_status_page(&workspace, None)
        .expect("retry re-synchronizes and promotes the applied append");
    assert_eq!(
        page.conversations[0].latest_entry_id.as_deref(),
        Some("root")
    );
    assert!(!transaction.exists(), "the durable transaction is cleared");
}

fn record_history_append_then_crash(workspace: &Path, point: StatusTransactionCrashPoint) -> u64 {
    create_review_run(workspace);
    commit_review_event(workspace);
    append_conversation_entry(workspace, "review", &entry("prior", None, "review-1", 1))
        .expect("the prior history entry commits");
    let prior_len = fs::metadata(history_path(workspace))
        .expect("history reads")
        .len();
    set_status_transaction_crash_point(point);
    append_conversation_entry(
        workspace,
        "review",
        &entry("root", Some("prior"), "review-1", 1),
    )
    .expect_err("the transaction remains after the crash point");
    prior_len
}

#[test]
fn conversation_status_rolls_back_a_torn_named_transaction_append() {
    let workspace = review_with_committed_event("conversation-status-torn-append");
    crash_root_append(&workspace, StatusTransactionCrashPoint::TransactionRecorded);
    let prior_len = fs::metadata(history_path(&workspace))
        .expect("history reads")
        .len();
    OpenOptions::new()
        .append(true)
        .open(history_path(&workspace))
        .expect("history opens")
        .write_all(b"{")
        .expect("torn append writes");

    conversation_status_page(&workspace, None).expect("a torn append rolls back");

    assert_eq!(
        fs::metadata(history_path(&workspace))
            .expect("history reads")
            .len(),
        prior_len,
        "the torn bytes are truncated to the recorded prior length"
    );
    assert!(
        !transaction_path(&workspace).exists(),
        "the rolled-back transaction is cleared"
    );
}

#[test]
fn conversation_status_refuses_a_target_longer_than_its_recorded_append() {
    let workspace = empty_workspace("conversation-status-foreign-tail");
    record_history_append_then_crash(&workspace, StatusTransactionCrashPoint::TransactionRecorded);
    let foreign = vec![b'x'; 64 * 1024];
    OpenOptions::new()
        .append(true)
        .open(history_path(&workspace))
        .expect("history opens")
        .write_all(&foreign)
        .expect("foreign tail writes");
    let len = fs::metadata(history_path(&workspace))
        .expect("history reads")
        .len();

    let error = conversation_status_page(&workspace, None)
        .expect_err("a target longer than its recorded append is foreign");

    assert!(
        error.to_string().contains("torn or foreign append"),
        "{error}"
    );
    assert_eq!(
        fs::metadata(history_path(&workspace))
            .expect("history reads")
            .len(),
        len,
        "refused bytes are left in place for diagnosis"
    );
    assert!(transaction_path(&workspace).is_file());
}
