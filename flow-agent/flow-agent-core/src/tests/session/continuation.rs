use super::{SessionProvider, session_credential};
use crate::{
    runtime::{
        config_io::load_global_config,
        context::{CONTEXT_SAFETY_MARGIN, ContextModelProfile, OPERATOR_MODEL_PROFILE_ID},
        conversations::{
            append_productive_run_checkpoint, conversation_status_page,
            create_conversation_run_with_model_profile,
        },
        fs_guards::AnchoredWorkspace,
        instructions::read_workspace_agent_instructions,
        live_events::live_event_channel,
        productive::{ProductiveProvider, ProviderCredential},
        session::{continue_conversation_with_provider, run_productive_session_with_provider},
        session_reading::SessionEventReader,
    },
    tests::{
        conversations::{write_terminal_recovery_snapshot, write_terminal_run},
        helpers::{
            ProductiveExecutionFixture, disabled_configured_smoke_productive_execution_fixture,
            empty_workspace, write_productive_workspace_config,
        },
        test_support::workspace_copy,
    },
};
use proto::EventType;
use std::{fs, path::Path};

pub(super) fn operator_profile() -> ContextModelProfile {
    ContextModelProfile {
        context_limit: 128_000,
        id: OPERATOR_MODEL_PROFILE_ID,
        output_reserve: 16_384,
        safety_margin: CONTEXT_SAFETY_MARGIN,
    }
}

fn start_conversation<P: ProductiveProvider>(
    workspace: &Path,
    fixture: &ProductiveExecutionFixture,
    provider: &mut P,
) {
    let config = load_global_config().expect("productive config");
    let credential = fixture.credential();
    run_productive_session_with_provider(
        workspace,
        &fixture.anchored,
        &config,
        "gpt-fixture",
        operator_profile(),
        &fixture.registry,
        fixture.smoke_flow(),
        &fixture.policy,
        None,
        None,
        false,
        || Ok(credential.clone()),
        "Agent guidance.",
        None,
        provider,
    )
    .expect("initial productive run completes");
}

#[test]
fn productive_continuation_rejects_missing_or_mismatched_parent_profile_before_provider() {
    let (workspace, fixture) = disabled_configured_smoke_productive_execution_fixture();
    let config = load_global_config().expect("productive config");
    let registry = &fixture.registry;
    let flow = fixture.smoke_flow();
    let credential = fixture.credential();
    let mut initial_provider = SessionProvider::default();
    let initial = run_productive_session_with_provider(
        &workspace,
        &fixture.anchored,
        &config,
        "gpt-fixture",
        operator_profile(),
        registry,
        flow,
        &fixture.policy,
        None,
        None,
        false,
        || Ok(credential.clone()),
        "",
        None,
        &mut initial_provider,
    )
    .expect("initial productive run completes");
    assert_eq!(initial_provider.calls, 1);
    let run_log = crate::tests::helpers::workspace_session_dir(&workspace)
        .join(&initial.session_id)
        .join("runs")
        .join(&initial.session_id)
        .join("run-log.jsonl");
    let original = fs::read_to_string(&run_log).expect("Run Log reads");
    let (definition, records) = original
        .split_once('\n')
        .expect("Run Log begins with its definition");

    for case in ["missing", "mismatched"] {
        let mut definition: serde_json::Value =
            serde_json::from_str(definition).expect("definition parses");
        let fields = definition.as_object_mut().expect("definition is an object");
        if case == "missing" {
            for field in [
                "model",
                "model_profile_id",
                "model_context_limit",
                "output_reserve",
                "safety_margin",
            ] {
                fields.remove(field);
            }
        } else {
            fields.insert("model".to_owned(), "gpt-different".into());
        }
        let definition = proto::canonical_json(&definition).expect("definition canonicalizes");
        fs::write(&run_log, format!("{definition}\n{records}"))
            .expect("invalid profile fixture writes");

        let mut continuation_provider = SessionProvider::default();
        let error = continue_conversation_with_provider(
            &workspace,
            &initial.session_id,
            None,
            None,
            None,
            false,
            || Ok(credential.clone()),
            &mut continuation_provider,
        )
        .expect_err("productive parent profile is required to match");
        assert!(
            error
                .to_string()
                .contains("model profile does not match the recorded Run"),
            "{case}: {error}"
        );
        assert_eq!(continuation_provider.calls, 0, "{case}");
    }
}

