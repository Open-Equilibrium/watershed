use std::path::Path;
use std::time::Duration;

#[cfg(unix)]
use super::{Dir, executable, read};
use crate::t3::server::{Server, listening_origin};
use crate::t3::t3_version;

#[cfg(unix)]
const LEFT: &str = r#"
import os, subprocess, sys, time
kind = sys.argv[1]
if os.fork():
    os._exit(0)
os.setsid()
null = os.open(os.devnull, os.O_RDWR)
stubborn = "import signal, time; signal.signal(signal.SIGTERM, signal.SIG_IGN); time.sleep(60)"
helper = subprocess.Popen(
    [sys.executable, "-c", stubborn],
    stdin=subprocess.PIPE if kind == "editor" else null,
    stdout=null,
    stderr=null,
    start_new_session=True,
)
print(os.getpid(), helper.pid, flush=True)
if kind == "editor":
    for stream in range(3):
        os.dup2(null, stream)
time.sleep(60)
"#;

#[cfg(unix)]
fn left(kind: &str, home: &Path) -> Vec<rustix::process::Pid> {
    use std::io::BufRead;
    use std::process::{Command, Stdio};
    let mut started = Command::new("/usr/bin/python3")
        .args(["-c", LEFT, kind])
        .env("T3CODE_HOME", home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    let mut said = std::io::BufReader::new(started.stdout.take().unwrap());
    said.read_line(&mut line).unwrap();
    started.wait().unwrap();
    line.split_whitespace()
        .map(|pid| rustix::process::Pid::from_raw(pid.parse().unwrap()).unwrap())
        .collect()
}

#[cfg(unix)]
#[tokio::test]
async fn a_start_ends_the_agents_an_earlier_t3_left_and_nothing_else() {
    use rustix::process::{Signal, kill_process, test_kill_process};
    let dir = Dir::new();
    let home = dir.join("home");
    std::fs::create_dir_all(home.join("userdata")).unwrap();
    let agent = left("agent", &home);
    let editor = left("editor", &home);
    let foreign = left("agent", &dir.join("home2"));
    let binary = dir.join("t3");
    executable(&binary, "#!/bin/sh\nexit 1\n");
    assert!(Server::start(&binary, &home).await.is_err());
    let runs = |pids: &[rustix::process::Pid]| -> Vec<bool> {
        let runs = pids.iter().map(|pid| test_kill_process(*pid).is_ok());
        runs.collect()
    };
    let (agent, others) = (runs(&agent), [runs(&editor), runs(&foreign)]);
    for pid in editor.into_iter().chain(foreign) {
        let _ = kill_process(pid, Signal::KILL);
    }
    assert_eq!(agent, [false, false]);
    assert_eq!(others, [[true, true], [true, true]]);
}

#[cfg(unix)]
const T3: &str = r#"#!/usr/bin/python3
import json, os, subprocess, sys, time
home = os.environ["T3CODE_HOME"]
null = subprocess.DEVNULL
launcher = """
import subprocess, sys, time
sleep = [sys.executable, "-c", "import time; time.sleep(60)"]
agent = subprocess.Popen(sleep, stdin=subprocess.PIPE, start_new_session=True)
open(sys.argv[1], "w").write(str(agent.pid))
time.sleep(60)
"""
agent = os.path.join(home, "agent")
subprocess.Popen([sys.executable, "-c", launcher, agent], stdin=null, stdout=null, stderr=null)
while not os.path.exists(agent) or not os.path.getsize(agent):
    time.sleep(0.01)
with open(os.path.join(home, "userdata/server-runtime.json"), "w") as runtime:
    json.dump({"pid": os.getpid(), "serverVersion": "VERSION", "origin": "http://127.0.0.1:1"}, runtime)
time.sleep(60)
"#;

#[cfg(unix)]
#[tokio::test]
async fn a_t3_that_dies_alone_leaves_no_agent_of_its_launcher() {
    use rustix::process::{Pid, Signal, kill_process, test_kill_process};
    let dir = Dir::new();
    let home = dir.join("home");
    std::fs::create_dir_all(home.join("userdata")).unwrap();
    let binary = dir.join("t3");
    executable(&binary, &T3.replace("VERSION", t3_version()));
    let _server = Server::start(&binary, &home).await.expect("T3 serves");
    let runtime = read(&home.join("userdata/server-runtime.json"));
    let runtime: serde_json::Value = serde_json::from_str(&runtime).unwrap();
    let pid = |text: &str| Pid::from_raw(text.parse().unwrap()).unwrap();
    let agent = pid(&read(&home.join("agent")));
    kill_process(pid(&runtime["pid"].to_string()), Signal::KILL).unwrap();
    for _ in 0..50 {
        if test_kill_process(agent).is_err() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    kill_process(agent, Signal::KILL).unwrap();
    panic!("the agent goes on");
}

#[cfg(unix)]
#[tokio::test]
async fn a_server_that_ends_during_its_start_is_started_again() {
    let dir = Dir::new();
    let home = dir.join("home");
    std::fs::create_dir_all(home.join("userdata")).unwrap();
    let binary = dir.join("t3");
    executable(
        &binary,
        &format!(
            "#!/bin/sh\n\
             [ \"$1\" = serve ] || exit 1\n\
             echo start >> \"$T3CODE_HOME/../starts\"\n\
             if [ ! -e \"$T3CODE_HOME/../started\" ]; then : > \"$T3CODE_HOME/../started\"; exit 1; fi\n\
             printf '{{\"pid\":%s,\"serverVersion\":\"{version}\",\"origin\":\"http://127.0.0.1:1\"}}' $$ \
             > \"$T3CODE_HOME/userdata/server-runtime.json\"\n\
             exec sleep 30\n",
            version = t3_version(),
        ),
    );

    let started = std::time::Instant::now();
    let mut server = Server::start(&binary, &home)
        .await
        .expect("the second start serves");
    assert_eq!(server.origin, "http://127.0.0.1:1");
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(
        read(&dir.join("starts")).lines().count(),
        2,
        "started again once"
    );
    server.stop().await;
    executable(&binary, "#!/bin/sh\nexit 1\n");
    assert!(
        Server::start(&binary, &home)
            .await
            .is_err_and(|e| e.contains("ended 3 times"))
    );
}

#[test]
fn a_stale_pid_counts_as_t3_only_when_it_serves_the_folder_with_the_binary() {
    let (binary, home) = (Path::new("/x/t3"), Path::new("/data/a"));
    let arguments = [
        "serve",
        "--host",
        "127.0.0.1",
        "--no-browser",
        "--base-dir",
        home.to_str().unwrap(),
    ];
    let prefix = format!("/x/t3 {}", arguments.join(" "));
    for (command, runs) in [
        (prefix.as_str(), true),
        (&prefix.replace("/data/a", "/data/b"), false),
        (&format!("{prefix}2"), false),
        (&prefix.replace("t3", "t3backup"), false),
        ("/x/t3-helper serve --other", false),
        ("/x/t3 auth session issue", false),
    ] {
        assert_eq!(
            crate::platform::matches_command(command, binary, &arguments),
            runs,
            "{command}"
        );
    }
}

#[test]
fn a_failed_executable_lookup_is_never_identity_evidence() {
    let binary = std::env::current_exe().unwrap();
    let missing = Path::new("missing-t3-executable");
    assert!(crate::platform::same_image(Some(binary.as_path()), &binary));
    assert!(!crate::platform::same_image(None, &binary));
    assert!(!crate::platform::same_image(Some(missing), missing));
    assert!(!crate::platform::same_image(Some(missing), &binary));
}

#[test]
fn a_server_of_another_release_fails_at_once_naming_both() {
    let text = r#"{"pid":7,"serverVersion":"0.0.0","origin":"http://127.0.0.1:1"}"#;
    assert_eq!(
        listening_origin(text, Some(7)),
        Err(format!(
            "The t3 executable runs T3 0.0.0; Meta-Harness needs {}",
            t3_version()
        ))
    );
}

#[test]
fn t3_stays_on_loopback_and_publishes_itself_through_tailscale_serve() {
    let args = crate::t3::server::serve_args();
    assert!(args.contains(&"--tailscale-serve"), "{args:?}");
    let host = args
        .iter()
        .position(|arg| *arg == "--host")
        .map(|at| args[at + 1]);
    assert_eq!(host, Some("127.0.0.1"), "{args:?}");
}
