use super::super::super::helpers::empty_workspace;
use super::super::recovery_fixtures::{
    published_productive_recovery_fixture, write_terminal_recovery_fixture,
    write_terminal_recovery_snapshot, write_terminal_recovery_snapshot_with_parent,
    write_terminal_recovery_snapshot_with_parent_and_prior_event_count,
};
use super::super::{FLOW_HASH, REGISTRY_HASH, entry, write_terminal_run};
use super::review_run_dir;
use crate::runtime::{
    conversations::{
        ConversationEntry, append_conversation_entry, append_productive_run_checkpoint,
        create_conversation_run, create_unpublished_productive_conversation_run,
        read_conversation_history, reserve_conversation_continuation,
        reserve_conversation_run_recovery,
    },
    session_authority::set_session_ownership_release_failure_for_test,
    types::RuntimeError,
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

fn append_checkpoint(
    workspace: &Path,
    run_session_id: &str,
    parent: Option<&ConversationEntry>,
    timestamp: &str,
) {
    let parent_entry_id = parent.map(|entry| entry.entry_id.as_str());
    let snapshot = write_terminal_recovery_snapshot_with_parent(
        workspace,
        "review",
        run_session_id,
        parent_entry_id,
    );
    append_productive_run_checkpoint(
        workspace,
        "review",
        run_session_id,
        parent_entry_id,
        &snapshot,
        2,
        timestamp,
    )
    .expect("checkpoint appends");
}

fn last_history_entry(workspace: &Path) -> ConversationEntry {
    read_conversation_history(workspace, "review")
        .expect("history reads")
        .pop()
        .expect("history has an entry")
}

#[test]
fn active_continuation_serializes_run_publication() {
    let workspace = empty_workspace("conversation-active-continuation");
    create_flow_run(&workspace, "review", "review");
    write_terminal_run(&workspace, "review", "review");
    write_terminal_recovery_fixture(&workspace, "review", "review", "root");

    let first = reserve_conversation_continuation(&workspace, "review", None)
        .expect("first continuation reserves the Conversation");
    let Err(error) = reserve_conversation_continuation(&workspace, "review", None) else {
        panic!("a second continuation cannot overlap the first")
    };
    assert!(matches!(error, RuntimeError::ActiveSession { .. }));
    assert!(
        crate::tests::helpers::workspace_session_dir(&workspace)
            .join("review")
            .is_dir()
    );
    assert!(!review_run_dir(&workspace, "review-2").exists());

    create_flow_run(&workspace, first.conversation_id(), first.run_session_id());
    write_terminal_run(&workspace, "review", "review-2");
    let continued = continued_entry(&workspace, "continued", "root", "review-2");
    append_conversation_entry(&workspace, "review", &continued)
        .expect("reserved continuation history appends");
    first.release().expect("first continuation releases");

    let second = reserve_conversation_continuation(&workspace, "review", None)
        .expect("the next continuation observes the committed predecessor");
    assert_eq!(second.parent_entry_id(), Some("continued"));
    assert_eq!(second.run_session_id(), "review-3");
    second.release().expect("second continuation releases");
}

#[test]
fn productive_recovery_reservation_recovers_an_empty_or_cut_off_event_prefix() {
    for (name, prefix) in [("empty", ""), ("cut-off", "{\"event_id\":")] {
        let (workspace, run, _) =
            published_productive_recovery_fixture(&format!("productive-recovery-{name}-prefix"));
        fs::write(run.join("events.jsonl"), prefix).expect("event prefix writes");

        let reservation = reserve_conversation_run_recovery(&workspace, "review", "review")
            .expect("the reservation drops any uncommitted event bytes under its lease");
        reservation
            .release()
            .expect("recovery reservation releases");
        assert_eq!(
            fs::metadata(run.join("events.jsonl"))
                .expect("event stream metadata reads")
                .len(),
            0,
            "{name}"
        );
    }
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
fn continuation_reads_only_the_selected_terminal_recovery_snapshot() {
    let workspace = empty_workspace("conversation-compact-recovery");
    create_flow_run(&workspace, "review", "review");
    write_terminal_recovery_fixture(&workspace, "review", "review", "root");
    write_terminal_run(&workspace, "review", "review");

    let reservation = reserve_conversation_continuation(&workspace, "review", None)
        .expect("terminal compact state is sufficient for continuation");
    assert_eq!(reservation.parent_entry_id(), Some("root"));
    assert_eq!(reservation.prior_event_count(), 2);
    let (continuity, _) = reservation
        .prior_history()
        .continuity()
        .expect("compact context is valid");
    assert!(
        continuity
            .expect("prior interaction is retained")
            .content
            .to_string()
            .contains("compact prior answer")
    );
    reservation.release().expect("reservation releases");
}

#[test]
fn continuation_rejects_a_history_parent_not_bound_by_the_recovery_snapshot() {
    let workspace = empty_workspace("conversation-recovery-parent-graft");
    for run_id in ["review", "review-2", "review-3"] {
        create_flow_run(&workspace, "review", run_id);
        write_terminal_run(&workspace, "review", run_id);
    }

    append_checkpoint(&workspace, "review", None, "2026-07-30T12:00:01Z");
    let root = last_history_entry(&workspace);

    append_checkpoint(&workspace, "review-2", Some(&root), "2026-07-30T12:00:02Z");
    let alternate = last_history_entry(&workspace);

    append_productive_run_checkpoint(
        &workspace,
        "review",
        "review-3",
        Some(&alternate.entry_id),
        &write_terminal_recovery_snapshot_with_parent(
            &workspace,
            "review",
            "review-3",
            Some(&root.entry_id),
        ),
        2,
        "2026-07-30T12:00:03Z",
    )
    .expect("grafted checkpoint appends");
    let grafted = last_history_entry(&workspace);

    let Err(error) =
        reserve_conversation_continuation(&workspace, "review", Some(&grafted.entry_id))
    else {
        panic!("history and recovery parents must agree")
    };
    assert!(error.to_string().contains("parent"), "{error}");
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

#[test]
fn a_run_that_was_never_published_does_not_count_as_interrupted() {
    let workspace = empty_workspace("conversation-unpublished-run-state");
    create_unpublished_productive_conversation_run(
        &workspace,
        "fresh",
        "fresh",
        "review-flow",
        REGISTRY_HASH,
        FLOW_HASH,
    )
    .expect("an unpublished first Run is staged");
    assert_eq!(
        crate::conversation_state(&workspace, "fresh").expect("the store reads"),
        crate::ConversationState::Absent
    );

    create_flow_run(&workspace, "review", "review");
    write_terminal_run(&workspace, "review", "review");
    write_terminal_recovery_fixture(&workspace, "review", "review", "root");
    create_unpublished_productive_conversation_run(
        &workspace,
        "review",
        "review-2",
        "review-flow",
        REGISTRY_HASH,
        FLOW_HASH,
    )
    .expect("an unpublished continuation is staged");
    assert_eq!(
        crate::conversation_state(&workspace, "review").expect("history reads"),
        crate::ConversationState::Settled
    );
}
