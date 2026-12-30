use std::fs::Permissions;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use liquid_channel::Failure;
use liquid_core::{AgentProfileId, Mutation, RoutineRequest, Template};
use meta_harness_core::harness::mutation;
use meta_harness_core::{
    Access, ClientKind, Delivery, NewRoutine, RoutineStanding, Schedule, ScheduleKind, TaskChange,
    TaskEdit, remote,
};
use serde_json::{Value, json};

use super::hosts::Remote;
use super::opening::Memory;
use super::t3::{Home, scripted, start, stop, until};
use crate::api::agents::BridgeAgent;
use crate::api::details::BridgeScheduleKind;
use crate::api::replica::LiquidWorkspace;
use crate::api::routine_requests::{BridgeRoutineOutcome, BridgeRoutineStanding, deliver, prepare};
use crate::api::session::{AgentHost, BridgeOutgoing, BridgePermissions, run};
use crate::api::thread::BridgeTurnStatus;
use crate::api::thread_tools::BridgeSetChoice;
use crate::frb_generated::RustAutoOpaque;
use crate::replica_store::{Fails, Replica};
use crate::state::Inner;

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

fn news_bot(home: &Home, host: &AgentHost) -> BridgeAgent {
    host.agent_start_in(
        &home.0,
        home.0.to_string_lossy().into_owned(),
        scripted(),
        BridgePermissions::FullAccess,
        "hello".into(),
        None,
        BridgeSetChoice::no_set(),
    )
    .unwrap()
}

fn on_host(home: &Home) -> Vec<String> {
    let direct = run(remote::Host::connect(&home.0, "operator")).unwrap();
    let list = run(direct.watch_scheduled_tasks()).unwrap();
    let listed = list.current();
    drop(list);
    listed
        .tasks
        .into_iter()
        .map(|task| task.automation.id)
        .collect()
}

fn stamp(host: &remote::Host, id: &str) -> String {
    let list = run(host.watch_scheduled_tasks()).unwrap();
    let mut listed = list.current().tasks.into_iter();
    let task = listed.find(|task| task.automation.id == id).unwrap();
    task.automation.created_at
}

fn made_directly(direct: &remote::Host, agent: &str, id: &str) {
    let hourly = Schedule {
        kind: ScheduleKind::Interval,
        every_ms: Some(3_600_000),
        time_of_day: None,
        weekdays: Vec::new(),
        run_at: None,
    };
    let unrelated = NewRoutine {
        id: Some(id.into()),
        title: "Foreign".into(),
        prompt: "Made directly.".into(),
        schedule: hourly,
        delivery: Delivery::Queue,
    };
    run(direct.agent_routine_add(agent, unrelated)).unwrap();
}

fn routines_of(direct: &remote::Host, agent: &str) -> Vec<(String, String, bool)> {
    let mut routines = run(direct.agent_routines(agent)).unwrap();
    routines.sort_by(|one, other| one.id.cmp(&other.id));
    let shown = routines.into_iter();
    shown.map(|it| (it.id, it.title, it.enabled)).collect()
}

fn fill(host: &AgentHost, direct: &remote::Host, agent: &BridgeAgent) -> String {
    let project = host.project(agent.root.clone()).unwrap();
    let thread = project.open(agent.thread.clone()).unwrap();
    until(|| {
        let turns = thread.turns().unwrap();
        turns
            .last()
            .is_some_and(|turn| turn.status == BridgeTurnStatus::Completed)
    });
    let plain = BridgeOutgoing::default();
    thread
        .send("fill".into(), false, plain, false, false)
        .unwrap();
    let now = || run(direct.agents()).unwrap().remove(0);
    until(|| {
        let now = now();
        now.thread != agent.thread && now.previous.is_none()
    });
    now().thread
}

#[test]
fn a_requested_routine_exists_only_after_a_person_adds_it() {
    let home = Home::new("ask");
    let keys = Memory::default();
    let (service, host) = start(&home.0);
    let agent = news_bot(&home, &host);
    let here = host.environment_id().unwrap();
    let workspace = opened(&home, &keys);
    allow(&workspace, &here, &agent.thread);
    let id = ask(&workspace, &here, &agent.thread, "News");
    let current = host
        .project(agent.root.clone())
        .unwrap()
        .open(agent.thread.clone())
        .unwrap();
    until(|| {
        let turns = current.turns().unwrap();
        turns
            .last()
            .is_some_and(|turn| turn.status == BridgeTurnStatus::Completed)
    });
    assert!(on_host(&home).is_empty());
    drop(workspace);

    let workspace = opened(&home, &keys);
    let waiting = workspace.routine_requests().unwrap();
    assert_eq!(waiting.len(), 1);
    assert_eq!((&waiting[0].id, &waiting[0].thread), (&id, &agent.thread));
    assert_eq!(waiting[0].host, here);
    assert_eq!(
        waiting[0].prompt,
        "Read<U+202E> the<U+2800><U+003C>U+2800> news."
    );
    assert_eq!(waiting[0].schedule.kind, BridgeScheduleKind::FixedTime);
    assert_eq!(waiting[0].schedule.weekdays, [1]);
    assert!(on_host(&home).is_empty());

    workspace.add_requested_routine(&host, id.clone()).unwrap();
    assert_eq!(on_host(&home), std::slice::from_ref(&id));
    assert_eq!(workspace.routine_requests().unwrap(), []);
    assert!(workspace.add_requested_routine(&host, id.clone()).is_err());
    assert!(workspace.decline_on(Some(&host), &id).is_err());
    assert_eq!(on_host(&home), std::slice::from_ref(&id));

    let declined = ask(&workspace, &here, &agent.thread, "Declined");
    workspace.decline_on(Some(&host), &declined).unwrap();
    assert_eq!(on_host(&home), std::slice::from_ref(&id));

    let left = ask(&workspace, &here, &agent.thread, "Left");
    let direct = run(remote::Host::connect(&home.0, "operator")).unwrap();
    let supervised = Some(meta_harness_core::Permissions::Supervised);
    run(direct.agent_update(&agent.name, None, None, None, supervised, None)).unwrap();
    let standing = workspace.standing_of(Some(&host), &left);
    assert_eq!(standing, Ok(BridgeRoutineStanding::Restricted));

    host.agent_remove(agent.name).unwrap();
    assert!(on_host(&home).is_empty());
    let standing = workspace.standing_of(Some(&host), &left);
    assert_eq!(standing, Ok(BridgeRoutineStanding::NoAgent));
    assert!(workspace.add_requested_routine(&host, left).is_err());
    assert!(on_host(&home).is_empty());
    stop(service);
}

