use super::super::helpers::empty_workspace;
use crate::runtime::tool_runner::{
    MAX_TOOL_STREAM_BYTES, READY_CANCELLATION_MARKER, ToolExecutionOutcome, ToolInvocation,
    ToolRunControl, ToolTerminalClassification,
    execute_tool_invocation as execute_anchored_tool_invocation, force_reap_timeout_for_test,
    measure_ready_tool_cancellation, observe_group_signals_for_test,
};
use crate::runtime::{fs_guards::AnchoredWorkspace, run_attempts::RunAttemptOutcome};
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};

fn shell_invocation(body: &str) -> ToolInvocation {
    ToolInvocation {
        executable: proto::EXECUTOR_OWN_SCRIPT_EXECUTABLE_V0.to_owned(),
        argv: vec![
            "-c".to_owned(),
            body.to_owned(),
            "flow-tool:test".to_owned(),
        ],
    }
}

fn execute_tool_invocation(
    invocation: &ToolInvocation,
    workspace: &Path,
    control: ToolRunControl<'_>,
) -> ToolExecutionOutcome {
    let workspace = AnchoredWorkspace::open(workspace).expect("workspace root opens");
    execute_anchored_tool_invocation(invocation, workspace.root(), control)
}

fn run_tool(
    invocation: &ToolInvocation,
    workspace: &Path,
    timeout: Duration,
) -> ToolExecutionOutcome {
    let cancelled = AtomicBool::new(false);
    execute_tool_invocation(
        invocation,
        workspace,
        ToolRunControl {
            cancelled: &cancelled,
            deadline: Instant::now() + timeout,
        },
    )
}

fn escaped_output_invocation(fixture: &str) -> ToolInvocation {
    let mut invocation = shell_invocation(
        "\"$1\" --exact \"$2\" --nocapture & printf leader-done; while [ ! -f escaped.filled ]; do /bin/sleep 0.01; done",
    );
    invocation.argv.push(
        std::env::current_exe()
            .expect("the test executable has a path")
            .to_string_lossy()
            .into_owned(),
    );
    invocation.argv.push(fixture.to_owned());
    invocation
}

fn run_escaped_output_fixture(marker: &str, write_cap: bool) -> bool {
    use std::io::Write as _;

    if !Path::new(marker).is_file() {
        return false;
    }
    rustix::process::setsid().expect("the background fixture can create a new session");
    if write_cap {
        std::thread::sleep(Duration::from_millis(50));
        let output = vec![0; MAX_TOOL_STREAM_BYTES + 1];
        std::io::stdout()
            .lock()
            .write_all(&output)
            .expect("the escaped fixture writes its retained stream");
    }
    std::fs::write("escaped.filled", b"filled")
        .expect("the escaped fixture publishes completed output");
    std::thread::sleep(Duration::from_secs(5));
    true
}

fn contains_bytes(bytes: &[u8], needle: &[u8]) -> bool {
    bytes.windows(needle.len()).any(|window| window == needle)
}

const TERM_READY: &str = "term-ready";

