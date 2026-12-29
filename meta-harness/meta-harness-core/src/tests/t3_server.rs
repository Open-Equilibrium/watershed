#[cfg(unix)]
use std::os::unix::process::CommandExt;
#[cfg(unix)]
use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant, SystemTime};

use super::Dir;
#[cfg(unix)]
use super::{executable, read};
use crate::platform::{image, process, same_file};
use crate::t3::left_behind::{ends, note_started, starting, stop_left_behind};
#[cfg(unix)]
use crate::t3::server::Server;
use crate::t3::server::listening_origin;
use crate::t3::{running_t3, t3_version};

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

    let binary = super::fake_t3(&dir.join("t3"), "exit 1").await;
    assert!(Server::start(&binary, &home, || Ok(())).await.is_err());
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
if sys.argv[1:] == ["--version"]:
    print("t3 vVERSION")
    sys.exit(0)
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
    let binary = crate::t3::verified(&binary).await.unwrap();
    let server = Server::start(&binary, &home, || Ok(()))
        .await
        .expect("T3 serves");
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
    let binary = super::fake_t3(
        &dir.join("t3"),
        &format!(
            "[ \"$1\" = serve ] || exit 1\n\
             echo start >> \"$T3CODE_HOME/../starts\"\n\
             if [ ! -e \"$T3CODE_HOME/../started\" ]; then : > \"$T3CODE_HOME/../started\"; exit 1; fi\n\
             printf '{{\"pid\":%s,\"serverVersion\":\"{version}\",\"origin\":\"http://127.0.0.1:1\"}}' $$ \
             > \"$T3CODE_HOME/userdata/server-runtime.json\"\n\
             exec sleep 30\n",
            version = t3_version(),
        ),
    ).await;

    let started = std::time::Instant::now();
    let mut server = Server::start(&binary, &home, || Ok(()))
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
    let binary = super::fake_t3(&dir.join("t3"), "exit 1").await;
    assert!(
        Server::start(&binary, &home, || Ok(()))
            .await
            .is_err_and(|e| e.contains("ended 3 times"))
    );
}

const WAITS_FOR: &str = "TEST_WAITS_FOR";

struct Waiting {
    child: std::process::Child,
    until: std::path::PathBuf,
}

impl Waiting {
    fn start(program: &std::path::Path, until: std::path::PathBuf, input: Stdio) -> Self {
        use std::io::BufRead;
        std::fs::write(&until, "").unwrap();
        let mut child = std::process::Command::new(program)
            .args(["--exact", "tests::t3_server::waits", "--nocapture"])
            .env(WAITS_FOR, &until)
            .stdin(input)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let said = std::io::BufReader::new(child.stdout.take().unwrap());
        assert!(said.lines().any(|line| line.unwrap() == "waits"));
        Self { child, until }
    }

    fn runs(&self) -> bool {
        process(self.child.id()).unwrap().is_some()
    }

