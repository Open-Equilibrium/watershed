use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use liquid_channel::Failure;
use liquid_core::{AgentProfileId, Mutation, RoutineRequest, Template};
use meta_harness_core::harness::mutation;
use meta_harness_core::{
    Delivery, NewRoutine, RoutineStanding, Schedule, ScheduleKind, Service, TaskChange, remote,
};
use serde_json::{Value, json};

use super::opening::Memory;
use super::t3::{Home, scripted, start, stop, until};
use crate::api::agents::BridgeAgent;
use crate::api::details::BridgeScheduleKind;
use crate::api::replica::LiquidWorkspace;
use crate::api::routine_requests::{
    BridgeRoutineOutcome as Outcome, BridgeRoutineStanding as Stands, deliver, prepare,
};
use crate::api::session::{AgentHost, BridgeOutgoing, BridgePermissions, run};
use crate::api::thread::BridgeTurnStatus;
use crate::api::thread_tools::BridgeSetChoice;
use crate::frb_generated::RustAutoOpaque;
use crate::replica_store::{Fails, Replica};
use crate::state::Inner;

type Told = Result<Outcome, String>;

struct Desk {
    service: Option<Service>,
    host: AgentHost,
    agent: BridgeAgent,
    here: String,
    workspace: Option<LiquidWorkspace>,
    keys: Memory,
    home: Home,
}

fn opened(home: &Home, keys: &Memory) -> LiquidWorkspace {
    let no_runtime = || {
        Err(liquid_core::Error::App(
            "no App runtime in this test".into(),
        ))
    };
    LiquidWorkspace::open_at(&home.0.join("replica"), keys, no_runtime).unwrap()
}

fn allow(workspace: &LiquidWorkspace, host: &str, thread: &str) {
    let allow = Mutation::AllowAgentGrant {
        host: host.into(),
        thread: thread.into(),
        profile: AgentProfileId::new("scribe"),
        role: Template::CanView.id(),
        area: None,
        expires: None,
    };
    workspace.done(allow).unwrap();
}

fn asking(
    workspace: &LiquidWorkspace,
    on: &str,
    thread: &str,
    title: &str,
) -> Result<Value, Failure> {
    let scribe = AgentProfileId::new("scribe");
    let mut inner = workspace.state().unwrap();
    let known = &mut inner.workspace;
    let actor = known.agent_actor(on, thread, Some(&scribe), &mut vec![])?;
    let news = json!({"title": title, "text": "Read\u{202e} the\u{2800}<U+2800> news.", "at": "07:30", "on": "mon"});
    known.cli(actor, "routine add", news).map(|(told, _)| told)
}

fn ask(workspace: &LiquidWorkspace, on: &str, thread: &str, title: &str) -> String {
    let told = asking(workspace, on, thread, title).unwrap();
    told["routine"].as_str().unwrap().to_owned()
}

fn stamp(host: &remote::Host, id: &str) -> String {
    let list = run(host.watch_scheduled_tasks()).unwrap();
    let mut listed = list.current().tasks.into_iter();
    let task = listed.find(|task| task.automation.id == id).unwrap();
    task.automation.created_at
}

fn open_ids(workspace: &LiquidWorkspace) -> Vec<String> {
    let requests = workspace.routine_requests().unwrap().into_iter();
    requests.map(|request| request.id).collect()
}

impl Desk {
    fn new(name: &str) -> Self {
        let home = Home::new(name);
        let (service, host) = start(&home.0);
        let root = home.0.to_string_lossy().into_owned();
        let agent = host.agent_start_in(
            &home.0,
            root,
            scripted(),
            BridgePermissions::FullAccess,
            "hello".into(),
            None,
            BridgeSetChoice::no_set(),
        );
        let keys = Memory::default();
        let desk = Self {
            here: host.environment_id().unwrap(),
            workspace: Some(opened(&home, &keys)),
            service: Some(service),
            agent: agent.unwrap(),
            host,
            keys,
            home,
        };
        allow(desk.ws(), &desk.here, &desk.agent.thread);
        desk
    }

    fn ws(&self) -> &LiquidWorkspace {
        self.workspace.as_ref().unwrap()
    }

    fn reopen(&mut self) {
        self.workspace = None;
        self.workspace = Some(opened(&self.home, &self.keys));
    }

