mod common;

use common::{confinement, files, spawn};
use liquid_app_runtime::{
    AppError, AppErrorKind, AppWorker, Confinement, Host, MAX_WORKER_REQUEST_BYTES,
    WALL_CLOCK_LIMIT_MS,
};
use serde_json::{Value, json};
use std::{path::Path, process::Command};

const WORKER: &str = env!("CARGO_BIN_EXE_liquid-app-worker");

fn hello_app() -> std::collections::BTreeMap<String, String> {
    files(&[
        (
            "app.ts",
            "import { add } from \"./math\";\nexport function total(xs: number[]): number {\n  return xs.reduce((sum, x) => add(sum, x), 0);\n}\nexport function ok(): number {\n  return 1;\n}\n",
        ),
        (
            "math.ts",
            "export function add(a: number, b: number): number {\n  return a + b;\n}\n",
        ),
    ])
}

struct Oversize;

impl Host for Oversize {
    fn request(&mut self, _: &Value) -> Result<Value, AppError> {
        Ok(json!({"rows": [{"id": "a", "fields": {"name": "x".repeat(MAX_WORKER_REQUEST_BYTES)}}]}))
    }
}

#[test]
fn an_oversize_host_answer_stops_the_call_and_the_next_call_answers() {
    let mut worker = spawn();
    let app = files(&[(
        "app.ts",
        "import { app, query, table, text } from \"liquid:app\";\nconst items = table(\"Items\", { name: text() });\nexport default app({\n  tables: { items },\n  queries: {\n    big: query((db) => { db.table(items).list({ limit: 1 }); return 1; }),\n    ok: query(() => 1),\n  },\n  actions: {},\n});\n",
    )]);
    worker.load("app.ts", app).expect("the App loads");
    let refused = worker
        .call_with("queries.big", &[], &mut Oversize)
        .expect_err("the oversize answer is refused");
    assert_eq!(refused.kind(), AppErrorKind::Limit);
    assert_eq!(
        worker
            .call("queries.ok", &[])
            .expect("the next call gets its own answer"),
        json!(1)
    );
}

#[test]
fn an_unresponsive_worker_is_killed_at_the_wall_clock_limit() {
    let mut worker = spawn();
    worker.load("app.ts", hello_app()).expect("the App loads");
    let pid = worker.pid().expect("a running worker has a pid");
    let pid = rustix::process::Pid::from_raw(pid as i32).expect("a real pid");
    rustix::process::kill_process(pid, rustix::process::Signal::STOP).expect("the worker stops");
    let error = worker.call("ok", &[]).expect_err("the call times out");
    assert_eq!(error.kind(), AppErrorKind::Limit);
    assert!(
        error.message().contains(&WALL_CLOCK_LIMIT_MS.to_string()),
        "{error}"
    );
    assert!(rustix::process::test_kill_process(pid).is_err());
}

#[test]
fn the_worker_refuses_to_run_app_code_without_a_declared_confinement() {
    let output = Command::new(WORKER).output().expect("the worker starts");
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("--confinement"));
    let output = Command::new(WORKER)
        .args(["--confinement", "none"])
        .output()
        .expect("the worker starts");
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("--confinement"));
}

#[cfg(not(target_os = "macos"))]
#[test]
fn seatbelt_confinement_is_refused_off_macos() {
    let Err(error) = AppWorker::spawn(Path::new(WORKER), Confinement::Seatbelt) else {
        panic!("Seatbelt is refused off macOS");
    };
    assert_eq!(error.kind(), AppErrorKind::Worker);
}

#[test]
fn a_worker_killed_from_outside_is_restarted_with_its_app_by_the_next_call() {
    let mut worker = spawn();
    worker.load("app.ts", hello_app()).expect("the App loads");
    let pid =
        rustix::process::Pid::from_raw(worker.pid().expect("a pid") as i32).expect("a real pid");
    rustix::process::kill_process(pid, rustix::process::Signal::KILL)
        .expect("the worker is killed");
    match worker.call("ok", &[]) {
        Ok(answer) => assert_eq!(answer, json!(1)),
        Err(lost) => assert_eq!(lost.kind(), AppErrorKind::Worker),
    }
    assert_eq!(
        worker
            .call("total", &[json!([4, 5])])
            .expect("the restarted worker answers"),
        json!(9)
    );
}

#[test]
fn a_call_before_any_load_is_refused() {
    let mut worker = spawn();
    let error = worker.call("ok", &[]).expect_err("no App is loaded");
    assert_eq!(error.kind(), AppErrorKind::Worker);
    assert_eq!(error.to_string(), "no App is loaded");
}

#[test]
fn a_program_that_is_missing_or_not_executable_is_refused() {
    let Err(missing) = AppWorker::spawn(Path::new("/nonexistent/liquid-app-worker"), confinement())
    else {
        panic!("a missing program is refused");
    };
    assert_eq!(missing.kind(), AppErrorKind::Worker);
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    let Err(not_executable) = AppWorker::spawn(&manifest, Confinement::UnconfinedForTests) else {
        panic!("a file that cannot run is refused");
    };
    assert_eq!(not_executable.kind(), AppErrorKind::Worker);
}

#[test]
fn a_program_that_answers_without_the_protocol_is_refused_and_stopped() {
    let directory = std::env::temp_dir().join(format!("liquid-app-fake-{}", std::process::id()));
    std::fs::create_dir_all(&directory).expect("the directory is created");
    let program = directory.join("echo-worker");
    std::fs::write(&program, "#!/bin/sh\nexec cat\n").expect("the script is written");
    std::fs::set_permissions(
        &program,
        std::os::unix::fs::PermissionsExt::from_mode(0o755),
    )
    .expect("executable");
    let mut worker =
        AppWorker::spawn(&program, Confinement::UnconfinedForTests).expect("the script starts");
    let error = worker
        .load("app.ts", hello_app())
        .expect_err("an echo is not a worker");
    std::fs::remove_dir_all(&directory).expect("the directory is removed");
    assert_eq!(error.kind(), AppErrorKind::Worker);
    assert_eq!(
        error.message(),
        "the App worker sent an unexpected response"
    );
    assert_eq!(worker.pid(), None);
}
