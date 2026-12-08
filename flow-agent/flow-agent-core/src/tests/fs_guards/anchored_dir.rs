use super::super::helpers::empty_workspace;
use crate::runtime::fs_guards::set_private_directory_open_observer;
use crate::runtime::fs_guards::validate_unix_private_directory_metadata;
use crate::runtime::fs_guards::{AnchoredDir, DirectoryErrorMode};
use crate::runtime::types::RuntimeError;
use std::{ffi::OsStr, fs, path::Path};

fn private_dir(path: &Path) {
    use std::os::unix::fs::PermissionsExt as _;

    fs::create_dir(path).expect("private directory created");
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).expect("private permissions set");
}

fn assert_symlink_open_race_is_denied(label: &str, leaf: &OsStr) {
    use std::os::unix::fs::symlink;

    let workspace = empty_workspace(label);
    let outside = empty_workspace(&format!("{label}-outside"));
    let private = workspace.join(leaf);
    let moved = workspace.join("private-checked");
    private_dir(&private);
    let checked = private.clone();
    set_private_directory_open_observer(move || {
        fs::rename(checked, moved).expect("checked directory moved");
        symlink(outside, private).expect("symlink replacement created");
    });
    let parent = AnchoredDir::workspace(&workspace).expect("workspace opens");

    let err = parent
        .private_child(leaf, false, DirectoryErrorMode::ScriptWrite)
        .expect_err("symlink replacement must be denied");

    assert!(
        matches!(
            &err,
            RuntimeError::Denied {
                reason: core_policy::DenyReasonCode::SymlinkEscapeDenied,
                ..
            }
        ),
        "{err}"
    );
}

#[test]
fn private_directory_validation_rejects_an_owner_other_than_the_effective_user() {
    let owner_uid = 1000;
    let other_uid = owner_uid + 1;

    let error = validate_unix_private_directory_metadata(
        std::path::Path::new("private"),
        owner_uid,
        0o700,
        other_uid,
    )
    .expect_err("directory owned by another user must be rejected");

    assert!(error.to_string().contains("current user"), "{error}");
}

#[test]
fn private_child_reports_a_removed_open_race_as_io() {
    let workspace = empty_workspace("private-directory-removed-open-race");
    let private = workspace.join("private");
    private_dir(&private);
    set_private_directory_open_observer(move || {
        fs::remove_dir(private).expect("checked directory removed");
    });
    let parent = AnchoredDir::workspace(&workspace).expect("workspace opens");

    let err = parent
        .private_child("private", false, DirectoryErrorMode::ScriptWrite)
        .expect_err("removed directory must report the open failure");

    assert!(
        matches!(
            &err,
            RuntimeError::Io { source, .. }
                if source.kind() == std::io::ErrorKind::NotFound
        ),
        "{err}"
    );
}

#[test]
fn private_child_still_denies_a_symlink_open_race() {
    assert_symlink_open_race_is_denied(
        "private-directory-symlink-open-race",
        OsStr::new("private"),
    );
}

#[cfg(not(target_os = "macos"))]
#[test]
fn private_child_denies_a_non_unicode_symlink_open_race() {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt as _};

    let leaf = OsString::from_vec(b"private-\xff".to_vec());
    assert_symlink_open_race_is_denied("private-directory-non-unicode-symlink-open-race", &leaf);
}
