use super::test_support::{session_home_path, workspace_copy};
use crate::runtime::{
    config_io::{ExecutionBackend, GlobalConfig, load_global_config, require_execution_backend},
    context::{CONTEXT_SAFETY_MARGIN, ContextModelProfile, OPERATOR_MODEL_PROFILE_ID},
    session::run_flow,
    types::{EmitMode, EventClock, RuntimeError},
};
use std::{fs, path::PathBuf};

fn global_config_path() -> PathBuf {
    let path = session_home_path().join("config.yaml");
    if !path.is_file() {
        crate::initialize_global_config(None).expect("isolated global Flow authority initializes");
    }
    path
}

fn write_global_config(source: impl AsRef<str>) {
    fs::write(global_config_path(), source.as_ref()).expect("global config written");
}

#[test]
fn unfinished_global_initialization_fails_before_session_mutation() {
    let workspace = workspace_copy("smoke-flow");
    fs::write(session_home_path().join(".flow-init.json"), "{}\n")
        .expect("conflicting transaction marker writes");

    let error = run_flow(&workspace, "smoke-flow", EmitMode::Jsonl)
        .expect_err("conflicting global state fails closed");

    assert!(
        error.to_string().contains("unfinished initialization"),
        "{error}"
    );
    assert!(!crate::tests::helpers::workspace_session_dir(&workspace).exists());
}

#[test]
fn live_global_config_requires_one_explicit_bounded_provider_and_model() {
    for (source, expected) in [
        ("registry_root: registry\n", "requires provider"),
        (
            "provider: openai-codex\nregistry_root: registry\n",
            "requires model",
        ),
        (
            "model: gpt-fixture\nprovider: openai-codex\nregistry_root: registry\n",
            "requires model_context_limit",
        ),
        (
            "model: gpt-fixture\nmodel_context_limit: 128000\nprovider: openai-codex\nregistry_root: registry\n",
            "requires output_reserve",
        ),
        (
            "model: gpt-fixture\nprovider: another\nregistry_root: registry\n",
            "unsupported FLOW_AGENT_HOME/config.yaml provider",
        ),
        (
            "model: ''\nprovider: openai-codex\nregistry_root: registry\n",
            "requires model",
        ),
    ] {
        write_global_config(source);
        let config = load_global_config().expect("configuration parses for authoring");
        assert!(
            matches!(
                require_execution_backend(&config),
                Err(RuntimeError::Usage(message)) if message.contains(expected)
            ),
            "{source}"
        );
    }

    write_global_config(format!(
        "model: {}\nprovider: openai-codex\nregistry_root: registry\n",
        "m".repeat(257)
    ));
    let config = load_global_config().expect("configuration parses for authoring");
    assert!(matches!(
        require_execution_backend(&config),
        Err(RuntimeError::Usage(message)) if message.contains("at most 256 Unicode scalars")
    ));

    write_global_config(
        "model: gpt-fixture\nmodel_context_limit: 128000\noutput_reserve: 16384\nprovider: openai-codex\nregistry_root: registry\n",
    );
    let config = load_global_config().expect("productive config parses");
    assert_eq!(
        require_execution_backend(&config).expect("productive backend resolves"),
        ExecutionBackend::OpenAiCodex {
            model: "gpt-fixture".to_owned(),
            model_profile: ContextModelProfile {
                context_limit: 128000,
                id: "operator-model-v0",
                output_reserve: 16384,
                safety_margin: CONTEXT_SAFETY_MARGIN,
            },
        }
    );

    write_global_config(
        "model: gpt-fixture\nmodel_context_limit: 20480\noutput_reserve: 16384\nprovider: openai-codex\nregistry_root: registry\n",
    );
    let config = load_global_config().expect("configuration parses for authoring");
    assert!(matches!(
        require_execution_backend(&config),
        Err(RuntimeError::Usage(message)) if message.contains("must leave a positive input budget")
    ));
}

#[test]
fn fixture_global_config_rejects_productive_backend_fields() {
    for field in ["provider: openai-codex", "model: gpt-fixture"] {
        write_global_config(format!(
            "fixture_profile: stub-model\nregistry_root: registry\nstub_model: deterministic\n{field}\n"
        ));
        let config = load_global_config().expect("mixed fixture config parses");
        assert!(matches!(
            require_execution_backend(&config),
            Err(RuntimeError::Usage(message))
                if message.contains("fixture profiles must not declare productive")
        ));
    }
}

#[test]
fn productive_model_validation_counts_unicode_scalars_and_rejects_controls() {
    let config = |model: &str| GlobalConfig {
        event_clock: EventClock::wall_clock(),
        model: Some(model.to_owned()),
        model_context_limit: Some(128000),
        output_reserve: Some(16384),
        provider: Some("openai-codex".to_owned()),
        registry_root: PathBuf::from("registry"),
        stub_model_fixture_profile: false,
    };

    assert!(matches!(
        require_execution_backend(&config("")),
        Err(RuntimeError::Usage(message)) if message.contains("at least one Unicode scalar")
    ));
    assert!(matches!(
        require_execution_backend(&config("model\nname")),
        Err(RuntimeError::Usage(message)) if message.contains("control characters")
    ));
    assert_eq!(
        require_execution_backend(&config(&"🦀".repeat(256)))
            .expect("256 Unicode scalars are accepted"),
        ExecutionBackend::OpenAiCodex {
            model: "🦀".repeat(256),
            model_profile: ContextModelProfile {
                context_limit: 128000,
                id: OPERATOR_MODEL_PROFILE_ID,
                output_reserve: 16384,
                safety_margin: CONTEXT_SAFETY_MARGIN,
            },
        }
    );
}
