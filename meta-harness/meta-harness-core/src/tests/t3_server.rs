use std::path::Path;
use std::time::Duration;

#[cfg(unix)]
use super::{Dir, executable, read};
use crate::t3::server::{Server, listening_origin};
use crate::t3::t3_version;

#[cfg(unix)]
const PYTHON: &str = "/usr/bin/python3";

#[cfg(unix)]
const NODE: &str = r#"
import json, os, signal, subprocess, sys, time
path, children = sys.argv[1], json.loads(sys.argv[2])
if path.endswith("stubborn"):
    signal.signal(signal.SIGTERM, signal.SIG_IGN)
for child in children:
    held = {name: value for name, value in os.environ.items() if name != "T3CODE_HOME"}
    if child["home"]:
        held["T3CODE_HOME"] = child["home"]
    spoken = subprocess.PIPE if child["piped"] else subprocess.DEVNULL
    subprocess.Popen(child["argv"], env=held, stdin=spoken, stdout=subprocess.DEVNULL,
                     stderr=subprocess.DEVNULL, start_new_session=child["alone"])
if path:
    with open(path + ".new", "w") as told:
        told.write(f"{os.getpid()} {os.getppid()}")
    os.rename(path + ".new", path)
    time.sleep(60)
"#;

#[cfg(unix)]
fn node(path: &str, children: &[serde_json::Value]) -> Vec<String> {
    let children = serde_json::Value::from(children).to_string();
    [PYTHON, "-c", NODE, path, &children]
        .map(str::to_owned)
        .into()
}

#[cfg(unix)]
fn in_shell(script: &str, paths: &[String]) -> Vec<String> {
    let given = ["/bin/sh", "-c", script, PYTHON, NODE].map(str::to_owned);
    given.into_iter().chain(paths.iter().cloned()).collect()
}

#[cfg(unix)]
fn child(argv: &[String], home: Option<&Path>, piped: bool, alone: bool) -> serde_json::Value {
    serde_json::json!({"argv": argv, "home": home, "piped": piped, "alone": alone})
}

