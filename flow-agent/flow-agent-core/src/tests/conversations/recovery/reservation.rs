use super::super::super::helpers::empty_workspace;
use super::super::recovery_fixtures::{
    unpublished_productive_run_fixture, write_terminal_recovery_fixture,
    write_terminal_recovery_snapshot,
    write_terminal_recovery_snapshot_with_parent_and_prior_event_count,
};
use super::super::{FLOW_HASH, REGISTRY_HASH, create_review_run, entry, write_terminal_run};
use super::review_run_dir;
use crate::runtime::{
    context::ContextHistory,
    conversations::{
        ConversationEntry, ProductiveRecoveryWriter, StatusTransactionCrashPoint,
        append_conversation_entry, conversation_status_page, create_conversation_run,
        create_unpublished_productive_conversation_run, read_conversation_history,
        reclaim_unpublished_productive_run, reserve_conversation_continuation,
        set_status_transaction_crash_point,
    },
    session_authority::set_session_ownership_release_failure_for_test,
};
use std::{fs, path::Path};

fn create_flow_run(workspace: &Path, conversation_id: &str, run_session_id: &str) {
    create_conversation_run(
        workspace,
        conversation_id,
        run_session_id,
        "review-flow",
        REGISTRY_HASH,
        FLOW_HASH,
    )
    .expect("conversation run is created");
}

fn continued_entry(
    workspace: &Path,
    entry_id: &str,
    parent_entry_id: &str,
    run_session_id: &str,
) -> ConversationEntry {
    let mut continued = entry(entry_id, Some(parent_entry_id), run_session_id, 2);
    continued.recovery_snapshot_hash =
        write_terminal_recovery_snapshot_with_parent_and_prior_event_count(
            workspace,
            "review",
            run_session_id,
            Some(parent_entry_id),
            2,
        );
    continued
}

#[test]
fn continuation_reclaims_an_unpublished_run_left_by_an_interrupted_continuation() {
    let workspace = empty_workspace("conversation-continuation-reclaims-unpublished");
    create_flow_run(&workspace, "review", "review");
    write_terminal_run(&workspace, "review", "review");
    write_terminal_recovery_fixture(&workspace, "review", "review", "root");
    set_status_transaction_crash_point(StatusTransactionCrashPoint::RunCreationApplied);
    let crash = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        create_unpublished_productive_conversation_run(
            &workspace,
            "review",
            "review-2",
            "review-flow",
            REGISTRY_HASH,
            FLOW_HASH,
        )
    }));
    assert!(crash.is_err(), "continuation creation is interrupted");

    let reservation = reserve_conversation_continuation(&workspace, "review", None)
        .expect("the next continuation reserves");
    assert_eq!(reservation.run_session_id(), "review-2");
    reservation.release().expect("continuation releases");
    assert_eq!(
        conversation_status_page(&workspace, None)
            .expect("status reads")
            .conversations[0]
            .run_count,
        1
    );
    let mut runs =
        fs::read_dir(crate::tests::helpers::workspace_session_dir(&workspace).join("review/runs"))
            .expect("runs list")
            .map(|entry| entry.expect("run entry").file_name())
            .collect::<Vec<_>>();
    runs.sort();
    assert_eq!(runs, ["review"]);
}

#[test]
fn unpublished_recovery_header_error_reclaims_only_the_preheader_run() {
    let (workspace, run) =
        unpublished_productive_run_fixture("productive-reservation-reclaims-header-error");
    let objects = run.join("objects");
    fs::remove_dir(&objects).expect("objects directory removes for error fixture");
    fs::write(&objects, b"not a directory").expect("error fixture writes");

    assert!(
        ProductiveRecoveryWriter::create(
            &workspace,
            "review",
            "review",
            "review",
            REGISTRY_HASH,
            FLOW_HASH,
            None,
            None,
            0,
            &ContextHistory::default(),
            0,
        )
        .is_err()
    );
    reclaim_unpublished_productive_run(&workspace, "review", "review")
        .expect("preheader recovery error is reclaimed");
    assert!(!review_run_dir(&workspace, "review").exists());
}

