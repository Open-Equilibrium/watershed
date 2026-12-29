use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread::Builder;
use std::time::{Duration, Instant};

use liquid_channel::{Failure, MAX_CLIENTS, Response, socket_path_in};
use liquid_core::{OTHER_AGENTS, Template};
use meta_harness_core::remote::DeviceLine;
use meta_harness_core::{ClientKind, DeviceCallRefusal};
use serde_json::{Value, json};

use super::automation::{new_thread, step, when};
use super::hosts::{Memory, Remote};
use super::space::{Space, every_entry, mutation, query};
use super::t3::{scripted, stop, until};
use super::workspace::Folder;
use crate::api::automation::{
    BridgeAssign, BridgeNewThread, BridgeStep, BridgeStepKind, BridgeTriggerKind,
};
use crate::api::database::BridgeFieldKind;
use crate::api::history::BridgeActorKind;
use crate::api::hosts::{BridgeHostAccess, pair_with};
use crate::api::session::{AgentHost, BridgePermissions, RUNTIME};
use crate::api::thread_tools::{BridgeSetChoice, BridgeToolChanges};
use crate::api::workspace::BridgeGrantState;
use crate::channel::{Client, SIGN_OF_LIFE, answered, answered_with};
use crate::keys::Tokens;
use crate::linked::{LIMITS, Limits};
use crate::state::locked;
use crate::threads;

struct Device {
    space: Space,
    tokens: Memory,
    host: AgentHost,
    id: String,
    table: String,
}

impl Device {
    fn new(remote: &Remote, name: &str) -> Self {
        let tokens = Memory::default();
        let code = remote.code(ClientKind::Device);
        pair_with(&tokens, &remote.url, &code, &format!("liquid-{name}")).unwrap();
        let host = AgentHost::connect_remote_with(&tokens, &remote.url).unwrap();
        let space = Space::new(&format!("linked-{name}"));
        assert_eq!(
            space.answer_host_with(&tokens, &host, "Build server"),
            Ok(BridgeHostAccess::Ready)
        );
        let id = host.environment_id().unwrap();
        let table = space.table("Tickets");
        Self {
            space,
            tokens,
            host,
            id,
            table,
        }
    }

    fn started(&self, remote: &Remote, number: u32) -> String {
        let (space, table) = (&self.space, &self.table);
        let button = space.field(table, &format!("Go {number}"), BridgeFieldKind::Button);
        let root = remote.home.0.to_string_lossy().into_owned();
        let to = new_thread(space);
        let assign = BridgeAssign {
            host: self.id.clone(),
            host_name: "Build server".into(),
            thread: to.thread.map(|thread| BridgeNewThread {
                root: root.clone(),
                model: scripted(),
                ..thread
            }),
            ..to
        };
        let assign = BridgeStep {
            assign: Some(assign),
            ..step(BridgeStepKind::Assign)
        };
        let clicked = BridgeTriggerKind::Clicked;
        let setup = when(clicked, table, Some(&button), vec![assign]);
        let made = space.make(mutation!(CreateAutomation, automation_setup = setup));
        let automation = made.automation.unwrap();
        space.make(mutation!(
            SetAutomationOn,
            automation = &automation,
            on = true
        ));
        space
            .press(table.clone(), space.row(table), button)
            .unwrap();
        let start = space.starts().unwrap().remove(0).id;
        space.confirm_starts(vec![start.clone()], vec![]).unwrap();
        let over = self.host.pairing();
        let order = space
            .start_order(start.clone(), over.clone())
            .unwrap()
            .unwrap();
        assert!(order.calls && order.message.contains("help workspace"));
        let thread = self.begun(&root, number, order.message);
        assert_eq!(
            space.send_starts(vec![start.clone()], thread.clone(), over.clone(), None),
            Ok(true)
        );
        assert!(space.accept_start(start, over).unwrap().is_some());
        thread
    }

    fn begun(&self, root: &str, number: u32, text: String) -> String {
        let thread = format!("thread-{number:024x}");
        let project = self.host.project(root.to_owned()).unwrap();
        let begun = project.start(
            thread.clone(),
            text,
            None,
            scripted(),
            None,
            None,
            None,
            BridgePermissions::FullAccess,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            BridgeSetChoice::no_set(),
            BridgeToolChanges::default(),
            true,
        );
        begun.unwrap();
        thread
    }

    fn rows(&self) -> usize {
        self.space.find(query!(Rows, block = &self.table)).count as usize
    }

    fn content(&self) -> (usize, usize) {
        let pages = self
            .space
            .find(query!(Pages, area = &self.space.area))
            .pages;
        (self.rows(), pages.len())
    }

    fn grant(&self) -> BridgeGrantState {
        self.space
            .find(query!(AgentGrants))
            .agent_grants
            .remove(0)
            .state
    }
}

struct Liq(DeviceLine, Vec<u8>);

impl Liq {
    fn open(remote: &Remote, thread: &str) -> Result<Self, DeviceCallRefusal> {
        let line = RUNTIME.block_on(remote.local.call_device(thread)).unwrap();
        line.map(|line| Self(line, Vec::new()))
    }