    fn restart(&mut self) {
        stop(self.service.take().unwrap());
        let (service, host) = start(&self.home.0);
        (self.service, self.host) = (Some(service), host);
    }

    fn end(mut self) {
        stop(self.service.take().unwrap());
    }

    fn ask(&self, title: &str) -> String {
        ask(self.ws(), &self.here, &self.agent.thread, title)
    }

    fn asked<const N: usize>(&self, titles: [&str; N]) -> [String; N] {
        titles.map(|title| self.ask(title))
    }

    fn stands(&self, id: &str) -> Stands {
        self.ws().standing_of(Some(&self.host), id).unwrap()
    }

    fn add(&self, id: &str) -> Told {
        self.ws().add_requested_routine(&self.host, id.into())
    }

    fn check(&self, id: &str) -> Told {
        self.ws().check_requested_routine(&self.host, id.into())
    }

    fn decline(&self, id: &str) -> Told {
        self.ws().decline_on(Some(&self.host), id)
    }

    fn leave(&self, id: &str) -> Told {
        self.ws().leave_requested_routine(&self.host, id.into())
    }

    fn open(&self) -> Vec<String> {
        open_ids(self.ws())
    }

    fn begin(&self, id: &str) -> RoutineRequest {
        self.ws().ask(|core| core.begin_routine(id)).unwrap()
    }

    fn answer_lost(&self, id: &str) {
        let request = self.begin(id);
        prepare(&self.host.host, id).unwrap();
        self.ws().ask(|core| core.routine_prepared(id)).unwrap();
        deliver(&self.host.host, request).unwrap();
    }

    fn kept(&self, id: &str) -> RoutineRequest {
        self.ws().ask(|core| core.open_routine(id)).unwrap()
    }

    fn arrives_late(&self, request: &RoutineRequest) {
        assert!(deliver(&self.host.host, request.clone()).is_err());
    }

    fn direct(&self) -> remote::Host {
        run(remote::Host::connect(&self.home.0, "operator")).unwrap()
    }

    fn on_host(&self) -> Vec<String> {
        let list = run(self.direct().watch_scheduled_tasks()).unwrap();
        let listed = list.current().tasks.into_iter();
        listed.map(|task| task.automation.id).collect()
    }

    fn delete(&self, id: &str) {
        let direct = self.direct();
        run(direct.change_task(id, &stamp(&direct, id), TaskChange::Delete)).unwrap();
    }

    fn pause(&self, id: &str) {
        let stamp = stamp(&self.host.host, id);
        let paused = self
            .host
            .set_scheduled_task_enabled(id.into(), stamp, false);
        paused.unwrap();
    }

    fn made_directly(&self, id: &str) {
        let unrelated = NewRoutine {
            id: Some(id.into()),
            title: "Foreign".into(),
            prompt: "Made directly.".into(),
            schedule: Schedule {
                kind: ScheduleKind::Interval,
                every_ms: Some(3_600_000),
                time_of_day: None,
                weekdays: Vec::new(),
                run_at: None,
            },
            delivery: Delivery::Queue,
        };
        run(self.direct().agent_routine_add(&self.agent.name, unrelated)).unwrap();
    }

    fn fill(&self) -> String {
        let project = self.host.project(self.agent.root.clone()).unwrap();
        let thread = project.open(self.agent.thread.clone()).unwrap();
        until(|| {
            let turns = thread.turns().unwrap();
            let last = turns.last();
            last.is_some_and(|turn| turn.status == BridgeTurnStatus::Completed)
        });
        let plain = BridgeOutgoing::default();
        let sent = thread.send("fill".into(), false, plain, false, false);
        sent.unwrap();
        let direct = self.direct();
        let now = || run(direct.agents()).unwrap().remove(0);
        until(|| {
            let now = now();
            now.thread != self.agent.thread && now.previous.is_none()
        });
        now().thread
    }
}

