use crate::{
    runtime::{
        context::ContextManifestSourceRecord, context_persistence::verify_context_manifest_objects,
        session_store::ensure_runtime_dirs, types::MAX_SESSION_OBJECT_TOTAL_BYTES,
    },
    tests::helpers::empty_workspace,
};
use std::{collections::BTreeSet, fs};

#[test]
fn context_object_verification_checks_the_aggregate_before_hashing() {
    let workspace = empty_workspace("context-object-aggregate");
    let sessions = ensure_runtime_dirs(&workspace)
        .expect("runtime dirs")
        .sessions;
    let session_id = "contextaggregate001";
    let digest = "0".repeat(64);
    fs::write(
        sessions
            .file(format!("{session_id}.object.sha256-{digest}"))
            .diagnostic_path(),
        b"x",
    )
    .expect("context object written");
    let source = ContextManifestSourceRecord {
        object_uri: format!("session-object:sha256:{digest}"),
        projection_hash: digest,
        source_id: String::new(),
    };
    let mut verified = BTreeSet::new();
    let mut verified_bytes = MAX_SESSION_OBJECT_TOTAL_BYTES;

    let err = verify_context_manifest_objects(
        &sessions,
        session_id,
        std::slice::from_ref(&source),
        &mut verified,
        &mut verified_bytes,
    )
    .expect_err("aggregate overflow must precede hash validation");
    assert!(err.to_string().contains("object data size"), "{err}");
}
