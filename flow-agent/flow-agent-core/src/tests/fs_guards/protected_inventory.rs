use crate::runtime::{
    fs_guards::{AnchoredDir, verify_protected_aliases},
    session_store::open_flow_agent_home_at,
};
use crate::tests::helpers::empty_workspace;
use std::{fs, os::unix::fs::PermissionsExt as _, path::Path};

fn store(path: &Path) -> AnchoredDir {
    open_flow_agent_home_at(path, true)
        .expect("store opens")
        .expect("store exists")
}

fn installation(workspace: &Path) -> AnchoredDir {
    let path = workspace.join("installed");
    fs::create_dir(&path).expect("synthetic installation created");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755))
        .expect("installation is not a private store");
    AnchoredDir::workspace(&path).expect("installation anchored")
}

#[test]
fn selected_image_names_count_directory_entries_not_lookup_spellings() {
    let workspace = empty_workspace("protected-inventory-spelling");
    let roots = [store(&workspace.join("home"))];
    let installed = installation(&workspace);
    let image = installed.file("executor");
    fs::write(&image.path, b"synthetic installed image").expect("image written");
    let opened = fs::File::open(&image.path).expect("image retained");

    let sibling = installed.file("executor-copy");
    fs::hard_link(&image.path, &sibling.path).expect("second selected entry created");
    verify_protected_aliases(&roots, &[(&image, &opened), (&sibling, &opened)])
        .expect("distinct selected entries cover each other");
    fs::remove_file(&sibling.path).expect("test owner removes second entry");

    let alternate = installed.file("EXECUTOR");
    if !alternate.path.exists() {
        return;
    }
    fs::hard_link(&image.path, workspace.join("outside")).expect("outside alias created");
    let error = verify_protected_aliases(&roots, &[(&image, &opened), (&alternate, &opened)])
        .expect_err("an alternate spelling must not cover an outside alias");
    assert!(
        error
            .to_string()
            .contains("match its directory entry exactly"),
        "{error}"
    );
}