#[test]
fn continuation_reservation_selects_latest_or_explicit_entry_without_erasing_descendants() {
    let workspace = empty_workspace("conversation-continuation-reservation");
    let definition_id = "review-flow";
    for run_id in ["review", "review-2", "review-3"] {
        create_flow_run(&workspace, "review", run_id);
        write_terminal_run(&workspace, "review", run_id);
    }
    let mut root = entry("root", None, "review", 2);
    root.recovery_snapshot_hash = write_terminal_recovery_snapshot(&workspace, "review", "review");
    append_conversation_entry(&workspace, "review", &root).expect("root appends");

    let left = continued_entry(&workspace, "left", "root", "review-2");
    append_conversation_entry(&workspace, "review", &left).expect("left appends");
    let right = continued_entry(&workspace, "right", "root", "review-3");
    append_conversation_entry(&workspace, "review", &right).expect("right appends");

    let latest = reserve_conversation_continuation(&workspace, "review", None)
        .expect("latest entry is reservable");
    assert_eq!(latest.parent_entry_id(), Some("right"));
    assert_eq!(latest.run_session_id(), "review-4");
    assert_eq!(latest.prior_event_count(), 4);
    assert_eq!(
        latest
            .recorded_definition()
            .and_then(|metadata| metadata.flow_definition_id.as_deref()),
        Some(definition_id)
    );
    latest.release().expect("latest reservation releases");

    let branch = reserve_conversation_continuation(&workspace, "review", Some("left"))
        .expect("explicit earlier entry is reservable");
    assert_eq!(branch.parent_entry_id(), Some("left"));
    assert_eq!(branch.prior_event_count(), 4);
    branch.release().expect("branch reservation releases");

    assert_eq!(
        read_conversation_history(&workspace, "review")
            .expect("history remains intact")
            .iter()
            .map(|entry| entry.entry_id.as_str())
            .collect::<Vec<_>>(),
        ["root", "left", "right"]
    );
    set_session_ownership_release_failure_for_test(true);
    let Err(error) = reserve_conversation_continuation(&workspace, "review", Some("missing"))
    else {
        panic!("an unknown branch point must fail before a run is created")
    };
    set_session_ownership_release_failure_for_test(false);
    assert_eq!(error.exit_code(), 65);
    assert!(
        error.to_string().contains("has no entry missing"),
        "{error}"
    );
    assert!(
        error
            .to_string()
            .contains("injected session ownership release failure"),
        "{error}"
    );
    reserve_conversation_continuation(&workspace, "review", None)
        .expect("continuation leases are released after selection failure")
        .release()
        .expect("retry releases");
    assert!(!review_run_dir(&workspace, "review-4").exists());
}

#[test]
fn continuation_without_a_committed_entry_uses_runtime_exit_class() {
    let workspace = empty_workspace("conversation-no-committed-entry");
    create_review_run(&workspace);

    let Err(error) = reserve_conversation_continuation(&workspace, "review", None) else {
        panic!("conversation without a committed entry must not continue")
    };

    assert_eq!(error.exit_code(), 65);
    assert!(
        error.to_string().contains("no committed entry to continue"),
        "{error}"
    );
    assert_eq!(
        fs::read_dir(crate::tests::helpers::workspace_session_dir(&workspace).join("review/runs"))
            .expect("Run inventory reads")
            .count(),
        1
    );
}

#[test]
fn a_conversation_is_absent_settled_or_has_its_newest_run_interrupted() {
    let workspace = empty_workspace("conversation-interrupted-run");
    create_flow_run(&workspace, "review", "review");
    write_terminal_run(&workspace, "review", "review");
    write_terminal_recovery_fixture(&workspace, "review", "review", "root");
    assert_eq!(
        crate::conversation_state(&workspace, "absent").expect("the store reads"),
        crate::ConversationState::Absent
    );
    assert_eq!(
        crate::conversation_flow(&workspace, "absent").expect("the store reads"),
        None
    );
    assert_eq!(
        crate::conversation_flow(&workspace, "review")
            .expect("the definition reads")
            .as_deref(),
        Some("review-flow")
    );
    assert_eq!(
        crate::conversation_state(&workspace, "review").expect("history reads"),
        crate::ConversationState::Settled
    );

    create_flow_run(&workspace, "review", "review-2");

    assert_eq!(
        crate::conversation_state(&workspace, "review").expect("history reads"),
        crate::ConversationState::Interrupted {
            run_session_id: "review-2".to_owned()
        }
    );
}