#[test]
fn a_requested_routine_exists_only_after_a_person_adds_it() {
    let mut desk = Desk::new("ask");
    let id = desk.ask("News");
    assert!(desk.on_host().is_empty());
    desk.reopen();
    let waiting = desk.ws().routine_requests().unwrap().remove(0);
    assert_eq!((&waiting.id, &waiting.thread), (&id, &desk.agent.thread));
    assert_eq!(waiting.host, desk.here);
    let shown = "Read<U+202E> the<U+2800><U+003C>U+2800> news.";
    assert_eq!(waiting.prompt, shown);
    let schedule = waiting.schedule.unwrap();
    assert_eq!(schedule.kind, BridgeScheduleKind::FixedTime);
    assert_eq!(schedule.weekdays, [1]);
    assert!(desk.on_host().is_empty());

    assert_eq!(desk.add(&id), Ok(Outcome::Added));
    assert!(desk.open().is_empty());
    assert!(desk.add(&id).is_err() && desk.decline(&id).is_err());
    let [declined, left] = desk.asked(["Declined", "Left"]);
    assert!(desk.leave(&left).is_err(), "nobody tried to add it");
    assert_eq!(desk.decline(&declined), Ok(Outcome::Declined));
    assert_eq!(desk.on_host(), [id]);

    let supervised = Some(meta_harness_core::Permissions::Supervised);
    let direct = desk.direct();
    let restrict = || direct.agent_update(&desk.agent.name, None, None, None, supervised, None);
    until(|| run(restrict()).is_ok());
    assert_eq!(desk.stands(&left), Stands::Restricted);
    desk.host.agent_remove(desk.agent.name.clone()).unwrap();
    assert_eq!(desk.stands(&left), Stands::NoAgent);
    assert!(desk.add(&left).is_err());
    assert!(desk.on_host().is_empty());
    desk.end();
}

#[test]
fn a_request_is_refused_where_t3_names_another_thread_or_host() {
    let desk = Desk::new("askelse");
    let no_agent = "current thread of a persistent agent";
    for (on, thread, told, standing) in [
        (
            "elsewhere",
            &*desk.agent.thread,
            "another agent host",
            Stands::OtherHost,
        ),
        (&*desk.here, "a-chat", no_agent, Stands::NoAgent),
    ] {
        allow(desk.ws(), on, thread);
        let id = ask(desk.ws(), on, thread, "News");
        assert_eq!(desk.stands(&id), standing);
        let refused = desk.add(&id).unwrap_err();
        assert!(refused.contains(told), "{refused}");
    }
    let id = desk.ask("News");
    let (host, thread) = (desk.here.clone(), desk.agent.thread.clone());
    desk.ws().revoke_agent_grant(host, thread).unwrap();
    assert_eq!(desk.stands(&id), Stands::AccessEnded);
    assert!(desk.add(&id).is_err());
    assert!(desk.on_host().is_empty());
    assert_eq!(desk.decline(&id), Ok(Outcome::Declined));
    desk.end();
}

#[test]
fn a_full_thread_expires_what_waits_and_keeps_every_unresolved_add_recoverable() {
    let mut desk = Desk::new("askfull");
    let [waiting, added, retried, paused, never, foreign] =
        desk.asked(["Waiting", "Added", "Retried", "Paused", "Never", "Foreign"]);
    desk.add(&added).unwrap();
    for sent in [&retried, &paused] {
        desk.answer_lost(sent);
    }
    desk.pause(&paused);
    let approved = desk.begin(&never);
    desk.begin(&foreign);
    desk.made_directly(&foreign);
    assert_eq!(desk.stands(&never), Stands::Ready);
    let expired = |desk: &Desk| desk.ws().expire_switched_routines(&desk.host).unwrap();
    assert!(expired(&desk).is_empty());

    let next = desk.fill();
    let everything = |desk: &Desk| {
        let list = run(desk.direct().watch_scheduled_tasks()).unwrap();
        let mut tasks = list.current().tasks;
        tasks.sort_by(|one, other| one.automation.id.cmp(&other.automation.id));
        tasks
    };
    let before = everything(&desk);
    assert_eq!(before.len(), 4);
    for task in &before {
        let direct = task.automation.id == foreign;
        let on = if direct { &desk.agent.thread } else { &next };
        assert_eq!(task.thread.as_ref(), Some(on), "{}", task.automation.title);
    }
    allow(desk.ws(), &desk.here, &next);
    let there = ask(desk.ws(), &desk.here, &next, "Waiting");
    assert_eq!(expired(&desk), std::slice::from_ref(&waiting));
    assert!(expired(&desk).is_empty());
    let refused = desk.add(&desk.ask("Late")).unwrap_err();
    assert!(refused.contains("expired"), "{refused}");
    desk.reopen();
    desk.restart();

    let open = [&retried, &paused, &never, &foreign, &there].map(String::clone);
    assert_eq!(desk.open(), open);
    for id in [&retried, &paused, &foreign] {
        assert_eq!(desk.stands(id), Stands::Unresolved);
    }
    assert!(desk.add(&waiting).is_err() && desk.decline(&waiting).is_err());
    assert_eq!(desk.check(&retried), Ok(Outcome::Added));
    assert_eq!(desk.stands(&never), Stands::EarlierThread);
    assert!(desk.add(&never).is_err());
    desk.arrives_late(&approved);
    assert_eq!(desk.decline(&never), Ok(Outcome::Declined));
    for (id, told) in [(&paused, Outcome::Changed), (&foreign, Outcome::Unproven)] {
        assert_eq!([desk.add(id), desk.decline(id)], [Ok(told), Ok(told)]);
        assert_eq!(desk.leave(id), Ok(Outcome::Left));
        assert!(desk.leave(id).is_err());
    }
    assert_eq!(everything(&desk), before);
    assert_eq!(desk.add(&there), Ok(Outcome::Added));
    let left = ask(desk.ws(), &desk.here, &next, "Left");
    desk.host.agent_remove(desk.agent.name.clone()).unwrap();
    assert!(expired(&desk).is_empty());
    assert_eq!(desk.open(), [left]);
    desk.end();
}

