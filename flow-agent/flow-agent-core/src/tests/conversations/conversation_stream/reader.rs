use super::super::super::helpers::empty_workspace;
use super::padded_json_value;
use crate::runtime::conversations::{
    MAX_CONVERSATION_RECORD_BYTES, MAX_CONVERSATION_SCAN_BYTES, MAX_CONVERSATION_SCAN_RECORDS,
    MAX_CONVERSATION_SEGMENT_BYTES, append_jsonl, read_jsonl, read_jsonl_quantum,
};
use std::{
    cell::RefCell,
    fs::{self, OpenOptions},
    path::{Path, PathBuf},
};

thread_local! {
    static PRODUCTIVE_LOG_GROWTH: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

#[test]
fn conversation_scan_count_budget() {
    let workspace = empty_workspace("conversation-scan-count-budget");
    let stream = workspace.join("records.jsonl");
    let line = b"{\"value\":0}\n";
    fs::write(&stream, line.repeat(MAX_CONVERSATION_SCAN_RECORDS + 1))
        .expect("count-boundary stream is written");

    let (first, cursor) =
        read_jsonl_quantum::<serde_json::Value>(&stream, None).expect("first scan quantum reads");
    assert_eq!(first.len(), MAX_CONVERSATION_SCAN_RECORDS);
    let (second, cursor) = read_jsonl_quantum::<serde_json::Value>(&stream, cursor)
        .expect("second scan quantum reads");
    assert_eq!(second.len(), 1);
    assert!(cursor.is_none());
}

#[test]
fn conversation_scan_rejects_a_cursor_after_segment_truncation() {
    let workspace = empty_workspace("conversation-scan-truncated-cursor");
    let stream = workspace.join("records.jsonl");
    let line = b"{\"value\":0}\n";
    fs::write(&stream, line.repeat(MAX_CONVERSATION_SCAN_RECORDS + 1))
        .expect("count-boundary stream is written");
    let (_, cursor) =
        read_jsonl_quantum::<serde_json::Value>(&stream, None).expect("first quantum reads");
    fs::write(&stream, "").expect("stream is truncated below the cursor");

    let error = read_jsonl_quantum::<serde_json::Value>(&stream, cursor)
        .expect_err("truncation below an observed cursor is rejected");
    assert!(error.to_string().contains("changed while it was scanned"));
}

fn exact_byte_quantum_stream(workspace: &Path) -> PathBuf {
    let stream = workspace.join("records.jsonl");
    fs::write(&stream, "").expect("stream is created");
    let stored_record_bytes = MAX_CONVERSATION_RECORD_BYTES;
    let record_count = usize::try_from(MAX_CONVERSATION_SCAN_BYTES).unwrap() / stored_record_bytes;
    for _ in 0..record_count {
        append_jsonl(&stream, &padded_json_value(stored_record_bytes - 1))
            .expect("byte-boundary record appends");
    }
    assert_eq!(
        fs::metadata(&stream).unwrap().len(),
        MAX_CONVERSATION_SCAN_BYTES
    );
    append_jsonl(&stream, &serde_json::json!({"next": true})).expect("next record rotates");
    stream
}

#[test]
fn conversation_scan_byte_budget() {
    let workspace = empty_workspace("conversation-scan-byte-budget");
    let stream = exact_byte_quantum_stream(&workspace);

    let (first, cursor) =
        read_jsonl_quantum::<serde_json::Value>(&stream, None).expect("exact 16 MiB quantum reads");
    assert_eq!(first.len(), 64);
    let (second, cursor) = read_jsonl_quantum::<serde_json::Value>(&stream, cursor)
        .expect("record behind the byte cursor reads next");
    assert_eq!(second, [serde_json::json!({"next": true})]);
    assert!(cursor.is_none());
}

#[test]
fn conversation_io_buffer_budget() {
    crate::runtime::m11_budget_evidence::verify_conversation_operation_boundaries_for_test(
        &empty_workspace("conversation-io-buffer-budget"),
    )
    .expect("replay stays within its finite scan and I/O bounds");
}

#[test]
fn conversation_stream_reader_rejects_malformed_inventory_and_framing() {
    let workspace = empty_workspace("conversation-stream-validation");
    let cases = workspace.join("stream-cases");
    fs::create_dir_all(&cases).expect("case root is created");
    let case = |name: &str| {
        let directory = cases.join(name);
        fs::create_dir(&directory).expect("case directory is created");
        directory
    };

    assert!(read_jsonl::<serde_json::Value>(&case("missing").join("records.jsonl")).is_err());

    let wrong_name = case("wrong-name");
    fs::write(wrong_name.join("records.txt"), b"{}\n").expect("fixture writes");
    assert!(read_jsonl::<serde_json::Value>(&wrong_name.join("records.txt")).is_err());

    let invalid_ordinal = case("invalid-ordinal");
    fs::write(invalid_ordinal.join("records.jsonl"), b"{}\n").expect("fixture writes");
    fs::write(invalid_ordinal.join("records.2.jsonl"), b"{}\n").expect("fixture writes");
    assert!(read_jsonl::<serde_json::Value>(&invalid_ordinal.join("records.jsonl")).is_err());

    let gap = case("gap");
    fs::write(gap.join("records.jsonl"), b"{}\n").expect("fixture writes");
    fs::write(gap.join("records.000003.jsonl"), b"{}\n").expect("fixture writes");
    assert!(read_jsonl::<serde_json::Value>(&gap.join("records.jsonl")).is_err());

    let empty_non_final = case("empty-non-final");
    fs::write(empty_non_final.join("records.jsonl"), "").expect("empty base writes");
    fs::write(empty_non_final.join("records.000002.jsonl"), b"{}\n")
        .expect("second segment writes");
    assert!(read_jsonl::<serde_json::Value>(&empty_non_final.join("records.jsonl")).is_err());

    let non_file = case("non-file");
    fs::create_dir(non_file.join("records.jsonl")).expect("directory fixture is created");
    assert!(read_jsonl::<serde_json::Value>(&non_file.join("records.jsonl")).is_err());

    let sparse_path = case("oversized-segment").join("records.jsonl");
    OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&sparse_path)
        .expect("sparse fixture opens")
        .set_len(MAX_CONVERSATION_SEGMENT_BYTES + 1)
        .expect("sparse fixture grows");
    assert!(read_jsonl::<serde_json::Value>(&sparse_path).is_err());

    for (name, bytes) in [
        ("crlf", b"{}\r\n".as_slice()),
        ("unterminated", b"{}".as_slice()),
        ("noncanonical", b"{\"b\":1,\"a\":2}\n".as_slice()),
    ] {
        let path = case(name).join("records.jsonl");
        fs::write(&path, bytes).expect("framing fixture writes");
        assert!(read_jsonl::<serde_json::Value>(&path).is_err());
    }

    let mut oversized_record = vec![b' '; MAX_CONVERSATION_RECORD_BYTES + 1];
    oversized_record.push(b'\n');
    let oversized_path = case("oversized-record").join("records.jsonl");
    fs::write(&oversized_path, oversized_record).expect("oversized record writes");
    assert!(read_jsonl::<serde_json::Value>(&oversized_path).is_err());
}