#[test]
fn an_add_whose_answer_was_lost_is_resolved_after_a_restart_without_a_copy_or_a_deletion() {
    let home = Home::new("asklost");
    let keys = Memory::default();
    let (service, host) = start(&home.0);
    let agent = news_bot(&home, &host);
    let here = host.environment_id().unwrap();
    let workspace = opened(&home, &keys);
    allow(&workspace, &here, &agent.thread);
    let asked = |title| ask(&workspace, &here, &agent.thread, title);
    let [retried, changed, never, foreign] =
        ["Retried", "Changed", "Never sent", "Foreign"].map(asked);
    for sent in [&retried, &changed] {
        answer_lost(&workspace, &host, sent);
    }
    host.set_scheduled_task_enabled(changed.clone(), stamp(&host.host, &changed), false)
        .unwrap();
    for cut in [&never, &foreign] {
        workspace.ask(|core| core.begin_routine(cut)).unwrap();
    }
    let direct = run(remote::Host::connect(&home.0, "operator")).unwrap();
    made_directly(&direct, &agent.name, &foreign);
    drop((workspace, direct, host));
    stop(service);

    let (service, host) = start(&home.0);
    let workspace = opened(&home, &keys);
    let direct = run(remote::Host::connect(&home.0, "operator")).unwrap();
    let everything = || routines_of(&direct, &agent.name);
    let before = everything();
    assert_eq!(before.len(), 3);
    let standing = |id: &String| workspace.standing_of(Some(&host), id);
    for id in [&retried, &changed, &foreign] {
        assert_eq!(standing(id), Ok(BridgeRoutineStanding::Unresolved));
    }
    assert_eq!(standing(&never), Ok(BridgeRoutineStanding::Ready));
    let check = workspace.check_requested_routine(&host, retried);
    assert_eq!(check, Ok(BridgeRoutineOutcome::Added));
    let decline = |id: &String| workspace.decline_on(Some(&host), id);
    assert_eq!(decline(&changed), Ok(BridgeRoutineOutcome::Changed));
    assert_eq!(decline(&never), Ok(BridgeRoutineOutcome::Declined));
    assert_eq!(
        workspace.add_requested_routine(&host, foreign.clone()),
        Ok(BridgeRoutineOutcome::Unproven)
    );
    assert_eq!(decline(&foreign), Ok(BridgeRoutineOutcome::Unproven));
    assert_eq!(standing(&foreign), Ok(BridgeRoutineStanding::Unresolved));
    assert_eq!(everything(), before);
    let left = workspace.routine_requests().unwrap();
    assert_eq!(
        left.iter().map(|left| &left.id).collect::<Vec<_>>(),
        [&changed, &foreign]
    );
    stop(service);
}

#[test]
fn a_request_is_refused_where_t3_names_another_thread_or_host() {
    let home = Home::new("askelse");
    let (service, host) = start(&home.0);
    let agent = news_bot(&home, &host);
    let here = host.environment_id().unwrap();
    let workspace = opened(&home, &Memory::default());
    for (on, thread, told, standing) in [
        (
            "elsewhere",
            &*agent.thread,
            "another agent host",
            BridgeRoutineStanding::OtherHost,
        ),
        (
            &*here,
            "a-chat",
            "current thread of a persistent agent",
            BridgeRoutineStanding::NoAgent,
        ),
    ] {
        allow(&workspace, on, thread);
        let id = ask(&workspace, on, thread, "News");
        let stands = workspace.standing_of(Some(&host), &id);
        assert_eq!(stands, Ok(standing));
        let refused = workspace.add_requested_routine(&host, id).unwrap_err();
        assert!(refused.contains(told), "{refused}");
    }
    allow(&workspace, &here, &agent.thread);
    let id = ask(&workspace, &here, &agent.thread, "News");
    workspace
        .revoke_agent_grant(here.clone(), agent.thread.clone())
        .unwrap();
    let stands = || workspace.standing_of(Some(&host), &id);
    assert_eq!(stands(), Ok(BridgeRoutineStanding::AccessEnded));
    assert!(workspace.add_requested_routine(&host, id.clone()).is_err());
    assert_eq!(stands(), Ok(BridgeRoutineStanding::AccessEnded));
    assert!(on_host(&home).is_empty());
    assert_eq!(
        workspace.decline_on(Some(&host), &id),
        Ok(BridgeRoutineOutcome::Declined)
    );
    stop(service);
}

