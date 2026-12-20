use liquid_app_runtime::AppErrorKind::{Limit, Run, Worker};
use liquid_app_runtime::{
    AppError, AppErrorKind, AppWorker, Confinement, Host, MAX_WORKER_REQUEST_BYTES,
    WALL_CLOCK_LIMIT_MS,
};
use rustix::process::{Pid, Signal, kill_process, test_kill_process};
use serde_json::{Value, json};
use std::{collections::BTreeMap, io::Write, path::Path, process::Command, process::Stdio};

const WORKER: &str = env!("CARGO_BIN_EXE_liquid-app-worker");

const APP: &str = r#"import { app, query } from "liquid:app";
import { add } from "./math";
export function total(xs: number[] = [4, 5]): number { return xs.reduce((sum: number, x: number) => add(sum, x), 0); }
export default app({ queries: { guarded: query((db) => { try { db.table("Tasks").list(); } catch (error) {} return 1; }) } });
"#;

const MATH: &str = "export function add(a: number, b: number): number { return a + b; }";

const UI: &str = r#"import { Button, useQuery } from "liquid:app";
export default () => <Button onPress={() => {}}>{`Open ${useQuery("open")}`}</Button>;
"#;

fn files(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
    entries
        .iter()
        .map(|(name, source)| (name.to_string(), source.to_string()))
        .collect()
}

fn spawn() -> AppWorker {
    let confinement = if cfg!(target_os = "macos") {
        Confinement::Seatbelt
    } else {
        Confinement::UnconfinedForTests
    };
    AppWorker::spawn(Path::new(WORKER), confinement).expect("the worker starts")
}

fn loaded() -> AppWorker {
    let mut worker = spawn();
    let app = files(&[("app.ts", APP), ("math.ts", MATH), ("ui.tsx", UI)]);
    worker.load("app.ts", app).expect("the App loads");
    worker
}

fn fails(outcome: Result<Value, AppError>, phrase: &str) -> AppErrorKind {
    let error = outcome.expect_err(phrase);
    assert!(error.message().contains(phrase), "{error} lacks {phrase}");
    error.kind()
}

struct Answers(Result<Value, AppError>);

fn total(worker: &mut AppWorker, args: &[Value]) -> Result<Value, AppError> {
    worker.call_with("total", args, &mut Answers(Ok(Value::Null)))
}

impl Host for Answers {
    fn request(&mut self, _: &Value) -> Result<Value, AppError> {
        self.0.clone()
    }
}

#[test]
fn the_host_enforces_refusals_and_drives_views_until_the_last_one_closes() {
    let mut worker = loaded();
    let mut refusing = Answers(Err(AppError::new(Run, "not connected to Tasks")));
    let outcome = worker.call_with("queries.guarded", &[], &mut refusing);
    assert_eq!(fails(outcome, "not connected to Tasks"), Run);
    let mut pending = Answers(Ok(json!({"pending": true})));
    let tree = worker.open_view(1, &mut pending).unwrap();
    worker.open_view(2, &mut pending).unwrap();
    assert_eq!(tree["children"][0], "Open undefined");
    let handler = tree["props"]["onPress"]["handler"].as_u64().unwrap();
    worker
        .view_event(1, handler, Value::Null, &mut Answers(Ok(Value::Null)))
        .unwrap();
    assert_eq!(
        worker
            .view_push(1, 0, json!(7), &mut Answers(Ok(Value::Null)))
            .unwrap()["children"][0],
        "Open 7"
    );
    assert_eq!(
        fails(
            worker.view_fail(2, 0, "gone", &mut Answers(Ok(Value::Null))),
            "gone"
        ),
        Run
    );
    assert!(!worker.lost_views());
    worker.close_view(1);
    assert!(worker.pid().is_some(), "a view is still open");
    worker.close_view(2);
    assert_eq!(worker.pid(), None, "no view keeps the worker running");
}

#[test]
fn a_lost_worker_restarts_with_its_app_and_an_unresponsive_one_is_killed_at_the_wall_clock() {
    assert_eq!(fails(total(&mut spawn(), &[]), "no App is loaded"), Worker);
    let mut worker = loaded();
    let oversize = Answers(Ok(json!("x".repeat(MAX_WORKER_REQUEST_BYTES))));
    let outcome = worker.call_with("queries.guarded", &[], &mut { oversize });
    assert_eq!(fails(outcome, &MAX_WORKER_REQUEST_BYTES.to_string()), Limit);
    let pid = |worker: &AppWorker| Pid::from_raw(worker.pid().unwrap() as i32).unwrap();
    assert_eq!(total(&mut worker, &[]).unwrap(), json!(9));
    kill_process(pid(&worker), Signal::KILL).unwrap();
    if let Err(lost) = total(&mut worker, &[]) {
        assert_eq!(lost.kind(), Worker);
    }
    assert_eq!(total(&mut worker, &[json!([1, 2])]).unwrap(), json!(3));
    let stopped = pid(&worker);
    kill_process(stopped, Signal::STOP).unwrap();
    let outcome = total(&mut worker, &[]);
    assert_eq!(fails(outcome, &WALL_CLOCK_LIMIT_MS.to_string()), Limit);
    assert!(test_kill_process(stopped).is_err());
}

