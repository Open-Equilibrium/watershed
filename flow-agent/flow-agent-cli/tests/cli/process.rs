use super::flow_command;
use std::{
    io::{Read, Write},
    process::{Child, Output, Stdio},
    time::{Duration, Instant},
};

pub(super) fn closed_pipe_stdout() -> Stdio {
    let mut reader = flow_command()
        .arg("--version")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("pipe reader should spawn");
    let writer = reader.stdin.take().expect("pipe writer is available");
    assert!(
        reader.wait().expect("pipe reader should exit").success(),
        "pipe reader should close its stdin"
    );
    Stdio::from(writer)
}

pub(super) fn wait_with_input_and_output_before(
    child: Child,
    input: &[u8],
    timeout: Duration,
) -> Output {
    wait_with_io_before(child, Some(input.to_vec()), timeout)
}

pub(super) fn wait_with_output_before(child: Child, timeout: Duration) -> Output {
    wait_with_io_before(child, None, timeout)
}

pub(super) fn cli_child_watchdog() -> Duration {
    if std::env::var_os("CARGO_LLVM_COV").is_some() {
        Duration::from_secs(30)
    } else {
        Duration::from_secs(10)
    }
}

fn wait_with_io_before(mut child: Child, input: Option<Vec<u8>>, timeout: Duration) -> Output {
    let started = Instant::now();
    let stdin_writer = input.map(|input| {
        let mut stdin = child.stdin.take().expect("stdin is piped");
        std::thread::spawn(move || stdin.write_all(&input))
    });
    let stdout_reader =
        read_to_end_in_thread(child.stdout.take().expect("stdout is piped"), "stdout");
    let stderr_reader =
        read_to_end_in_thread(child.stderr.take().expect("stderr is piped"), "stderr");
    let status = loop {
        if let Some(status) = child.try_wait().expect("child status should be readable") {
            break status;
        }
        if started.elapsed() >= timeout {
            child.kill().expect("timed-out child should stop");
            child.wait().expect("timed-out child should be reaped");
            if let Some(stdin_writer) = stdin_writer {
                let _ = stdin_writer.join();
            }
            let _ = stdout_reader.join();
            let _ = stderr_reader.join();
            panic!("child did not exit within {timeout:?}");
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    if let Some(stdin_writer) = stdin_writer {
        stdin_writer
            .join()
            .expect("stdin writer should finish")
            .expect("stdin write");
    }
    Output {
        status,
        stdout: stdout_reader.join().expect("stdout reader should finish"),
        stderr: stderr_reader.join().expect("stderr reader should finish"),
    }
}

pub(super) fn read_to_end_in_thread(
    mut reader: impl Read + Send + 'static,
    stream: &'static str,
) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut output = Vec::new();
        reader
            .read_to_end(&mut output)
            .unwrap_or_else(|error| panic!("{stream} should be readable: {error}"));
        output
    })
}
