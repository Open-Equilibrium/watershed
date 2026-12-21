use std::collections::HashSet;
use std::future::Future;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::Value;
use tokio::sync::watch;

use super::{Shared, agents, sets};
use crate::Permissions;
use crate::agents::{Agent, AgentCarry, Snapshot};
use crate::handoff::Handoff;
use crate::hosts::{self, Access};
use crate::remote;
use crate::thread::Thread;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Tries {
    UntilArrived,
    Once,
}

pub(super) fn once_departed(
    shared: Arc<Shared>,
    thread: Thread,
    handoff: Handoff,
    started: bool,
    tries: Tries,
) {
    detach(&shared.clone(), {
        async move {
            let departed = depart(&shared, &thread, &handoff, started, tries).await;
            if tries == Tries::Once {
                retried(&shared, thread.id());
            }
            if let Err(error) = departed {
                eprintln!(
                    "meta: the agent or capability set of thread {} did not move with it: {error}",
                    thread.id()
                );
            }
        }
    });
}

pub(super) fn detach(shared: &Shared, task: impl Future<Output = ()> + Send + 'static) {
    let task = tokio::spawn(task);
    let mut detached = crate::util::lock(&shared.detached);
    detached.retain(|task| !task.is_finished());
    detached.push(task.abort_handle());
}

pub(super) fn resume(shared: &Arc<Shared>) {
    detach(shared, rearm(shared.clone()));
}

const FIRST_RETRY: Duration = Duration::from_secs(1);
const LAST_RETRY: Duration = Duration::from_secs(300);

async fn rearm(shared: Arc<Shared>) {
    let mut stopping = shared.stopping.clone();
    let armed = Mutex::new(HashSet::new());
    retry_until_resumed(&mut stopping, agents::RETRY, || rearm_pass(&shared, &armed)).await;
}

async fn rearm_pass(shared: &Arc<Shared>, armed: &Mutex<HashSet<String>>) -> Result<(), String> {
    let listed = crate::agents::list(&shared.store.db(), &shared.home)?;
    let mut waiting = Vec::new();
    for agent in listed {
        if crate::util::lock(armed).contains(&agent.id) {
            continue;
        }
        match rearm_agent(shared, &agent).await {
            Ok(()) => {
                crate::util::lock(armed).insert(agent.id.clone());
            }
            Err(error) => waiting.push(format!("{}: {error}", agent.name)),
        }
    }
    let mut moving = crate::thread_sets::all(&shared.store.db())?;
    let leaving = shared.host.leaving().await?;
    moving.retain(|thread, _| leaving.contains_key(thread));
    for thread in moving.into_keys() {
        let agent = crate::agents::of_thread(&shared.store.db(), &shared.home, &thread)?;
        if agent.is_some() || crate::util::lock(armed).contains(&thread) {
            continue;
        }
        match rearm_thread(shared, &leaving[&thread], &thread).await {
            Ok(()) => {
                crate::util::lock(armed).insert(thread);
            }
            Err(error) => waiting.push(format!("{thread}: {error}")),
        }
    }
    if waiting.is_empty() {
        Ok(())
    } else {
        Err(waiting.join("; "))
    }
}

async fn departing(
    shared: &Shared,
    root: &str,
    thread: &str,
) -> Result<Option<(Thread, Handoff)>, String> {
    let project = shared.host.project(Path::new(root)).await?;
    let thread = project.open(thread).await?;
    let handoff = thread.snapshot().handoff;
    let handoff = handoff.filter(|handoff| moving(Some(handoff), None).is_some());
    Ok(handoff.map(|handoff| (thread, handoff)))
}

async fn rearm_thread(shared: &Arc<Shared>, root: &str, thread: &str) -> Result<(), String> {
    if let Some((thread, handoff)) = departing(shared, root, thread).await? {
        once_departed(shared.clone(), thread, handoff, true, Tries::UntilArrived);
    }
    Ok(())
}

