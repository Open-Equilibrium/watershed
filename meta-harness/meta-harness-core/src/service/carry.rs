use std::collections::HashSet;
use std::future::Future;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::watch;

use super::{Shared, agents, freed, sets};
use crate::agents::{AgentCarry, Mark, Sent};
use crate::handoff::Handoff;
use crate::hosts;
use crate::remote;
use crate::thread::Thread;
use crate::unfinished_moves::{self, UnfinishedMove};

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
    let id = handoff.handoff_id().to_owned();
    if !crate::util::lock(&shared.agents.carrying).insert(id.clone()) {
        return;
    }
    detach(&shared.clone(), async move {
        if tries == Tries::Once {
            retry_move(&shared, thread.id()).await;
            agents::announce(&shared);
        }
        let departed = depart(&shared, &thread, &handoff, started, tries).await;
        crate::util::lock(&shared.agents.carrying).remove(&id);
        crate::util::lock(&shared.agents.retrying).remove(thread.id());
        agents::announce(&shared);
        if let Err(error) = departed {
            eprintln!(
                "meta: the agent or capability set of thread {} did not move with it: {error}",
                thread.id()
            );
        }
    });
}

pub(super) fn detach(
    shared: &Shared,
    task: impl Future<Output = ()> + Send + 'static,
) -> tokio::task::JoinHandle<()> {
    let task = tokio::spawn(task);
    let mut detached = crate::util::lock(&shared.detached);
    detached.retain(|task| !task.is_finished());
    detached.push(task.abort_handle());
    task
}

pub(super) fn resume(shared: &Arc<Shared>) {
    detach(shared, rearm(shared.clone()));
}

const FIRST_RETRY: Duration = Duration::from_secs(1);
pub(super) const LAST_RETRY: Duration = Duration::from_secs(300);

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
        match rearm_thread(shared, &agent.root, &agent.thread).await {
            Ok(()) => {
                crate::util::lock(armed).insert(agent.id.clone());
            }
            Err(error) => waiting.push(format!("{}: {error}", agent.name)),
        }
    }
    let bound = {
        let db = shared.store.db();
        let limited = crate::thread_sets::all_brought(&db)?.into_keys();
        let bound = crate::thread_sets::all(&db)?.into_keys();
        bound.chain(limited).collect::<HashSet<_>>()
    };
    for (thread, root) in shared.host.leaving().await? {
        let agent = crate::agents::of_thread(&shared.store.db(), &shared.home, &thread)?;
        let skipped = agent.is_some() || !bound.contains(&thread);
        if skipped || crate::util::lock(armed).contains(&thread) {
            continue;
        }
        match rearm_thread(shared, &root, &thread).await {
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
        let failed = unfinished_moves::handoff_of(&shared.store.db(), thread.id())?;
        let tries = if failed.as_deref() == Some(handoff.handoff_id()) {
            Tries::Once
        } else {
            Tries::UntilArrived
        };
        once_departed(shared.clone(), thread, handoff, true, tries);
    }
    Ok(())
}

pub(super) async fn keep_carried(shared: Arc<Shared>) {
    let waits = "the agents or capability sets of threads that moved away wait";
    freed::follow_departed(&shared.host.client, waits, |departed| {
        carry_new(&shared, departed)
    })
    .await;
}

async fn carry_new(shared: &Arc<Shared>, departed: freed::Departed) -> Result<(), String> {
    let mut new = Vec::new();
    {
        let db = shared.store.db();
        let failed = unfinished_moves::all(&db)?;
        let bound = crate::thread_sets::all(&db)?;
        let limited = crate::thread_sets::all_brought(&db)?;
        for (thread, handoff) in departed {
            let failed = failed.get(&thread);
            let failed = failed.is_some_and(|(failed, _)| failed == handoff.handoff_id());
            let brings = bound.contains_key(&thread)
                || limited.contains_key(&thread)
                || crate::agents::of_thread(&db, &shared.home, &thread)?.is_some();
            if brings && !failed {
                new.push(thread);
            }
        }
    }
    if new.is_empty() {
        return Ok(());
    }
    let roots = shared.host.leaving().await?;
    for thread in new {
        if let Some(root) = roots.get(&thread) {
            rearm_thread(shared, root, &thread).await?;
        }
    }
    Ok(())
}

pub(super) async fn finish(shared: &Arc<Shared>, thread: &str) -> Result<(), String> {
    let roots = shared.host.leaving().await?;
    let root = roots.get(thread);
    let root = root.ok_or("This thread is not on another agent host any more.")?;
    rearm_thread(shared, root, thread).await
}

