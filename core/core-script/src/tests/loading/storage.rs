use super::super::super::error::RegistryError;
use super::super::super::load::{RegistryTraversalLimits, load_flow_registry_from_root};
use super::super::super::model::ResolvedRegistry;
#[cfg(windows)]
use super::super::create_windows_junction;
use super::super::{load_registry, registry_location, temp_registry_dir};
use super::{INSPECT, write_registry_file};
use std::path::Path;

fn load_registry_with_traversal_limits(
    root: &Path,
    limits: RegistryTraversalLimits,
) -> Result<ResolvedRegistry, RegistryError> {
    let (workspace, registry_root) = registry_location(root);
    ResolvedRegistry::load_for_flow_with_all_limits(workspace, registry_root, "root", 1024, limits)
}

#[test]
fn registry_loader_enforces_selected_root_boundary_and_reports_missing_root() {
    let root = temp_registry_dir("registry-root-boundary");
    let escaping_root = Path::new("../outside");
    let err = load_flow_registry_from_root(&root, escaping_root, "root")
        .expect_err("registry root must stay within the selected root");
    assert!(
        matches!(&err, RegistryError::UnsafePath { path, .. } if path == escaping_root),
        "unexpected error: {err:?}"
    );

    let missing_root = root.join("missing-root");
    let err = load_flow_registry_from_root(&missing_root, Path::new("registry"), "root")
        .expect_err("missing selected root must remain an I/O failure");
    assert!(
        matches!(&err, RegistryError::Io { path, source }
            if path.as_path() == missing_root && source.kind() == std::io::ErrorKind::NotFound),
        "unexpected error: {err:?}"
    );
}

#[test]
fn registry_loader_bounds_definition_and_non_definition_entries_independently() {
    let root = temp_registry_dir("registry-entry-count-limit");
    let limit = |root: &Path| {
        load_registry_with_traversal_limits(
            root,
            RegistryTraversalLimits {
                max_file_bytes: 1024,
                max_total_bytes: 1024,
                max_entries: 1,
                max_depth: 64,
            },
        )
        .expect_err("traversal entries are bounded")
    };
    write_registry_file(&root, "a.yaml", INSPECT);
    write_registry_file(&root, "README.txt", "ignored");
    write_registry_file(&root, "LICENSE.txt", "ignored");
    assert!(matches!(
        limit(&root),
        RegistryError::TraversalLimitExceeded {
            limit: "non-definition entry count",
            observed: 2,
            max: 1,
            ..
        }
    ));

    std::fs::remove_file(root.join("README.txt")).expect("first ignored entry is removed");
    std::fs::remove_file(root.join("LICENSE.txt")).expect("second ignored entry is removed");
    write_registry_file(
        &root,
        "b.yaml",
        "instruction:\n  id: inspect-b\n  name: InspectB\n  prompt: Inspect\n",
    );
    assert!(matches!(
        limit(&root),
        RegistryError::TraversalLimitExceeded {
            limit: "definition entry count",
            observed: 2,
            max: 1,
            ..
        }
    ));
}

#[test]
fn registry_loader_rejects_directories_above_traversal_depth_limit() {
    let root = temp_registry_dir("registry-depth-limit");
    std::fs::create_dir_all(root.join("nested")).expect("nested dir created");
    write_registry_file(&root, "nested/instruction.yaml", INSPECT);

    let err = load_registry_with_traversal_limits(
        &root,
        RegistryTraversalLimits {
            max_file_bytes: 1024,
            max_total_bytes: 1024,
            max_entries: 1024,
            max_depth: 0,
        },
    )
    .expect_err("registry traversal depth is rejected before recursion");

    assert!(matches!(
        err,
        RegistryError::TraversalLimitExceeded {
            limit: "depth",
            observed: 1,
            max: 0,
            ..
        }
    ));
}

#[cfg(unix)]
#[test]
fn registry_loader_rejects_symlinked_registry_entries() {
    use std::os::unix::fs::symlink;

    let root = temp_registry_dir("symlink-root");
    let outside = temp_registry_dir("symlink-outside");
    symlink(&outside, root.join("linked")).expect("registry symlink created");

    let err = load_registry(&root).expect_err("registry symlink must be rejected");

    assert!(
        matches!(err, RegistryError::UnsafePath { message, .. } if message.contains("symlink"))
    );
}

#[cfg(windows)]
#[test]
fn registry_loader_rejects_junction_registry_entries() {
    let root = temp_registry_dir("junction-root");
    let outside = temp_registry_dir("junction-outside");
    write_registry_file(&outside, "outside.yaml", INSPECT);
    create_windows_junction(&root.join("linked"), &outside);

    let err = load_registry(&root).expect_err("registry junction must be rejected");

    assert!(
        matches!(err, RegistryError::UnsafePath { ref message, .. } if message.contains("reparse")),
        "unexpected error: {err:?}"
    );
}

#[cfg(any(unix, windows))]
#[test]
fn registry_loader_rejects_linked_registry_root() {
    let parent = temp_registry_dir("linked-root-parent");
    let outside = temp_registry_dir("linked-root-target");
    let linked_root = parent.join("linked-root");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, &linked_root).expect("registry root symlink created");
    #[cfg(windows)]
    create_windows_junction(&linked_root, &outside);

    let err = load_flow_registry_from_root(&parent, Path::new("linked-root"), "root")
        .expect_err("linked registry root must be rejected");

    assert!(
        matches!(err, RegistryError::UnsafePath { ref path, ref message }
            if path == &linked_root && (message.contains("symlink") || message.contains("reparse"))),
        "unexpected error: {err:?}"
    );
}
