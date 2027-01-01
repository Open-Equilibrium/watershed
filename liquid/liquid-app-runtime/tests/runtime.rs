use liquid_app_runtime::AppErrorKind::{Build, Limit, Run, Worker};
use liquid_app_runtime::{
    AppError, AppErrorKind, AppWorker, Confinement, Host, MAX_READ_BYTES_PER_CALL,
    MAX_READ_ROWS_PER_CALL, MAX_VIEW_WATCHES, MAX_WORKER_REQUEST_BYTES, MAX_WRITE_BYTES_PER_CALL,
    MAX_WRITES_PER_CALL, WALL_CLOCK_LIMIT_MS,
};
use rustix::process::{Pid, Signal, kill_process, test_kill_process};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap, io::Write, path::Path, path::PathBuf, process::Command, time::Duration,
};

const WORKER: &str = env!("CARGO_BIN_EXE_liquid-app-worker");

const APP: &str = r#"import { app, query } from "liquid:app";
import { add } from "./math";
export function total(xs: number[] = [4, 5]): number { return xs.reduce((sum: number, x: number) => add(sum, x), 0); }
export default app({ queries: { guarded: query((db) => { try { db.table("Tasks").list(); } catch (error) {} return 1; }) } });
"#;

const GREEDY: &str = r#"import { app, query, action, table, text } from "liquid:app";
const items = table("Items", { name: text() });
export default app({
  tables: { items },
  queries: {
    spree: query((db) => { for (let i = 0; i < 3; i++) { try { db.table(items).list({ limit: 500 }); } catch (error) {} } return 1; }),
  },
  actions: {
    fill: action({ description: "Add many" }, (db) => { for (let i = 0; i < 501; i++) { try { db.table(items).insert({ name: "x" }); } catch (error) {} } }),
    stuff: action({ description: "Add big" }, (db) => { for (let i = 0; i < 3; i++) { try { db.table(items).insert({ name: "x".repeat(530000) }); } catch (error) {} } }),
  },
});
"#;

const MATH: &str = "export function add(a: number, b: number): number { return a + b; }";

const UI: &str = r#"import { useQuery } from "liquid:app";
export default () => <button onClick={() => {}}>{`Open ${useQuery("open")}`}</button>;
"#;

fn files(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
    entries
        .iter()
        .map(|(name, source)| (name.to_string(), source.to_string()))
        .collect()
}

fn started() -> AppWorker {
    AppWorker::spawn(Path::new(WORKER), Confinement::SYSTEM).expect("the worker starts")
}

fn direct() -> Command {
    let confinement = if cfg!(target_os = "macos") {
        Confinement::UnconfinedForTests
    } else {
        Confinement::SYSTEM
    };
    let mut worker = Command::new(WORKER);
    worker.args(["--confinement", confinement.token()]);
    worker
}

fn loaded() -> AppWorker {
    let mut worker = started();
    let app = files(&[("app.ts", APP), ("math.ts", MATH), ("ui.tsx", UI)]);
    worker.load("app.ts", app).expect("the App loads");
    worker
}

fn fails<T: std::fmt::Debug>(outcome: Result<T, AppError>, phrase: &str, kind: AppErrorKind) {
    let error = outcome.expect_err(phrase);
    assert!(
        error.message().contains(phrase) && error.kind() == kind,
        "{error} is not {phrase}"
    );
}

struct Answers<F>(F);

impl<F: FnMut() -> Result<Value, AppError>> Host for Answers<F> {
    fn request(&mut self, _: &Value) -> Result<Value, AppError> {
        (self.0)()
    }
}

fn answer(value: Value) -> Answers<impl FnMut() -> Result<Value, AppError>> {
    Answers(move || Ok(value.clone()))
}

fn total(worker: &mut AppWorker, args: &[Value]) -> Result<Value, AppError> {
    worker.call_with("total", args, &mut answer(Value::Null))
}

struct Peer(AppWorker, PathBuf);

impl Drop for Peer {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.1);
    }
}

fn peer(name: &str, replies: &[&str]) -> Peer {
    let script = std::env::temp_dir().join(format!("liquid-app-{name}-{}", std::process::id()));
    let framed = replies.iter().map(|reply| {
        let length = reply
            .len()
            .to_be_bytes()
            .map(|byte| format!("\\0{byte:03o}"));
        format!("{}{reply}", length[4..].concat())
    });
    let body = format!(
        "#!/bin/sh\nprintf '%b' '{}'\nexec /bin/cat 3>&1 >/dev/null\n",
        framed.collect::<String>()
    );
    std::fs::write(&script, body).expect("the script is written");
    std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755))
        .expect("the script runs");
    Peer(
        AppWorker::spawn(&script, Confinement::UnconfinedForTests).expect("the peer starts"),
        script,
    )
}