#[test]
fn a_full_thread_expires_what_waits_and_keeps_every_unresolved_add_recoverable() {
    let home = Home::new("askfull");
    let keys = Memory::default();
    let (service, host) = start(&home.0);
    let agent = news_bot(&home, &host);
    let here = host.environment_id().unwrap();
    let direct = run(remote::Host::connect(&home.0, "operator")).unwrap();
    let workspace = opened(&home, &keys);
    allow(&workspace, &here, &agent.thread);
    let asked = |title| ask(&workspace, &here, &agent.thread, title);
    let [waiting, added, retried, paused, never, foreign] =
        ["Waiting", "Added", "Retried", "Paused", "Never", "Foreign"].map(asked);
    workspace.add_requested_routine(&host, added).unwrap();
    for sent in [&retried, &paused] {
        answer_lost(&workspace, &host, sent);
    }
    host.set_scheduled_task_enabled(paused.clone(), stamp(&host.host, &paused), false)
        .unwrap();
    for cut in [&never, &foreign] {
        workspace.ask(|core| core.begin_routine(cut)).unwrap();
    }
    made_directly(&direct, &agent.name, &foreign);
    assert_eq!(workspace.expire_switched_routines(&host), Ok(vec![]));

    let next = fill(&host, &direct, &agent);
    let everything = || {
        let list = run(direct.watch_scheduled_tasks()).unwrap();
        let mut tasks = list.current().tasks;
        tasks.sort_by(|one, other| one.automation.id.cmp(&other.automation.id));
        tasks
    };
    let before = everything();
    assert_eq!(before.len(), 4);
    for task in &before {
        let direct_task = task.automation.id == foreign;
        let on = if direct_task { &agent.thread } else { &next };
        assert_eq!(task.thread.as_ref(), Some(on), "{}", task.automation.title);
    }
    allow(&workspace, &here, &next);
    let there = ask(&workspace, &here, &next, "Waiting");
    assert_eq!(
        workspace.expire_switched_routines(&host),
        Ok(vec![waiting.clone()])
    );
    assert_eq!(workspace.expire_switched_routines(&host), Ok(vec![]));
    let late = ask(&workspace, &here, &agent.thread, "Late");
    let refused = workspace.add_requested_routine(&host, late).unwrap_err();
    assert!(refused.contains("expired"), "{refused}");
    drop(workspace);

    let workspace = opened(&home, &keys);
    let open = || {
        let requests = workspace.routine_requests().unwrap().into_iter();
        requests.map(|request| request.id).collect::<Vec<_>>()
    };
    assert_eq!(
        open(),
        [&retried, &paused, &never, &foreign, &there].map(String::clone)
    );
    let add = |id: &String| workspace.add_requested_routine(&host, id.clone());
    let decline = |id: &String| workspace.decline_on(Some(&host), id);
    assert!(add(&waiting).is_err());
    assert!(decline(&waiting).is_err());
    assert_eq!(add(&retried), Ok(BridgeRoutineOutcome::Added));
    for changed in [add(&paused), decline(&paused)] {
        assert_eq!(changed, Ok(BridgeRoutineOutcome::Changed));
    }
    let stands = workspace.standing_of(Some(&host), &never);
    assert_eq!(stands, Ok(BridgeRoutineStanding::EarlierThread));
    assert!(add(&never).is_err());
    for unproven in [add(&foreign), decline(&foreign)] {
        assert_eq!(unproven, Ok(BridgeRoutineOutcome::Unproven));
    }
    assert_eq!(
        open(),
        [&paused, &never, &foreign, &there].map(String::clone)
    );
    assert_eq!(decline(&never), Ok(BridgeRoutineOutcome::Declined));
    assert_eq!(everything(), before);
    assert_eq!(add(&there), Ok(BridgeRoutineOutcome::Added));

    let left = ask(&workspace, &here, &next, "Left");
    host.agent_remove(agent.name).unwrap();
    assert_eq!(workspace.expire_switched_routines(&host), Ok(vec![]));
    assert_eq!(open(), [&paused, &foreign, &left].map(String::clone));
    stop(service);
}

fn answer_lost(workspace: &LiquidWorkspace, host: &AgentHost, id: &str) {
    let request = workspace.ask(|core| core.begin_routine(id)).unwrap();
    prepare(&host.host, id).unwrap();
    workspace.ask(|core| core.routine_prepared(id)).unwrap();
    deliver(&host.host, request).unwrap();
}

fn open_ids(workspace: &LiquidWorkspace) -> Vec<String> {
    let requests = workspace.routine_requests().unwrap().into_iter();
    requests.map(|request| request.id).collect()
}

fn arrives_late(host: &AgentHost, request: &RoutineRequest) {
    assert!(deliver(&host.host, request.clone()).is_err());
}

fn kept(workspace: &LiquidWorkspace, id: &str) -> RoutineRequest {
    workspace.ask(|core| core.open_routine(id)).unwrap()
}

#[test]
fn an_add_that_reaches_the_host_after_a_decline_creates_nothing() {
    let home = Home::new("asklate");
    let (service, host) = start(&home.0);
    let agent = news_bot(&home, &host);
    let here = host.environment_id().unwrap();
    let workspace = opened(&home, &Memory::default());
    allow(&workspace, &here, &agent.thread);
    let id = ask(&workspace, &here, &agent.thread, "Late");
    let late = kept(&workspace, &id);
    workspace.ask(|core| core.begin_routine(&id)).unwrap();
    prepare(&host.host, &id).unwrap();
    let declined = workspace.decline_on(Some(&host), &id);
    assert_eq!(declined, Ok(BridgeRoutineOutcome::Declined));
    assert!(open_ids(&workspace).is_empty());
    arrives_late(&host, &late);
    assert!(on_host(&home).is_empty(), "it was told as declined");
    drop(host);
    stop(service);

    let (service, host) = start(&home.0);
    arrives_late(&host, &late);
    assert!(on_host(&home).is_empty(), "also after a restart");
    stop(service);
}

#[test]
fn a_creation_t3_never_answered_is_not_told_as_declined_while_it_can_still_land() {
    let home = Home::new("askflight");
    let (service, host) = start(&home.0);
    let agent = news_bot(&home, &host);
    let here = host.environment_id().unwrap();
    let workspace = opened(&home, &Memory::default());
    allow(&workspace, &here, &agent.thread);
    let id = ask(&workspace, &here, &agent.thread, "In flight");
    let late = kept(&workspace, &id);
    mutation::lose(&id, mutation::Loss::Call);
    let add = || workspace.add_requested_routine(&host, id.clone());
    for again in [add(), add()] {
        assert_eq!(again, Ok(BridgeRoutineOutcome::Unconfirmed));
    }
    assert!(on_host(&home).is_empty(), "nothing is sent a second time");
    let left = workspace.leave_requested_routine(&host, id.clone());
    assert_eq!(left, Ok(BridgeRoutineOutcome::Unconfirmed));
    assert_eq!(open_ids(&workspace), std::slice::from_ref(&id));
    drop(host);
    stop(service);

    let (service, host) = start(&home.0);
    let add = || workspace.add_requested_routine(&host, id.clone());
    let check = || workspace.check_requested_routine(&host, id.clone());
    for told in [check(), add(), check()] {
        assert_eq!(told, Ok(BridgeRoutineOutcome::Untraced));
    }
    assert!(on_host(&home).is_empty(), "it may have run already");
    assert_eq!(open_ids(&workspace), std::slice::from_ref(&id));
    let declined = workspace.decline_on(Some(&host), &id);
    assert_eq!(declined, Ok(BridgeRoutineOutcome::Declined));
    assert!(open_ids(&workspace).is_empty(), "that T3 has ended");
    arrives_late(&host, &late);
    assert!(on_host(&home).is_empty());
    stop(service);
}

