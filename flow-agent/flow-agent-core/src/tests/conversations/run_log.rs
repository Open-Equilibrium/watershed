use super::super::{helpers::empty_workspace, test_support::TempWorkspace};
use super::{REQUEST_HASH, create_review_run};
use crate::runtime::{
    conversations::{
        MAX_CONVERSATION_RECORD_BYTES, MAX_CONVERSATION_STATUS_BYTES, RunLogProjectionPage,
        RunLogRecord, append_jsonl, canonical_json, project_tool_run_log,
        project_tool_run_log_page, read_jsonl,
    },
    run_attempts::{RunAttemptKind, RunAttemptOutcome, ToolEnforcementExpectation},
};
use std::fs;

fn terminal_record(index: usize, padding_bytes: usize) -> RunLogRecord {
    RunLogRecord::TerminalResult {
        schema: "flow-run-log-record-v1".to_owned(),
        attempt_id: format!("tool-{index:04}"),
        attempt_kind: RunAttemptKind::Tool,
        tool_id: Some("inspect".to_owned()),
        outcome: RunAttemptOutcome::Completed,
        classification: None,
        exit_code: Some(0),
        timestamp: "2026-07-30T12:00:00Z".to_owned(),
        durable_output: Some(serde_json::json!({"padding": "x".repeat(padding_bytes)})),
    }
}

fn intent_record(index: usize) -> RunLogRecord {
    RunLogRecord::Intent {
        schema: "flow-run-log-record-v1".to_owned(),
        attempt_id: format!("tool-{index:04}"),
        attempt_kind: RunAttemptKind::Tool,
        expected_enforcement: Some(tool_enforcement_expectation()),
        request_hash: format!("sha256:{index:064x}"),
        tool_id: Some("inspect".to_owned()),
        timestamp: "2026-07-30T12:00:00Z".to_owned(),
    }
}

fn provider_intent(attempt_id: &str) -> RunLogRecord {
    RunLogRecord::Intent {
        schema: "flow-run-log-record-v1".to_owned(),
        attempt_id: attempt_id.to_owned(),
        attempt_kind: RunAttemptKind::Provider,
        expected_enforcement: None,
        request_hash: REQUEST_HASH.to_owned(),
        tool_id: None,
        timestamp: "2026-07-30T12:00:00Z".to_owned(),
    }
}

fn provider_result(attempt_id: &str) -> RunLogRecord {
    RunLogRecord::TerminalResult {
        schema: "flow-run-log-record-v1".to_owned(),
        attempt_id: attempt_id.to_owned(),
        attempt_kind: RunAttemptKind::Provider,
        tool_id: None,
        outcome: RunAttemptOutcome::Completed,
        classification: None,
        exit_code: None,
        timestamp: "2026-07-30T12:00:01Z".to_owned(),
        durable_output: None,
    }
}

fn tool_enforcement_expectation() -> ToolEnforcementExpectation {
    ToolEnforcementExpectation {
        applied_policy_digest: "0".repeat(64),
    }
}

fn projection_workspace(name: &str) -> TempWorkspace {
    let workspace = empty_workspace(name);
    create_review_run(&workspace);
    workspace
}

fn review_run_log(workspace: &TempWorkspace) -> std::path::PathBuf {
    crate::tests::helpers::workspace_session_dir(workspace)
        .join("review/runs/review-1/run-log.jsonl")
}

#[test]
fn conversation_page_byte_budget() {
    let workspace = projection_workspace("conversation-page-byte-budget");
    let path = review_run_log(&workspace);
    let mut records = (0..3)
        .map(|index| {
            let empty = terminal_record(index, 0);
            let overhead = canonical_json(&empty).unwrap().len();
            terminal_record(index, MAX_CONVERSATION_RECORD_BYTES - overhead)
        })
        .collect::<Vec<_>>();
    records.push(terminal_record(3, 0));
    let page_records = |records: &[RunLogRecord]| {
        records
            .iter()
            .enumerate()
            .flat_map(|(index, result)| [intent_record(index), result.clone()])
            .collect::<Vec<_>>()
    };
    let empty_page = RunLogProjectionPage {
        schema: "flow-tool-run-log-page-v0".to_owned(),
        records: page_records(&records),
        continuation_cursor: Some(9),
    };
    let padding = MAX_CONVERSATION_STATUS_BYTES - canonical_json(&empty_page).unwrap().len();
    records[3] = terminal_record(3, padding);
    let exact_page = RunLogProjectionPage {
        schema: "flow-tool-run-log-page-v0".to_owned(),
        records: page_records(&records),
        continuation_cursor: Some(9),
    };
    assert_eq!(
        canonical_json(&exact_page).unwrap().len(),
        MAX_CONVERSATION_STATUS_BYTES
    );
    for (index, record) in records.iter().enumerate() {
        append_jsonl(&path, &intent_record(index)).expect("page intent appends");
        append_jsonl(&path, record).expect("page result appends");
    }
    append_jsonl(&path, &provider_intent("provider-sparse"))
        .expect("filtered provider intent appends");
    append_jsonl(&path, &provider_result("provider-sparse"))
        .expect("filtered provider result appends");
    append_jsonl(&path, &intent_record(4)).expect("intent behind cursor appends");
    append_jsonl(&path, &terminal_record(4, 0)).expect("record behind cursor appends");

    let first = project_tool_run_log_page(&workspace, "review", "review-1", "inspect", None)
        .expect("exact byte page reads");
    assert!(canonical_json(&first).unwrap().len() <= MAX_CONVERSATION_STATUS_BYTES);
    let second = project_tool_run_log_page(
        &workspace,
        "review",
        "review-1",
        "inspect",
        first.continuation_cursor,
    )
    .expect("record behind the byte cursor reads next");
    assert!(second.continuation_cursor.is_none());
    let expected = page_records(&records)
        .into_iter()
        .chain([intent_record(4), terminal_record(4, 0)])
        .map(|record| canonical_json(&record).expect("expected record canonicalizes"))
        .collect::<Vec<_>>();
    let actual = first
        .records
        .iter()
        .chain(&second.records)
        .map(|record| canonical_json(record).expect("projected record canonicalizes"))
        .collect::<Vec<_>>();
    assert_eq!(actual.len(), expected.len());
    for (index, (actual, expected)) in actual.iter().zip(&expected).enumerate() {
        assert_eq!(
            actual.len(),
            expected.len(),
            "record {index} has the same size"
        );
        assert_eq!(actual, expected, "record {index} is returned exactly once");
    }

    let projected = project_tool_run_log(&workspace, "review", "review-1", "inspect", None)
        .expect("public projection serializes the same first page");
    assert_eq!(
        projected,
        format!("{}\n", canonical_json(&first).expect("page canonicalizes"))
    );
}

#[test]
fn run_log_append_durability() {
    let workspace = empty_workspace("run-log-append-durability");
    let path = workspace.join("run-log.jsonl");
    fs::write(&path, "").expect("run log is created");
    let records = (0..8)
        .map(|index| {
            let empty = proto::canonical_json(&serde_json::json!({
                "index": index,
                "padding": ""
            }))
            .unwrap();
            serde_json::json!({
                "index": index,
                "padding": "x".repeat(576 - empty.len())
            })
        })
        .collect::<Vec<_>>();
    for record in &records {
        assert_eq!(canonical_json(record).unwrap().len(), 576);
        append_jsonl(&path, record).expect("record appends and synchronizes");
    }

    assert_eq!(
        read_jsonl::<serde_json::Value>(&path).expect("synchronized records replay"),
        records
    );
}