thread_local! {
    static TERM_READY_WORKSPACE: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

fn await_term_ready(signal: rustix::process::Signal) {
    let Some(workspace) = TERM_READY_WORKSPACE.with_borrow(Clone::clone) else {
        return;
    };
    let ready_deadline = Instant::now() + Duration::from_secs(5);
    while signal == rustix::process::Signal::TERM
        && !workspace.join(TERM_READY).is_file()
        && Instant::now() < ready_deadline
    {
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn hold_term_until_ready(_: rustix::process::Pid, signal: rustix::process::Signal) {
    await_term_ready(signal);
}

fn execute_timed_out_after_term_ready(label: &str, body: &str) -> ToolExecutionOutcome {
    let workspace = empty_workspace(label);
    TERM_READY_WORKSPACE.set(Some(workspace.to_path_buf()));
    observe_group_signals_for_test(Some(hold_term_until_ready));
    let outcome = run_tool(
        &shell_invocation(body),
        &workspace,
        Duration::from_millis(100),
    );
    observe_group_signals_for_test(None);
    TERM_READY_WORKSPACE.set(None);
    outcome
}

#[test]
fn runner_pre_cancelled_before_spawn_does_not_launch() {
    let cancelled = AtomicBool::new(true);
    let workspace = empty_workspace("runner-cancelled-before-spawn");
    let outcome = execute_tool_invocation(
        &shell_invocation("printf launched > cancelled-tool-started"),
        &workspace,
        ToolRunControl {
            cancelled: &cancelled,
            deadline: Instant::now() + Duration::from_secs(5),
        },
    );

    assert_eq!(outcome.status, RunAttemptOutcome::Cancelled);
    assert_eq!(
        outcome.classification,
        Some(ToolTerminalClassification::Cancelled)
    );
    assert_eq!(outcome.exit_code, None);
    assert!(
        !workspace.join("cancelled-tool-started").exists(),
        "a pre-cancelled Tool must not start"
    );
}

#[test]
fn runner_stream_budgets_accept_the_cap_and_fail_one_byte_beyond() {
    for (label, redirect, retained, classification) in [
        (
            "stdout",
            "",
            (MAX_TOOL_STREAM_BYTES, 0),
            ToolTerminalClassification::StdoutCapExceeded,
        ),
        (
            "stderr",
            " >&2",
            (0, MAX_TOOL_STREAM_BYTES),
            ToolTerminalClassification::StderrCapExceeded,
        ),
    ] {
        let exact = run_tool(
            &shell_invocation(&format!("/usr/bin/head -c 4194304 /dev/zero{redirect}")),
            Path::new("."),
            Duration::from_secs(10),
        );
        assert_eq!(exact.status, RunAttemptOutcome::Completed, "{label}");
        assert_eq!(
            (exact.stdout.len(), exact.stderr.len()),
            retained,
            "{label}"
        );

        let excess = run_tool(
            &shell_invocation(&format!("/usr/bin/head -c 4194305 /dev/zero{redirect}")),
            Path::new("."),
            Duration::from_secs(10),
        );
        assert_eq!(excess.status, RunAttemptOutcome::Failed, "{label}");
        assert_eq!(excess.classification, Some(classification), "{label}");
        assert!(matches!(excess.exit_code, None | Some(0)), "{label}");
        assert_eq!(
            (excess.stdout.len(), excess.stderr.len()),
            retained,
            "{label}"
        );
    }
}

#[test]
fn forced_reap_fails_the_run_and_hands_the_leader_to_a_reaper() {
    force_reap_timeout_for_test(true);
    let started = Instant::now();
    let outcome = execute_timed_out_after_term_ready(
        "runner-forced-reap",
        "trap '' TERM; printf %s $$; : > term-ready; while :; do /bin/sleep 1; done",
    );
    force_reap_timeout_for_test(false);

    assert_eq!(outcome.status, RunAttemptOutcome::Failed);
    assert_eq!(
        outcome.classification,
        Some(ToolTerminalClassification::ProcessReapFailed)
    );
    assert!(started.elapsed() >= Duration::from_secs(2));
    assert!(started.elapsed() < Duration::from_secs(4));

    let leader = std::str::from_utf8(&outcome.stdout)
        .expect("leader pid is UTF-8")
        .parse::<i32>()
        .expect("the Tool reports its leader pid");
    let leader = rustix::process::Pid::from_raw(leader).expect("leader pid is positive");
    let reaping = Instant::now();
    loop {
        match rustix::process::waitid(
            rustix::process::WaitId::Pid(leader),
            rustix::process::WaitIdOptions::EXITED
                | rustix::process::WaitIdOptions::NOHANG
                | rustix::process::WaitIdOptions::NOWAIT,
        ) {
            Err(rustix::io::Errno::CHILD) => break,
            Ok(_) => {}
            Err(error) => panic!("leader observation failed: {error}"),
        }
        assert!(
            reaping.elapsed() < Duration::from_secs(5),
            "the leader outlived its forced reap without being reaped"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn runner_noop_lifecycle() {
    let cancelled = AtomicBool::new(false);
    for _ in 0..4 {
        let outcome = execute_tool_invocation(
            &ToolInvocation {
                executable: "/usr/bin/true".to_owned(),
                argv: Vec::new(),
            },
            Path::new("."),
            ToolRunControl {
                cancelled: &cancelled,
                deadline: Instant::now() + Duration::from_secs(5),
            },
        );
        assert_eq!(outcome.status, RunAttemptOutcome::Completed);
        assert_eq!(outcome.exit_code, Some(0));
    }
}

#[test]
fn runner_output_drain() {
    const FILTER: &str = "tests::tool_runner::unix_process::runner_output_drain";
    const MARKER: &str = "escaped-output-holder";
    if run_escaped_output_fixture(MARKER, false) {
        return;
    }
    let workspace = empty_workspace("runner-output-drain");
    std::fs::write(workspace.join(MARKER), b"fixture").expect("fixture mode is selected");
    let started = Instant::now();
    let outcome = run_tool(
        &escaped_output_invocation(FILTER),
        &workspace,
        Duration::from_secs(5),
    );

    assert_eq!(outcome.status, RunAttemptOutcome::Failed);
    assert_eq!(
        outcome.classification,
        Some(ToolTerminalClassification::OutputDrainTimeout)
    );
    assert!(contains_bytes(&outcome.stdout, b"leader-done"));
    assert!(started.elapsed() < Duration::from_secs(3));
}

#[test]
fn runner_term_grace() {
    let started = Instant::now();
    let outcome = execute_timed_out_after_term_ready(
        "runner-term-grace",
        "trap '' TERM; : > term-ready; printf ready; while :; do /bin/sleep 1; done",
    );

    assert_eq!(outcome.status, RunAttemptOutcome::TimedOut);
    assert_eq!(
        outcome.classification,
        Some(ToolTerminalClassification::ToolTimedOut)
    );
    assert_eq!(outcome.stdout, b"ready");
    assert!(started.elapsed() >= Duration::from_secs(1));
    assert!(started.elapsed() < Duration::from_secs(3));
}

#[test]
fn runner_cancellation_lifecycle() {
    let workspace = empty_workspace("runner-cancelled-after-ready");
    let (_elapsed, outcome) = measure_ready_tool_cancellation(&workspace)
        .expect("one ready Tool is cancelled through the production controller");

    assert_eq!(outcome.status, RunAttemptOutcome::Cancelled);
    assert_eq!(
        outcome.classification,
        Some(ToolTerminalClassification::Cancelled)
    );
    assert_eq!(outcome.exit_code, None);
    assert!(outcome.stdout.is_empty());
    assert!(outcome.stderr.is_empty());
    assert_eq!(
        std::fs::read(workspace.join(READY_CANCELLATION_MARKER))
            .expect("the Tool published readiness"),
        b"ready"
    );
}
