#![cfg(target_os = "macos")]

use liquid_app_runtime::SEATBELT_PROFILE;
use std::{net::TcpListener, process::Command, time::Duration};

const WORKER: &str = env!("CARGO_BIN_EXE_liquid-app-worker");
const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";

fn under_profile(tool: &str, args: &[&str]) -> Command {
    let mut command = Command::new(SANDBOX_EXEC);
    command
        .args([
            "-p",
            SEATBELT_PROFILE,
            "-D",
            &format!("WORKER={WORKER}"),
            tool,
        ])
        .args(args);
    command
}

#[test]
fn the_profile_denies_running_an_ordinary_tool_on_a_user_file() {
    let secret = std::env::temp_dir().join(format!("liquid-app-secret-{}", std::process::id()));
    std::fs::write(&secret, "private").expect("the file is written");
    let output = under_profile("/bin/cat", &[secret.to_str().expect("utf-8 path")])
        .output()
        .expect("sandbox-exec runs");
    std::fs::remove_file(&secret).expect("the file is removed");
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("Operation not permitted"));
    assert!(!String::from_utf8_lossy(&output.stdout).contains("private"));
}

#[test]
fn the_profile_denies_a_connection_to_a_loopback_listener() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("the listener binds");
    listener.set_nonblocking(true).expect("non-blocking");
    let port = listener.local_addr().expect("address").port().to_string();
    let output = under_profile("/usr/bin/nc", &["-z", "127.0.0.1", &port])
        .output()
        .expect("sandbox-exec runs");
    std::thread::sleep(Duration::from_millis(200));
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("Operation not permitted"));
    assert!(
        listener.accept().is_err(),
        "no connection reached the listener"
    );
}