#[test]
fn workspace_agent_instructions_refuse_symlinks() {
    use std::os::unix::fs::symlink;

    let workspace = empty_workspace("workspace-instructions-symlink");
    fs::write(workspace.join("real-agents.md"), "Workspace guidance.\n")
        .expect("target instructions write");
    symlink("real-agents.md", workspace.join("AGENTS.md")).expect("symlink fixture creates");
    let anchored = AnchoredWorkspace::open(&workspace).expect("workspace anchors");
    assert!(read_workspace_agent_instructions(&anchored).is_err());
}

#[test]
fn productive_continuation_uses_the_selected_history_input_and_live_checkpoint_stream() {
    let (workspace, fixture) = disabled_configured_smoke_productive_execution_fixture();
    let credential = fixture.credential();
    let mut provider = SessionProvider::default();

    start_conversation(&workspace, &fixture, &mut provider);
    let page = conversation_status_page(&workspace, None).expect("conversation status");
    let conversation_id = page.conversations[0].conversation_id.clone();
    let selected_entry = page.conversations[0]
        .latest_entry_id
        .clone()
        .expect("latest entry");
    let (notifier, receiver) = live_event_channel();

    let output = continue_conversation_with_provider(
        &workspace,
        &conversation_id,
        Some(&selected_entry),
        Some(core_script::FlowValue::String(
            "operator follow-up".to_owned(),
        )),
        Some(notifier),
        false,
        || Ok(credential.clone()),
        &mut provider,
    )
    .expect("productive continuation completes");

    assert!(!output.failed);
    assert!(
        output.stdout.starts_with("flow smoke-flow (conversation "),
        "notifier-backed execution must not retain canonical JSONL in memory"
    );
    let mut reader =
        SessionEventReader::open_conversation_run(&workspace, &conversation_id, &output.session_id)
            .expect("continuation Run opens");
    let events = reader.read_after(0).expect("continuation Run reads");
    assert_eq!(events.len(), output.event_count);
    assert_eq!(
        events.last().map(|event| event.event_type),
        Some(EventType::SessionCompleted)
    );
    assert_eq!(
        receiver.highest_committed_sequence(),
        events.last().expect("terminal event exists").sequence
    );
    assert_eq!(provider.calls, 2);
    let page = conversation_status_page(&workspace, None).expect("updated conversation status");
    assert_eq!(page.conversations[0].run_count, 2);
    assert_ne!(
        page.conversations[0].latest_entry_id.as_deref(),
        Some(selected_entry.as_str())
    );
}

#[test]
fn conversation_continuation_rejects_registry_drift_before_auth_or_run_creation() {
    let workspace = workspace_copy("smoke-flow");
    write_productive_workspace_config(&workspace);
    create_conversation_run_with_model_profile(
        &workspace,
        "review",
        "review",
        "smoke-flow",
        "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        "sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
        ("gpt-fixture", operator_profile()),
    )
    .expect("recorded run is created");
    write_terminal_run(&workspace, "review", "review");
    append_productive_run_checkpoint(
        &workspace,
        "review",
        "review",
        None,
        &write_terminal_recovery_snapshot(&workspace, "review", "review"),
        2,
        "2026-07-30T12:00:01Z",
    )
    .expect("root checkpoint appends");

    let mut provider = SessionProvider::default();
    let error = continue_conversation_with_provider(
        &workspace,
        "review",
        None,
        None,
        None,
        false,
        || Ok(ProviderCredential::OpenAiCodex(session_credential())),
        &mut provider,
    )
    .expect_err("registry drift must reject continuation");
    assert!(error.to_string().contains("registry drift"), "{error}");
    assert_eq!(provider.calls, 0, "preflight must not call the provider");
    assert!(
        !crate::tests::helpers::workspace_session_dir(&workspace)
            .join("review/runs/review-2")
            .exists(),
        "preflight rejection must not create a run"
    );
}
