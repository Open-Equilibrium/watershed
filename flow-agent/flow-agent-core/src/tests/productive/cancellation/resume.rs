use crate::{
    runtime::{session::resume_conversation_run_with_provider_and_preflight, types::RuntimeError},
    tests::{
        helpers::write_productive_workspace_config, productive::support::FakeProvider,
        test_support::workspace_copy,
    },
};

#[test]
fn resume_cancellation_wins_over_preflight_outcome() {
    fn cancel() {
        let action = crate::request_productive_interrupt();
        assert_eq!(action, crate::ProductiveInterruptAction::Cancel);
    }
    let preflights: [fn() -> Result<(), RuntimeError>; 2] = [
        || {
            cancel();
            Err(RuntimeError::ProductiveExecutionUnavailable)
        },
        || {
            cancel();
            Ok(())
        },
    ];

    for preflight in preflights {
        let workspace = workspace_copy("smoke-flow");
        write_productive_workspace_config(&workspace);
        let mut provider = FakeProvider::default();
        let error = resume_conversation_run_with_provider_and_preflight(
            &workspace,
            preflight,
            &mut provider,
        )
        .expect_err("cancellation wins over the preflight outcome");

        assert!(matches!(error, RuntimeError::Cancelled), "{error:?}");
        assert!(provider.bodies.is_empty());
        assert!(!crate::settle_productive_operation());
    }
}
