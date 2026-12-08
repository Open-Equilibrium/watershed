use super::{SessionProvider, continuation::operator_profile, session_credential};
use crate::{
    runtime::{
        config_io::load_global_config,
        context::{ContextHistory, ContextModelProfile},
        conversations::{
            ConversationAttemptLog, ConversationEventWriter, ProductiveRecoveryWriter,
            create_conversation_run_with_model_profile,
        },
        live_events::live_event_channel,
        productive::{ProductiveExecution, execute_productive_flow_with_recovery},
        session::resume_conversation_run_with_provider_and_live_events,
        session_definition::session_definition_metadata,
        session_reading::SessionEventReader,
        types::EventClock,
    },
    tests::{
        helpers::{
            ProductiveExecutionFixture, load_productive_execution_fixture_with_credential,
            replace_registry_text, write_productive_workspace_config,
        },
        productive_recovery_support::{
            InterruptingProductiveRecovery, ProductiveInterruptionPoint,
        },
        test_support::{TempWorkspace, workspace_copy},
    },
};
use proto::EventType;
use std::time::Duration;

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
