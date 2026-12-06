use super::helpers::{empty_workspace, reserve_session_log};
use crate::runtime::{
    session_reservation::write_reserved_session_metadata,
    stage_results::reconcile_controlled_stages, types::RuntimeError,
};
use std::fs;

fn failed(message: &str) -> Result<(), RuntimeError> {
    Err(RuntimeError::Protocol(message.to_owned()))
}

fn stage(fails: bool, message: &str) -> Result<(), RuntimeError> {
    if fails { failed(message) } else { Ok(()) }
}

#[test]
fn controlled_stage_failure_combinations_preserve_every_cause() {
    for (operation_failed, finalization_failed, cleanup_failed) in [
        (true, false, false),
        (false, true, false),
        (false, false, true),
        (true, true, false),
        (true, false, true),
        (false, true, true),
        (true, true, true),
    ] {
        let operation = stage(operation_failed, "operation failed");
        let finalization = stage(finalization_failed, "finalization failed");
        let cleanup = stage(cleanup_failed, "cleanup failed");

        let err = reconcile_controlled_stages(operation, finalization, cleanup)
            .expect_err("the injected stage failure must be returned");
        let text = err.to_string();

        assert_eq!(
            text.contains("operation failed"),
            operation_failed,
            "{text}"
        );
        assert_eq!(
            text.contains("finalization failed"),
            finalization_failed,
            "{text}"
        );
        assert_eq!(text.contains("cleanup failed"), cleanup_failed, "{text}");
        let expected_source = if operation_failed {
            "operation failed"
        } else if finalization_failed {
            "finalization failed"
        } else {
            "cleanup failed"
        };
        assert_eq!(
            std::error::Error::source(&err).map(ToString::to_string),
            if operation_failed as u8 + finalization_failed as u8 + cleanup_failed as u8 > 1 {
                Some(expected_source.to_owned())
            } else {
                None
            },
            "{text}"
        );
    }
}

#[test]
fn controlled_cleanup_retains_empty_orphans_and_preserves_active_reservations() {
    let workspace = empty_workspace("controlled-reservation-state");
    let empty =
        reserve_session_log(&workspace, "emptycontrolled001").expect("empty reservation succeeds");
    let empty_paths = [
        empty.session_path.diagnostic_path().to_owned(),
        empty.log_path.diagnostic_path().to_owned(),
        empty.context_path.diagnostic_path().to_owned(),
        empty.lock_path.diagnostic_path().to_owned(),
    ];

    let empty_err =
        reconcile_controlled_stages::<()>(failed("controlled failure"), Ok(()), empty.cleanup())
            .expect_err("operation failure remains visible");

    match empty_err {
        RuntimeError::ControlledStageFailures {
            operation: Some(operation),
            finalization: None,
            cleanup: Some(cleanup),
        } => {
            assert!(matches!(
                *operation,
                RuntimeError::Protocol(message) if message == "controlled failure"
            ));
            assert!(
                cleanup.to_string().contains("cannot safely remove"),
                "{cleanup}"
            );
        }
        other => panic!("unexpected controlled failure: {other}"),
    }
    for orphan in &empty_paths[..3] {
        assert_eq!(
            fs::read(orphan).expect("owned orphan remains readable"),
            b""
        );
    }
    assert!(!empty_paths[3].exists());

    let active = reserve_session_log(&workspace, "activecontrolled001")
        .expect("active reservation succeeds");
    write_reserved_session_metadata(&active, None).expect("metadata activates reservation");
    let active_paths = [
        active.session_path.diagnostic_path().to_owned(),
        active.log_path.diagnostic_path().to_owned(),
        active.context_path.diagnostic_path().to_owned(),
    ];
    let active_lock = active.lock_path.diagnostic_path().to_owned();

    let active_err =
        reconcile_controlled_stages::<()>(failed("controlled failure"), Ok(()), active.cleanup())
            .expect_err("operation failure remains visible");

    assert!(
        matches!(active_err, RuntimeError::Protocol(message) if message == "controlled failure")
    );
    assert!(active_paths.iter().all(|path| path.is_file()));
    assert!(active_lock.exists());
}
