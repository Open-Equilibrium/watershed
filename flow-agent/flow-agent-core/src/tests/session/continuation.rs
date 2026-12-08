use crate::{
    runtime::{
        context::{CONTEXT_SAFETY_MARGIN, ContextModelProfile, OPERATOR_MODEL_PROFILE_ID},
        fs_guards::AnchoredWorkspace,
        instructions::read_workspace_agent_instructions,
    },
    tests::helpers::empty_workspace,
};
use std::fs;

pub(super) fn operator_profile() -> ContextModelProfile {
    ContextModelProfile {
        context_limit: 128_000,
        id: OPERATOR_MODEL_PROFILE_ID,
        output_reserve: 16_384,
        safety_margin: CONTEXT_SAFETY_MARGIN,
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
