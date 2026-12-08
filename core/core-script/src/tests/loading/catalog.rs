use super::super::super::model::{FlowBlock, PhaseBlock, RegistryBlock};
use super::super::{assert_missing_reference, starting_phase, test_flow, test_phase};

#[test]
fn registry_reference_validation_reports_each_missing_reference_shape() {
    for (reference_kind, blocks) in [
        (
            "instruction",
            vec![RegistryBlock::Phase(PhaseBlock {
                instruction_refs: vec!["missing-instruction".to_owned()],
                ..test_phase()
            })],
        ),
        (
            "tool",
            vec![RegistryBlock::Phase(PhaseBlock {
                tool_refs: vec!["missing-tool".to_owned()],
                ..test_phase()
            })],
        ),
        (
            "phase",
            vec![RegistryBlock::Flow(FlowBlock {
                phase_refs: vec!["missing-phase".to_owned()],
                ..test_flow()
            })],
        ),
        (
            "flow",
            vec![
                RegistryBlock::Phase(starting_phase("phase", vec!["missing-flow".to_owned()])),
                RegistryBlock::Flow(test_flow()),
            ],
        ),
    ] {
        assert_missing_reference(blocks, reference_kind);
    }
}