#[test]
fn a_changed_routine_is_neither_told_as_added_nor_touched() {
    let home = Home::new("askchanged");
    let (service, host) = start(&home.0);
    let agent = news_bot(&home, &host);
    let here = host.environment_id().unwrap();
    let workspace = opened(&home, &Memory::default());
    allow(&workspace, &here, &agent.thread);
    let paused = ask(&workspace, &here, &agent.thread, "Paused");
    let edited = ask(&workspace, &here, &agent.thread, "Edited");
    for id in [&paused, &edited] {
        answer_lost(&workspace, &host, id);
    }
    host.set_scheduled_task_enabled(paused.clone(), stamp(&host.host, &paused), false)
        .unwrap();
    let edit = TaskEdit {
        prompt: Some("Something else.".into()),
        ..TaskEdit::default()
    };
    run(host.host.change_task(
        &edited,
        &stamp(&host.host, &edited),
        TaskChange::Edit(Box::new(edit)),
    ))
    .unwrap();
    let list = run(host.host.watch_scheduled_tasks()).unwrap();
    let before = list.current().tasks;
    for id in [&paused, &edited] {
        for told in [
            workspace.add_requested_routine(&host, id.clone()),
            workspace.decline_on(Some(&host), id),
        ] {
            assert_eq!(told, Ok(BridgeRoutineOutcome::Changed));
        }
    }
    assert_eq!(open_ids(&workspace), [&paused, &edited].map(String::clone));
    let waiting = ask(&workspace, &here, &agent.thread, "Waiting");
    let leave = |id: &String| workspace.leave_requested_routine(&host, id.clone());
    assert!(leave(&waiting).is_err(), "nobody tried to add it");
    for id in [&paused, &edited] {
        assert_eq!(leave(id), Ok(BridgeRoutineOutcome::Left));
        assert!(leave(id).is_err());
    }
    assert_eq!(open_ids(&workspace), [waiting]);
    let list = run(host.host.watch_scheduled_tasks()).unwrap();
    assert_eq!(list.current().tasks, before);
    stop(service);
}

#[test]
fn a_retry_never_brings_back_a_routine_whose_deletion_was_not_confirmed() {
    let home = Home::new("askdeleted");
    let (service, host) = start(&home.0);
    let agent = news_bot(&home, &host);
    let here = host.environment_id().unwrap();
    let workspace = opened(&home, &Memory::default());
    allow(&workspace, &here, &agent.thread);
    let id = ask(&workspace, &here, &agent.thread, "Deleted");
    let late = kept(&workspace, &id);
    answer_lost(&workspace, &host, &id);
    run(host
        .host
        .change_task(&id, &stamp(&host.host, &id), TaskChange::Delete))
    .unwrap();
    let again = workspace.add_requested_routine(&host, id.clone());
    assert_eq!(again, Ok(BridgeRoutineOutcome::Removed));
    let check = workspace.check_requested_routine(&host, id.clone());
    assert_eq!(check, Ok(BridgeRoutineOutcome::Removed));
    assert!(on_host(&home).is_empty());
    arrives_late(&host, &late);
    assert!(on_host(&home).is_empty());
    let left = workspace.leave_requested_routine(&host, id.clone());
    assert_eq!(left, Ok(BridgeRoutineOutcome::Left));
    assert!(open_ids(&workspace).is_empty(), "it is known to be gone");
    let next = ask(&workspace, &here, &agent.thread, "Deleted");
    assert_ne!(next, id, "it was not declined, so the agent can ask again");
    assert!(
        on_host(&home).is_empty(),
        "a new request waits for a person"
    );
    assert!(prepare(&host.host, &id).is_err());
    arrives_late(&host, &late);
    let added = workspace.add_requested_routine(&host, next.clone());
    assert_eq!(added, Ok(BridgeRoutineOutcome::Added));
    assert_eq!(on_host(&home), [next]);
    stop(service);
}

#[test]
fn an_add_whose_thread_switched_before_it_arrived_schedules_nothing_on_the_next_thread() {
    let home = Home::new("askswitch");
    let (service, host) = start(&home.0);
    let agent = news_bot(&home, &host);
    let here = host.environment_id().unwrap();
    let direct = run(remote::Host::connect(&home.0, "operator")).unwrap();
    let workspace = opened(&home, &Memory::default());
    allow(&workspace, &here, &agent.thread);
    let id = ask(&workspace, &here, &agent.thread, "Approved");
    let stands = || workspace.standing_of(Some(&host), &id);
    assert_eq!(stands(), Ok(BridgeRoutineStanding::Ready));
    fill(&host, &direct, &agent);
    assert_eq!(stands(), Ok(BridgeRoutineStanding::EarlierThread));
    let approved = workspace.ask(|core| core.begin_routine(&id)).unwrap();
    assert!(deliver(&host.host, approved).is_err());
    assert!(on_host(&home).is_empty());
    assert_eq!(
        workspace.decline_on(Some(&host), &id),
        Ok(BridgeRoutineOutcome::Declined)
    );
    stop(service);
}

#[test]
fn a_creation_that_lands_after_its_answer_was_lost_stays_unresolved_without_proof() {
    let home = Home::new("asklanded");
    let (service, host) = start(&home.0);
    let agent = news_bot(&home, &host);
    let here = host.environment_id().unwrap();
    let direct = run(remote::Host::connect(&home.0, "operator")).unwrap();
    let workspace = opened(&home, &Memory::default());
    allow(&workspace, &here, &agent.thread);
    let id = ask(&workspace, &here, &agent.thread, "Landed");
    let late = kept(&workspace, &id);
    mutation::lose(&id, mutation::Loss::Call);
    let add = || workspace.add_requested_routine(&host, id.clone());
    assert_eq!(add(), Ok(BridgeRoutineOutcome::Unconfirmed));
    made_directly(&direct, &agent.name, &id);
    assert_eq!(add(), Ok(BridgeRoutineOutcome::Unproven));
    let decline = workspace.decline_on(Some(&host), &id);
    assert_eq!(decline, Ok(BridgeRoutineOutcome::Unproven));
    assert_eq!(on_host(&home), std::slice::from_ref(&id));
    assert_eq!(open_ids(&workspace), std::slice::from_ref(&id));
    let left = workspace.leave_requested_routine(&host, id.clone());
    assert_eq!(left, Ok(BridgeRoutineOutcome::Left));
    assert_eq!(on_host(&home), std::slice::from_ref(&id));
    assert!(open_ids(&workspace).is_empty());
    arrives_late(&host, &late);
    run(direct.change_task(&id, &stamp(&direct, &id), TaskChange::Delete)).unwrap();
    arrives_late(&host, &late);
    assert!(on_host(&home).is_empty(), "the request is closed for good");
    stop(service);
}