async fn rearm_agent(shared: &Arc<Shared>, agent: &crate::agents::Agent) -> Result<(), String> {
    if let Some((thread, handoff)) = departing(shared, &agent.root, &agent.thread).await? {
        let failed = crate::agents::mark_of(
            &shared.store.db(),
            &agent.id,
            crate::agents::Mark::MoveFailed,
        )?;
        let tries = if failed.as_deref() == Some(handoff.handoff_id()) {
            retry_move(shared, &agent.thread).await;
            Tries::Once
        } else {
            Tries::UntilArrived
        };
        once_departed(shared.clone(), thread, handoff, true, tries);
    }
    Ok(())
}

pub(crate) async fn retry_until_resumed<F, Fut>(
    stopping: &mut watch::Receiver<bool>,
    every: Duration,
    mut attempt: F,
) where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<(), String>>,
{
    loop {
        match attempt().await {
            Ok(()) => return,
            Err(error) => eprintln!(
                "meta: the moves of agents and capability sets wait to be resumed: {error}"
            ),
        }
        tokio::select! {
            () = tokio::time::sleep(every) => {}
            _ = stopping.wait_for(|stop| *stop) => return,
        }
    }
}

pub(super) fn moving(handoff: Option<&Handoff>, failed: Option<String>) -> Option<&str> {
    let handoff = handoff?;
    if failed.as_deref() == Some(handoff.handoff_id()) {
        return None;
    }
    match handoff {
        Handoff::Pending { label, .. }
        | Handoff::Departing { label, .. }
        | Handoff::Departed { label, .. } => Some(label),
        Handoff::Failed { .. } => None,
    }
}

pub(crate) enum Settled {
    Departed(String),
    Failed,
    Over,
}

fn settled(
    handoff: Option<&Handoff>,
    handoff_id: &str,
    seen: &mut bool,
    started: bool,
) -> Option<Settled> {
    match handoff {
        Some(handoff) if handoff.handoff_id() == handoff_id => match handoff {
            Handoff::Departed { thread_id, .. } => Some(Settled::Departed(thread_id.clone())),
            Handoff::Failed { .. } => Some(Settled::Failed),
            Handoff::Pending { .. } | Handoff::Departing { .. } => {
                *seen = true;
                None
            }
        },
        None if started || *seen => Some(Settled::Over),
        Some(_) if started || *seen => Some(Settled::Over),
        Some(_) | None => None,
    }
}

async fn depart(
    shared: &Arc<Shared>,
    thread: &Thread,
    handoff: &Handoff,
    started: bool,
    tries: Tries,
) -> Result<(), String> {
    match settle(thread, handoff, started).await? {
        Settled::Departed(departed_as) => carry(shared, thread, handoff, &departed_as, tries).await,
        Settled::Failed | Settled::Over => Ok(()),
    }
}

pub(crate) async fn settle(
    thread: &Thread,
    start: &Handoff,
    started: bool,
) -> Result<Settled, String> {
    if let Handoff::Departed { thread_id, .. } = start {
        return Ok(Settled::Departed(thread_id.clone()));
    }
    let handoff_id = start.handoff_id();
    let mut seen = false;
    loop {
        let (snapshot, mut events) = thread.subscribe();
        let mut current = snapshot.handoff;
        loop {
            if let Some(outcome) = settled(current.as_ref(), handoff_id, &mut seen, started) {
                return Ok(outcome);
            }
            if events.recv().await.is_none() {
                break;
            }
            current = thread.snapshot().handoff;
        }
        if thread.ended() {
            return Err("the thread ended before its move settled".to_owned());
        }
    }
}

enum Failure {
    Passing(String),
    Lasting(String),
}

fn answered(error: String) -> Failure {
    if remote::connection_lost(&error) {
        Failure::Passing(error)
    } else {
        Failure::Lasting(error)
    }
}

