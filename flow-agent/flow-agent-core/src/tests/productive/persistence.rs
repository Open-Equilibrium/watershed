use super::super::{
    helpers::{
        ProductiveExecutionFixture, disabled_configured_smoke_productive_execution_fixture,
        workspace_session_dir,
    },
    support::run_isolated_test,
};
use super::support::FakeProvider;
use crate::runtime::{
    config_io::load_global_config,
    context::ContextModelProfile,
    conversations::set_productive_run_creation_observer,
    productive::{ProductiveProvider, ProviderCredential},
    session::{
        run_productive_session_with_provider, set_productive_pre_run_create_observer,
        set_productive_pre_run_publish_observer, set_productive_run_commit_observer,
    },
    types::{RunOutput, RuntimeError},
};
use std::{fs, path::Path};

fn run_smoke_session<P: ProductiveProvider>(
    workspace: &Path,
    fixture: &ProductiveExecutionFixture,
    resolve_credential: impl FnOnce() -> Result<ProviderCredential, RuntimeError>,
    provider: &mut P,
) -> Result<RunOutput, RuntimeError> {
    let config = load_global_config()?;
    run_productive_session_with_provider(
        workspace,
        &fixture.anchored,
        &config,
        "gpt-fixture",
        ContextModelProfile::stub_v0(),
        &fixture.registry,
        fixture.smoke_flow(),
        &fixture.policy,
        None,
        None,
        false,
        resolve_credential,
        "",
        None,
        provider,
    )
}

#[test]
fn cancellation_at_productive_run_creation_respects_publication_boundary() {
    if run_isolated_test("WATERSHED_PRE_RUN_CREATE_CANCELLATION_CHILD") {
        return;
    }

    for cancellation_point in [
        "before-creation",
        "during-creation",
        "before-publication",
        "during-publication",
    ] {
        crate::begin_productive_operation().expect("productive operation begins");
        let (workspace, fixture) = disabled_configured_smoke_productive_execution_fixture();
        let cancel = || {
            assert_eq!(
                crate::request_productive_interrupt(),
                crate::ProductiveInterruptAction::Cancel
            );
        };
        match cancellation_point {
            "before-creation" => set_productive_pre_run_create_observer(cancel),
            "during-creation" => set_productive_run_creation_observer(cancel),
            "before-publication" => set_productive_pre_run_publish_observer(cancel),
            "during-publication" => set_productive_run_commit_observer(cancel),
            _ => unreachable!(),
        }
        let mut provider = FakeProvider::default();

        let error = run_smoke_session(
            &workspace,
            &fixture,
            || Ok(fixture.credential().clone()),
            &mut provider,
        )
        .expect_err("cancellation wins at the durable run creation boundary");
        assert!(provider.bodies.is_empty());
        let sessions = workspace_session_dir(&workspace);
        assert!(
            !sessions.exists()
                || fs::read_dir(&sessions)
                    .expect("session root reads")
                    .next()
                    .is_none(),
            "cancellation at {cancellation_point} must leave no durable conversation or Run"
        );
        assert!(matches!(error, RuntimeError::Cancelled), "{error:?}");
        assert!(!crate::settle_productive_operation());
    }
}
