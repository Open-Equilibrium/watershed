use super::super::helpers::empty_workspace;
use super::{
    FLOW_HASH, REGISTRY_HASH, create_review_run, create_terminal_review_run, entry,
    history_support::{assert_history_validation_scratch_is_empty, write_history_records},
    write_terminal_run,
};
use crate::runtime::conversations::{
    ConversationEntry, ConversationEntryType, MAX_CONVERSATION_RECORD_BYTES,
    append_conversation_entry, canonical_json, create_conversation_run, read_conversation_history,
    set_event_pointer_sort_record_limit_for_test, set_history_index_sort_record_limit_for_test,
    take_history_index_metrics_for_test,
};
use std::fs;

mod event_identifiers;

#[test]
fn conversation_history_preserves_branches_and_rejects_dangling_or_foreign_runs() {
    let workspace = empty_workspace("conversation-history");
    create_terminal_review_run(&workspace);
    append_conversation_entry(&workspace, "review", &entry("root", None, "review-1", 1))
        .expect("root appends");
    append_conversation_entry(
        &workspace,
        "review",
        &entry("left", Some("root"), "review-1", 2),
    )
    .expect("left branch appends");
    append_conversation_entry(
        &workspace,
        "review",
        &entry("right", Some("root"), "review-1", 2),
    )
    .expect("right branch appends");

    let history = read_conversation_history(&workspace, "review").expect("history replays");
    assert_eq!(
        history
            .iter()
            .map(|entry| entry.entry_id.as_str())
            .collect::<Vec<_>>(),
        ["root", "left", "right"]
    );
    assert_eq!(
        history.last().unwrap().parent_entry_id.as_deref(),
        Some("root")
    );

    assert!(
        append_conversation_entry(
            &workspace,
            "review",
            &entry("dangling", Some("missing"), "review-1", 4),
        )
        .is_err()
    );
    assert!(
        append_conversation_entry(
            &workspace,
            "review",
            &entry("foreign", Some("right"), "other-run", 4),
        )
        .is_err()
    );
    assert_eq!(
        read_conversation_history(&workspace, "review")
            .expect("failed appends preserve prior history")
            .len(),
        3
    );
}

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
fn conversation_history_raw_count_preserves_record_and_framing_bounds() {
    let root = canonical_json(&entry("root", None, "review-1", 1)).expect("entry canonicalizes");
    for (name, bytes, expected) in [
        ("missing-lf", root.clone().into_bytes(), "LF framing"),
        ("crlf", format!("{root}\r\n").into_bytes(), "LF framing"),
        (
            "oversized",
            format!("{}\n", "x".repeat(MAX_CONVERSATION_RECORD_BYTES + 1)).into_bytes(),
            "byte limit",
        ),
    ] {
        let workspace = empty_workspace(&format!("conversation-history-raw-count-{name}"));
        create_review_run(&workspace);
        fs::write(
            crate::tests::helpers::workspace_session_dir(&workspace).join("review/history.jsonl"),
            bytes,
        )
        .expect("invalid history fixture writes");

        let error = read_conversation_history(&workspace, "review")
            .expect_err("bounded raw count must reject invalid framing before indexing");
        assert!(error.to_string().contains(expected), "{name}: {error}");
    }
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

#[test]
fn productive_entry_types_must_match_their_ancestry() {
    let mut root = entry("root", None, "review-1", 1);
    root.recovery_snapshot_hash = "a".repeat(64);
    let mut wrong_root = root.clone();
    wrong_root.entry_type = ConversationEntryType::Continuation;
    let mut wrong_child = entry("child", Some("root"), "review-1", 1);
    wrong_child.recovery_snapshot_hash = "b".repeat(64);
    wrong_child.entry_type = ConversationEntryType::Checkpoint;

    for (name, valid, wrong) in [
        ("root", None, wrong_root),
        ("child", Some(root), wrong_child),
    ] {
        let workspace = empty_workspace(&format!("conversation-entry-type-{name}"));
        create_terminal_review_run(&workspace);
        if let Some(valid) = &valid {
            append_conversation_entry(&workspace, "review", valid)
                .expect("valid productive root appends");
        }
        append_conversation_entry(&workspace, "review", &wrong)
            .expect_err("a productive entry with the wrong type must not append");
        write_history_records(&workspace, "review", valid.iter().chain([&wrong]));
        read_conversation_history(&workspace, "review")
            .expect_err("a persisted productive entry with the wrong type must fail closed");
    }
}
