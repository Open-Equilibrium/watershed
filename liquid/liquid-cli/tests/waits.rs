#![allow(clippy::unwrap_used)]

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::process::{Child, Stdio};
use std::time::{Duration, Instant};

use liquid_bridge::harness::{AGENT_HOST, Host};
use liquid_core::{AgentProfileId, Created, GrantState, Mutation, Template};
use serde_json::{Value, json};

mod kit;
use kit::{Home, ended};

const SOON: Duration = Duration::from_secs(20);

fn until(what: &str, mut done: impl FnMut() -> bool) {
    let since = Instant::now();
    while !done() {
        assert!(since.elapsed() < SOON, "never: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

struct Desk {
    host: Host,
    home: Home,
}

struct Waits(Option<Child>, String);

impl Waits {
    fn goes_on(&mut self) -> bool {
        self.0.as_mut().unwrap().try_wait().unwrap().is_none()
    }

    fn stopped(mut self) {
        let mut child = self.0.take().unwrap();
        child.kill().unwrap();
        child.wait().unwrap();
    }

    fn answer(mut self) -> Result<Value, Value> {
        let output = ended(self.0.take().unwrap(), &self.1);
        let answer: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(!answer.to_string().contains("\"again\""), "{answer}");
        match output.status.success() {
            true => Ok(answer["result"].clone()),
            false => Err(answer["error"].clone()),
        }
    }
}

impl Drop for Waits {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn liq(home: &Home, thread: &str, longest: u32, args: &str) -> Waits {
    let mut liq = home.liq(args);
    liq.env("T3CODE_THREAD_ID", thread)
        .env("LIQ_WAIT", longest.to_string())
        .stdout(Stdio::piped());
    Waits(Some(liq.spawn().unwrap()), args.to_owned())
}

impl Desk {
    fn new() -> Self {
        let home = Home::new();
        let host = Host::open(&home.0, &home.0.join("replica")).unwrap();
        let area = Mutation::CreateArea {
            id: None,
            name: "Private".into(),
        };
        let Some(Created::Area(area)) = host.apply(area).unwrap().created else {
            panic!("an Area")
        };
        let table = Mutation::CreateTable {
            id: None,
            area,
            name: "T".into(),
        };
        host.apply(table).unwrap();
        Self { host, home }
    }

    fn liq(&self, thread: &str, longest: u32, args: &str) -> Waits {
        liq(&self.home, thread, longest, args)
    }

    fn allow(&self, thread: &str) {
        let allow = Mutation::AllowAgentGrant {
            host: AGENT_HOST.into(),
            thread: thread.into(),
            profile: AgentProfileId::new("other-agents"),
            role: Template::CanEdit.id(),
            area: None,
            expires: None,
        };
        self.host.apply(allow).unwrap();
    }

    fn state(&self, thread: &str) -> Option<GrantState> {
        let grants = self.host.grants().unwrap();
        let grant = grants.into_iter().find(|grant| grant.thread == thread);
        grant.map(|grant| grant.state)
    }

    fn requested(&self, thread: &str) {
        let requested = Some(GrantState::Requested);
        until("the request", || self.state(thread) == requested);
    }

    fn told(&self, title: &str) -> usize {
        let titles = self.host.titles().unwrap();
        titles.iter().filter(|told| told.contains(title)).count()
    }

    fn proposes(&self, thread: &str) -> String {
        let row = self.liq(thread, 0, "row add T").answer().unwrap();
        let remove = format!("row rm T {}", row["row"].as_str().unwrap());
        let proposed = self.liq(thread, 0, &remove).answer().unwrap();
        proposed["proposal"].as_str().unwrap().to_owned()
    }
}

#[test]
fn a_command_waits_for_the_person_and_does_nothing_before_the_yes() {
    let desk = Desk::new();
    let mut waits = desk.liq("asks", 60, "row add T");
    let mut other = desk.liq("other", 60, "table rows T");
    desk.requested("asks");
    desk.requested("other");
    let since = Instant::now();
    until("some more asks", || {
        since.elapsed() > Duration::from_secs(3)
    });
    assert!(waits.goes_on() && other.goes_on());
    assert_eq!(desk.told("Asked for an agent thread's access"), 2);
    assert_eq!(desk.told("Added a row"), 0);

    desk.allow("asks");
    assert!(waits.answer().unwrap()["row"].is_string());
    assert_eq!(desk.told("Added a row"), 1);
    assert!(other.goes_on(), "it was not asked for this thread");
    let deny = Mutation::DenyAgentGrant {
        host: AGENT_HOST.into(),
        thread: "other".into(),
    };
    desk.host.apply(deny).unwrap();
    let denied = other.answer().unwrap_err();
    assert_eq!(denied["code"], "denied");
    assert_eq!(denied["error"], "The person denied this thread.");
    assert_eq!(desk.told("Asked for an agent thread's access"), 2);
}

#[test]
fn a_thread_asks_the_person_once_however_often_its_commands_stop() {
    let desk = Desk::new();
    for _ in 0..20 {
        let stopped = desk.liq("asks", 60, "row add T");
        let since = Instant::now();
        until("it asks", || since.elapsed() > Duration::from_millis(200));
        desk.requested("asks");
        stopped.stopped();
    }
    let gave_up = desk.liq("asks", 2, "row add T").answer().unwrap_err();
    assert_eq!(gave_up["code"], "no_grant");
    let said = gave_up["error"].as_str().unwrap();
    assert!(said.starts_with("Allow this thread in Liquid's Chat first."));
    assert!(said.ends_with("run the command again once the person allowed it."));
    desk.requested("asks");
    assert_eq!(desk.host.grants().unwrap().len(), 1);
    assert_eq!(desk.told("agent thread"), 1);
    desk.allow("asks");
    assert_eq!(desk.told("Added a row"), 0, "a later call does it");
    desk.liq("asks", 60, "row add T").answer().unwrap();
}

#[test]
fn those_who_wait_outlast_a_restart_of_liquid() {
    let desk = Desk::new();
    desk.allow("one");
    let id = desk.proposes("one");
    let mut proposal = desk.liq("one", 60, &format!("proposals --wait {id}"));
    let mut grant = desk.liq("asks", 60, "row add T");
    desk.requested("asks");
    let since = Instant::now();
    until("their first answers", || {
        since.elapsed() > Duration::from_secs(2)
    });
    let Desk { host, home } = desk;
    drop(host);
    let since = Instant::now();
    until("some asks", || since.elapsed() > Duration::from_secs(3));
    assert!(proposal.goes_on() && grant.goes_on());
    let host = Host::open(&home.0, &home.0.join("replica")).unwrap();
    let desk = Desk { host, home };
    desk.allow("asks");
    assert!(grant.answer().unwrap()["row"].is_string());
    desk.host.decide(&id, true).unwrap();
    assert_eq!(proposal.answer().unwrap()["state"], "allowed");
    assert_eq!(desk.told("Asked for an agent thread's access"), 1);
    let waits = desk.liq("late", 60, "row add T");
    desk.requested("late");
    let since = Instant::now();
    until("its first answer", || {
        since.elapsed() > Duration::from_secs(2)
    });
    let Desk { host, home: _home } = desk;
    drop(host);
    let since = Instant::now();
    assert_eq!(waits.answer().unwrap_err()["code"], "not_running");
    assert!(since.elapsed() > Duration::from_secs(9));
}

#[test]
fn a_proposal_is_awaited_until_the_person_decides_it() {
    let desk = Desk::new();
    desk.allow("one");
    desk.allow("two");
    let proposals = [desk.proposes("one"), desk.proposes("one")];
    let await_it = |id: &str| format!("proposals --wait {id}");
    let state = |id: &str, state: &str| Ok(json!({"proposal": id, "state": state}));
    let mut waits = proposals.each_ref().map(|id| {
        let args = await_it(id);
        desk.liq("one", 60, &args)
    });
    let given_up = desk.liq("one", 2, &await_it(&proposals[0])).answer();
    assert_eq!(given_up, state(&proposals[0], "waiting"));
    let foreign = desk.liq("two", 60, &await_it(&proposals[0])).answer();
    assert_eq!(foreign.unwrap_err()["code"], "not_found");
    assert!(waits.iter_mut().all(Waits::goes_on));

    let [allowed, mut denied] = waits;
    desk.host.decide(&proposals[0], true).unwrap();
    assert_eq!(allowed.answer(), state(&proposals[0], "allowed"));
    assert!(denied.goes_on());
    desk.host.decide(&proposals[1], false).unwrap();
    assert_eq!(denied.answer(), state(&proposals[1], "denied"));

    let open = desk.proposes("one");
    let mut waits = desk.liq("one", 60, &await_it(&open));
    let since = Instant::now();
    until("a second ask", || since.elapsed() > Duration::from_secs(2));
    assert!(waits.goes_on());
    let revoke = Mutation::RevokeAgentGrant {
        host: AGENT_HOST.into(),
        thread: "one".into(),
    };
    desk.host.apply(revoke).unwrap();
    assert_eq!(waits.answer().unwrap_err()["code"], "no_grant");
    assert_eq!(desk.state("one"), Some(GrantState::Revoked), "no new card");
}

#[test]
fn ten_agents_wait_at_once_and_leave_the_channel_to_the_others() {
    let desk = Desk::new();
    desk.allow("works");
    let threads: Vec<_> = (0..10).map(|at| format!("waits-{at}")).collect();
    let waits: Vec<_> = threads
        .iter()
        .map(|thread| desk.liq(thread, 60, "status"))
        .collect();
    for thread in &threads {
        desk.requested(thread);
    }
    for _ in 0..50 {
        desk.liq("works", 60, "table rows T").answer().unwrap();
    }
    for thread in &threads {
        desk.allow(thread);
    }
    for wait in waits {
        assert_eq!(wait.answer().unwrap()["agent"], "other-agents");
    }
    assert_eq!(desk.told("Asked for an agent thread's access"), 10);
}

struct Channel(UnixListener);

impl Channel {
    fn new(home: &Home) -> Self {
        let socket = liquid_channel::socket_path_in(&home.0);
        std::fs::create_dir_all(socket.parent().unwrap()).unwrap();
        let listener = UnixListener::bind(socket).unwrap();
        listener.set_nonblocking(true).unwrap();
        Self(listener)
    }

    fn called(&self) -> UnixStream {
        let mut call = None;
        until("a call", || {
            call = self.0.accept().ok();
            call.is_some()
        });
        let (stream, _) = call.unwrap();
        stream.set_nonblocking(false).unwrap();
        stream.set_read_timeout(Some(SOON)).unwrap();
        stream
    }
}

fn heard(stream: &UnixStream) -> Value {
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).unwrap();
    serde_json::from_str(&line).unwrap()
}

#[test]
fn a_call_that_finds_no_place_is_made_again_whole() {
    let home = Home::new();
    let channel = Channel::new(&home);
    let text = "x".repeat(250 * 1024);
    std::fs::write(home.0.join("large.ts"), &text).unwrap();
    let write = "app draft write A x.ts --file large.ts";
    let turn_away = || {
        let mut stream = channel.called();
        let busy = r#"{"ok":false,"error":{"code":"busy","error":"full","limit":4}}"#;
        writeln!(stream, "{busy}").unwrap();
    };
    let at_once = liq(&home, "t", 0, write);
    turn_away();
    assert_eq!(at_once.answer().unwrap_err()["code"], "busy");

    let again = liq(&home, "t", 60, write);
    turn_away();
    turn_away();
    let mut stream = channel.called();
    let request = heard(&stream);
    assert_eq!(request["args"]["text"], text);
    let written = json!({"proposal": "p", "state": "waiting"});
    writeln!(stream, "{}", json!({"ok": true, "result": written})).unwrap();
    assert_eq!(again.answer().unwrap(), written, "only --wait waits for it");
}

#[test]
fn a_question_without_an_answer_is_asked_again_and_a_command_never() {
    let home = Home::new();
    let channel = Channel::new(&home);
    let waits = liq(&home, "t", 60, "row add T");
    let no_grant = json!({"ok": false, "error": {"code": "no_grant", "error": "ask"}});
    for (command, answer) in [
        ("row add", Some(&no_grant)),
        ("status", None),
        ("status", Some(&no_grant)),
        ("status", None),
        ("status", Some(&json!({"ok": true, "result": {}}))),
        ("row add", None),
    ] {
        let mut stream = channel.called();
        assert_eq!(heard(&stream)["command"], command);
        if let Some(answer) = answer {
            writeln!(stream, "{answer}").unwrap();
        }
    }
    assert_eq!(waits.answer().unwrap_err()["code"], "failed");
    assert!(channel.0.accept().is_err(), "it was not made again");
}
