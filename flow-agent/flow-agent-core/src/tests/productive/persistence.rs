use super::super::{
    helpers::{
        ProductiveExecutionFixture, configured_smoke_productive_execution_fixture,
        disabled_configured_smoke_productive_execution_fixture, workspace_session_dir,
    },
    productive_recovery_support::{InterruptingProductiveRecovery, ProductiveInterruptionPoint},
    support::run_isolated_test,
};
use super::support::{
    FakeProvider, FakeToolExecutor, ScriptedProvider, smoke_productive_execution_fixture,
    string_provider_turn,
};
use crate::runtime::{
    config_io::load_global_config,
    context::{ContextHistory, ContextModelProfile},
    conversations::{
        ConversationAttemptLog, ConversationEventWriter, ProductiveRecoveryWriter,
        create_conversation_run, inspect_run_attempts, reserve_conversation_run_recovery,
        set_productive_run_creation_observer,
    },
    openai_codex::{ProviderToolCall, ProviderTurn},
    productive::{
        ProductiveExecution, ProductiveProvider, ProviderCredential,
        execute_productive_flow_with_tool_executor_and_recovery,
    },
    run_attempts::RunAttemptKind,
    session::{
        execute_reserved_productive_recovery, run_productive_session_with_provider,
        set_productive_pre_run_create_observer, set_productive_pre_run_publish_observer,
        set_productive_run_commit_observer,
    },
    session_definition::session_definition_metadata,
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
fn missing_selected_executor_fails_before_provider_dispatch_or_run_reservation() {
    if crate::tests::test_support::run_current_test_isolated_session_home() {
        return;
    }
    let (workspace, fixture) = smoke_productive_execution_fixture();
    #[cfg(target_os = "linux")]
    unsafe {
        std::env::set_var("XDG_CONFIG_HOME", workspace.join("platform-config"));
    }
    #[cfg(target_os = "macos")]
    unsafe {
        std::env::set_var("HOME", &*workspace);
    }
    let missing_executor = workspace.join("removed-custom-executor");
    crate::runtime::executor::ExecutorConfigStore::platform_default()
        .expect("isolated Executor configuration opens")
        .configure(&missing_executor)
        .expect("a persisted selection can outlive its installed executable");
    let mut provider = FakeProvider::default();

    let error = run_smoke_session(
        &workspace,
        &fixture,
        || panic!("missing Executor must fail before credential resolution"),
        &mut provider,
    )
    .expect_err("missing selected Executor must reject execution before reservation");

    assert!(matches!(
        error,
        RuntimeError::Executor(ref failure)
            if failure.code() == proto::ExecutorErrorCodeV0::Unavailable
    ));
    assert!(
        error
            .to_string()
            .contains("executable is missing or unsafe"),
        "{error}"
    );
    assert!(provider.bodies.is_empty(), "the provider must not dispatch");
    assert!(
        !workspace_session_dir(&workspace)
            .join("conversation")
            .exists(),
        "missing Executor must not create a durable conversation reservation"
    );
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

#[test]
fn productive_recovery_reuses_committed_provider_and_tool_attempts_without_redispatch() {
    let (workspace, fixture) = configured_smoke_productive_execution_fixture();
    let config = load_global_config().expect("productive config");
    let flow = fixture.smoke_flow();
    let definition =
        session_definition_metadata(&fixture.registry, flow).expect("definition metadata");
    let prior_history = ContextHistory::default();
    create_conversation_run(
        &workspace,
        "conversation",
        "run",
        &definition.flow_definition_id,
        &definition.registry_hash,
        &definition.flow_definition_hash,
    )
    .expect("conversation run");
    let mut recovery = ProductiveRecoveryWriter::create(
        &workspace,
        "conversation",
        "run",
        &definition.flow_definition_id,
        &definition.registry_hash,
        &definition.flow_definition_hash,
        None,
        None,
        config.event_clock.base_unix_seconds,
        &prior_history,
        0,
    )
    .expect("recovery header");
    let mut writer = ConversationEventWriter::open(&workspace, "conversation", "run", false)
        .expect("conversation event writer");
    let mut attempts = ConversationAttemptLog::open(&workspace, "conversation", "run")
        .expect("conversation attempt log opens");
    let mut initial_provider = ScriptedProvider::new([
        ProviderTurn {
            token_usage: None,
            response_id: "response-tool".to_owned(),
            output_text: String::new(),
            retained_items: vec![serde_json::json!({
                "arguments": "{}",
                "call_id": "call-1",
                "name": "echo",
                "type": "function_call",
            })],
            tool_calls: vec![ProviderToolCall {
                call_id: "call-1".to_owned(),
                name: "echo".to_owned(),
                arguments: "{}".to_owned(),
            }],
        },
        string_provider_turn("response-final", "after-tool"),
    ]);
    let mut tools = FakeToolExecutor::default();
    {
        let mut interruption =
            InterruptingProductiveRecovery::new(&mut recovery, ProductiveInterruptionPoint::Phase);
        execute_productive_flow_with_tool_executor_and_recovery(
            ProductiveExecution {
                clock: config.event_clock,
                prior_history,
                agent_instructions: "Agent guidance.",
                ..fixture.execution(flow, "run")
            },
            &mut initial_provider,
            &mut attempts,
            &mut writer,
            &mut tools,
            &mut interruption,
        )
        .expect_err("fixture interruption leaves a recoverable Tool attempt");
    }
    writer.finish().expect("event prefix finalizes");
    drop(recovery);
    assert_eq!(initial_provider.bodies.len(), 2);
    assert_eq!(tools.invocations.len(), 1);

    let mut recovery_provider = ScriptedProvider::new([]);
    let reservation = reserve_conversation_run_recovery(&workspace, "conversation", "run")
        .expect("interrupted run reserves for exact recovery");
    let execution = ProductiveExecution {
        agent_instructions: "Agent guidance.",
        ..fixture.execution(flow, "run")
    };
    let output = execute_reserved_productive_recovery(
        &workspace,
        execution.workspace,
        execution.model,
        execution.model_profile,
        execution.registry,
        execution.root_flow,
        execution.policy,
        false,
        execution.credential,
        execution.agent_instructions,
        &mut recovery_provider,
        &mut tools,
        &reservation,
        None,
    )
    .expect("exact recovery completes");
    reservation
        .release()
        .expect("recovery reservation releases");

    assert!(!output.failed);
    assert!(
        recovery_provider.bodies.is_empty(),
        "provider must not rerun"
    );
    assert_eq!(tools.invocations.len(), 1, "Tool must not rerun");
    let recovered_attempts =
        inspect_run_attempts(&workspace, "conversation", "run").expect("attempts");
    assert_eq!(recovered_attempts.len(), 3);
    assert_eq!(
        recovered_attempts
            .iter()
            .filter(|attempt| attempt.attempt_kind == RunAttemptKind::Tool)
            .count(),
        1
    );
}