const LOADED: &str = r#"{"status":"loaded","declaration":null,"notes":[]}"#;
const ASK: &str = r#"{"status":"ask","request":{"op":"list"}}"#;
const VALUE: &str = r#"{"status":"value","value":1}"#;

#[test]
fn the_host_enforces_refusals_and_drives_views_until_the_last_one_closes() {
    let mut worker = loaded();
    let mut refused = Answers(|| Err(AppError::new(Run, "not connected to Tasks")));
    let outcome = worker.call_with("queries.guarded", &[], &mut refused);
    fails(outcome, "not connected", Run);
    let (mut pending, mut null) = (answer(json!({"pending": true})), answer(Value::Null));
    let tree = worker.open_view(1, &mut pending).unwrap();
    worker.open_view(2, &mut pending).unwrap();
    let button = &tree["children"][0];
    assert_eq!(button["children"][0], "Open undefined");
    let handler = button["props"]["onClick"]["handler"].as_u64().unwrap();
    worker
        .view_event(1, handler, Value::Null, &mut null)
        .unwrap();
    let pushed = worker.view_push(1, 0, json!(7), &mut null).unwrap();
    assert_eq!(pushed["children"][0]["children"][0], "Open 7");
    fails(worker.view_fail(2, 0, "gone", &mut null), "gone", Run);
    assert!(!worker.lost_views());
    worker.close_view(1);
    assert!(worker.pid().is_some(), "a view is still open");
    worker.close_view(2);
    assert_eq!(worker.pid(), None, "no view keeps the worker running");
}

#[test]
fn a_lost_worker_restarts_with_its_app_and_an_unresponsive_one_is_killed_at_the_wall_clock() {
    let mut worker = loaded();
    let broken = files(&[("app.ts", "export const = ;")]);
    fails(worker.load("app.ts", broken.clone()), "app.ts:1:", Build);
    assert!(!worker.loads("app.ts", &broken.into()));
    let oversize = answer(json!("x".repeat(MAX_WORKER_REQUEST_BYTES)));
    let outcome = worker.call_with("queries.guarded", &[], &mut { oversize });
    fails(outcome, &MAX_WORKER_REQUEST_BYTES.to_string(), Limit);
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
    fails(outcome, &WALL_CLOCK_LIMIT_MS.to_string(), Limit);
    assert!(test_kill_process(stopped).is_err());
}

#[test]
fn a_worker_cannot_override_a_host_refusal_or_outrun_the_wall_clock_with_queued_replies() {
    let Peer(worker, _) = &mut peer("peer", &[LOADED, ASK, VALUE, ASK, VALUE]);
    worker.load("app.ts", files(&[("app.ts", MATH)])).unwrap();
    let mut refused = Answers(|| Err(AppError::new(Run, "not connected to Tasks")));
    fails(
        worker.call_with("add", &[], &mut refused),
        "not connected",
        Run,
    );
    let late = Duration::from_millis(WALL_CLOCK_LIMIT_MS + 100);
    let slow = || {
        std::thread::sleep(late);
        Ok(Value::Null)
    };
    let outcome = worker.call_with("add", &[], &mut Answers(slow));
    fails(outcome, &WALL_CLOCK_LIMIT_MS.to_string(), Limit);
    assert_eq!(worker.pid(), None);
    let insert = r#"{"status":"ask","request":{"op":"insert"}}"#;
    let Peer(worker, _) = &mut loaded_peer("written", &[insert, VALUE]);
    let written = worker.call_with("add", &[], &mut Answers(slow));
    assert_eq!(written.unwrap(), json!(1));
}

