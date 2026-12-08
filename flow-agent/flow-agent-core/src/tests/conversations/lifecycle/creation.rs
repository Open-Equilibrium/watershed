use super::super::super::helpers::{empty_workspace, workspace_session_dir};
use super::super::{FLOW_HASH, REGISTRY_HASH};
use crate::runtime::{
    context::{CONTEXT_SAFETY_MARGIN, ContextModelProfile, OPERATOR_MODEL_PROFILE_ID},
    conversations::{
        MAX_CONVERSATION_RECORD_BYTES, create_conversation_run_with_model_profile,
        set_partial_run_cleanup_observer,
    },
    types::RuntimeError,
};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn conversation_dir(workspace: &Path) -> PathBuf {
    workspace_session_dir(workspace).join("review")
}

fn create_oversized_model_run(workspace: &Path) -> Result<(), RuntimeError> {
    let oversized_model = "x".repeat(MAX_CONVERSATION_RECORD_BYTES);
    create_conversation_run_with_model_profile(
        workspace,
        "review",
        "review-1",
        "review-flow",
        REGISTRY_HASH,
        FLOW_HASH,
        (
            &oversized_model,
            ContextModelProfile {
                context_limit: 128_000,
                id: OPERATOR_MODEL_PROFILE_ID,
                output_reserve: 16_384,
                safety_margin: CONTEXT_SAFETY_MARGIN,
            },
        ),
    )
}

fn assert_record_failure_with_cleanup(error: &RuntimeError, cleanup_contains: &str) {
    assert!(
        matches!(
            error,
            RuntimeError::ControlledStageFailures {
                operation: Some(operation),
                finalization: None,
                cleanup: Some(cleanup),
            } if operation.to_string().contains("conversation record exceeds its byte limit")
                && cleanup.to_string().contains(cleanup_contains)
        ),
        "{error:?}"
    );
}

#[test]
fn partial_run_creation_preserves_the_operation_and_cleanup_failures() {
    let workspace = empty_workspace("conversation-partial-run-cleanup-failure");
    let foreign = b"foreign replacement";
    let replacement_path = std::rc::Rc::new(std::cell::RefCell::new(None));
    let observed_path = replacement_path.clone();
    set_partial_run_cleanup_observer(move |run| {
        fs::rename(run, run.with_file_name(".displaced-partial-run"))
            .expect("partial run is displaced");
        fs::create_dir(run).expect("foreign replacement directory is installed");
        fs::write(run.join("foreign.txt"), foreign).expect("foreign replacement bytes write");
        observed_path.replace(Some(run.to_path_buf()));
    });

    let error = create_oversized_model_run(&workspace)
        .expect_err("record and cleanup failures must both remain visible");
    assert_record_failure_with_cleanup(&error, "review-1");

    assert_eq!(
        fs::read(
            replacement_path
                .borrow()
                .as_ref()
                .expect("cleanup path is observed")
                .join("foreign.txt"),
        )
        .expect("foreign replacement remains"),
        foreign
    );
}

#[test]
fn failed_root_run_creation_removes_the_new_empty_conversation() {
    let workspace = empty_workspace("conversation-root-run-cleanup");

    let error =
        create_oversized_model_run(&workspace).expect_err("oversized run definition is rejected");

    assert!(
        error
            .to_string()
            .contains("conversation record exceeds its byte limit"),
        "{error}"
    );
    assert!(
        !conversation_dir(&workspace).exists(),
        "a failed first run must not leave an empty conversation"
    );
}