#[test]
fn a_decline_is_told_as_final_only_once_nothing_can_land_any_more() {
    let mut desk = Desk::new("asklate");
    let [late, flight, missing, there] = desk.asked(["Late", "Flight", "Missing", "There"]);
    let requests = [&late, &flight].map(|id| desk.kept(id));
    desk.begin(&late);
    prepare(&desk.host.host, &late).unwrap();
    assert_eq!(desk.decline(&late), Ok(Outcome::Declined));
    for id in [&flight, &missing] {
        mutation::lose(id, mutation::Loss::Call);
        assert_eq!(desk.add(id), Ok(Outcome::Unconfirmed));
    }
    let again = [desk.add(&flight), desk.leave(&flight)];
    assert!(again.iter().all(|told| *told == Ok(Outcome::Unconfirmed)));
    assert!(desk.on_host().is_empty(), "nothing is sent a second time");
    desk.answer_lost(&there);
    assert_eq!(desk.decline(&there), Ok(Outcome::StillThere));
    assert_eq!(desk.decline(&missing), Ok(Outcome::Unconfirmed));
    desk.arrives_late(&requests[0]);

    desk.reopen();
    let open = desk.ws().routine_requests().unwrap();
    let open: Vec<_> = open
        .iter()
        .map(|it| (&it.id, it.declined, it.unsettled))
        .collect();
    let expected = [(&flight, false), (&missing, true), (&there, true)];
    assert_eq!(open, expected.map(|(id, declined)| (id, declined, true)));
    let still = [desk.check(&there), desk.leave(&there)];
    assert!(still.iter().all(|told| *told == Ok(Outcome::StillThere)));
    assert_eq!(desk.check(&missing), Ok(Outcome::Unconfirmed));
    assert!(desk.add(&there).is_err() && desk.add(&missing).is_err());
    assert_eq!(desk.on_host(), std::slice::from_ref(&there));
    desk.delete(&there);
    assert_eq!(desk.check(&there), Ok(Outcome::Declined));

    desk.restart();
    for told in [desk.check(&flight), desk.add(&flight), desk.check(&flight)] {
        assert_eq!(told, Ok(Outcome::Untraced), "it may have run already");
    }
    assert_eq!(desk.decline(&flight), Ok(Outcome::Declined));
    assert_eq!(desk.check(&missing), Ok(Outcome::Declined));
    for request in &requests {
        desk.arrives_late(request);
    }
    assert!(desk.open().is_empty() && desk.on_host().is_empty());
    desk.end();
}

