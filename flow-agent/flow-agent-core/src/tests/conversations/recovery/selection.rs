use super::super::super::helpers::empty_workspace;
use super::super::recovery_fixtures::{
    replace_terminal_recovery_snapshot, write_terminal_recovery_fixture,
    write_terminal_recovery_snapshot,
};
use super::super::{
    append_uncertain_provider_intent, create_review_run, create_terminal_review_run,
    write_terminal_run,
};
use super::review_run_dir;
use crate::runtime::{
    conversations::{append_productive_run_checkpoint, reserve_conversation_continuation},
    digest::{prefixed_sha256_hex, sha256_hex},
};
use std::fs::{self};

#[test]
fn selected_continuation_rejects_every_incomplete_or_foreign_recovery_snapshot() {
    for case in [
        "hash-mismatch",
        "no-header",
        "foreign-address",
        "no-terminal",
        "missing-history-object",
        "invalid-history-object",
        "flow-definition-id",
        "registry-hash",
        "flow-definition-hash",
    ] {
        let workspace = empty_workspace(&format!("conversation-selected-recovery-{case}"));
        create_review_run(&workspace);
        write_terminal_recovery_fixture(&workspace, "review", "review-1", "root");
        write_terminal_run(&workspace, "review", "review-1");
        let recovery_path = review_run_dir(&workspace, "review-1").join("recovery.jsonl");
        let mut records = fs::read_to_string(&recovery_path)
            .expect("recovery reads")
            .lines()
            .map(|line| serde_json::from_str(line).expect("recovery record parses"))
            .collect::<Vec<serde_json::Value>>();
        let expected = match case {
            "hash-mismatch" => {
                fs::write(&recovery_path, "{}\n").expect("mismatched recovery writes");
                "does not match its conversation entry hash"
            }
            "no-header" => {
                records.remove(0);
                replace_terminal_recovery_snapshot(&workspace, "review", "review-1", &records);
                "must begin with a header"
            }
            "foreign-address" => {
                records[0]["run_session_id"] = serde_json::json!("other-run");
                replace_terminal_recovery_snapshot(&workspace, "review", "review-1", &records);
                "does not match its addressed run"
            }
            "no-terminal" => {
                records.pop();
                replace_terminal_recovery_snapshot(&workspace, "review", "review-1", &records);
                "has no terminal record"
            }
            "missing-history-object" => {
                records[1]["history_object"] =
                    serde_json::json!(format!("session-object:sha256:{}", "d".repeat(64)));
                replace_terminal_recovery_snapshot(&workspace, "review", "review-1", &records);
                "dddddddddddddddd"
            }
            "invalid-history-object" => {
                let invalid_history = b"{}";
                let digest = sha256_hex(invalid_history);
                fs::write(
                    review_run_dir(&workspace, "review-1")
                        .join("objects")
                        .join(&digest),
                    invalid_history,
                )
                .expect("invalid history object writes");
                records[1]["history_object"] =
                    serde_json::json!(format!("session-object:sha256:{digest}"));
                replace_terminal_recovery_snapshot(&workspace, "review", "review-1", &records);
                "missing field"
            }
            "flow-definition-id" | "registry-hash" | "flow-definition-hash" => {
                let field = case.replace('-', "_");
                records[0][&field] = if case == "flow-definition-id" {
                    serde_json::json!("other-flow")
                } else {
                    serde_json::json!(prefixed_sha256_hex(b"other definition"))
                };
                replace_terminal_recovery_snapshot(&workspace, "review", "review-1", &records);
                "conflicts with the run definition"
            }
            _ => unreachable!("bounded selected recovery matrix"),
        };

        let Err(error) = reserve_conversation_continuation(&workspace, "review", None) else {
            panic!("incomplete or foreign snapshot must fail closed")
        };
        assert!(error.to_string().contains(expected), "{case}: {error}");
        assert!(
            !review_run_dir(&workspace, "review-2").exists(),
            "{case}: no Run is allocated"
        );
    }
}

#[test]
fn continuation_refuses_an_uncertain_attempt_in_its_selected_ancestry() {
    let workspace = empty_workspace("conversation-uncertain-continuation");
    create_terminal_review_run(&workspace);
    append_productive_run_checkpoint(
        &workspace,
        "review",
        "review-1",
        None,
        &write_terminal_recovery_snapshot(&workspace, "review", "review-1"),
        2,
        "2026-07-30T12:00:01Z",
    )
    .expect("root checkpoint appends");
    append_uncertain_provider_intent(&workspace);

    let error = match reserve_conversation_continuation(&workspace, "review", None) {
        Ok(_) => panic!("continuation must not redispatch after an uncertain ancestral attempt"),
        Err(error) => error,
    };
    assert_eq!(error.exit_code(), 65);
    assert!(error.to_string().contains("uncertain"));
    assert!(!review_run_dir(&workspace, "review-2").exists());
}