#[test]
fn a_device_full_of_open_requests_keeps_them_all_until_a_person_settles_one() {
    let home = Home::new("askcapacity");
    let keys = Memory::default();
    let workspace = opened(&home, &keys);
    let threads: Vec<_> = (0..100).map(|at| format!("t{at}")).collect();
    for thread in &threads {
        allow(&workspace, "desk", thread);
        for title in 0..10 {
            let id = ask(&workspace, "desk", thread, &title.to_string());
            if title == 0 {
                workspace.ask(|core| core.begin_routine(&id)).unwrap();
            }
        }
    }
    allow(&workspace, "desk", "late");
    let open = |workspace: &LiquidWorkspace| {
        let mut open = workspace.ask(|core| core.waiting_routines()).unwrap();
        open.sort_by(|one, other| one.id.cmp(&other.id));
        open
    };
    let before = open(&workspace);
    assert_eq!(before.len(), 1_000);
    let full = |workspace: &LiquidWorkspace| {
        let failure = asking(workspace, "desk", "late", "Late").unwrap_err();
        assert_eq!((&*failure.code, failure.limit), ("limit", Some(1_000)));
        assert_eq!(open(workspace), before);
    };
    full(&workspace);
    drop(workspace);

    let workspace = opened(&home, &keys);
    full(&workspace);
    let known = ask(&workspace, "desk", "t7", "3");
    assert!(before.iter().any(|request| request.id == known));
    let of = |title: &str| before.iter().find(|known| known.title == title).unwrap();
    let begun = &of("0").id;
    let again = workspace.ask(|core| core.begin_routine(begun)).unwrap();
    assert_eq!(&again, of("0"), "an unresolved one can be tried again");
    let declined = of("1");
    workspace
        .ask(|core| core.decline_routine(&declined.id))
        .unwrap();
    ask(&workspace, "desk", "late", "Late");
    workspace.ask(|core| core.routine_added(begun)).unwrap();
    ask(&workspace, "desk", "late", "Later");
    drop(workspace);

    let workspace = opened(&home, &keys);
    assert_eq!(open(&workspace).len(), 1_000);
    for settled in [&declined.id, begun] {
        assert!(
            workspace.ask(|core| core.begin_routine(settled)).is_err(),
            "a settled one never comes back"
        );
    }
    let denied = asking(&workspace, "desk", &declined.thread, "1").unwrap_err();
    assert_eq!(denied.code, "denied");
}

#[test]
fn a_request_whose_record_the_host_lost_is_never_sent_again() {
    let home = Home::new("asklostrecord");
    let (service, host) = start(&home.0);
    let agent = news_bot(&home, &host);
    let here = host.environment_id().unwrap();
    let workspace = opened(&home, &Memory::default());
    allow(&workspace, &here, &agent.thread);
    let id = ask(&workspace, &here, &agent.thread, "Lost");
    mutation::lose(&id, mutation::Loss::Answer);
    let sent = workspace.add_requested_routine(&host, id.clone());
    assert_eq!(sent, Ok(BridgeRoutineOutcome::Unproven));
    let direct = run(remote::Host::connect(&home.0, "operator")).unwrap();
    run(direct.change_task(&id, &stamp(&direct, &id), TaskChange::Delete)).unwrap();
    drop(direct);
    stop(service);
    let unreachable = workspace.check_requested_routine(&host, id.clone());
    assert!(unreachable.is_err(), "{unreachable:?}");
    assert!(workspace.add_requested_routine(&host, id.clone()).is_err());
    assert_eq!(open_ids(&workspace), std::slice::from_ref(&id));
    drop(host);

    for file in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(home.0.join(format!("meta-harness.sqlite{file}")));
    }
    let (service, host) = start(&home.0);
    assert_eq!(host.environment_id().unwrap(), here, "T3 kept its identity");
    for told in [
        workspace.check_requested_routine(&host, id.clone()),
        workspace.add_requested_routine(&host, id.clone()),
    ] {
        assert_eq!(told, Ok(BridgeRoutineOutcome::Untraced));
    }
    assert!(on_host(&home).is_empty());
    let left = workspace.leave_requested_routine(&host, id.clone());
    assert_eq!(left, Ok(BridgeRoutineOutcome::Left));
    assert!(workspace.add_requested_routine(&host, id.clone()).is_err());
    assert_ne!(ask(&workspace, &here, &agent.thread, "Lost"), id);
    stop(service);
}

#[test]
fn a_decline_after_an_uncertain_add_is_remembered_until_its_outcome_is_clear() {
    let home = Home::new("askdeclined");
    let keys = Memory::default();
    let (service, host) = start(&home.0);
    let agent = news_bot(&home, &host);
    let here = host.environment_id().unwrap();
    let workspace = opened(&home, &keys);
    allow(&workspace, &here, &agent.thread);
    let there = ask(&workspace, &here, &agent.thread, "There");
    let missing = ask(&workspace, &here, &agent.thread, "Missing");
    answer_lost(&workspace, &host, &there);
    mutation::lose(&missing, mutation::Loss::Call);
    let sent = workspace.add_requested_routine(&host, missing.clone());
    assert_eq!(sent, Ok(BridgeRoutineOutcome::Unconfirmed));
    let decline = |id: &String| workspace.decline_on(Some(&host), id);
    assert_eq!(decline(&there), Ok(BridgeRoutineOutcome::StillThere));
    assert_eq!(decline(&missing), Ok(BridgeRoutineOutcome::Unconfirmed));
    drop(workspace);

    let workspace = opened(&home, &keys);
    let open = workspace.routine_requests().unwrap();
    assert_eq!(open.len(), 2);
    assert!(
        open.iter()
            .all(|request| request.declined && request.unsettled)
    );
    let check = |id: &String| workspace.check_requested_routine(&host, id.clone());
    assert_eq!(check(&there), Ok(BridgeRoutineOutcome::StillThere));
    assert_eq!(check(&missing), Ok(BridgeRoutineOutcome::Unconfirmed));
    for id in [&there, &missing] {
        assert!(workspace.add_requested_routine(&host, id.clone()).is_err());
    }
    let left = workspace.leave_requested_routine(&host, there.clone());
    assert_eq!(left, Ok(BridgeRoutineOutcome::StillThere));
    let again = asking(&workspace, &here, &agent.thread, "There").unwrap_err();
    assert_eq!(again.code, "denied");
    assert_eq!(on_host(&home), std::slice::from_ref(&there));
    let direct = run(remote::Host::connect(&home.0, "operator")).unwrap();
    run(direct.change_task(&there, &stamp(&direct, &there), TaskChange::Delete)).unwrap();
    assert_eq!(check(&there), Ok(BridgeRoutineOutcome::Declined));
    assert_eq!(open_ids(&workspace), std::slice::from_ref(&missing));
    drop((direct, host));
    stop(service);

    let (service, host) = start(&home.0);
    let check = workspace.check_requested_routine(&host, missing);
    assert_eq!(check, Ok(BridgeRoutineOutcome::Declined));
    assert!(open_ids(&workspace).is_empty());
    assert!(on_host(&home).is_empty());
    stop(service);
}