async fn carry(
    shared: &Arc<Shared>,
    thread: &Thread,
    handoff: &Handoff,
    departed_as: &str,
    mut tries: Tries,
) -> Result<(), String> {
    let mut stopping = shared.stopping.clone();
    let mut wait = FIRST_RETRY;
    loop {
        match deliver(shared, thread, handoff, departed_as, tries).await {
            Ok(()) => break,
            Err(Failure::Lasting(error)) => {
                return match mark_failed(shared, thread, Some(handoff.handoff_id())).await {
                    Ok(()) => Err(error),
                    Err(kept) => Err(format!("{error}; {kept}")),
                };
            }
            Err(Failure::Passing(error)) => {
                if tries == Tries::Once {
                    tries = Tries::UntilArrived;
                    if let Err(kept) = mark_failed(shared, thread, None).await {
                        eprintln!(
                            "meta: the agent of thread {} keeps its failed move: {kept}",
                            thread.id()
                        );
                    }
                }
                eprintln!(
                    "meta: the agent or capability set of thread {} waits to move: {error}",
                    thread.id()
                );
            }
        }
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            _ = stopping.wait_for(|stop| *stop) => return Ok(()),
        }
        let current = thread.snapshot().handoff;
        if current.is_none_or(|current| current.handoff_id() != handoff.handoff_id()) {
            return Ok(());
        }
        wait = (wait * 2).min(LAST_RETRY);
    }
    retry_until_resumed(&mut stopping, agents::RETRY, || moved_away(shared, thread)).await;
    Ok(())
}

async fn deliver(
    shared: &Arc<Shared>,
    thread: &Thread,
    handoff: &Handoff,
    departed_as: &str,
    tries: Tries,
) -> Result<(), Failure> {
    let agent = pack_agent(shared, thread).await.map_err(Failure::Lasting)?;
    let tools = sets::carried(shared, thread.id()).map_err(Failure::Lasting)?;
    if agent.is_none() && tools.is_none() {
        return Ok(());
    }
    let linked = hosts::linked_environment(&shared.store.db(), handoff.environment_id())
        .map_err(|error| match tries {
            Tries::Once => Failure::Lasting(error),
            Tries::UntilArrived => Failure::Passing(error),
        })?
        .ok_or_else(|| {
            Failure::Lasting("The host the thread moved to is not linked here.".to_owned())
        })?;
    let other = remote::Host::connect_to(&linked.address, &linked.token, &shared.name)
        .await
        .map_err(|error| match tries {
            Tries::Once => Failure::Lasting(error),
            Tries::UntilArrived => answered(error),
        })?;
    let handoff = handoff.handoff_id().to_owned();
    let delivered = match (agent, tools) {
        (Some(agent), set) => {
            let agent = AgentCarry {
                handoff,
                set,
                ..agent
            };
            other.adopt_agent(departed_as, agent).await
        }
        (None, Some(tools)) => other.carry_tools(departed_as, tools).await,
        (None, None) => Ok(()),
    };
    delivered.map_err(answered)
}

pub(super) async fn pack_agent(
    shared: &Shared,
    thread: &Thread,
) -> Result<Option<crate::agents::AgentCarry>, String> {
    let _serial = shared.agents.serial.lock().await;
    let agent = crate::agents::of_thread(&shared.store.db(), &shared.home, thread.id())?;
    match agent {
        Some(agent) => {
            let routines = thread.routine_tasks().await?;
            Ok(Some(
                agents::blocking(move || crate::agents::pack(&agent, routines)).await?,
            ))
        }
        None => Ok(None),
    }
}

