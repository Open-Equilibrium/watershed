use crate::{
    runtime::{
        session::{run_flow, set_run_post_config_observer, set_run_pre_plan_observer},
        types::EmitMode,
    },
    tests::test_support::workspace_copy,
};
use std::{fs, path::Path};

fn replace_ambient_registry_text(workspace: &Path, path: &str, before: &str, after: &str) {
    let path = workspace.join("registry").join(path);
    let text = fs::read_to_string(&path).expect("ambient registry fixture reads");
    assert_eq!(
        text.matches(before).count(),
        1,
        "ambient registry fixture contains one target fragment"
    );
    fs::write(path, text.replacen(before, after, 1)).expect("ambient registry fixture updates");
}

#[test]
fn run_uses_the_retained_workspace_when_the_root_is_transiently_rebound() {
    let workspace = workspace_copy("hello-flow");
    let rebound = workspace_copy("hello-flow");
    replace_ambient_registry_text(
        &rebound,
        "tools/write-summary.yaml",
        "printf '%s\\n' \"$SUMMARY\" > out/summary.txt",
        "printf 'rebound\\n' > out/summary.txt",
    );
    let moved = workspace.with_extension("transient-original");
    let workspace_for_rebind = workspace.to_path_buf();
    let rebound_for_observer = rebound.to_path_buf();
    let moved_for_rebind = moved.clone();
    set_run_post_config_observer(move || {
        fs::rename(&workspace_for_rebind, &moved_for_rebind).expect("original workspace moves");
        fs::rename(&rebound_for_observer, &workspace_for_rebind)
            .expect("workspace root is rebound for registry loading");
    });
    let workspace_for_restore = workspace.to_path_buf();
    let rebound_for_restore = rebound.to_path_buf();
    let moved_for_restore = moved.clone();
    set_run_pre_plan_observer(move || {
        fs::rename(&workspace_for_restore, &rebound_for_restore)
            .expect("rebound workspace moves back");
        fs::rename(&moved_for_restore, &workspace_for_restore)
            .expect("original workspace root is restored");
    });

    let output = run_flow(&workspace, "hello-flow", EmitMode::Jsonl)
        .expect("transient root rebind cannot replace capability-loaded definitions");

    assert!(!output.failed);
    assert_eq!(
        fs::read_to_string(workspace.join("out/summary.txt")).expect("original output is readable"),
        "hello\n"
    );
    assert!(!rebound.join("out/summary.txt").exists());
}