pub(super) async fn unfinished(shared: &Shared) -> Result<Vec<UnfinishedMove>, String> {
    let failed = unfinished_moves::all(&shared.store.db())?;
    if failed.is_empty() {
        return Ok(Vec::new());
    }
    let mut departed = freed::departed_in(&*shared.host.client.shell().await?);
    let mut limited = HashSet::new();
    for thread in failed.keys() {
        if sets::carried(shared, thread)?.is_some() {
            limited.insert(thread.clone());
        }
    }
    let (db, retrying) = (
        shared.store.db(),
        crate::util::lock(&shared.agents.retrying).clone(),
    );
    let mut unfinished = Vec::new();
    for (thread, (failed, reason)) in failed {
        let Some(Handoff::Departed {
            handoff_id,
            environment_id,
            label,
            thread_id,
        }) = departed.remove(&thread)
        else {
            continue;
        };
        if handoff_id != failed {
            continue;
        }
        let agent = crate::agents::of_thread(&db, &shared.home, &thread)?;
        unfinished.push(UnfinishedMove {
            environment: environment_id,
            label,
            arrived_as: thread_id,
            agent: agent.map(|agent| agent.title),
            limited: limited.contains(&thread),
            reason,
            trying: retrying.contains(&thread),
            thread,
        });
    }
    Ok(unfinished)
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
                return match note_failed(shared, thread, handoff, &error).await {
                    Ok(()) => Err(error),
                    Err(kept) => Err(format!("{error}; {kept}")),
                };
            }
            Err(Failure::Passing(error)) => {
                if tries == Tries::Once {
                    tries = Tries::UntilArrived;
                    let forgotten = unfinished_moves::forget(&shared.store.db(), thread.id());
                    if let Err(kept) = forgotten {
                        eprintln!("meta: thread {} keeps its failed move: {kept}", thread.id());
                    }
                    agents::announce(shared);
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
        if superseded(thread.snapshot().handoff.as_ref(), handoff) {
            return Ok(());
        }
        wait = (wait * 2).min(LAST_RETRY);
    }
    retry_until_resumed(&mut stopping, agents::RETRY, || {
        moved_away(shared, thread, handoff)
    })
    .await;
    Ok(())
}

fn superseded(current: Option<&Handoff>, handoff: &Handoff) -> bool {
    !matches!(current, Some(Handoff::Departed { handoff_id, .. })
        if handoff_id == handoff.handoff_id())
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
    if tools.is_some() && !other.holds_limits().await.map_err(answered)? {
        let why = no_limits(&linked.name);
        return Err(Failure::Lasting(format!("{why}, then try again.")));
    }
    let delivered = match (agent, tools) {
        (Some((id, agent)), set) => {
            let sent = Sent {
                handoff: handoff.handoff_id().to_owned(),
                routines: agent.routines.clone(),
                thread: thread.id().to_owned(),
                environment: handoff.environment_id().to_owned(),
                departed_as: departed_as.to_owned(),
                ..Default::default()
            };
            let earlier = crate::agents::note_sent(&shared.store.db(), &id, sent)
                .map_err(Failure::Lasting)?;
            let agent = AgentCarry {
                handoff: handoff.handoff_id().to_owned(),
                set,
                ..agent
            };
            let adopted = other.adopt_agent(departed_as, agent).await;
            return adopted.map_err(|error| match answered(error) {
                Failure::Lasting(refused) => {
                    let db = shared.store.db();
                    let kept = crate::agents::set_mark(&db, &id, Mark::Sent, earlier.as_deref());
                    Failure::Lasting(match kept {
                        Ok(()) => refused,
                        Err(kept) => format!("{refused}; {kept}"),
                    })
                }
                passing => passing,
            });
        }
        (None, Some(tools)) => other.carry_tools(departed_as, tools).await,
        (None, None) => Ok(()),
    };
    delivered.map_err(answered)
}

pub(super) async fn adopted(shared: &Shared, sent: &Sent) -> Result<bool, String> {
    let linked = hosts::linked_environment(&shared.store.db(), &sent.environment)?
        .ok_or("The host the thread moved to is not linked here.")?;
    let other = remote::Host::connect_to(&linked.address, &linked.token, &shared.name).await?;
    other.agent_adopted(&sent.departed_as, &sent.handoff).await
}