#[test]
fn every_answer_of_the_host_has_one_outcome_and_settles_only_what_is_clear() {
    use RoutineStanding as Known;
    let home = Home::new("askoutcomes");
    let workspace = opened(&home, &Memory::default());
    allow(&workspace, "desk", "t");
    for (known, added, declined, left) in [
        (Known::Unchanged, Outcome::Added, Outcome::StillThere, None),
        (Known::Changed, Outcome::Changed, Outcome::Changed, Some(())),
        (
            Known::Unproven,
            Outcome::Unproven,
            Outcome::Unproven,
            Some(()),
        ),
        (
            Known::Removed,
            Outcome::Removed,
            Outcome::Declined,
            Some(()),
        ),
        (Known::Moved, Outcome::Moved, Outcome::Moved, Some(())),
        (
            Known::Unknown,
            Outcome::Unconfirmed,
            Outcome::Unconfirmed,
            None,
        ),
        (
            Known::Untraced,
            Outcome::Untraced,
            Outcome::Untraced,
            Some(()),
        ),
        (
            Known::Unrecorded,
            Outcome::Untraced,
            Outcome::Untraced,
            None,
        ),
        (Known::Absent, Outcome::NotThere, Outcome::NotThere, None),
        (Known::Withdrawn, Outcome::Declined, Outcome::Declined, None),
        (Known::Kept, Outcome::Left, Outcome::Declined, None),
    ] {
        for (decline, leave) in [(false, false), (true, false), (false, true), (true, true)] {
            let id = ask(
                &workspace,
                "desk",
                "t",
                &format!("{known:?} {decline} {leave}"),
            );
            workspace.ask(|core| core.begin_routine(&id)).unwrap();
            let request = workspace.ask(|core| core.routine_prepared(&id)).unwrap();
            let request = match decline {
                true => workspace.ask(|core| core.decline_routine(&id)).unwrap(),
                false => request,
            };
            let told = match leave {
                true => workspace.left(&request, known),
                false => workspace.concluded(&request, known),
            };
            let expected = match (leave && left.is_some(), decline) {
                (true, _) => Outcome::Left,
                (_, true) => declined,
                (_, false) => added,
            };
            assert_eq!(told, Ok(expected), "{known:?} {decline} {leave}");
            let ended = [Outcome::Added, Outcome::Declined, Outcome::Left].contains(&expected);
            assert_eq!(open_ids(&workspace).is_empty(), ended, "{known:?}");
            if !ended {
                workspace.ask(|core| core.leave_routine(&id)).unwrap();
            }
        }
    }
}

#[test]
fn a_request_whose_record_the_host_lost_is_never_sent_again() {
    let mut desk = Desk::new("asklostrecord");
    let id = desk.ask("Lost");
    mutation::lose(&id, mutation::Loss::Answer);
    assert_eq!(desk.add(&id), Ok(Outcome::Unproven));
    desk.delete(&id);
    stop(desk.service.take().unwrap());
    assert!(desk.check(&id).is_err() && desk.add(&id).is_err());
    assert_eq!(desk.open(), std::slice::from_ref(&id));
    for file in ["", "-wal", "-shm"] {
        let file = format!("meta-harness.sqlite{file}");
        let _ = std::fs::remove_file(desk.home.0.join(file));
    }
    let (service, host) = start(&desk.home.0);
    (desk.service, desk.host) = (Some(service), host);
    let here = desk.host.environment_id().unwrap();
    assert_eq!(here, desk.here, "T3 kept its identity");
    for told in [desk.check(&id), desk.add(&id)] {
        assert_eq!(told, Ok(Outcome::Untraced));
    }
    assert!(desk.on_host().is_empty());
    assert_eq!(desk.leave(&id), Ok(Outcome::Left));
    assert!(desk.add(&id).is_err());
    desk.end();
}

#[test]
fn a_request_nobody_tried_to_add_is_declined_for_good_without_any_host() {
    let home = Home::new("askoffline");
    let keys = Memory::default();
    let workspace = opened(&home, &keys);
    let ids = ["first", "second"].map(|thread| {
        allow(&workspace, "desk", thread);
        ask(&workspace, "desk", thread, "Offline")
    });
    let revoked = workspace.revoke_agent_grant("desk".into(), "second".into());
    revoked.unwrap();
    for (id, standing) in ids.iter().zip([Stands::NotConnected, Stands::AccessEnded]) {
        assert_eq!(workspace.standing_of(None, id), Ok(standing));
        assert_eq!(workspace.decline_on(None, id), Ok(Outcome::Declined));
    }
    drop(workspace);
    let workspace = opened(&home, &keys);
    assert!(open_ids(&workspace).is_empty());
    for id in ids {
        assert!(workspace.decline_on(None, &id).is_err());
    }
    let again = asking(&workspace, "desk", "first", "Offline").unwrap_err();
    assert_eq!(again.code, "denied");
}

