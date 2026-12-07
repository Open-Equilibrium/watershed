use super::{SessionProvider, continuation::operator_profile, session_credential};
use crate::{
    runtime::{
        config_io::load_global_config,
        context::{ContextHistory, ContextModelProfile},
        conversations::{
            ConversationAttemptLog, ConversationEventWriter, ProductiveRecoveryWriter,
            append_run_attempt_intent, create_conversation_run_with_model_profile,
            read_conversation_history, set_conversation_file_sync_error_for_path_for_test,
        },
        live_events::live_event_channel,
        productive::{ProductiveExecution, execute_productive_flow_with_recovery},
        run_attempts::{RunAttemptIntent, RunAttemptKind},
        session::{
            resume_conversation_run_with_provider,
            resume_conversation_run_with_provider_and_live_events,
        },
        session_definition::session_definition_metadata,
        session_reading::SessionEventReader,
        types::{EmitMode, EventClock, RuntimeError},
    },
    tests::{
        helpers::{
            ProductiveExecutionFixture, disable_smoke_echo_tool,
            load_productive_execution_fixture_with_credential, replace_registry_text,
            write_productive_workspace_config,
        },
        productive_recovery_support::{
            InterruptingProductiveRecovery, ProductiveInterruptionPoint,
        },
        test_support::{TempWorkspace, workspace_copy},
    },
};
use proto::EventType;
use std::{fs, time::Duration};

struct ProductiveResumeFixture {
    clock: EventClock,
    definition: crate::runtime::session_definition::SessionDefinitionMetadata,
    execution_fixture: ProductiveExecutionFixture,
    model_profile: ContextModelProfile,
    workspace: TempWorkspace,
}

impl ProductiveResumeFixture {
    fn new(workspace: TempWorkspace) -> Self {
        write_productive_workspace_config(&workspace);
        let config = load_global_config().expect("productive config");
        let execution_fixture = load_productive_execution_fixture_with_credential(
            &workspace,
            "smoke-flow",
            session_credential(),
        );
        let definition = session_definition_metadata(
            &execution_fixture.registry,
            execution_fixture.smoke_flow(),
        )
        .expect("definition metadata");
        let model_profile = operator_profile();
        create_conversation_run_with_model_profile(
            &workspace,
            "conversation",
            "run",
            &definition.flow_definition_id,
            &definition.registry_hash,
            &definition.flow_definition_hash,
            ("gpt-fixture", model_profile),
        )
        .expect("conversation run creates");
        Self {
            clock: config.event_clock,
            definition,
            execution_fixture,
            model_profile,
            workspace,
        }
    }

    fn create_recovery(&self, prior_history: &ContextHistory) -> ProductiveRecoveryWriter {
        ProductiveRecoveryWriter::create(
            &self.workspace,
            "conversation",
            "run",
            &self.definition.flow_definition_id,
            &self.definition.registry_hash,
            &self.definition.flow_definition_hash,
            None,
            None,
            self.clock.base_unix_seconds,
            prior_history,
            0,
        )
        .expect("recovery header creates")
    }

    fn open_recovery_prefix(
        &self,
        prior_history: &ContextHistory,
    ) -> (
        ProductiveRecoveryWriter,
        ConversationEventWriter,
        ConversationAttemptLog,
    ) {
        let recovery = self.create_recovery(prior_history);
        let writer = ConversationEventWriter::open(&self.workspace, "conversation", "run", false)
            .expect("event writer opens");
        let attempts = ConversationAttemptLog::open(&self.workspace, "conversation", "run")
            .expect("conversation attempt log opens");
        (recovery, writer, attempts)
    }

    fn execution(&self, prior_history: ContextHistory) -> ProductiveExecution<'_> {
        ProductiveExecution {
            conversation_id: "conversation",
            clock: self.clock,
            credential: self.execution_fixture.credential(),
            model: "gpt-fixture",
            model_profile: self.model_profile,
            policy: &self.execution_fixture.policy,
            prior_history,
            registry: &self.execution_fixture.registry,
            agent_instructions: "",
            root_flow: self.execution_fixture.smoke_flow(),
            root_input: None,
            session_id: "run",
            workspace: &self.execution_fixture.anchored,
        }
    }
}

fn provider_intent(request_hash: &str) -> RunAttemptIntent {
    RunAttemptIntent {
        attempt_id: "provider-001".to_owned(),
        attempt_kind: RunAttemptKind::Provider,
        expected_enforcement: None,
        request_hash: request_hash.to_owned(),
        tool_id: None,
        timestamp: "2026-07-30T12:00:00Z".to_owned(),
    }
}