pub(super) async fn adopt(
    shared: &Arc<Shared>,
    root: &str,
    thread: &Thread,
    carry: crate::agents::AgentCarry,
    caller: Access,
) -> Result<(), String> {
    let _serial = shared.agents.serial.lock().await;
    let existing = crate::agents::of_thread(&shared.store.db(), &shared.home, thread.id())?;
    if let Some(existing) = existing {
        let replayed = !carry.handoff.is_empty()
            && crate::agents::mark_of(
                &shared.store.db(),
                &existing.id,
                crate::agents::Mark::Carried,
            )?
            .as_deref()
                == Some(carry.handoff.as_str());
        return if replayed {
            Ok(())
        } else {
            Err("This thread already has an agent.".to_owned())
        };
    }
    if carry.named && !carry.title.is_empty() {
        crate::agents::check_title(&carry.title)?;
    }
    crate::agents::check_icon(&carry.icon)?;
    let permissions = carry.permissions.min(caller.permissions());
    let name = if carry.named {
        Some(crate::agents::free_name(
            &shared.store.db(),
            &shared.home,
            &carry.name,
        )?)
    } else {
        None
    };
    let agent = crate::agents::create(
        &shared.store.db(),
        &shared.home,
        &crate::agents::NewAgent {
            name,
            root: root.to_owned(),
            model: carry.model.clone(),
            permissions,
            instructions: String::new(),
            request: None,
            thread: None,
            set: Default::default(),
        },
        thread.id(),
    )?;
    let mut routines = Vec::new();
    match place(shared, thread, &agent, carry, permissions, &mut routines).await {
        Ok(()) => {
            shared.agents.start(shared, &agent.id);
            agents::announce(shared);
            Ok(())
        }
        Err(error) => {
            if let Err(cleanup) = discard(shared, thread, &agent, &routines).await {
                eprintln!(
                    "meta: the refused carry of {} was not cleaned up: {cleanup}",
                    agent.name
                );
            }
            Err(error)
        }
    }
}

async fn place(
    shared: &Shared,
    thread: &Thread,
    agent: &Agent,
    mut carry: crate::agents::AgentCarry,
    permissions: Permissions,
    routines: &mut Vec<Value>,
) -> Result<(), String> {
    if carry.named && !carry.title.is_empty() {
        crate::agents::rename(&shared.store.db(), &agent.id, &carry.title)?;
    }
    crate::agents::set_icon(&shared.store.db(), &agent.id, &carry.icon)?;
    let (memory, files) = (agent.memory.clone(), std::mem::take(&mut carry.files));
    agents::blocking(move || crate::agents::unpack(&memory, &files)).await?;
    if carry.named && !carry.title.is_empty() {
        let text = crate::agents::instructions(agent)?;
        if crate::agents::heading(&text).is_some_and(|heading| heading != carry.title.as_str()) {
            crate::agents::write_instructions(
                agent,
                &crate::agents::with_heading(&text, &carry.title),
            )?;
        }
    }
    for routine in &carry.routines {
        let copy = crate::agents::adopted_routine(routine, permissions);
        routines.push(thread.save_routine(&copy, false).await?);
    }
    if let Some(tools) = carry.set.take() {
        let set = sets::arrive(shared, thread, tools)?;
        crate::agents::set_tools(&shared.store.db(), &agent.id, set.as_deref())?;
    }
    crate::agents::set_seen(
        &shared.store.db(),
        &agent.id,
        &Snapshot {
            instructions: crate::agents::instructions(agent)?,
            routines: routines.clone(),
            fresh: false,
        },
    )?;
    let adopted = crate::agents::get(&shared.store.db(), &shared.home, &agent.id)?
        .ok_or("The adopted agent is missing.")?;
    let opening = crate::agents::opening(&adopted, &crate::agents::instructions(&adopted)?, None);
    thread
        .send_once(
            &crate::agents::message_id(&agent.id, agent.generation),
            &opening,
            false,
        )
        .await?;
    crate::agents::set_mark(
        &shared.store.db(),
        &agent.id,
        crate::agents::Mark::Carried,
        Some(&carry.handoff),
    )
}

async fn discard(
    shared: &Shared,
    thread: &Thread,
    agent: &Agent,
    routines: &[Value],
) -> Result<(), String> {
    let mut failures = Vec::new();
    failures.extend(crate::agents::remove(&shared.store.db(), &agent.id).err());
    for routine in routines {
        let id = routine["id"].as_str().unwrap_or_default();
        failures.extend(thread.remove_routine(id).await.err());
    }
    if let Some(folder) = agent.memory.parent() {
        failures.extend(
            std::fs::remove_dir_all(folder)
                .err()
                .map(|e| format!("Could not remove {}: {e}", folder.display())),
        );
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("; "))
    }
}