#[test]
fn a_decline_without_its_host_keeps_a_tried_request_until_that_host_answers() {
    let mut desk = Desk::new("askaway");
    allow(desk.ws(), "elsewhere", "other");
    let [there, begun, held] = desk.asked(["There", "Begun", "Held"]);
    let other = ask(desk.ws(), "elsewhere", "other", "Other");
    desk.answer_lost(&there);
    for id in [&begun, &held, &other] {
        desk.begin(id);
    }
    for id in [&there, &begun, &other] {
        assert_eq!(desk.stands(id) == Stands::Ready, *id == begun);
        let standing = desk.ws().standing_of(None, id);
        assert_eq!(standing, Ok(Stands::Unresolved));
        let told = desk.ws().decline_on(None, id);
        assert_eq!(told, Ok(Outcome::Unconfirmed));
    }
    desk.reopen();
    assert_eq!(desk.stands(&begun), Stands::Unresolved);
    assert_eq!(desk.check(&there), Ok(Outcome::StillThere));
    assert_eq!(desk.check(&begun), Ok(Outcome::Declined));
    for told in [desk.check(&other), desk.decline(&other)] {
        assert!(told.unwrap_err().contains("another agent host"));
    }
    for id in [&there, &begun, &other] {
        assert!(desk.add(id).is_err());
    }
    let (host, thread) = (desk.here.clone(), desk.agent.thread.clone());
    desk.ws().revoke_agent_grant(host, thread).unwrap();
    let name = desk.home.0.display().to_string();
    let host = RustAutoOpaque::new(AgentHost::connect(Some(name)).unwrap());
    for (host, expected) in [
        (Some(host.clone()), Stands::AccessEnded),
        (None, Stands::Unresolved),
    ] {
        let standing = desk.ws().routine_request_standing(host, held.clone());
        assert_eq!(standing, Ok(expected));
    }
    let declined = desk.ws().decline_requested_routine(Some(host), held);
    assert_eq!(declined, Ok(Outcome::Declined));
    assert_eq!(desk.open(), [there.clone(), other]);
    assert_eq!(desk.on_host(), [there]);
    desk.end();
}

#[test]
fn an_add_tells_what_became_of_the_routine_by_the_time_t3_answered() {
    let desk = Desk::new("askraced");
    for (title, call, told) in [
        ("Paused", "scheduledTasks.setEnabled", Outcome::Changed),
        ("Deleted", "scheduledTasks.delete", Outcome::Removed),
    ] {
        let id = desk.ask(title);
        let mut payload = json!({"id": id});
        if told == Outcome::Changed {
            payload["enabled"] = json!(false);
        }
        mutation::lose(&id, mutation::Loss::AnswerAfter(call, payload));
        assert_eq!(desk.add(&id), Ok(told));
        assert!(desk.open().contains(&id), "it is not settled");
    }
    desk.end();
}

#[test]
fn a_stalled_add_delays_no_decline_and_never_outweighs_its_own() {
    let desk = Desk::new("askstalled");
    allow(desk.ws(), "elsewhere", "other");
    let stalled = desk.ask("Stalled");
    let [waiting, tried] =
        ["Waiting", "Tried"].map(|title| ask(desk.ws(), "elsewhere", "other", title));
    desk.begin(&tried);
    let (release, held) = tokio::sync::oneshot::channel();
    mutation::lose(&stalled, mutation::Loss::AnswerHeld(held));
    let (workspace, host) = (desk.ws(), &desk.host);
    let added = std::thread::scope(|scope| {
        let add = scope.spawn(|| workspace.add_requested_routine(host, stalled.clone()));
        until(|| desk.on_host().contains(&stalled));
        let (done, told) = mpsc::channel();
        let asked = [&waiting, &tried, &stalled];
        scope.spawn(move || done.send(asked.map(|id| workspace.decline_on(None, id))));
        let told = told.recv_timeout(Duration::from_secs(10));
        let _ = release.send(());
        let kept = Ok(Outcome::Unconfirmed);
        let expected = [Ok(Outcome::Declined), kept.clone(), kept];
        assert_eq!(told.expect("it does not wait"), expected);
        add.join().unwrap()
    });
    assert_eq!(added, Ok(Outcome::StillThere));
    let open = workspace.routine_requests().unwrap();
    assert!(open.iter().all(|request| request.declined));
    assert_eq!(desk.open(), [stalled, tried]);
    desk.end();
}