pub(super) async fn pack_agent(
    shared: &Shared,
    thread: &Thread,
) -> Result<Option<(String, AgentCarry)>, String> {
    let _serial = shared.agents.serial.lock().await;
    let agent = crate::agents::of_thread(&shared.store.db(), &shared.home, thread.id())?;
    match agent {
        Some(agent) => {
            let id = agent.id.clone();
            let mut routines = thread.routine_tasks().await?;
            let mut paused = Vec::new();
            if !thread.exists().await? {
                let list = shared.host.scheduled_tasks().await?;
                let seen = crate::agents::seen(&shared.store.db(), &agent.id)?;
                let left = agents::left_behind(shared, &agent, thread.id(), &list, &seen)?;
                let stopped = left.iter().enumerate().filter(|(_, (_, paused))| *paused);
                paused = stopped.map(|(index, _)| index).collect();
                routines = left.into_iter().map(|(routine, _)| routine).collect();
            }
            let carry = agents::blocking(move || crate::agents::pack(&agent, routines)).await?;
            Ok(Some((id, AgentCarry { paused, ..carry })))
        }
        None => Ok(None),
    }
}

async fn note_failed(
    shared: &Shared,
    thread: &Thread,
    handoff: &Handoff,
    reason: &str,
) -> Result<(), String> {
    let _serial = shared.agents.serial.lock().await;
    unfinished_moves::note(
        &shared.store.db(),
        thread.id(),
        handoff.handoff_id(),
        reason,
    )
}

fn no_limits(host: &str) -> String {
    format!(
        "{host} uses no capability sets, so the limits of this thread would not hold there. \
         Connect {host} under Agent hosts in Liquid's Settings, so that it follows your Workspace"
    )
}

pub(super) async fn may_move(
    shared: &Shared,
    thread: &Thread,
    environment: &str,
) -> Result<(), String> {
    let agent = pack_agent(shared, thread).await?;
    let limited = sets::limits(shared)?;
    let calls = shared.device_calls_of(thread.id()).await;
    if agent.is_none() && !limited && calls.is_ok_and(|calls| calls.stay_here()) {
        return Ok(());
    }
    let linked = hosts::linked_environment(&shared.store.db(), environment)?.ok_or_else(|| {
        "This host is not linked to the other one, so the version of Meta-Harness there could \
         not be read. Link the other host here, then move the thread again."
            .to_owned()
    })?;
    let name = &linked.name;
    let there = remote::Host::connect_to(&linked.address, &linked.token, &shared.name).await;
    let there = there.map_err(|error| match remote::older_side(&error) {
        Some(remote::OlderSide::Client) => format!(
            "{name} has a newer Meta-Harness. Update Meta-Harness on this host, then move the \
             thread again."
        ),
        Some(remote::OlderSide::Host) => format!(
            "{name} has an older Meta-Harness. Update Meta-Harness on {name}, then move the \
             thread again."
        ),
        None => format!(
            "Meta-Harness on {name} did not answer. Check that it runs and is still linked, then \
             move the thread again. {error}"
        ),
    })?;
    if limited && !there.holds_limits().await? {
        return Err(format!("{}, then move the thread again.", no_limits(name)));
    }
    Ok(())
}

async fn retry_move(shared: &Shared, thread: &str) {
    let _serial = shared.agents.serial.lock().await;
    crate::util::lock(&shared.agents.retrying).insert(thread.to_owned());
}

async fn moved_away(shared: &Shared, thread: &Thread, handoff: &Handoff) -> Result<(), String> {
    let _serial = shared.agents.serial.lock().await;
    if superseded(thread.snapshot().handoff.as_ref(), handoff) {
        return Ok(());
    }
    let agent = crate::agents::of_thread(&shared.store.db(), &shared.home, thread.id())?;
    let Some(agent) = agent else {
        return sets::forget(shared, thread.id());
    };
    let sent = crate::agents::sent(&shared.store.db(), &agent.id)?
        .filter(|sent| sent.handoff == handoff.handoff_id())
        .unwrap_or_default();
    thread.remove_sent_routines(&sent.routines).await?;
    agents::left(shared, &agent)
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
    fn a_move_retires_its_agent_only_while_the_thread_is_still_departed_by_it() {
        let mine = handoff("pending", "mine");
        assert!(!superseded(Some(&handoff("departed", "mine")), &mine));
        for current in [
            handoff("departed", "later"),
            handoff("pending", "later"),
            handoff("failed", "mine"),
        ] {
            assert!(superseded(Some(&current), &mine), "{current:?}");
        }
        assert!(superseded(None, &mine));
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
