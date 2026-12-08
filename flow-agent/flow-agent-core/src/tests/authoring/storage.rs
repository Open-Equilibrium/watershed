use super::support::authoring_workspace;
use crate::create_global_registry_block;
use crate::runtime::authoring::set_authoring_post_publication_failure;
use crate::runtime::fs_guards::set_directory_sync_error_for_path_for_test;
use crate::runtime::m11_budget_evidence::maximum_tool;
use crate::runtime::types::RuntimeError;
use std::{fs, io};

#[test]
fn authoring_post_publication_failure_retry_syncs_before_duplicate_result() {
    let workspace = authoring_workspace("authoring-committed-publication-failure");
    let target = workspace.join("registry/tools/maximum-tool.yaml");
    let block = maximum_tool();
    let mut expected = serde_json::to_string_pretty(&block).expect("definition serializes");
    expected.push('\n');
    set_authoring_post_publication_failure();

    let error = create_global_registry_block(block.clone())
        .expect_err("post-publication finalization failure remains visible");

    assert!(error.to_string().contains("was published"), "{error}");
    assert_eq!(
        fs::read_to_string(&target).expect("the published definition is visible"),
        expected
    );
    let canonical_target = fs::canonicalize(&target).expect("published definition canonicalizes");

    set_directory_sync_error_for_path_for_test(
        target.parent().expect("target parent"),
        io::ErrorKind::Other,
    );
    let error = create_global_registry_block(block.clone())
        .expect_err("retry reports the injected publication finalization failure");
    assert!(matches!(
        error,
        RuntimeError::PublishedOutputFinalizationFailure { ref output, .. }
            if output == &canonical_target
    ));
    assert_eq!(
        fs::read_to_string(&target).expect("retry preserves the published definition"),
        expected
    );

    let error = create_global_registry_block(block)
        .expect_err("a synchronized duplicate remains a stable duplicate");
    assert!(matches!(error, RuntimeError::DefinitionExists { .. }));
    assert_eq!(
        fs::read_to_string(&target).expect("duplicate publication never overwrites"),
        expected
    );
}