    fn say(&mut self, value: &Value) {
        self.send(format!("{value}\n").as_bytes());
    }

    fn send(&mut self, bytes: &[u8]) {
        RUNTIME.block_on(self.0.write(bytes)).unwrap();
    }

    fn hear(&mut self) -> Value {
        loop {
            if let Some(end) = self.1.iter().position(|byte| *byte == b'\n') {
                let line: Vec<u8> = self.1.drain(..=end).collect();
                return serde_json::from_slice(&line).unwrap();
            }
            let part = RUNTIME.block_on(self.0.read()).unwrap();
            self.1.extend(part.expect("an answer"));
        }
    }

    fn answer(&mut self) -> Result<Value, Failure> {
        let answer: Response = serde_json::from_value(self.hear()).unwrap();
        answer.error.map_or_else(|| Ok(answer.result.unwrap()), Err)
    }
}

fn asked(remote: &Remote, thread: &str, command: &str, args: Value) -> Result<Value, Failure> {
    let mut liq = Liq::open(remote, thread).unwrap();
    liq.say(&json!({"thread": "another", "command": command, "args": args}));
    liq.answer()
}

fn adds_a_row(remote: &Remote, thread: &str) -> Result<Value, Failure> {
    asked(remote, thread, "row add", json!({"table": "Tickets"}))
}

#[test]
fn two_devices_of_one_host_each_serve_only_the_threads_they_started() {
    let remote = Remote::new("two-devices");
    let (one, two) = (Device::new(&remote, "one"), Device::new(&remote, "two"));
    let (first, second) = (one.started(&remote, 1), two.started(&remote, 2));
    let rows = || (one.rows(), two.rows());
    assert_eq!(rows(), (1, 1));
    adds_a_row(&remote, &first).unwrap();
    assert_eq!(rows(), (2, 1));
    adds_a_row(&remote, &second).unwrap();
    assert_eq!(rows(), (2, 2));
    let newest = one.space.entries(every_entry()).remove(0).actor;
    assert_eq!(newest.kind, BridgeActorKind::Agent);
    let on = newest.host.unwrap();
    assert_eq!((on.id, &*on.name), (one.id.clone(), "Build server"));

    let Device { space, host, .. } = two;
    drop((space, host));
    until(|| Liq::open(&remote, &second).err() == Some(DeviceCallRefusal::Away));
    adds_a_row(&remote, &first).unwrap();
    assert_eq!(one.rows(), 3);
    stop(remote.service);
}

#[test]
fn a_thread_without_a_grant_hears_the_same_as_one_whose_grant_ended() {
    let remote = Remote::new("grant-ends");
    let device = Device::new(&remote, "ends");
    let root = remote.home.0.to_string_lossy().into_owned();
    let bare = device.begun(&root, 1, "hello".into());
    let refused = adds_a_row(&remote, &bare).unwrap_err();
    assert_eq!(refused.code, "no_access");
    assert_eq!(device.content(), (0, 1));
    assert!(
        device
            .space
            .find(query!(AgentGrants))
            .agent_grants
            .is_empty()
    );

    let thread = device.started(&remote, 2);
    let mut import = Liq::open(&remote, &thread).unwrap();
    import.say(&json!({"thread": thread, "command": "page import", "args": {}}));
    import.say(&json!({"kind": "markdown", "from": null, "path": "notes.md", "bytes": 8}));
    import.send(b"# Notes\n");
    import.say(&json!({"kind": "end"}));
    assert_eq!(import.hear(), json!({"wants": []}));
    let revoked = device
        .space
        .revoke_agent_grant(device.id.clone(), thread.clone());
    revoked.unwrap();
    import.say(&json!({"kind": "end"}));
    assert_eq!(
        import.answer().unwrap_err(),
        refused,
        "revoked during a call"
    );
    assert_eq!(adds_a_row(&remote, &thread).unwrap_err(), refused);
    assert_eq!(device.content(), (1, 1));

    let thread = device.started(&remote, 3);
    adds_a_row(&remote, &thread).unwrap();
    device.tokens.delete(&remote.url).unwrap();
    device
        .space
        .unlink_forgotten_hosts_with(&device.tokens)
        .unwrap();
    until(|| Liq::open(&remote, &thread).err() == Some(DeviceCallRefusal::Away));
    stop(remote.service);
}

#[test]
fn a_second_link_to_a_known_host_and_a_closed_workspace_answer_nothing() {
    let remote = Remote::new("second-link");
    let device = Device::new(&remote, "first");
    let again = remote.url.replace("127.0.0.1", "localhost");
    let code = remote.code(ClientKind::Device);
    pair_with(&device.tokens, &again, &code, "liquid-again").unwrap();
    let host = AgentHost::connect_remote_with(&device.tokens, &again).unwrap();
    let answers = device
        .space
        .answer_host_with(&device.tokens, &host, "Build server");
    assert_eq!(answers, Ok(BridgeHostAccess::Refused));

    let thread = device.started(&remote, 1);
    adds_a_row(&remote, &thread).unwrap();
    assert_eq!(device.grant(), BridgeGrantState::Allowed);
    let Device { space, host, .. } = device;
    drop(space);
    until(|| Liq::open(&remote, &thread).err() == Some(DeviceCallRefusal::Away));
    drop(host);
    stop(remote.service);
}