fn greedy_answers() -> [(&'static str, &'static str, Value, usize, String); 4] {
    let over = |what: &str| format!("App {what} in one call");
    let id = json!({"id": "r"});
    [
        (
            "actions.fill",
            r#"{"op":"insert"}"#,
            id.clone(),
            MAX_WRITES_PER_CALL,
            over(&format!("writes more than {MAX_WRITES_PER_CALL} rows")),
        ),
        (
            "actions.stuff",
            r#"{"op":"insert","values":{"name":"BIG"}}"#,
            id,
            1,
            over(&format!(
                "writes more than {MAX_WRITE_BYTES_PER_CALL} bytes"
            )),
        ),
        (
            "queries.spree",
            r#"{"op":"list"}"#,
            json!({"rows": vec![json!({"id": "r"}); 3_000]}),
            2,
            over(&format!("reads more than {MAX_READ_ROWS_PER_CALL} rows")),
        ),
        (
            "queries.spree",
            r#"{"op":"list"}"#,
            json!({"rows": ["x".repeat(2_100_000)]}),
            2,
            over(&format!("reads more than {MAX_READ_BYTES_PER_CALL} bytes")),
        ),
    ]
}

#[test]
fn the_host_counts_what_a_call_reads_and_writes_even_when_the_app_catches_the_limit() {
    let mut worker = loaded();
    let app = files(&[("app.ts", GREEDY)]);
    worker.load("app.ts", app).expect("the App loads");
    for (export, _, given, most, message) in greedy_answers() {
        let mut asked = 0;
        let mut host = Answers(|| {
            asked += 1;
            Ok(given.clone())
        });
        let outcome = worker.call_with(export, &[], &mut host);
        fails(outcome, &message, Limit);
        assert_eq!(asked, most, "{message}");
    }
}