#[test]
fn a_request_nobody_tried_to_add_is_declined_for_good_without_any_host() {
    let home = Home::new("askoffline");
    let keys = Memory::default();
    let workspace = opened(&home, &keys);
    for thread in ["first", "second"] {
        allow(&workspace, "desk", thread);
    }
    let declined = ask(&workspace, "desk", "first", "Offline");
    let revoked = ask(&workspace, "desk", "second", "Offline");
    workspace
        .revoke_agent_grant("desk".into(), "second".into())
        .unwrap();
    let standing = |id: &String| workspace.standing_of(None, id);
    assert_eq!(standing(&declined), Ok(BridgeRoutineStanding::NotConnected));
    assert_eq!(standing(&revoked), Ok(BridgeRoutineStanding::AccessEnded));
    for id in [&declined, &revoked] {
        let told = workspace.decline_on(None, id);
        assert_eq!(told, Ok(BridgeRoutineOutcome::Declined));
    }
    drop(workspace);

    let workspace = opened(&home, &keys);
    assert!(open_ids(&workspace).is_empty());
    for id in [declined, revoked] {
        assert!(workspace.ask(|core| core.begin_routine(&id)).is_err());
        assert!(workspace.decline_on(None, &id).is_err());
    }
    let again = asking(&workspace, "desk", "first", "Offline").unwrap_err();
    assert_eq!(again.code, "denied");
}

#[test]
fn a_decline_without_its_host_keeps_a_tried_request_until_that_host_answers() {
    let home = Home::new("askaway");
    let keys = Memory::default();
    let (service, host) = start(&home.0);
    let agent = news_bot(&home, &host);
    let here = host.environment_id().unwrap();
    let workspace = opened(&home, &keys);
    allow(&workspace, &here, &agent.thread);
    allow(&workspace, "elsewhere", "other");
    let there = ask(&workspace, &here, &agent.thread, "There");
    let begun = ask(&workspace, &here, &agent.thread, "Begun");
    let other = ask(&workspace, "elsewhere", "other", "Other");
    answer_lost(&workspace, &host, &there);
    for id in [&begun, &other] {
        workspace.ask(|core| core.begin_routine(id)).unwrap();
    }
    let tried = [there.clone(), begun.clone(), other.clone()];
    drop(host);
    stop(service);
    for id in &tried {
        let standing = workspace.standing_of(None, id);
        assert_eq!(standing, Ok(BridgeRoutineStanding::Unresolved));
        let told = workspace.decline_on(None, id);
        assert_eq!(told, Ok(BridgeRoutineOutcome::Unconfirmed));
    }
    drop(workspace);

    let workspace = opened(&home, &keys);
    let open = workspace.routine_requests().unwrap();
    assert_eq!(open_ids(&workspace), tried);
    assert!(open.iter().all(|it| it.declined && it.unsettled));
    let (service, host) = start(&home.0);
    let before = on_host(&home);
    assert_eq!(before, std::slice::from_ref(&there));
    let stands = |id: &String| workspace.standing_of(Some(&host), id);
    assert_eq!(stands(&begun), Ok(BridgeRoutineStanding::Unresolved));
    let check = |id: &String| workspace.check_requested_routine(&host, id.clone());
    assert_eq!(check(&there), Ok(BridgeRoutineOutcome::StillThere));
    assert_eq!(check(&begun), Ok(BridgeRoutineOutcome::Declined));
    assert!(check(&other).is_err());
    let unrelated = workspace.decline_on(Some(&host), &other);
    assert!(unrelated.unwrap_err().contains("another agent host"));
    for id in &tried {
        assert!(workspace.add_requested_routine(&host, id.clone()).is_err());
    }
    let apart = ask(&workspace, "elsewhere", "other", "Apart");
    workspace.ask(|core| core.begin_routine(&apart)).unwrap();
    assert_eq!(stands(&apart), Ok(BridgeRoutineStanding::Unresolved));
    let held = ask(&workspace, &here, &agent.thread, "Held");
    workspace.ask(|core| core.begin_routine(&held)).unwrap();
    workspace.revoke_agent_grant(here, agent.thread).unwrap();
    let host = RustAutoOpaque::new(host);
    let with = || Some(host.clone());
    let standing = workspace.routine_request_standing(with(), held.clone());
    assert_eq!(standing, Ok(BridgeRoutineStanding::AccessEnded));
    let standing = workspace.routine_request_standing(None, held.clone());
    assert_eq!(standing, Ok(BridgeRoutineStanding::Unresolved));
    let declined = workspace.decline_requested_routine(with(), held);
    assert_eq!(declined, Ok(BridgeRoutineOutcome::Declined));
    assert_eq!(open_ids(&workspace), [there, other, apart]);
    assert_eq!(on_host(&home), before);
    stop(service);
}

fn git(folder: &Path, words: &[&str]) {
    let mut git = Command::new("git");
    let ran = git.args(words).current_dir(folder).output().unwrap();
    assert!(ran.status.success(), "{words:?}: {ran:?}");
}

