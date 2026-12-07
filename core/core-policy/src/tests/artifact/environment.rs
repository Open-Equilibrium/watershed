use super::valid_policy_artifact;

#[test]
fn policy_artifact_checks_environment_allow_grammar_not_semantics() {
    let too_long = "A".repeat(65);
    for (name, valid) in [
        ("_A1", true),
        ("CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUNNER", true),
        ("LD_PRELOAD", true),
        ("OPENAI_API_KEY", true),
        ("PATH", true),
        ("", false),
        ("lowercase", false),
        ("A-B", false),
        ("1INVALID", false),
        (too_long.as_str(), false),
    ] {
        let mut artifact = valid_policy_artifact("environment-tool");
        artifact.commands[0].environment.allow = vec![name.to_owned()];
        assert_eq!(artifact.validate().is_ok(), valid, "{name:?}");
    }
}
