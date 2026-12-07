use super::super::load::parse_registry_block;
use proptest::prelude::*;

proptest! {
    #[test]
    fn parser_never_panics_on_arbitrary_utf8(
        source in prop::collection::vec(any::<char>(), 0..1024)
            .prop_map(|chars| chars.into_iter().collect::<String>())
    ) {
        let _ = parse_registry_block("property.yaml", &source);
    }
}

#[test]
fn parser_enforces_registry_schema() {
    let tool =
        include_str!("../../../../flow-agent/fixtures/hello-flow/registry/tools/read-file.yaml");
    let instruction = include_str!(
        "../../../../flow-agent/fixtures/hello-flow/registry/instructions/inspect-input.yaml"
    );
    let phase =
        include_str!("../../../../flow-agent/fixtures/hello-flow/registry/phases/inspect.yaml");
    let flow_block =
        include_str!("../../../../flow-agent/fixtures/hello-flow/registry/flows/hello-flow.yaml");
    for (case, source) in [
        tool.replacen("id: read-file", "id: ReadFile", 1),
        tool.replace("command_id: agent-read", "command_id: AgentRead"),
        tool.replace("name: \"--file\"", "name: file"),
        tool.replace(
            "      max_length: 128\n",
            "      max_length: 128\n    - name: \"--file\"\n      value_type: none\n      required: false\n",
        ),
        tool.replace("value_type: workspace-relative-path", "value_type: string")
            .replace("      max_length: 128\n", ""),
        instruction.replace(
            "prompt: \"Read the selected input and report only deterministic facts.\"",
            "prompt: \"\"",
        ),
        phase.replace("  output:\n    type: string\n", ""),
        flow_block.replace("phase_refs: [inspect, summarize]", "phase_refs: []"),
    ]
    .into_iter()
    .enumerate()
    {
        assert!(
            parse_registry_block("invalid.yaml", &source).is_err(),
            "case {case}"
        );
    }
}
