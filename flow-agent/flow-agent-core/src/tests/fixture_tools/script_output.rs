use super::super::{helpers::empty_workspace, support::assert_denied};
use crate::runtime::{
    fixture_tools::{
        anchored_workspace_write_path, replace_script_output_atomically,
        set_script_output_publish_observer,
    },
    fs_guards::{AnchoredFile, replacement_temp_path},
};
use std::{fs, path::Path, thread};

mod target;

fn result_target(workspace: &Path) -> AnchoredFile {
    anchored_workspace_write_path(workspace, "out/result.txt", true)
        .expect("target resolves")
        .expect("target parent exists")
}

#[test]
fn rejects_existing_target_without_changing_it_or_allocating_a_temp() {
    use std::os::unix::fs::PermissionsExt as _;

    let workspace = empty_workspace("script-replacement-mode");
    fs::create_dir(workspace.join("out")).expect("output directory created");
    let output = workspace.join("out/result.txt");
    fs::write(&output, "old").expect("original output written");
    fs::set_permissions(&output, fs::Permissions::from_mode(0o600))
        .expect("restrictive output mode configured");
    let target = result_target(&workspace);
    let temp = replacement_temp_path(&output, 0).expect("temp path derives");

    let err =
        replace_script_output_atomically(&target, b"new").expect_err("existing output must reject");
    assert_denied(
        err,
        core_policy::DenyReasonCode::WriteDenied,
        "already exists",
    );

    let mode = fs::metadata(&output)
        .expect("original metadata reads")
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600);
    assert_eq!(fs::read(&output).expect("original output reads"), b"old");
    assert!(!temp.exists(), "replacement temp must not be created");
}

#[test]
fn concurrent_publication_is_create_only() {
    use std::sync::{Arc, Barrier};

    let workspace = empty_workspace("script-output-create-only-race");
    fs::create_dir(workspace.join("out")).expect("output directory created");
    let target = result_target(&workspace);
    let barrier = Arc::new(Barrier::new(2));
    let handles = [b"first".as_slice(), b"second".as_slice()].map(|contents| {
        let target = target.clone();
        let barrier = Arc::clone(&barrier);
        thread::spawn(move || {
            set_script_output_publish_observer(move || {
                barrier.wait();
            });
            replace_script_output_atomically(&target, contents).map(|()| contents)
        })
    });
    let results = handles.map(|handle| handle.join().expect("writer thread joins"));
    let winner = results
        .iter()
        .filter_map(|result| result.as_ref().ok().copied())
        .collect::<Vec<_>>();

    assert_eq!(winner.len(), 1, "exactly one create-only publish must win");
    let loser = results
        .into_iter()
        .find_map(Result::err)
        .expect("one publication must reject");
    assert_denied(
        loser,
        core_policy::DenyReasonCode::WriteDenied,
        "already exists",
    );
    assert_eq!(
        fs::read(target.diagnostic_path()).expect("winning output reads"),
        winner[0]
    );
}