#[test]
fn paired_resume_refuses_to_redispatch_an_uncertain_productive_attempt() {
    let workspace = workspace_copy("smoke-flow");
    disable_smoke_echo_tool(&workspace);
    let fixture = ProductiveResumeFixture::new(workspace);
    append_run_attempt_intent(
        &fixture.workspace,
        "conversation",
        "run",
        &provider_intent("sha256:cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc"),
    )
    .expect("uncertain Provider intent is durable");
    let run_log = crate::tests::helpers::workspace_session_dir(&fixture.workspace)
        .join("conversation/runs/run/run-log.jsonl");
    let before = fs::read(&run_log).expect("Run Log reads before Resume");
    let mut provider = SessionProvider::default();

    let error = resume_conversation_run_with_provider(
        &fixture.workspace,
        "conversation",
        "run",
        EmitMode::Human,
        || Ok(fixture.execution_fixture.credential().clone()),
        &mut provider,
    )
    .expect_err("Resume must not automatically repeat an uncertain attempt");

    assert_eq!(error.exit_code(), 65);
    assert!(error.to_string().contains("uncertain"), "{error}");
    assert_eq!(provider.calls, 0, "provider must not redispatch");
    assert_eq!(
        fs::read(&run_log).expect("Run Log reads after rejected Resume"),
        before
    );
}

fn interrupt(fixture: &ProductiveResumeFixture, point: ProductiveInterruptionPoint) -> String {
    let prior_history = ContextHistory::default();
    let (mut recovery, mut writer, mut attempts) = fixture.open_recovery_prefix(&prior_history);
    let mut interruption = InterruptingProductiveRecovery::new(&mut recovery, point);
    let error = execute_productive_flow_with_recovery(
        fixture.execution(prior_history),
        &mut SessionProvider::default(),
        &mut attempts,
        &mut writer,
        &mut interruption,
    )
    .expect_err("interruption leaves a recovery prefix");
    writer.finish().expect("event prefix finalizes");
    error.to_string()
}

fn interrupted_before_terminal_snapshot() -> ProductiveResumeFixture {
    let workspace = workspace_copy("smoke-flow");
    disable_smoke_echo_tool(&workspace);
    let fixture = ProductiveResumeFixture::new(workspace);
    assert!(
        interrupt(&fixture, ProductiveInterruptionPoint::Terminal)
            .contains("prevents a terminal snapshot")
    );
    fixture
}

fn resume_exact_run(fixture: &ProductiveResumeFixture) -> Result<bool, RuntimeError> {
    let mut provider = SessionProvider::default();
    let output = resume_conversation_run_with_provider(
        &fixture.workspace,
        "conversation",
        "run",
        EmitMode::Human,
        || Ok(fixture.execution_fixture.credential().clone()),
        &mut provider,
    )?;
    assert_eq!(provider.calls, 0, "provider must not redispatch");
    Ok(output.failed)
}