fn until_it_names_itself(to: String, name: Option<String>) -> (String, Arc<AtomicBool>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let armed = Arc::new(AtomicBool::new(false));
    let cuts = armed.clone();
    std::thread::spawn(move || {
        let (mut near, _) = listener.accept().unwrap();
        let mut far = TcpStream::connect(to).unwrap();
        let (mut from, mut onward) = (near.try_clone().unwrap(), far.try_clone().unwrap());
        std::thread::spawn(move || std::io::copy(&mut from, &mut onward));
        let mut part = vec![0; 1 << 16];
        while let Ok(read @ 1..) = far.read(&mut part) {
            let cut = cuts.load(Ordering::SeqCst);
            let told = String::from_utf8_lossy(&part[..read]);
            if cut && name.is_none() {
                continue;
            }
            near.write_all(&part[..read]).unwrap();
            if cut && name.as_ref().is_some_and(|name| told.contains(name)) {
                break;
            }
        }
        for side in [&near, &far] {
            let _ = side.shutdown(Shutdown::Both);
        }
    });
    (address, armed)
}

fn carried(home: &Home, name: Option<String>) -> (AgentHost, Arc<AtomicBool>) {
    let file = home.0.join("connection.json");
    let known = std::fs::read(&file).unwrap();
    let mut carried: Value = serde_json::from_slice(&known).unwrap();
    let url = carried["url"].as_str().unwrap().to_owned();
    let address = url.trim_start_matches("ws://").split('/').next().unwrap();
    let (carrier, armed) = until_it_names_itself(address.to_owned(), name);
    carried["url"] = json!(url.replace(address, &carrier));
    std::fs::write(&file, carried.to_string()).unwrap();
    let host = AgentHost::connect(Some(home.0.display().to_string())).unwrap();
    std::fs::write(&file, known).unwrap();
    (host, armed)
}

#[test]
fn a_check_its_host_never_answers_ends_in_time_and_leaves_the_request_open() {
    let desk = Desk::new("asksilent");
    let [id, slow] = desk.asked(["News", "On its way"]);
    desk.answer_lost(&id);
    let (silent, armed) = carried(&desk.home, None);
    silent.environment_id().unwrap();
    armed.store(true, Ordering::SeqCst);
    desk.begin(&slow);
    prepare(&desk.host.host, &slow).unwrap();
    let late = desk.ws().ask(|core| core.routine_prepared(&slow)).unwrap();
    assert_eq!(desk.stands(&slow), Stands::Unresolved);
    assert_eq!(desk.add(&slow), Ok(Outcome::Unconfirmed));
    let begun = std::time::Instant::now();
    let told = desk.ws().check_requested_routine(&silent, id.clone());
    assert!(told.is_err_and(|error| error.contains("in time")));
    assert!(begun.elapsed() < meta_harness_core::FIRST_WAIT * 2);
    assert_eq!(desk.open(), [id.clone(), slow.clone()]);
    assert_eq!(desk.check(&id), Ok(Outcome::Added));
    desk.arrives_late(&late);
    assert_eq!(desk.on_host(), [id]);
    assert_eq!(desk.stands(&slow), Stands::Ready);
    assert_eq!(desk.add(&slow), Ok(Outcome::Added));
    desk.end();
}