#[cfg(unix)]
async fn told(path: &Path) -> Vec<i32> {
    for _ in 0..200 {
        if let Ok(text) = std::fs::read_to_string(path) {
            let pids = text.split(' ').map(|pid| pid.parse().unwrap());
            return pids.collect();
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{} did not start", path.display());
}

#[cfg(unix)]
fn runs(pid: i32) -> bool {
    let listing = std::process::Command::new("ps")
        .args(["-o", "stat=", "-p", &pid.to_string()])
        .output()
        .unwrap();
    let state = String::from_utf8_lossy(&listing.stdout);
    !state.trim().is_empty() && !state.trim().starts_with('Z')
}

#[cfg(unix)]
#[tokio::test]
async fn a_start_ends_the_agents_an_earlier_t3_left_and_nothing_else() {
    let dir = Dir::new();
    let (home, foreign) = (dir.join("home"), dir.join("home2"));
    std::fs::create_dir_all(home.join("userdata")).unwrap();
    let ours = Some(home.as_path());
    let at = |name: &str| dir.join(name).to_string_lossy().into_owned();
    let one = |name: &str| node(&at(name), &[]);

    let gone = ["agent", "tool-stubborn", "mate", "wrapped"];
    let stay = [
        "cleared",
        "background",
        "opened",
        "opened-host",
        "running",
        "running-host",
        "producer",
        "consumer",
        "foreign",
    ];
    let agent = node(
        &at("agent"),
        &[
            child(&one("tool-stubborn"), ours, true, true),
            child(&one("mate"), ours, false, false),
            child(&one("cleared"), None, true, false),
            child(&one("background"), ours, false, true),
        ],
    );
    let wrapped = in_shell(r#""$0" -c "$1" "$2" "[]"; :"#, &[at("wrapped")]);
    let opened = node(
        &at("opened"),
        &[child(&one("opened-host"), ours, true, false)],
    );
    let pipeline = in_shell(
        r#""$0" -c "$1" "$2" "[]" | "$0" -c "$1" "$3" "[]""#,
        &[at("producer"), at("consumer")],
    );
    let running = node(
        &at("running"),
        &[
            child(&one("running-host"), ours, true, false),
            child(&pipeline, ours, false, true),
        ],
    );
    let orphans = node(
        "",
        &[
            child(&agent, ours, true, true),
            child(&wrapped, ours, true, true),
            child(&opened, ours, false, true),
            child(&running, None, false, true),
            child(&one("foreign"), Some(&foreign), true, true),
        ],
    );
    let left = std::process::Command::new(&orphans[0])
        .args(&orphans[1..])
        .status();
    assert!(left.unwrap().success());
    let mut pids = std::collections::BTreeMap::new();
    for name in gone.iter().chain(&stay) {
        pids.insert(*name, told(&dir.join(name)).await);
    }
    pids.insert("shell", vec![pids["wrapped"][1]]);

    let binary = dir.join("t3");
    executable(&binary, "#!/bin/sh\nexit 1\n");
    assert!(Server::start(&binary, &home).await.is_err());
    let still: Vec<&str> = pids
        .iter()
        .filter(|(_, pids)| runs(pids[0]))
        .map(|(name, _)| *name)
        .collect();
    for pid in pids.values().map(|pids| pids[0]).filter(|pid| runs(*pid)) {
        let pid = rustix::process::Pid::from_raw(pid).unwrap();
        let _ = rustix::process::kill_process(pid, rustix::process::Signal::KILL);
    }
    let mut stay = stay.to_vec();
    stay.sort_unstable();
    assert_eq!(still, stay);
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
async fn serving(dir: &Dir) -> (Server, i32, i32) {
    let home = dir.join("home");
    std::fs::create_dir_all(home.join("userdata")).unwrap();
    let binary = dir.join("t3");
    executable(&binary, &T3.replace("VERSION", t3_version()));
    let server = Server::start(&binary, &home).await.expect("T3 serves");
    let runtime = read(&home.join("userdata/server-runtime.json"));
    let runtime: serde_json::Value = serde_json::from_str(&runtime).unwrap();
    let t3 = i32::try_from(runtime["pid"].as_i64().unwrap()).unwrap();
    (server, t3, read(&home.join("agent")).parse().unwrap())
}

#[cfg(unix)]
fn send(pid: i32, how: rustix::process::Signal) {
    let pid = rustix::process::Pid::from_raw(pid).unwrap();
    rustix::process::kill_process(pid, how).unwrap();
}

#[cfg(unix)]
#[tokio::test]
async fn a_t3_that_dies_alone_leaves_no_agent_of_its_launcher() {
    let dir = Dir::new();
    let (_server, t3, agent) = serving(&dir).await;
    send(t3, rustix::process::Signal::KILL);
    for _ in 0..50 {
        if !runs(agent) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    send(agent, rustix::process::Signal::KILL);
    panic!("the agent goes on");
}

#[cfg(unix)]
#[tokio::test]
async fn a_t3_that_stands_still_has_not_ended_and_can_still_be_stopped() {
    use rustix::process::Signal;
    let dir = Dir::new();
    let (mut server, t3, agent) = serving(&dir).await;
    let mut agent_lives = Vec::new();
    for how in [Signal::STOP, Signal::CONT, Signal::STOP] {
        send(t3, how);
        tokio::time::sleep(Duration::from_millis(500)).await;
        agent_lives.push(server.runs() && runs(agent));
    }
    let limit = Duration::from_secs(20);
    let stopped = tokio::time::timeout(limit, server.stop()).await.is_ok();
    let left = [t3, agent].map(runs);
    if !stopped {
        send(t3, Signal::KILL);
    }
    assert_eq!(agent_lives, [true; 3]);
    assert!(stopped, "the stop goes on");
    assert_eq!(left, [false; 2]);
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