async fn mark_failed(
    shared: &Shared,
    thread: &Thread,
    handoff: Option<&str>,
) -> Result<(), String> {
    let _serial = shared.agents.serial.lock().await;
    let agent = crate::agents::of_thread(&shared.store.db(), &shared.home, thread.id())?;
    match agent {
        Some(agent) => crate::agents::set_mark(
            &shared.store.db(),
            &agent.id,
            crate::agents::Mark::MoveFailed,
            handoff,
        ),
        None => Ok(()),
    }
}

pub(super) async fn retry_move(shared: &Shared, thread: &str) {
    let _serial = shared.agents.serial.lock().await;
    crate::util::lock(&shared.agents.retrying).insert(thread.to_owned());
}

pub(super) fn retried(shared: &Shared, thread: &str) {
    crate::util::lock(&shared.agents.retrying).remove(thread);
}

pub(super) async fn moved_away(shared: &Shared, thread: &Thread) -> Result<(), String> {
    let _serial = shared.agents.serial.lock().await;
    let agent = crate::agents::of_thread(&shared.store.db(), &shared.home, thread.id())?;
    let Some(agent) = agent else {
        return sets::forget(shared, thread.id());
    };
    for routine in thread.routine_tasks().await? {
        thread
            .remove_routine(routine["id"].as_str().unwrap_or_default())
            .await?;
    }
    crate::agents::remove(&shared.store.db(), &agent.id)?;
    shared.agents.stop(&agent.id);
    agents::announce(shared);
    sets::forget(shared, thread.id())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn handoff(state: &str, id: &str) -> Handoff {
        serde_json::from_value(serde_json::json!({"state": state, "handoffId": id,
            "environmentId": "env-b", "label": "B", "threadId": "thread:import:1",
            "lastError": "refused"}))
        .unwrap()
    }

    #[test]
    fn a_watch_settles_only_on_this_moves_outcome() {
        let mut seen = false;
        assert!(
            settled(
                Some(&handoff("departed", "other")),
                "mine",
                &mut seen,
                false
            )
            .is_none()
        );
        assert!(settled(None, "mine", &mut seen, false).is_none());
        assert!(settled(Some(&handoff("pending", "mine")), "mine", &mut seen, false).is_none());
        assert!(seen);
        let outcome = settled(Some(&handoff("departed", "mine")), "mine", &mut seen, false);
        assert!(matches!(outcome, Some(Settled::Departed(t)) if t == "thread:import:1"));
        let failed = settled(Some(&handoff("failed", "mine")), "mine", &mut seen, false);
        assert!(matches!(failed, Some(Settled::Failed)));
        let later = settled(Some(&handoff("pending", "retry")), "mine", &mut seen, false);
        assert!(matches!(later, Some(Settled::Over)));
        assert!(matches!(
            settled(None, "mine", &mut seen, false),
            Some(Settled::Over)
        ));
        let replaced = settled(Some(&handoff("pending", "retry")), "mine", &mut false, true);
        assert!(matches!(replaced, Some(Settled::Over)));
    }

    #[test]
    fn an_agent_is_moving_while_its_move_is_pending_departing_or_departed_and_its_carry_not_failed()
    {
        for state in ["pending", "departing", "departed"] {
            assert_eq!(
                moving(Some(&handoff(state, "mine")), None),
                Some("B"),
                "{state}"
            );
        }
        let departed = handoff("departed", "mine");
        assert_eq!(moving(Some(&departed), Some("other".to_owned())), Some("B"));
        assert_eq!(moving(Some(&departed), Some("mine".to_owned())), None);
        assert_eq!(moving(Some(&handoff("failed", "mine")), None), None);
        assert_eq!(moving(None, None), None);
    }
}