#[test]
fn a_moved_routine_left_as_it_is_closes_the_request_for_good_and_stays_unchanged() {
    let (from, to) = (Remote::new("askfrom"), Remote::new("askto"));
    let shared = Home::new("askrepos");
    git(
        &shared.0,
        &["init", "-q", "--bare", "-b", "main", "origin.git"],
    );
    let transport = shared.0.join("fake-ssh");
    let script = "#!/bin/sh\nfor last; do :; done\nexec sh -c \"$last\"\n";
    std::fs::write(&transport, script).unwrap();
    std::fs::set_permissions(&transport, Permissions::from_mode(0o755)).unwrap();
    let origin = shared.0.join("origin.git");
    let url = format!("git@example.invalid:{}", origin.display());
    let transport = transport.display().to_string();
    let [here, there] = ["here", "there"].map(|name| {
        git(&shared.0, &["clone", "-q", "origin.git", name]);
        let repo = shared.0.join(name);
        for (key, value) in [
            ("user.name", "Contract"),
            ("user.email", "contract@example.invalid"),
            ("core.sshCommand", &*transport),
        ] {
            git(&repo, &["config", key, value]);
        }
        if name == "here" {
            git(&repo, &["commit", "-q", "--allow-empty", "-m", "First"]);
            git(&repo, &["push", "-q", "origin", "HEAD:main"]);
        }
        git(&repo, &["remote", "set-url", "origin", &url]);
        repo
    });
    let code = to.code(ClientKind::Host);
    run(from.local.host_add(&to.url, &code, Some(Access::Auto))).unwrap();
    let onward = run(to.local.environment_id()).unwrap();
    run(to.local.project(&there)).unwrap();

    let host = AgentHost::connect(Some(from.home.0.display().to_string())).unwrap();
    let agent = host
        .agent_start_in(
            &from.home.0,
            here.display().to_string(),
            scripted(),
            BridgePermissions::FullAccess,
            "hello".into(),
            None,
            BridgeSetChoice::no_set(),
        )
        .unwrap();
    let thread = host.project(agent.root.clone()).unwrap();
    let thread = thread.open(agent.thread.clone()).unwrap();
    until(|| {
        let turns = thread.turns().unwrap();
        turns
            .last()
            .is_some_and(|turn| turn.status == BridgeTurnStatus::Completed)
    });
    let keys = Memory::default();
    let workspace = opened(&from.home, &keys);
    let source = host.environment_id().unwrap();
    allow(&workspace, &source, &agent.thread);
    let id = ask(&workspace, &source, &agent.thread, "Moved");
    answer_lost(&workspace, &host, &id);
    thread.handoff_start(onward, None, None).unwrap();
    let check = || workspace.check_requested_routine(&host, id.clone());
    until(|| run(from.local.agents()).is_ok_and(|agents| agents.is_empty()));
    assert_eq!(check(), Ok(BridgeRoutineOutcome::Moved));
    let moved = || {
        let list = run(to.local.watch_scheduled_tasks()).unwrap();
        list.current().tasks
    };
    let before = moved();
    assert_eq!(before.len(), 1);
    assert_eq!(before[0].automation.title, "Moved");
    let leave = |workspace: &LiquidWorkspace| workspace.leave_requested_routine(&host, id.clone());
    assert_eq!(leave(&workspace), Ok(BridgeRoutineOutcome::Left));
    assert!(open_ids(&workspace).is_empty());
    drop(workspace);

    let workspace = opened(&from.home, &keys);
    assert!(open_ids(&workspace).is_empty(), "it stays closed");
    assert!(leave(&workspace).is_err());
    assert!(workspace.add_requested_routine(&host, id.clone()).is_err());
    assert_eq!(moved(), before);
    let left = run(from.local.watch_scheduled_tasks()).unwrap();
    let left: Vec<_> = left
        .current()
        .tasks
        .iter()
        .map(|t| t.automation.enabled)
        .collect();
    assert_eq!(left, [false], "the paused copy stays with its thread");
    let shown = run(from.local.clone().for_liquid().watch_scheduled_tasks()).unwrap();
    assert!(
        shown.current().tasks.is_empty(),
        "Liquid manages it no more"
    );
    stop(from.service);
    stop(to.service);
}

fn at_once<T: Send>(
    release: tokio::sync::oneshot::Sender<()>,
    run: impl FnOnce() -> T + Send,
) -> T {
    let (done, told) = mpsc::channel();
    std::thread::scope(|scope| {
        scope.spawn(move || done.send(run()));
        let told = told.recv_timeout(Duration::from_secs(10));
        let _ = release.send(());
        told.expect("it does not wait for the stalled Add")
    })
}

#[test]
fn an_add_tells_what_became_of_the_routine_by_the_time_t3_answered() {
    let home = Home::new("askraced");
    let (service, host) = start(&home.0);
    let agent = news_bot(&home, &host);
    let here = host.environment_id().unwrap();
    let workspace = opened(&home, &Memory::default());
    allow(&workspace, &here, &agent.thread);
    for (title, call, told) in [
        (
            "Paused",
            "scheduledTasks.setEnabled",
            BridgeRoutineOutcome::Changed,
        ),
        (
            "Deleted",
            "scheduledTasks.delete",
            BridgeRoutineOutcome::Removed,
        ),
    ] {
        let id = ask(&workspace, &here, &agent.thread, title);
        let mut payload = json!({"id": id});
        if told == BridgeRoutineOutcome::Changed {
            payload["enabled"] = json!(false);
        }
        mutation::lose(&id, mutation::Loss::AnswerAfter(call, payload));
        let added = workspace.add_requested_routine(&host, id.clone());
        assert_eq!(added, Ok(told));
        assert!(open_ids(&workspace).contains(&id), "it is not settled");
    }
    stop(service);
}

