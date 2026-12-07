use crate::{
    EXECUTOR_PROTECTED_DESCRIPTOR_BASE_V0, EXECUTOR_REQUEST_SCHEMA_V0, ExecutorLimitsV0,
    ExecutorObjectKindV0, ExecutorProtectedObjectV0, ExecutorRequestV0, ExecutorResolvedPolicyV0,
    MAX_EXECUTOR_PROTECTED_OBJECTS_V0, MAX_EXECUTOR_TOOL_STREAM_BYTES_V0, UnixObjectIdentityV0,
    decode_executor_stream_v0, encode_executor_stream_v0, parse_executor_request_v0,
    resolved_policy_digest_v0,
};

use serde::Serialize;

use std::collections::BTreeMap;

fn canonical_wire(document: &impl Serialize) -> Vec<u8> {
    let mut wire = crate::canonical_json(&serde_json::to_value(document).unwrap())
        .unwrap()
        .into_bytes();
    wire.push(b'\n');
    wire
}

fn identity(device: u64, inode: u64, kind: ExecutorObjectKindV0) -> UnixObjectIdentityV0 {
    UnixObjectIdentityV0 {
        device,
        inode,
        kind,
    }
}

fn request() -> ExecutorRequestV0 {
    let resolved_policy = ExecutorResolvedPolicyV0 {
        argv: vec!["hello".to_owned()],
        environment: BTreeMap::from([("LANG".to_owned(), "C".to_owned())]),
        executable: "/bin/echo".to_owned(),
        limits: ExecutorLimitsV0 {
            max_stderr_bytes: 2,
            max_stdout_bytes: 3,
            timeout_ms: 1_000,
        },
        protected_objects: vec![
            ExecutorProtectedObjectV0 {
                descriptor: EXECUTOR_PROTECTED_DESCRIPTOR_BASE_V0,
                identity: identity(1, 2, ExecutorObjectKindV0::Directory),
                path: "/home/engineer/.flow-agent".to_owned(),
            },
            ExecutorProtectedObjectV0 {
                descriptor: EXECUTOR_PROTECTED_DESCRIPTOR_BASE_V0 + 1,
                identity: identity(3, 4, ExecutorObjectKindV0::File),
                path: "/opt/flow/bin/flow".to_owned(),
            },
        ],
        tool_id: "echo".to_owned(),
        tool_kind: "predefined-command".to_owned(),
        working_directory: "/workspace".to_owned(),
    };
    ExecutorRequestV0 {
        policy_digest: resolved_policy_digest_v0(&resolved_policy).unwrap(),
        resolved_policy,
        request_id: "request-1".to_owned(),
        schema: EXECUTOR_REQUEST_SCHEMA_V0.to_owned(),
    }
}

fn refresh_policy_digest(request: &mut ExecutorRequestV0) {
    request.policy_digest = resolved_policy_digest_v0(&request.resolved_policy).unwrap();
}

#[test]
fn executor_response_preserves_bounded_non_utf8_tool_streams() {
    for (bytes, expected) in [
        (&[][..], ""),
        (&[0][..], "AA=="),
        (&[0, 0xff][..], "AP8="),
        (&[0, 0xff, b'\n'][..], "AP8K"),
        (&[0x6b, 0xef, 0xf3][..], "a+/z"),
    ] {
        let encoded = encode_executor_stream_v0(bytes);
        assert_eq!(encoded, expected);
        assert_eq!(decode_executor_stream_v0(&encoded).unwrap(), bytes);
    }

    for encoded in ["A", "AA=", "AA", "AA=A", "AB==", "AAF=", "AA-_", "AAAA="] {
        assert!(
            decode_executor_stream_v0(encoded).is_err(),
            "accepted non-canonical base64: {encoded}"
        );
    }
}