    fn end(&self) {
        std::fs::remove_file(&self.until).unwrap();
        let limit = Instant::now() + Duration::from_secs(30);
        while self.runs() {
            assert!(Instant::now() < limit, "an ended child still runs");
            std::thread::yield_now();
        }
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn waits() {
    let Some(until) = std::env::var_os(WAITS_FOR) else {
        return;
    };
    println!("\nwaits");
    let limit = Instant::now() + Duration::from_secs(60);
    while std::path::Path::new(&until).exists() && Instant::now() < limit {
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_process_is_known_by_its_start_until_it_has_ended() {
    let dir = Dir::new();
    let test = std::env::current_exe().unwrap();
    let child = Waiting::start(&test, dir.join("until"), Stdio::null());
    for pid in [std::process::id(), child.child.id()] {
        let known = process(pid).unwrap().unwrap();
        assert_eq!(process(pid).unwrap().unwrap().mark, known.mark);
        assert!(known.started <= SystemTime::now() + Duration::from_secs(1));
        assert!(same_file(&image(pid).unwrap().unwrap(), &test));
    }
    child.end();
}

#[test]
fn the_t3_of_a_data_folder_is_found_without_its_service() {
    let home = Dir::new();
    let t3 = home.join("t3");
    std::fs::create_dir(&t3).unwrap();
    assert_eq!(running_t3(&home), None);
    let test = std::env::current_exe().unwrap();
    let child = Waiting::start(&test, home.join("until"), Stdio::null());
    note_started(&t3, child.child.id()).unwrap();
    assert_eq!(running_t3(&home), Some(child.child.id()));
    child.end();
    assert_eq!(running_t3(&home), None);
}

#[test]
fn a_t3_whose_number_was_not_noted_yet_counts_as_running() {
    let home = Dir::new();
    let record = home.join("t3-process.json");
    std::fs::write(&record, "of the T3 before").unwrap();
    let test = std::env::current_exe().unwrap();
    let t3 = Waiting::start(&test, home.join("until"), starting(&home).unwrap());
    assert!(!record.exists());
    let runs = stop_left_behind(&home).unwrap_err();
    assert!(runs.contains("still runs"), "{runs}");
    assert!(t3.runs());
    std::fs::create_dir(home.join("userdata")).unwrap();
    std::fs::write(home.join("userdata/server-runtime.json"), "published").unwrap();
    assert_eq!(
        stop_left_behind(&home),
        Ok(()),
        "only an agent of it is left"
    );
    assert!(t3.runs());
    std::fs::remove_dir_all(home.join("userdata")).unwrap();
    t3.end();
    assert_eq!(stop_left_behind(&home), Ok(()));
}

#[cfg(unix)]
#[tokio::test]
async fn a_t3_left_behind_and_one_that_crashed_leave_no_agent() {
    for crashed in [false, true] {
        let (stopped, still) = left_behind(crashed).await;
        assert_eq!(stopped, Ok(()));
        assert_eq!(still, [false; 3], "crashed: {crashed}");
    }
}

#[cfg(unix)]
async fn left_behind(crashed: bool) -> (Result<(), String>, Vec<bool>) {
    let dir = Dir::new();
    let home = dir.join("home");
    std::fs::create_dir_all(home.join("userdata")).unwrap();
    let ours = Some(home.as_path());
    let at = |name: &str| dir.join(name).to_string_lossy().into_owned();
    let t3 = node(
        &at("t3"),
        &[
            child(&node(&at("agent"), &[]), ours, true, true),
            child(&node(&at("launcher"), &[]), ours, false, false),
        ],
    );
    let mut t3 = std::process::Command::new(&t3[0])
        .args(&t3[1..])
        .env("T3CODE_HOME", &home)
        .stdin(starting(&home).unwrap())
        .stdout(Stdio::null())
        .process_group(0)
        .spawn()
        .unwrap();
    note_started(&home, t3.id()).unwrap();
    let mut pids = Vec::new();
    for name in ["t3", "agent", "launcher"] {
        pids.push(told(&dir.join(name)).await[0]);
    }
    if crashed {
        send(pids[0], rustix::process::Signal::KILL);
        while runs(pids[0]) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }
    let stopped = stop_left_behind(&home);
    let still: Vec<bool> = pids.iter().map(|pid| runs(*pid)).collect();
    for pid in pids.iter().filter(|pid| runs(**pid)) {
        send(*pid, rustix::process::Signal::KILL);
    }
    t3.wait().unwrap();
    (stopped, still)
}

#[test]
fn only_the_t3_that_serves_this_home_is_ended() {
    let home = Dir::new();
    std::fs::create_dir(home.join("userdata")).unwrap();
    let t3 = home.join(format!("t3{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(std::env::current_exe().unwrap(), &t3).unwrap();
    let t3 = Waiting::start(&t3, home.join("until"), Stdio::null());
    let pid = t3.child.id();
    let published = |started: &str| {
        let text = format!(r#"{{"pid":{pid},"startedAt":"{started}"}}"#);
        std::fs::write(home.join("userdata/server-runtime.json"), text).unwrap();
    };
    let (long_ago, later) = ("2020-01-01T00:00:00.000Z", "2100-01-01T00:00:00.000Z");
    published(later);
    assert_eq!(stop_left_behind(&home), Ok(()));
    assert!(t3.runs(), "it serves another home");

    let lock = rusqlite::Connection::open(home.join("userdata/server-owner.sqlite")).unwrap();
    lock.execute_batch("BEGIN EXCLUSIVE").unwrap();
    published(long_ago);
    assert!(stop_left_behind(&home).is_err());
    assert!(t3.runs(), "it started after the T3 of this number");
    published(later);
    let record = format!(r#"{{"pid":{pid},"started":"another time"}}"#);
    std::fs::write(home.join("t3-process.json"), record).unwrap();
    assert!(stop_left_behind(&home).is_err());
    assert!(t3.runs(), "the record tells that it is another");

    std::fs::write(home.join("t3-process.json"), "{").unwrap();
    assert!(stop_left_behind(&home).is_err());
    assert!(!t3.runs());
}

#[test]
fn what_ends_a_moment_later_has_ended() {
    let runs_for = |mut looks: u32| {
        ends(3, move || {
            looks = looks.saturating_sub(1);
            Ok(looks > 0)
        })
    };
    assert_eq!(runs_for(1), Ok(true));
    assert_eq!(runs_for(3), Ok(true));
    assert_eq!(runs_for(4), Ok(false));
    assert_eq!(
        ends(3, || Err("unknown".to_owned())),
        Err("unknown".to_owned())
    );
}

#[test]
fn only_t3s_own_lock_tells_that_an_unknown_t3_has_ended() {
    let home = Dir::new();
    std::fs::create_dir(home.join("userdata")).unwrap();
    let record = home.join("t3-process.json");
    assert_eq!(stop_left_behind(&home), Ok(()));
    let lock = rusqlite::Connection::open(home.join("userdata/server-owner.sqlite")).unwrap();
    lock.execute_batch("BEGIN EXCLUSIVE").unwrap();
    for known in [None, Some("{")] {
        if let Some(known) = known {
            std::fs::write(&record, known).unwrap();
        }
        let runs = stop_left_behind(&home).unwrap_err();
        assert!(runs.contains("still runs"), "{runs}");
    }
    drop(lock);
    assert_eq!(stop_left_behind(&home), Ok(()));
    assert!(!record.exists());
    std::fs::write(
        home.join("userdata/server-owner.sqlite"),
        "no database, but text",
    )
    .unwrap();
    let unknown = stop_left_behind(&home).unwrap_err();
    assert!(unknown.contains("Could not find out"), "{unknown}");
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

#[cfg(target_os = "linux")]
#[test]
fn only_the_slice_t3_names_after_its_own_data_is_stopped() {
    let named = |home: &str| crate::t3::agent_slice::name(std::path::Path::new(home));
    let slice = "app-t3code-agents-492775dc483d.slice";
    assert_eq!(named("/home/person/.meta-harness/t3"), slice);
    assert_eq!(named("/home//person/x/../.meta-harness/./t3"), slice);
    assert_ne!(named("/home/person/.t3"), slice);
}