#[test]
fn a_worker_that_ignores_the_limits_of_a_call_reaches_no_row_beyond_them() {
    for (_, request, given, most, message) in greedy_answers() {
        let request = request.replace("BIG", &"x".repeat(530_000));
        let ask = format!(r#"{{"status":"ask","request":{request}}}"#);
        let mut call = vec![ask.as_str(); most + 3];
        call.push(VALUE);
        let replies = [&[LOADED][..], &call, &call].concat();
        let Peer(worker, _) = &mut peer("greedy", &replies);
        worker.load("app.ts", files(&[("app.ts", MATH)])).unwrap();
        let mut asked = 0;
        let mut host = Answers(|| {
            asked += 1;
            Ok(given.clone())
        });
        fails(worker.call_with("add", &[], &mut host), &message, Limit);
        assert_eq!(worker.open_view(1, &mut host).unwrap(), json!(1));
        assert_eq!(asked, most * 2, "{message}");
    }
}

#[test]
fn a_view_worker_that_ignores_the_limit_on_actions_starts_64_in_each_answer() {
    let ask = r#"{"status":"ask","request":{"op":"action","name":"add"}}"#;
    let answered = [&[ask; 70][..], &[VALUE]].concat();
    let replies = [&[LOADED][..], &answered, &answered].concat();
    let Peer(worker, _) = &mut peer("eager", &replies);
    worker.load("app.ts", files(&[("app.ts", MATH)])).unwrap();
    let mut started = 0;
    let mut host = Answers(|| {
        started += 1;
        Ok(Value::Null)
    });
    assert_eq!(worker.open_view(1, &mut host).unwrap(), json!(1));
    let again = worker.view_event(1, 1, Value::Null, &mut host);
    assert_eq!((again.unwrap(), started), (json!(1), 128));
}

#[test]
fn a_view_follows_only_so_many_queries_and_bytes_of_their_arguments_at_once() {
    let ask = |slot: usize, args: &str| {
        let request = json!({"op": "watch", "slot": slot, "name": "open", "args": args});
        json!({"status": "ask", "request": request}).to_string()
    };
    let long = "x".repeat(MAX_WRITE_BYTES_PER_CALL / 4);
    for (args, most) in [("", MAX_VIEW_WATCHES), (&*long, 3)] {
        let asks: Vec<String> = (0..most + 2).map(|slot| ask(slot, args)).collect();
        let again = [&*asks[0], &*asks[most + 1], VALUE];
        let opened: Vec<&str> = asks.iter().map(String::as_str).collect();
        let replies = [&[LOADED][..], &opened, &[VALUE], &again].concat();
        let Peer(worker, _) = &mut peer("follower", &replies);
        worker.load("app.ts", files(&[("app.ts", MATH)])).unwrap();
        let mut followed = 0;
        let mut host = Answers(|| {
            followed += 1;
            Ok(json!({"pending": true}))
        });
        worker.open_view(1, &mut host).unwrap();
        worker.view_event(1, 1, Value::Null, &mut host).unwrap();
        assert_eq!(followed, most + 1);
    }
}

#[test]
fn an_answer_nested_without_end_stops_the_worker_and_never_reaches_the_drawing() {
    let nested = |levels: usize| {
        let (open, close) = ("[".repeat(levels), "]".repeat(levels));
        format!(r#"{{"status":"value","value":{open}{close}}}"#)
    };
    let (shallow, deep) = (nested(100), nested(100_000));
    let Peer(worker, _) = &mut peer("deep", &[LOADED, &shallow, &deep]);
    worker.load("app.ts", files(&[("app.ts", MATH)])).unwrap();
    let mut null = answer(Value::Null);
    assert!(worker.open_view(1, &mut null).is_ok());
    fails(
        worker.view_event(1, 1, Value::Null, &mut null),
        "unexpected response",
        Worker,
    );
    assert_eq!(worker.pid(), None);
}

#[test]
fn a_program_that_is_missing_cannot_run_or_does_not_speak_the_protocol_is_refused() {
    let unconfined = |program: &Path| AppWorker::spawn(program, Confinement::UnconfinedForTests);
    assert!(unconfined(Path::new("/nonexistent/worker")).is_err());
    assert!(unconfined(Path::new(env!("CARGO_MANIFEST_DIR"))).is_err());
    #[cfg(not(target_os = "macos"))]
    assert!(AppWorker::spawn(Path::new(WORKER), Confinement::Seatbelt).is_err());
    let Peer(worker, _) = &mut peer("foreign", &[VALUE]);
    let outcome = worker.load("math.ts", files(&[("math.ts", MATH)]));
    fails(outcome, "unexpected response", Worker);
    assert_eq!(worker.pid(), None);
    fails(total(worker, &[]), "no App is loaded", Worker);
}

fn frame(text: &str) -> Vec<u8> {
    [&(text.len() as u32).to_be_bytes()[..], text.as_bytes()].concat()
}

fn answers(worker: &mut Command, input: &[u8]) -> (std::process::ExitStatus, Vec<String>) {
    let mut child = worker
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("the worker starts");
    let mut requests = child.stdin.take().expect("its input is piped");
    requests.write_all(input).expect("it takes the requests");
    drop(requests);
    let output = child.wait_with_output().expect("it ends");
    let mut rest = &output.stdout[..];
    let seen = std::iter::from_fn(|| {
        let (header, body) = rest.split_first_chunk::<4>()?;
        let (payload, tail) = body.split_at(u32::from_be_bytes(*header) as usize);
        rest = tail;
        Some(String::from_utf8_lossy(payload).into_owned())
    });
    (output.status, seen.collect())
}

#[test]
fn the_worker_binary_refuses_malformed_requests_oversize_frames_and_missing_confinement() {
    let load = json!({"op": "load", "entry": "math.ts", "files": {"math.ts": MATH}});
    let call = json!({"op": "call", "export": "add", "args": [1, 2]});
    let requests = ["{not json".to_owned(), load.to_string(), call.to_string()];
    let mut input = requests.map(|text| frame(&text)).concat();
    input.extend(((MAX_WORKER_REQUEST_BYTES + 1) as u32).to_be_bytes());
    let mut unconfined = Command::new(WORKER);
    unconfined.args(["--confinement", "unconfined-for-tests"]);
    let (status, seen) = answers(&mut unconfined, &input);
    let expected = [
        r#"{"status":"error","kind":"worker","message":"malformed request"#,
        r#"{"status":"loaded","declaration":"#,
        r#"{"status":"value","value":3}"#,
        r#"{"status":"error","kind":"limit","#,
    ];
    let framed = seen
        .iter()
        .zip(expected)
        .all(|(seen, expected)| seen.starts_with(expected));
    assert!(!status.success() && seen.len() == 4 && framed, "{seen:?}");
    for args in [&[][..], &["--confinement", "none"]] {
        let refused = Command::new(WORKER).args(args).output().unwrap();
        assert!(!refused.status.success() && refused.stdout.is_empty());
        assert!(String::from_utf8_lossy(&refused.stderr).contains("--confinement"));
    }
    let idle = unconfined.stdin(std::process::Stdio::null()).output();
    let idle = idle.unwrap();
    assert!(idle.status.success() && idle.stderr.is_empty());
}

#[cfg(target_os = "macos")]
fn confined(worker: &str, tool: &[&str]) -> Command {
    let parameter = format!("WORKER={worker}");
    let profile = ["-p", liquid_app_runtime::SEATBELT_PROFILE, "-D", &parameter];
    let mut command = Command::new("/usr/bin/sandbox-exec");
    command.args(profile).args(tool);
    command
}

#[cfg(target_os = "macos")]
#[test]
fn the_seatbelt_profile_runs_only_the_worker_and_denies_reading_writing_and_loopback() {
    let temp = std::env::temp_dir().join(format!("liquid-app-seatbelt-{}", std::process::id()));
    let secret = temp.with_extension("secret");
    let written = temp.with_extension("written");
    std::fs::write(&secret, "private").unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port().to_string();
    let zones = Path::new("/var/db/timezone/zoneinfo")
        .canonicalize()
        .unwrap();
    let mut foreign = confined(WORKER, &["/bin/cat", secret.to_str().unwrap()]);
    let foreign = foreign.output().unwrap();
    assert_eq!(foreign.status.code(), Some(71), "only the worker may run");
    for tool in [
        vec!["/bin/cat", secret.to_str().unwrap()],
        vec!["/bin/cat", "/etc/hosts"],
        vec!["/bin/cat", "/usr/share/dict/README"],
        vec!["/bin/cat", "/bin/cat"],
        vec!["/bin/ls", "/System"],
        vec!["/bin/ls", "/usr/lib"],
        vec!["/bin/ls", "/usr/share"],
        vec!["/bin/ls", zones.parent().unwrap().to_str().unwrap()],
        vec!["/bin/ls", "/private/etc"],
        vec!["/bin/ls", "/private/var"],
        vec!["/bin/ls", "/private/var/db/timezone"],
        vec!["/bin/ls", zones.to_str().unwrap()],
        vec!["/usr/bin/touch", written.to_str().unwrap()],
        vec!["/usr/bin/nc", "-vz", "127.0.0.1", &port],
    ] {
        let output = confined(tool[0], &tool).output().unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        let name = Path::new(tool[0]).file_name().unwrap().to_string_lossy();
        assert_eq!(output.status.code(), Some(1), "{stderr}");
        assert!(
            stderr.starts_with(&format!("{name}: ")) && stderr.contains("Operation not permitted")
        );
        assert!(output.stdout.is_empty());
    }
    std::fs::remove_file(&secret).unwrap();
    assert!(!written.exists());
    assert!(listener.accept().is_err());
}

#[cfg(target_os = "macos")]
#[test]
fn an_app_shows_the_hour_of_the_zone_of_this_computer() {
    let mut date = Command::new("/bin/date");
    date.env_remove("TZ").args(["-r", "0", "+%H"]);
    let shown = String::from_utf8(date.output().unwrap().stdout).unwrap();
    let hour: u8 = shown.trim().parse().unwrap();
    let clock = "export const hour = () => new Date(0).getHours();";
    let mut worker = loaded();
    worker.load("app.ts", files(&[("app.ts", clock)])).unwrap();
    let shown = worker.call_with("hour", &[], &mut answer(Value::Null));
    assert_eq!(shown.unwrap(), json!(hour));
}

#[cfg(target_os = "linux")]
#[test]
fn an_app_shows_the_hour_of_the_zone_although_it_reads_no_file() {
    let clock = "export const hour = () => new Date(0).getHours();";
    let load = json!({"op": "load", "entry": "app.ts", "files": {"app.ts": clock}});
    let call = json!({"op": "call", "export": "hour", "args": []});
    let input = [load, call].map(|request| frame(&request.to_string()));
    let (_, seen) = answers(direct().env("TZ", "Asia/Kolkata"), &input.concat());
    assert_eq!(seen[1], r#"{"status":"value","value":5}"#);
}

#[cfg(target_os = "linux")]
#[test]
fn a_worker_that_crashes_leaves_no_copy_of_its_memory() {
    use std::os::unix::process::ExitStatusExt;
    let nested = format!("export const a = {}1;", "(".repeat(100_000));
    let load = json!({"op": "load", "entry": "app.ts", "files": {"app.ts": nested}});
    let (status, _) = answers(&mut direct(), &frame(&load.to_string()));
    assert!(
        status.signal().is_some() && !status.core_dumped(),
        "{status}"
    );
}

#[cfg(target_os = "linux")]
fn on_a_kernel_without_filters(work: impl FnOnce() + Send) {
    #[repr(C)]
    struct Program(u16, *const [u32; 2]);
    unsafe extern "C" {
        fn prctl(option: i32, ...) -> i32;
    }
    let unknown_call = [
        [0x20, 0],
        [0x0100_0015, 317],
        [0x06, 0x0005_0026],
        [0x06, 0x7fff_0000],
    ];
    let run = move || {
        rustix::thread::set_no_new_privs(true).expect("the thread gives up new rights");
        let program = Program(4, unknown_call.as_ptr());
        assert_eq!(unsafe { prctl(22, 2_i64, &raw const program) }, 0);
        work();
    };
    std::thread::scope(|scope| scope.spawn(run).join().expect("the check ends"));
}

#[cfg(target_os = "linux")]
#[test]
fn a_system_without_the_protection_runs_no_app_and_says_so() {
    on_a_kernel_without_filters(|| {
        let app = files(&[("app.ts", APP), ("math.ts", MATH)]);
        let sentence = "Apps cannot run on this computer";
        fails(started().load("app.ts", app), sentence, Worker);
        let font = liquid_app_runtime::rebuild_font(Path::new(WORKER), Confinement::SYSTEM, b"");
        fails(font, sentence, Build);
        let preview =
            liquid_app_runtime::DatabaseReader::open(Path::new(WORKER), Confinement::SYSTEM, b"");
        fails(preview.map(|_| ()), sentence, Worker);
    });
}

#[test]
fn a_worker_holds_nothing_of_its_host_but_the_two_pipes() {
    use rustix::fs::{Mode, OFlags, open};
    let _inherited = open("/etc/hosts", OFlags::RDONLY, Mode::empty()).unwrap();
    let worker = loaded();
    let held = open_files(worker.pid().unwrap());
    let pipes_and_nothing = ["0 pipe", "1 pipe", "2 /dev/null"];
    assert_eq!(held, pipes_and_nothing);
}

#[cfg(target_os = "macos")]
fn open_files(id: u32) -> Vec<String> {
    let mut list = Command::new("/usr/sbin/lsof");
    list.args([
        "-w",
        "-a",
        "-p",
        &id.to_string(),
        "-d",
        "0-9999",
        "-F",
        "ftn",
    ]);
    let list = list.output().expect("lsof runs").stdout;
    let list = String::from_utf8_lossy(&list).into_owned();
    let files = list.split("\nf").skip(1).map(|file| {
        let parts: Vec<_> = file.lines().collect();
        match parts[1] {
            "tPIPE" => format!("{} pipe", parts[0]),
            _ => format!("{} {}", parts[0], &parts[2][1..]),
        }
    });
    files.collect()
}

#[cfg(target_os = "linux")]
fn open_files(id: u32) -> Vec<String> {
    let files = std::fs::read_dir(format!("/proc/{id}/fd")).expect("the worker runs");
    let files = files.map(|file| {
        let file = file.expect("the worker runs").path();
        let target = std::fs::read_link(&file).expect("the file is open");
        let target = target.to_string_lossy();
        let target = target.split(":[").next().unwrap_or_default();
        format!("{} {target}", file.file_name().expect("a number").display())
    });
    let mut files: Vec<_> = files.collect();
    files.sort();
    files
}

#[cfg(target_os = "macos")]
#[test]
fn the_seatbelt_profile_hides_the_other_programs_and_which_mac_this_is() {
    let folder = std::env::temp_dir().canonicalize().unwrap();
    let probe = folder.join(format!("liquid-app-probe-{}", std::process::id()));
    let source = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/probe.c");
    let mut compiler = Command::new("/usr/bin/cc");
    compiler
        .args(["-Wno-deprecated-declarations", "-framework", "IOKit"])
        .args(["-framework", "CoreFoundation", source, "-o"])
        .arg(&probe);
    assert!(compiler.status().unwrap().success());
    let marker = "a-marker-only-this-test-knows";
    let mut other = Command::new("/bin/sh")
        .args(["-c", "echo runs; read line; exit 0", marker])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut runs = [0; 5];
    std::io::Read::read_exact(&mut other.stdout.take().unwrap(), &mut runs).unwrap();
    let program = probe.to_str().unwrap();
    let asked = [program, &other.id().to_string(), marker];
    let learned = |mut command: Command| {
        let output = command.output().unwrap();
        let lines = String::from_utf8(output.stdout).unwrap();
        lines.lines().map(str::to_owned).collect::<Vec<_>>()
    };
    let mut free = Command::new(program);
    free.args(&asked[1..]);
    let free = learned(free);
    let hidden = learned(confined(program, &asked));
    drop(other.stdin.take());
    other.wait().unwrap();
    std::fs::remove_file(&probe).unwrap();
    for known in [
        "the running programs",
        "the path of a program",
        "the arguments of a program",
        "the signing name of a program",
        "the end of a program",
        "the serial number",
        "the hardware ID",
        "asked everything",
    ] {
        assert!(free.iter().any(|line| line == known), "{known}: {free:?}");
    }
    assert_eq!(hidden, ["asked everything"]);
}

#[test]
fn an_app_that_fills_the_memory_of_its_worker_ends_in_a_limit_error_and_harms_no_other() {
    let mut worker = loaded();
    let heavy = format!(".a {{ --x: {} }}", "x ".repeat(1_900_000));
    let ui = format!("import \"./a.css\";\n{UI}");
    let app = files(&[
        ("app.ts", APP),
        ("math.ts", MATH),
        ("ui.tsx", &ui),
        ("a.css", &heavy),
    ]);
    fails(worker.load("app.ts", app), "MB of memory", Limit);
    let app = files(&[("app.ts", APP), ("math.ts", MATH)]);
    worker.load("app.ts", app).expect("a small App loads");
    assert_eq!(total(&mut worker, &[]).unwrap(), 9);
}

#[test]
fn a_source_nested_without_end_ends_in_an_error_and_harms_no_other() {
    let mut worker = loaded();
    let nested = |open: &str, close: &str| {
        let (open, close) = (open.repeat(100_000), close.repeat(100_000));
        format!("export default () => {open}1{close};")
    };
    for source in [
        nested("(", ")"),
        nested("[", "]"),
        nested("-(", ")"),
        nested("<i>", "</i>"),
        nested("() => ", ""),
        format!("export default () => 1{};", "+1".repeat(500_000)),
    ] {
        let app = files(&[("app.ts", APP), ("math.ts", MATH), ("ui.tsx", &source)]);
        fails(
            worker.load("app.ts", app),
            "worker stopped",
            AppErrorKind::Worker,
        );
        let app = files(&[("app.ts", APP), ("math.ts", MATH)]);
        worker.load("app.ts", app).expect("a small App loads");
        assert_eq!(total(&mut worker, &[]).unwrap(), 9);
    }
}

#[test]
fn the_longest_chain_of_imports_ends_with_an_answer() {
    for (ending, import, last) in [("ts", "import", 55_000), ("css", "@import", 50_000)] {
        let link = |at: usize| {
            let next = format!("{import}\"./{}.{ending}\";", at + 1);
            (
                format!("{at}.{ending}"),
                if at == last { String::new() } else { next },
            )
        };
        let mut app: BTreeMap<String, String> = (0..=last).map(link).collect();
        app.extend(files(&[("app.ts", APP), ("math.ts", MATH)]));
        app.insert("ui.tsx".into(), format!("import \"./0.{ending}\"; {UI}"));
        let bytes: usize = app.values().map(String::len).sum();
        assert!((900_000..=1024 * 1024).contains(&bytes), "{bytes}");
        let load = json!({"op": "load", "entry": "app.ts", "files": app});
        let open = json!({"op": "open_view", "view": 1});
        let answer = json!({"op": "answer", "value": 7});
        let (requests, expected) = match ending {
            "ts" => (
                vec![load, open],
                ["App exceeded its stack limit"].as_slice(),
            ),
            _ => (
                vec![load, open, answer],
                [r#""status":"ask""#, "Open undefined"].as_slice(),
            ),
        };
        let input: Vec<u8> = requests
            .iter()
            .flat_map(|request| frame(&request.to_string()))
            .collect();
        let (status, seen) = answers(&mut direct(), &input);
        assert!(status.success(), "{status}: {seen:?}");
        assert!(seen[0].starts_with(r#"{"status":"loaded""#), "{seen:?}");
        assert_eq!(seen.len(), expected.len() + 1, "{seen:?}");
        for (seen, expected) in seen[1..].iter().zip(expected) {
            assert!(seen.contains(expected), "{seen} is not {expected}");
        }
    }
}

fn loaded_peer(name: &str, replies: &[&str]) -> Peer {
    let mut peer = peer(name, &[&[LOADED][..], replies].concat());
    let app = files(&[("app.ts", MATH)]);
    peer.0.load("app.ts", app).expect("the App loads");
    peer
}