#[test]
fn a_flood_from_an_agent_host_leaves_liq_on_this_computer_working() {
    let remote = Remote::new("flood");
    let mut device = Device::new(&remote, "flood");
    let thread = device.started(&remote, 1);
    let home = Folder(PathBuf::from(format!(
        "/tmp/lqb-flood-{}",
        std::process::id()
    )));
    std::fs::create_dir_all(&home.0).unwrap();
    let socket = socket_path_in(&home.0);
    device.space.workspace.serve(&socket).unwrap();
    threads::set_host("desk".into());
    let role = Template::CanView.id().to_string();
    let (host, local) = ("desk".into(), "local".into());
    device
        .space
        .allow_agent_grant(host, local, OTHER_AGENTS.into(), role, None, None)
        .unwrap();

    let idle: Vec<_> = (0..8)
        .map(|_| Liq::open(&remote, &thread).unwrap())
        .collect();
    let mut liq = UnixStream::connect(&socket).unwrap();
    liq.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let asked = json!({"thread": "local", "command": "status", "args": null});
    liq.write_all(format!("{asked}\n").as_bytes()).unwrap();
    let mut line = String::new();
    BufReader::new(liq).read_line(&mut line).unwrap();
    let answer: Response = serde_json::from_str(&line).unwrap();
    assert!(answer.result.is_some(), "{line}");

    let ninth = Liq::open(&remote, &thread).err();
    assert_eq!(ninth, Some(DeviceCallRefusal::Busy));
    drop(idle);
    adds_a_row(&remote, &thread).unwrap();
    stop(remote.service);
}

#[test]
fn an_agent_host_makes_at_most_120_calls_a_minute() {
    let limits = Limits::new();
    let start = Instant::now();
    for _ in 0..120 {
        limits.admit(|| start).unwrap();
    }
    let later = start + Duration::from_secs(59);
    let refused = limits.admit(|| later).unwrap_err();
    assert_eq!((&*refused.code, refused.limit), ("busy", Some(120)));
    limits.admit(|| start + Duration::from_secs(60)).unwrap();
}

#[test]
fn a_call_is_counted_at_the_time_it_has_its_turn() {
    let limits = Limits::new();
    let read = || {
        assert!(limits.recent.try_lock().is_err());
        Instant::now()
    };
    limits.admit(read).unwrap();
}

#[test]
fn a_call_that_cannot_show_that_it_goes_on_is_refused() {
    let out = Mutex::new(Vec::new());
    let impossible = Builder::new().stack_size(1 << 47);
    answered_with(impossible, &out, SIGN_OF_LIFE, || panic!("it runs"));
    let answer: Response = serde_json::from_slice(&out.into_inner().unwrap()).unwrap();
    assert_eq!(answer.error.unwrap().code, "busy");
}

#[test]
fn a_client_leaves_its_place_however_it_ends() {
    let clients = Arc::default();
    let ends = std::panic::catch_unwind(|| {
        let _one = Client::of(&clients).unwrap();
        panic!("it ends");
    });
    assert!(ends.is_err());
    let all: Vec<_> = (0..MAX_CLIENTS).map(|_| Client::of(&clients)).collect();
    assert!(all.iter().all(Option::is_some));
    assert!(Client::of(&clients).is_none());
    drop(all);
    assert!(Client::of(&clients).is_some());
}

#[test]
fn a_pairing_nobody_holds_is_forgotten_once_its_minute_is_over() {
    let held = Limits::of("a held pairing");
    let spent = Limits::of("a spent pairing");
    spent.admit(Instant::now).unwrap();
    let ago = |seconds| Instant::now().checked_sub(Duration::from_secs(seconds));
    held.admit(|| ago(61).unwrap()).unwrap();
    let rested = Limits::of("a rested pairing");
    rested.admit(|| ago(61).unwrap()).unwrap();
    drop((spent, rested, Limits::of("an idle pairing")));
    let next = Limits::of("the next pairing");
    let known = |link| locked(&LIMITS).as_ref().unwrap().contains_key(link);
    assert!(known("a held pairing") && known("a spent pairing"));
    assert!(!known("an idle pairing") && !known("a rested pairing"));
    drop((held, next));
}

#[test]
fn a_long_call_shows_that_it_goes_on_before_its_answer() {
    let out = Mutex::new(Vec::new());
    answered(&out, Duration::from_millis(5), || {
        until(|| out.lock().unwrap().len() > 1);
        Ok(json!("done"))
    });
    let out = String::from_utf8(out.into_inner().unwrap()).unwrap();
    assert!(out.starts_with("  "));
    let answer: Response = serde_json::from_str(&out).unwrap();
    assert_eq!(answer.result, Some(json!("done")));
}