#[test]
fn a_stalled_add_delays_no_decline_and_never_outweighs_its_own() {
    let home = Home::new("askstalled");
    let (service, host) = start(&home.0);
    let agent = news_bot(&home, &host);
    let here = host.environment_id().unwrap();
    let workspace = opened(&home, &Memory::default());
    allow(&workspace, &here, &agent.thread);
    allow(&workspace, "elsewhere", "other");
    let stalled = ask(&workspace, &here, &agent.thread, "Stalled");
    let waiting = ask(&workspace, "elsewhere", "other", "Waiting");
    let tried = ask(&workspace, "elsewhere", "other", "Tried");
    workspace.ask(|core| core.begin_routine(&tried)).unwrap();
    let (release, held) = tokio::sync::oneshot::channel();
    mutation::lose(&stalled, mutation::Loss::AnswerHeld(held));
    let added = std::thread::scope(|scope| {
        let add = scope.spawn(|| workspace.add_requested_routine(&host, stalled.clone()));
        until(|| on_host(&home).contains(&stalled));
        let (told, other) = at_once(release, || {
            (
                [&waiting, &tried, &stalled].map(|id| workspace.decline_on(None, id)),
                workspace.check_requested_routine(&host, tried.clone()),
            )
        });
        assert!(other.unwrap_err().contains("another agent host"));
        let kept = Ok(BridgeRoutineOutcome::Unconfirmed);
        assert_eq!(
            told,
            [Ok(BridgeRoutineOutcome::Declined), kept.clone(), kept]
        );
        add.join().unwrap()
    });
    assert_eq!(added, Ok(BridgeRoutineOutcome::StillThere));
    let open = workspace.routine_requests().unwrap();
    assert!(open.iter().all(|request| request.declined));
    assert_eq!(open_ids(&workspace), [stalled, tried]);
    stop(service);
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
    let home = Home::new("asksilent");
    let (service, direct) = start(&home.0);
    let agent = news_bot(&home, &direct);
    let here = direct.environment_id().unwrap();
    let workspace = opened(&home, &Memory::default());
    allow(&workspace, &here, &agent.thread);
    let id = ask(&workspace, &here, &agent.thread, "News");
    answer_lost(&workspace, &direct, &id);
    let slow = ask(&workspace, &here, &agent.thread, "On its way");
    let (silent, armed) = carried(&home, None);
    silent.environment_id().unwrap();
    armed.store(true, Ordering::SeqCst);
    workspace.ask(|core| core.begin_routine(&slow)).unwrap();
    prepare(&direct.host, &slow).unwrap();
    let late = workspace.ask(|core| core.routine_prepared(&slow)).unwrap();
    let standing = || workspace.standing_of(Some(&direct), &slow);
    let add = || workspace.add_requested_routine(&direct, slow.clone());
    assert_eq!(standing(), Ok(BridgeRoutineStanding::Unresolved));
    assert_eq!(add(), Ok(BridgeRoutineOutcome::Unconfirmed));
    let begun = std::time::Instant::now();
    let told = workspace.check_requested_routine(&silent, id.clone());
    assert!(told.is_err_and(|error| error.contains("in time")));
    assert!(begun.elapsed() < meta_harness_core::FIRST_WAIT * 2);
    assert_eq!(open_ids(&workspace), [id.clone(), slow.clone()]);
    let told = workspace.check_requested_routine(&direct, id.clone());
    assert_eq!(told, Ok(BridgeRoutineOutcome::Added));
    assert_eq!(standing(), Ok(BridgeRoutineStanding::Ready));
    arrives_late(&direct, &late);
    assert_eq!(on_host(&home), [id]);
    assert_eq!(standing(), Ok(BridgeRoutineStanding::Ready));
    assert_eq!(add(), Ok(BridgeRoutineOutcome::Added));
    stop(service);
}

#[test]
fn a_connection_that_turns_to_another_host_after_the_check_tells_it_nothing() {
    let (home, elsewhere) = (Home::new("askturned"), Home::new("askturnedto"));
    let (service, direct) = start(&home.0);
    let (other, there) = start(&elsewhere.0);
    let agent = news_bot(&home, &direct);
    let here = direct.environment_id().unwrap();
    let foreign = there.environment_id().unwrap();
    let workspace = opened(&home, &Memory::default());
    allow(&workspace, &here, &agent.thread);
    let asked = |title| ask(&workspace, &here, &agent.thread, title);
    let [added, checked, declined] = ["Added", "Checked", "Declined"].map(asked);
    answer_lost(&workspace, &direct, &checked);
    answer_lost(&workspace, &direct, &declined);
    let before = on_host(&home);

    let file = |home: &Home| home.0.join("connection.json");
    let known: Value = serde_json::from_slice(&std::fs::read(file(&home)).unwrap()).unwrap();
    let turned = |act: &dyn Fn(&AgentHost) -> Result<BridgeRoutineOutcome, String>| {
        std::fs::write(file(&home), known.to_string()).unwrap();
        let (host, armed) = carried(&home, Some(here.clone()));
        std::fs::copy(file(&elsewhere), file(&home)).unwrap();
        armed.store(true, Ordering::SeqCst);
        let told = act(&host);
        assert!(told.is_err(), "{told:?}");
        assert_eq!(host.environment_id().unwrap(), foreign);
        let again = act(&host).unwrap_err();
        assert!(again.contains("another agent host"), "{again}");
    };
    turned(&|host| workspace.add_requested_routine(host, added.clone()));
    turned(&|host| workspace.check_requested_routine(host, checked.clone()));
    turned(&|host| workspace.decline_on(Some(host), &declined));
    for id in [&added, &checked, &declined] {
        let known = run(there.host.agent_routine_standing(id));
        assert_eq!(known, Ok(RoutineStanding::Unrecorded));
    }
    assert_eq!(open_ids(&workspace), [added, checked, declined]);
    std::fs::write(file(&home), known.to_string()).unwrap();
    assert_eq!(on_host(&home), before);
    stop(service);
    stop(other);
}

#[test]
fn a_request_kept_as_it_is_never_turns_into_a_declined_one() {
    let home = Home::new("askkept");
    let keys = Memory::default();
    let (service, host) = start(&home.0);
    let agent = news_bot(&home, &host);
    let here = host.environment_id().unwrap();
    let workspace = opened(&home, &keys);
    allow(&workspace, &here, &agent.thread);
    let kept_ids = ["Kept", "Declined later"].map(|title| {
        let id = ask(&workspace, &here, &agent.thread, title);
        workspace.ask(|core| core.begin_routine(&id)).unwrap();
        prepare(&host.host, &id).unwrap();
        id
    });
    let direct = run(remote::Host::connect(&home.0, "operator")).unwrap();
    for id in &kept_ids {
        made_directly(&direct, &agent.name, id);
        let unheard = run(host.host.agent_routine_leave(id));
        assert_eq!(unheard, Ok(RoutineStanding::Unproven));
        run(direct.change_task(id, &stamp(&direct, id), TaskChange::Delete)).unwrap();
    }
    drop((workspace, direct, host));
    stop(service);

    let (service, host) = start(&home.0);
    let workspace = opened(&home, &keys);
    let [kept, declined] = kept_ids;
    let check = workspace.check_requested_routine(&host, kept.clone());
    assert_eq!(check, Ok(BridgeRoutineOutcome::Left));
    let told = workspace.decline_on(Some(&host), &declined);
    assert_eq!(told, Ok(BridgeRoutineOutcome::Declined));
    assert!(open_ids(&workspace).is_empty());
    assert_ne!(ask(&workspace, &here, &agent.thread, "Kept"), kept);
    let again = asking(&workspace, &here, &agent.thread, "Declined later");
    assert_eq!(again.unwrap_err().code, "denied");
    stop(service);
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
    assert_eq!(told, Ok(BridgeRoutineOutcome::Unconfirmed));
    *fails.lock().unwrap() = Fails::Nothing;
    let open = workspace.routine_requests().unwrap();
    assert!(open.len() == 1 && open[0].declined && open[0].unsettled);
}