#[test]
fn a_connection_that_turns_to_another_host_after_the_check_tells_it_nothing() {
    let (desk, elsewhere) = (Desk::new("askturned"), Home::new("askturnedto"));
    let (other, there) = start(&elsewhere.0);
    let ids = desk.asked(["Added", "Checked", "Declined"]);
    let [added, checked, declined] = &ids;
    desk.answer_lost(checked);
    desk.answer_lost(declined);
    let before = desk.on_host();
    let file = |home: &Home| home.0.join("connection.json");
    let known = std::fs::read(file(&desk.home)).unwrap();
    let turned = |act: &dyn Fn(&AgentHost) -> Told| {
        std::fs::write(file(&desk.home), &known).unwrap();
        let (host, armed) = carried(&desk.home, Some(desk.here.clone()));
        std::fs::copy(file(&elsewhere), file(&desk.home)).unwrap();
        armed.store(true, Ordering::SeqCst);
        let told = act(&host);
        assert!(told.is_err(), "{told:?}");
        let again = act(&host).unwrap_err();
        assert!(again.contains("another agent host"), "{again}");
    };
    turned(&|host| desk.ws().add_requested_routine(host, added.clone()));
    turned(&|host| desk.ws().check_requested_routine(host, checked.clone()));
    turned(&|host| desk.ws().decline_on(Some(host), declined));
    for id in &ids {
        let known = run(there.host.agent_routine_standing(id));
        assert_eq!(known, Ok(RoutineStanding::Unrecorded));
    }
    assert_eq!(desk.open(), ids);
    std::fs::write(file(&desk.home), known).unwrap();
    assert_eq!(desk.on_host(), before);
    desk.end();
    stop(other);
}

#[test]
fn a_tried_decline_is_not_told_as_finished_when_the_store_cannot_be_read_again() {
    let home = Home::new("askunread");
    let store = liquid_storage::Sqlite::open(&home.0.join("liquid.db"), &[7; 32]).unwrap();
    let fails = Arc::new(Mutex::new(Fails::Nothing));
    let store = Replica::Failing(store, fails.clone());
    let core = liquid_core::Workspace::create(liquid_core::PersonId::new("owner"), store);
    let workspace = LiquidWorkspace::around(Inner::new(core.unwrap(), None), false);
    allow(&workspace, "desk", "t");
    let id = ask(&workspace, "desk", "t", "Tried");
    workspace.ask(|core| core.begin_routine(&id)).unwrap();
    *fails.lock().unwrap() = Fails::RoutineOnceWritten;
    let told = workspace.decline_on(None, &id);
    assert_eq!(told, Ok(Outcome::Unconfirmed));
    *fails.lock().unwrap() = Fails::Nothing;
    let open = workspace.routine_requests().unwrap();
    assert!(open.len() == 1 && open[0].declined && open[0].unsettled);
}

#[test]
fn damaged_requests_keep_readable_details_and_cannot_be_sent() {
    use liquid_core::{KeptKind, Store, Write};
    let home = Home::new("damaged-request");
    let keys = Memory::default();
    let workspace = opened(&home, &keys);
    allow(&workspace, "desk", "t");
    let id = ask(&workspace, "desk", "t", "News");
    let good = ask(&workspace, "desk", "t", "Keep");
    drop(workspace);
    let mut store =
        liquid_storage::Sqlite::open(&home.0.join("replica/replica.db"), &keys.only().unwrap())
            .unwrap();
    let kind = KeptKind::Routine;
    let mut request: Value =
        serde_json::from_str(&store.kept(kind, &id).unwrap().unwrap()).unwrap();
    request["prompt"] = Value::Null;
    let keep = |id, value| Write::Keep {
        kind,
        id,
        value: Some(value),
    };
    store
        .migrate(&[
            keep(id.clone(), request.to_string()),
            keep("lost".into(), "{".into()),
            keep(
                "unclear".into(),
                r#"{"id":"unclear","state":"Sent","state":"Waiting","declined":false}"#.into(),
            ),
        ])
        .unwrap();
    drop(store);
    let workspace = opened(&home, &keys);
    let requests = workspace.routine_requests().unwrap();
    assert_eq!(requests.len(), 4);
    let partial = requests.iter().find(|r| r.id == id).unwrap();
    assert_eq!((&*partial.title, &*partial.thread), ("News", "t"));
    assert!(workspace.ask(|core| core.begin_routine(&id)).is_err());
    assert!(partial.damaged && !partial.unsettled);
    assert!(
        requests
            .iter()
            .any(|r| r.id == "lost" && r.damaged && r.unsettled)
    );
    assert!(requests.iter().any(|r| r.id == "unclear" && r.unsettled));
    workspace.dismiss_damaged_routine("unclear".into()).unwrap();
    assert!(workspace.dismiss_damaged_routine(good.clone()).is_err());
    workspace.dismiss_damaged_routine(id.clone()).unwrap();
    workspace.dismiss_damaged_routine("lost".into()).unwrap();
    assert_eq!(open_ids(&workspace), [good]);
    assert_ne!(ask(&workspace, "desk", "t", "News"), id);
}
