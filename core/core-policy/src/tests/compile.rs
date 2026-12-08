use super::fixture_registry;
use crate::{PolicyArtifact, canonical_artifact_json, compile_policy_artifact};
use std::{fs, path::Path};

#[test]
fn policy_compiler_matches_canonical_fixtures() {
    for fixture in ["smoke-flow", "hello-flow"] {
        let registry = fixture_registry(fixture, fixture);

        let expected = fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("fixtures")
                .join(fixture)
                .join("policy.json"),
        )
        .expect("expected policy fixture is readable");
        let expected_artifact: PolicyArtifact =
            serde_json::from_str(&expected).expect("expected policy fixture parses");

        let artifact =
            compile_policy_artifact(&registry, fixture).expect("policy artifact compiles");
        let actual = canonical_artifact_json(&artifact).expect("artifact serializes");

        assert_eq!(actual, expected, "{fixture}");
        assert_eq!(artifact, expected_artifact, "{fixture}");
    }
}