#[test]
fn exact_productive_resume_resyncs_a_complete_recovery_record_before_publication() {
    let fixture = interrupted_before_terminal_snapshot();
    let run = crate::tests::helpers::workspace_session_dir(&fixture.workspace)
        .join("conversation/runs/run");
    let recovery_path = run.join("recovery.jsonl");
    let history_path = conversation_history_path(&fixture);
    let history_before = fs::read(&history_path).expect("history prefix reads");
    let mut resumed_recovery =
        ProductiveRecoveryWriter::open_for_resume(&fixture.workspace, "conversation", "run")
            .expect("recovery snapshot reopens before the injected append failure");
    let mut resumed_writer = ConversationEventWriter::open_for_recovery(
        &fixture.workspace,
        "conversation",
        "run",
        false,
        None,
    )
    .expect("recovery event writer opens");
    let mut resumed_attempts =
        ConversationAttemptLog::open(&fixture.workspace, "conversation", "run")
            .expect("recovery attempt log opens");
    set_conversation_file_sync_error_for_path_for_test(&recovery_path, std::io::ErrorKind::Other);
    let mut first_retry_provider = SessionProvider::default();
    let error = execute_productive_flow_with_recovery(
        fixture.execution(ContextHistory::default()),
        &mut first_retry_provider,
        &mut resumed_attempts,
        &mut resumed_writer,
        &mut resumed_recovery,
    )
    .expect_err("terminal recovery target sync failure is reported");
    resumed_writer
        .finish()
        .expect("event prefix finalizes after failed terminal recovery sync");
    drop(resumed_recovery);
    assert!(
        error
            .to_string()
            .contains("injected conversation file synchronization failure"),
        "{error}"
    );
    assert_eq!(
        first_retry_provider.calls, 0,
        "provider must not redispatch"
    );
    assert_eq!(
        fs::read(&history_path).expect("history remains readable"),
        history_before
    );
    let recovery_records = fs::read_to_string(&recovery_path)
        .expect("visible recovery prefix reads")
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).expect("record parses"))
        .collect::<Vec<_>>();
    assert_eq!(
        recovery_records
            .last()
            .and_then(|record| record["record_type"].as_str()),
        Some("terminal")
    );
    let mut reader =
        SessionEventReader::open_conversation_run(&fixture.workspace, "conversation", "run")
            .expect("incomplete run opens");
    let events_after_first_failure = reader.read_after(0).expect("event prefix reads");
    assert_ne!(
        events_after_first_failure
            .last()
            .map(|event| event.event_type),
        Some(EventType::SessionCompleted)
    );

    set_conversation_file_sync_error_for_path_for_test(&recovery_path, std::io::ErrorKind::Other);
    let events_before_reopen = fs::read(run.join("events.jsonl")).expect("event prefix reads");
    let mut second_retry_provider = SessionProvider::default();
    let error = resume_conversation_run_with_provider(
        &fixture.workspace,
        "conversation",
        "run",
        EmitMode::Human,
        || Ok(fixture.execution_fixture.credential().clone()),
        &mut second_retry_provider,
    )
    .expect_err("reopen must resynchronize the visible terminal record");
    assert!(
        error
            .to_string()
            .contains("injected conversation file synchronization failure"),
        "{error}"
    );
    assert_eq!(
        second_retry_provider.calls, 0,
        "provider must not redispatch"
    );
    assert_eq!(
        fs::read(run.join("events.jsonl")).expect("event prefix remains readable"),
        events_before_reopen
    );
    assert_eq!(
        fs::read(&history_path).expect("history remains readable"),
        history_before
    );

    assert!(
        !resume_exact_run(&fixture).expect("the synchronized terminal record resumes exactly once")
    );
    let mut reader =
        SessionEventReader::open_conversation_run(&fixture.workspace, "conversation", "run")
            .expect("completed run opens");
    let events = reader.read_after(0).expect("completed run reads");
    assert_eq!(
        events
            .iter()
            .filter(|event| event.event_type == EventType::SessionCompleted)
            .count(),
        1
    );
    assert_eq!(
        read_conversation_history(&fixture.workspace, "conversation")
            .expect("conversation history")
            .len(),
        1
    );
}

#[test]
fn exact_productive_resume_announces_committed_failure_before_returning_error() {
    let workspace = workspace_copy("smoke-flow");
    replace_registry_text(
        &workspace,
        "phases/smoke.yaml",
        "tool_refs: [echo]\n  output:\n    type: string",
        "tool_refs: []\n  output:\n    type: string\n  loop:\n    max_iterations: 1\n    until:\n      path: []\n      equals:\n        type: string\n        value: done",
    );
    let fixture = ProductiveResumeFixture::new(workspace);
    interrupt(&fixture, ProductiveInterruptionPoint::Phase);

    let (notifier, receiver) = live_event_channel();
    let mut recovery_provider = SessionProvider::default();
    let error = resume_conversation_run_with_provider_and_live_events(
        &fixture.workspace,
        "conversation",
        "run",
        fixture.execution_fixture.credential(),
        &mut recovery_provider,
        notifier,
    )
    .expect_err("loop exhaustion returns the committed terminal error");

    assert!(error.to_string().contains("max_iterations"), "{error}");
    let notification = receiver
        .recv_timeout(Duration::from_secs(1))
        .expect("committed recovery failure is announced");
    assert_eq!(
        notification.conversation_id.as_deref(),
        Some("conversation")
    );
    assert_eq!(notification.session_id, "run");
    let mut reader =
        SessionEventReader::open_conversation_run(&fixture.workspace, "conversation", "run")
            .expect("recovered run opens");
    let events = reader.read_after(0).expect("recovered run reads");
    assert_eq!(
        events.last().map(|event| event.event_type),
        Some(EventType::SessionFailed)
    );
    assert_eq!(
        receiver.highest_committed_sequence(),
        events.last().expect("terminal event exists").sequence
    );
    assert_eq!(recovery_provider.calls, 0, "provider must not redispatch");
}

fn conversation_history_path(fixture: &ProductiveResumeFixture) -> std::path::PathBuf {
    crate::tests::helpers::workspace_session_dir(&fixture.workspace)
        .join("conversation/history.jsonl")
}
