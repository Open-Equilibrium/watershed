use super::super::helpers::empty_workspace;
use super::{
    FLOW_HASH, REGISTRY_HASH, create_review_run, create_terminal_review_run, entry,
    history_support::{assert_history_validation_scratch_is_empty, write_history_records},
    write_terminal_run,
};
use crate::runtime::conversations::{
    ConversationEntry, append_conversation_entry, create_conversation_run,
    read_conversation_history, set_event_pointer_sort_record_limit_for_test,
    set_history_index_sort_record_limit_for_test, take_history_index_metrics_for_test,
};
use std::fs;

mod event_identifiers;

#[test]
fn conversation_history_append_rejects_uncommitted_event_sequences_without_mutation() {
    let workspace = empty_workspace("conversation-history-append-event-pointer");
    create_terminal_review_run(&workspace);

    let history_path =
        crate::tests::helpers::workspace_session_dir(&workspace).join("review/history.jsonl");
    fs::remove_file(&history_path).expect("history fixture is removed");
    let error = append_conversation_entry(
        &workspace,
        "review",
        &entry("invalid-missing-history-root", None, "review-1", 3),
    )
    .expect_err("an uncommitted root is rejected when the history file is missing");
    assert!(error.to_string().contains("committed event"), "{error}");
    assert!(!history_path.exists());

    fs::write(&history_path, b"").expect("empty history fixture is restored");

    let error = append_conversation_entry(
        &workspace,
        "review",
        &entry("invalid-root", None, "review-1", 3),
    )
    .expect_err("an uncommitted root event pointer is rejected before append");
    assert!(error.to_string().contains("committed event"), "{error}");
    assert!(
        read_conversation_history(&workspace, "review")
            .expect("rejected root append preserves readable history")
            .is_empty()
    );

    append_conversation_entry(&workspace, "review", &entry("root", None, "review-1", 1))
        .expect("committed root appends");
    let error = append_conversation_entry(
        &workspace,
        "review",
        &entry("invalid-child", Some("root"), "review-1", 3),
    )
    .expect_err("an uncommitted child event pointer is rejected before append");
    assert!(error.to_string().contains("committed event"), "{error}");
    let history = read_conversation_history(&workspace, "review")
        .expect("rejected child append preserves readable history");
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].entry_id, "root");
    assert_history_validation_scratch_is_empty(&workspace);
}

#[test]
fn conversation_history_work_budget() {
    let workspace = empty_workspace("conversation-history-work-budget");
    for run_id in ["review-1", "review-2"] {
        create_conversation_run(
            &workspace,
            "review",
            run_id,
            "review-flow",
            REGISTRY_HASH,
            FLOW_HASH,
        )
        .expect("conversation run is created");
        write_terminal_run(&workspace, "review", run_id);
    }
    let records = (0..5)
        .map(|ordinal| {
            let reverse = 4 - ordinal;
            let entry_id = format!("entry-{reverse:04}");
            let parent_entry_id = (ordinal > 0).then(|| format!("entry-{:04}", reverse + 1));
            let run_id = if ordinal % 2 == 0 {
                "review-1"
            } else {
                "review-2"
            };
            entry(&entry_id, parent_entry_id.as_deref(), run_id, 1)
        })
        .collect::<Vec<_>>();
    write_history_records(&workspace, "review", &records);

    set_history_index_sort_record_limit_for_test(Some(2));
    set_event_pointer_sort_record_limit_for_test(Some(2));
    let history = read_conversation_history(&workspace, "review");
    set_event_pointer_sort_record_limit_for_test(None);
    set_history_index_sort_record_limit_for_test(None);

    let history = history.expect("event pointers merge by exact run id");
    assert_eq!(history.len(), records.len());
    assert_eq!(history.first().unwrap().entry_id, "entry-0004");
    assert_eq!(history.last().unwrap().entry_id, "entry-0000");
    let metrics = take_history_index_metrics_for_test().expect("index metrics are recorded");
    assert_eq!(metrics.entries, records.len() as u64);
    assert!(metrics.work > metrics.entries);
    assert!(metrics.work <= metrics.work_limit);
    assert_history_validation_scratch_is_empty(&workspace);
}

#[test]
fn conversation_entry_validation_rejects_every_malformed_persisted_shape() {
    let workspace = empty_workspace("conversation-entry-validation");
    create_review_run(&workspace);

    type Mutation = fn(&mut ConversationEntry);
    let mutations: [Mutation; 7] = [
        |candidate| candidate.schema = "flow-conversation-entry-v2".to_owned(),
        |candidate| {
            candidate.schema = "flow-conversation-entry-v1".to_owned();
            candidate.recovery_snapshot_hash = "A".repeat(64);
        },
        |candidate| candidate.entry_id = "INVALID".to_owned(),
        |candidate| candidate.parent_entry_id = Some("INVALID".to_owned()),
        |candidate| candidate.run_session_id = "INVALID".to_owned(),
        |candidate| candidate.event_sequence = 0,
        |candidate| candidate.timestamp = "not-a-timestamp".to_owned(),
    ];
    for mutate in mutations {
        let mut candidate = entry("root", None, "review-1", 1);
        mutate(&mut candidate);
        append_conversation_entry(&workspace, "review", &candidate)
            .expect_err("malformed conversation entry must fail closed");
    }
    assert!(
        read_conversation_history(&workspace, "review")
            .expect("failed appends preserve history")
            .is_empty()
    );

    let mut invalid_type =
        serde_json::to_value(entry("root", None, "review-1", 1)).expect("entry converts to JSON");
    invalid_type["entry_type"] = serde_json::json!("unknown");
    write_history_records(&workspace, "review", [&invalid_type]);
    read_conversation_history(&workspace, "review")
        .expect_err("unknown persisted entry type must fail closed");
}