#[test]
fn a_program_that_is_missing_cannot_run_or_does_not_speak_the_protocol_is_refused() {
    let echo = std::env::temp_dir().join(format!("liquid-app-echo-{}", std::process::id()));
    std::fs::write(&echo, "#!/bin/sh\nexec cat\n").unwrap();
    let executable = std::os::unix::fs::PermissionsExt::from_mode(0o755);
    std::fs::set_permissions(&echo, executable).unwrap();
    let unconfined = |program: &Path| AppWorker::spawn(program, Confinement::UnconfinedForTests);
    assert!(unconfined(Path::new("/nonexistent/worker")).is_err());
    assert!(unconfined(Path::new(env!("CARGO_MANIFEST_DIR"))).is_err());
    #[cfg(not(target_os = "macos"))]
    assert!(AppWorker::spawn(Path::new(WORKER), Confinement::Seatbelt).is_err());
    let mut worker = unconfined(&echo).unwrap();
    let outcome = worker.load("math.ts", files(&[("math.ts", MATH)]));
    std::fs::remove_file(&echo).unwrap();
    let outcome = outcome.map(|report| report.declaration);
    assert_eq!(
        fails(outcome, "the App worker sent an unexpected response"),
        Worker
    );
    assert_eq!(worker.pid(), None);
}

#[test]
fn the_worker_binary_refuses_malformed_requests_oversize_frames_and_missing_confinement() {
    let frame = |text: &str| [&(text.len() as u32).to_be_bytes()[..], text.as_bytes()].concat();
    let load = json!({"op": "load", "entry": "math.ts", "files": {"math.ts": MATH}});
    let call = json!({"op": "call", "export": "add", "args": [1, 2]});
    let mut input = [
        frame("{not json"),
        frame(&load.to_string()),
        frame(&call.to_string()),
    ]
    .concat();
    input.extend(((MAX_WORKER_REQUEST_BYTES + 1) as u32).to_be_bytes());
    let mut child = Command::new(WORKER)
        .args(["--confinement", "unconfined-for-tests"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(&input).unwrap();
    let output = child.wait_with_output().unwrap();
    let (mut rest, mut seen) = (&output.stdout[..], Vec::new());
    while let Some((header, body)) = rest.split_first_chunk::<4>() {
        let (payload, tail) = body.split_at(u32::from_be_bytes(*header) as usize);
        let response: Value = serde_json::from_slice(payload).unwrap();
        seen.push(
            response
                .get("kind")
                .or(response.get("value"))
                .unwrap_or(&response["status"])
                .clone(),
        );
        rest = tail;
    }
    assert!(!output.status.success());
    assert_eq!(
        seen,
        [json!("worker"), json!("loaded"), json!(3), json!("limit")]
    );
    for args in [&[][..], &["--confinement", "none"]] {
        let refused = Command::new(WORKER).args(args).output().unwrap();
        assert!(!refused.status.success() && refused.stdout.is_empty());
        assert!(String::from_utf8_lossy(&refused.stderr).contains("--confinement"));
    }
}

#[cfg(target_os = "macos")]
#[test]
fn the_seatbelt_profile_denies_reading_user_files_and_connecting_to_loopback() {
    let secret = std::env::temp_dir().join(format!("liquid-app-secret-{}", std::process::id()));
    std::fs::write(&secret, "private").unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port().to_string();
    let parameter = format!("WORKER={WORKER}");
    let profile = ["-p", liquid_app_runtime::SEATBELT_PROFILE, "-D", &parameter];
    for tool in [
        vec!["/bin/cat", secret.to_str().unwrap()],
        vec!["/usr/bin/nc", "-z", "127.0.0.1", &port],
    ] {
        let output = Command::new("/usr/bin/sandbox-exec")
            .args(profile)
            .args(tool)
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success() && stderr.contains("Operation not permitted"));
        assert!(!String::from_utf8_lossy(&output.stdout).contains("private"));
    }
    std::fs::remove_file(&secret).unwrap();
    assert!(
        listener.accept().is_err(),
        "no connection reached the listener"
    );
}
