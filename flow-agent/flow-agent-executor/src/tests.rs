use crate::protocol;
use proto::{
    ExecutorLimitsV0, ExecutorObjectKindV0, ExecutorProtectedObjectV0, ExecutorRequestV0,
    ExecutorResolvedPolicyV0, UnixObjectIdentityV0, resolved_policy_digest_v0,
};
use serde_json::json;
use std::{
    collections::BTreeMap,
    io::{Cursor, Write},
};

#[derive(Default)]
struct FlushTrackingOutput {
    bytes: Vec<u8>,
    flushes: usize,
}

impl Write for FlushTrackingOutput {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.flushes += 1;
        Ok(())
    }
}

#[test]
fn absent_or_invalid_start_never_dispatches_after_a_flushed_ready() {
    let cases = [
        Vec::new(),
        vec![b' '; proto::MAX_EXECUTOR_CONTROL_BYTES_V0 + 1],
        b"{\"request_id\":\"other\",\"schema\":\"flow-executor-start-v0\"}\n".to_vec(),
        b"{\"request_id\":\"request-1\",\"schema\":\"flow-executor-start-v0\",\"start\":true}\n"
            .to_vec(),
        b"{\"request_id\":\"request-1\",\"schema\":\"flow-executor-start-v0\"}\n{\"request_id\":\"request-1\",\"schema\":\"flow-executor-start-v0\"}\n"
            .to_vec(),
    ];

    for start in cases {
        let mut output = FlushTrackingOutput::default();
        let mut dispatched = false;
        let error =
            protocol::complete_preflight(Cursor::new(start), &mut output, "request-1", || {
                dispatched = true;
                unreachable!("invalid start must not dispatch")
            })
            .expect_err("missing or invalid start aborts");

        assert!(!error.is_empty());
        assert!(!dispatched);
        assert_eq!(output.flushes, 1, "Ready must be flushed before waiting");
        assert!(matches!(
            proto::parse_executor_preflight_v0(&output.bytes, "request-1").unwrap(),
            proto::ExecutorPreflightV0::Ready { .. }
        ));
    }
}

#[test]
fn changed_invocation_or_protected_objects_fail_before_readiness() {
    let original = serde_json::to_value(request()).unwrap();
    proto::canonical_executor_request_v0(&request()).expect("baseline request is valid");
    for (name, pointer, value) in [
        (
            "argv",
            "/argv",
            json!(["literal host argument", "different argument"]),
        ),
        ("environment", "/environment/DECLARED", json!("different")),
        ("executable", "/executable", json!("/opt/tool/bin/tool")),
        (
            "working directory",
            "/working_directory",
            json!("/other-workspace"),
        ),
        ("timeout", "/limits/timeout_ms", json!(1_001)),
        ("stdout bound", "/limits/max_stdout_bytes", json!(1_025)),
        ("stderr bound", "/limits/max_stderr_bytes", json!(1_025)),
        (
            "protected path",
            "/protected_objects/0/path",
            json!("/other-owned"),
        ),
        (
            "protected identity",
            "/protected_objects/0/identity/inode",
            json!(2),
        ),
        (
            "protected kind",
            "/protected_objects/0/identity/kind",
            json!("file"),
        ),
        ("Tool id", "/tool_id", json!("different")),
        ("Tool kind", "/tool_kind", json!("own-script")),
    ] {
        let mut altered = original.clone();
        *altered["resolved_policy"].pointer_mut(pointer).unwrap() = value;
        let error = assert_rejected_document(&altered);
        assert!(error.contains("digest does not match"), "{name}: {error}");
    }
}

fn request() -> ExecutorRequestV0 {
    let resolved_policy = ExecutorResolvedPolicyV0 {
        argv: vec!["literal host argument".to_owned()],
        environment: BTreeMap::from([("DECLARED".to_owned(), "literal value".to_owned())]),
        executable: "/bin/echo".to_owned(),
        limits: ExecutorLimitsV0 {
            max_stderr_bytes: 1_024,
            max_stdout_bytes: 1_024,
            timeout_ms: 1_000,
        },
        protected_objects: vec![ExecutorProtectedObjectV0 {
            descriptor: proto::EXECUTOR_PROTECTED_DESCRIPTOR_BASE_V0,
            path: "/flow-owned".to_owned(),
            identity: UnixObjectIdentityV0 {
                device: 1,
                inode: 1,
                kind: ExecutorObjectKindV0::Directory,
            },
        }],
        tool_id: "echo".to_owned(),
        tool_kind: "predefined-command".to_owned(),
        working_directory: "/workspace".to_owned(),
    };
    ExecutorRequestV0 {
        policy_digest: resolved_policy_digest_v0(&resolved_policy).expect("policy digest"),
        resolved_policy,
        request_id: "request-1".to_owned(),
        schema: proto::EXECUTOR_REQUEST_SCHEMA_V0.to_owned(),
    }
}

fn assert_rejected_document(document: &serde_json::Value) -> String {
    let mut input = serde_json::to_vec(document).unwrap();
    input.push(b'\n');
    let mut output = Vec::new();
    let error = protocol::run_with(&[], Cursor::new(input), &mut output)
        .expect_err("invalid request must fail before dispatch");
    assert!(output.is_empty(), "invalid request must not publish Ready");
    error
}

pub(crate) fn run_isolated(child_env: &str) -> bool {
    if std::env::var_os(child_env).is_some() {
        return false;
    }
    let name = std::thread::current()
        .name()
        .expect("test thread has a name")
        .to_owned();
    let output =
        std::process::Command::new(std::env::current_exe().expect("test executable resolves"))
            .args(["--exact", &name, "--nocapture"])
            .env(child_env, "1")
            .output()
            .expect("isolated test starts");
    assert!(
        output.status.success(),
        "isolated test failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    true
}