#[test]
fn executor_request_rejects_invalid_limits_protection_environment_and_ids() {
    type Mutation = fn(&mut ExecutorResolvedPolicyV0);
    let cases: &[(&str, Mutation, &str)] = &[
        (
            "empty tool id",
            |policy| policy.tool_id.clear(),
            "Executor tool_id is invalid",
        ),
        (
            "empty tool kind",
            |policy| policy.tool_kind.clear(),
            "Executor tool_kind is invalid",
        ),
        (
            "zero stdout limit",
            |policy| policy.limits.max_stdout_bytes = 0,
            "Executor limits must be nonzero",
        ),
        (
            "zero stderr limit",
            |policy| policy.limits.max_stderr_bytes = 0,
            "Executor limits must be nonzero",
        ),
        (
            "zero deadline",
            |policy| policy.limits.timeout_ms = 0,
            "Executor limits must be nonzero",
        ),
        (
            "oversized stdout limit",
            |policy| policy.limits.max_stdout_bytes = MAX_EXECUTOR_TOOL_STREAM_BYTES_V0 as u64 + 1,
            "Executor stream limits exceed the protocol bound",
        ),
        (
            "oversized stderr limit",
            |policy| policy.limits.max_stderr_bytes = MAX_EXECUTOR_TOOL_STREAM_BYTES_V0 as u64 + 1,
            "Executor stream limits exceed the protocol bound",
        ),
        (
            "non-contiguous descriptor",
            |policy| policy.protected_objects[1].descriptor += 1,
            "Executor protected object descriptor is invalid",
        ),
        (
            "wrong descriptor base",
            |policy| policy.protected_objects[0].descriptor -= 1,
            "Executor protected object descriptor is invalid",
        ),
        (
            "duplicate descriptor",
            |policy| {
                policy.protected_objects[1].descriptor = policy.protected_objects[0].descriptor
            },
            "Executor protected object descriptor is invalid",
        ),
        (
            "no protected objects",
            |policy| policy.protected_objects.clear(),
            "Executor protected object list must be nonempty",
        ),
        (
            "control character in environment",
            |policy| {
                policy
                    .environment
                    .insert("BAD\nNAME".to_owned(), "value".to_owned());
            },
            "Executor environment name is invalid",
        ),
        (
            "NUL in argv",
            |policy| policy.argv = vec!["invalid\0argument".to_owned()],
            "Executor argv is invalid",
        ),
        (
            "too many environment entries",
            |policy| {
                policy.environment = (0..257)
                    .map(|index| (format!("KEY_{index}"), "value".to_owned()))
                    .collect();
            },
            "Executor environment has too many entries",
        ),
        (
            "too many protected objects",
            |policy| {
                let template = policy.protected_objects[0].clone();
                policy.protected_objects = (0..=MAX_EXECUTOR_PROTECTED_OBJECTS_V0)
                    .map(|index| ExecutorProtectedObjectV0 {
                        descriptor: EXECUTOR_PROTECTED_DESCRIPTOR_BASE_V0 + index as u32,
                        path: format!("/protected/object-{index}"),
                        ..template.clone()
                    })
                    .collect();
            },
            "Executor protected object list exceeds its limit",
        ),
        (
            "duplicate protected path",
            |policy| {
                policy.protected_objects[1].path = policy.protected_objects[0].path.clone();
            },
            "Executor protected object path is duplicated",
        ),
    ];

    for &(name, mutate, expected) in cases {
        let mut candidate = request();
        mutate(&mut candidate.resolved_policy);
        refresh_policy_digest(&mut candidate);
        let error = parse_executor_request_v0(&canonical_wire(&candidate))
            .expect_err(&format!("accepted request with {name}"));
        assert_eq!(error.to_string(), expected, "{name}");
    }
    let mut candidate = request();
    candidate.request_id.clear();
    assert_eq!(
        parse_executor_request_v0(&canonical_wire(&candidate))
            .unwrap_err()
            .to_string(),
        "Executor request_id is invalid"
    );
    let mut candidate = request();
    candidate.schema = "flow-executor-request-v1".to_owned();
    assert_eq!(
        parse_executor_request_v0(&canonical_wire(&candidate))
            .unwrap_err()
            .to_string(),
        "unsupported Executor request schema"
    );
    let mut candidate = request();
    candidate.policy_digest = "A".repeat(64);
    assert_eq!(
        parse_executor_request_v0(&canonical_wire(&candidate))
            .unwrap_err()
            .to_string(),
        "Executor policy_digest is not lowercase SHA-256"
    );
}
