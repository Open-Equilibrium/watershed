use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tokio::sync::watch;

use super::agents::Watchers;
use super::{Shared, agents, freed, sets};
use crate::CarriedTools;
use crate::agents::{AgentCarry, Mark, Sent};
use crate::handoff::Handoff;
use crate::hosts;
use crate::remote;
use crate::thread::{Thread, details};
use crate::thread_sets::Binding;
use crate::unfinished_moves::{self, Departed, State, UnfinishedMove};

#[derive(Clone, Copy, PartialEq)]
enum Tries {
    UntilArrived,
    Once,
}

impl Tries {
    fn after(state: State) -> Self {
        match state {
            State::Failed => Self::Once,
            State::Waits | State::Done => Self::UntilArrived,
        }
    }
}

pub(super) fn onward(shared: &Arc<Shared>, thread: &str) {
    let (own, thread) = (shared.clone(), thread.to_owned());
    detach(shared, async move {
        let mut stopping = own.stopping.clone();
        let goes_on = || std::future::ready(goes_on(&own, &thread));
        retry_until_resumed(&mut stopping, agents::RETRY, goes_on).await;
    });
}

fn goes_on(shared: &Arc<Shared>, thread: &str) -> Result<(), String> {
    let departed = {
        let db = shared.store.db();
        let Some(left) = unfinished_moves::noted(&db, thread)? else {
            return Ok(());
        };
        unfinished_moves::note(&db, &left.departed, State::Waits)?;
        left.departed
    };
    follow(shared, departed, Tries::UntilArrived, true);
    Ok(())
}

fn begins(agents: &Watchers, handoff: &str, again: bool) -> bool {
    let mut begins = false;
    agents.carrying.send_if_modified(|carrying| {
        if let Some(asked) = carrying.get_mut(handoff) {
            *asked |= again;
            return again;
        }
        carrying.insert(handoff.to_owned(), false);
        begins = true;
        false
    });
    begins
}

fn ends(agents: &Watchers, handoff: &str) -> bool {
    let mut again = false;
    agents.carrying.send_if_modified(|carrying| {
        again = carrying.get_mut(handoff).is_some_and(std::mem::take);
        if !again {
            carrying.remove(handoff);
        }
        false
    });
    !again
}

async fn asked_again(agents: &Watchers, handoff: &str) {
    let mut carrying = agents.carrying.subscribe();
    let asked = carrying.wait_for(|carrying| carrying.get(handoff) == Some(&true));
    let _ = asked.await.map(drop);
    agents.carrying.send_if_modified(|carrying| {
        carrying.insert(handoff.to_owned(), false);
        false
    });
}

fn follow(shared: &Arc<Shared>, departed: Departed, tries: Tries, again: bool) {
    if !begins(&shared.agents, &departed.handoff, again) {
        return;
    }
    let own = shared.clone();
    detach(shared, async move {
        if tries == Tries::Once {
            retry_move(&own, &departed.thread).await;
            agents::announce(&own);
        }
        loop {
            if let Err(error) = carry(&own, &departed, tries).await {
                eprintln!(
                    "meta: the agent or capability set of thread {} did not move with it: {error}",
                    departed.thread
                );
            }
            if ends(&own.agents, &departed.handoff) {
                break;
            }
        }
        crate::util::lock(&own.agents.retrying).remove(&departed.thread);
        agents::announce(&own);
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

const FIRST_RETRY: Duration = Duration::from_secs(1);
pub(super) const LAST_RETRY: Duration = Duration::from_secs(300);

pub(super) async fn keep_unfinished(shared: Arc<Shared>) {
    let (mut stopping, mut restarted) = (shared.stopping.clone(), true);
    loop {
        let resume = || resume(&shared, restarted);
        retry_until_resumed(&mut stopping, agents::RETRY, resume).await;
        restarted = false;
        tokio::select! {
            () = shared.agents.left_behind.notified() => {}
            _ = stopping.wait_for(|stop| *stop) => return,
        }
    }
}

async fn resume(shared: &Arc<Shared>, restarted: bool) -> Result<(), String> {
    let mut left = unfinished_moves::all(&shared.store.db())?;
    left.retain(|left| restarted || left.state == State::Waits);
    let mut going = Vec::new();
    for left in left {
        let thread = &left.departed.thread;
        let agent = crate::agents::of_thread(&shared.store.db(), &shared.home, thread)?;
        if agent.is_none() || crate::host::thread_exists(&shared.host.client, thread).await? {
            going.push(left);
        }
    }
    for left in going {
        follow(shared, left.departed, Tries::after(left.state), false);
    }
    Ok(())
}

pub(super) async fn keep_carried(shared: Arc<Shared>) {
    let waits = "the agents or capability sets of threads that moved away wait";
    freed::follow_departed(&shared.host.client, waits, |departed| {
        std::future::ready(carry_new(&shared, departed))
    })
    .await;
}

pub(super) async fn look(shared: &Arc<Shared>) -> Result<(), String> {
    let shell = crate::host::fresh_shell(&shared.host.client).await?;
    carry_new(shared, freed::departed_in(&shell))
}

fn carry_new(shared: &Arc<Shared>, departed: freed::Departed) -> Result<(), String> {
    for departed in new_among(shared, departed)? {
        follow(shared, departed, Tries::UntilArrived, false);
    }
    Ok(())
}

fn new_among(shared: &Shared, departed: freed::Departed) -> Result<Vec<Departed>, String> {
    let uses_sets = sets::offered(shared)?.sets.is_some();
    let mut db = shared.store.db();
    let tx = db.transaction().map_err(crate::store::failed)?;
    let earlier = unfinished_moves::first_look(&tx)?;
    let mut new = Vec::new();
    let departed = departed.into_iter();
    for departed in departed.filter_map(|(thread, handoff)| Departed::of(&thread, handoff)) {
        let thread = &departed.thread;
        let noted = unfinished_moves::noted(&tx, thread)?.map(|left| left.state);
        let recorded = crate::thread_sets::earlier(&tx, thread)?.is_some()
            || crate::agents::of_thread(&tx, &shared.home, thread)?.is_some();
        let brings = recorded || uses_sets && noted.is_none() && !earlier;
        match noted {
            Some(State::Waits | State::Failed) => {}
            _ if brings => {
                if !recorded {
                    crate::thread_sets::inherit(&tx, thread, &Binding::default())?;
                }
                unfinished_moves::note(&tx, &departed, State::Waits)?;
                new.push(departed);
            }
            Some(State::Done) => {}
            None => unfinished_moves::note(&tx, &departed, State::Done)?,
        }
    }
    tx.commit().map_err(crate::store::failed)?;
    Ok(new)
}

pub(super) fn leave_behind(shared: &Shared, thread: &str) -> Result<(), String> {
    let unfinished = unfinished_moves::unfinished(&shared.store.db(), thread)?;
    if unfinished.is_none() || sets::carried(shared, thread)?.is_none() {
        return sets::forget(shared, thread);
    }
    unfinished_moves::tell(&shared.store.db(), thread, State::Waits, "")?;
    shared.agents.left_behind.notify_one();
    Ok(())
}

pub(super) fn finish(shared: &Arc<Shared>, thread: &str) -> Result<(), String> {
    let noted = unfinished_moves::noted(&shared.store.db(), thread)?;
    let left = noted.ok_or("This thread is not on another agent host.")?;
    if left.state != State::Done {
        follow(shared, left.departed, Tries::after(left.state), true);
    }
    Ok(())
}

pub(super) fn unfinished(shared: &Shared) -> Result<Vec<UnfinishedMove>, String> {
    let mut left = unfinished_moves::all(&shared.store.db())?;
    left.retain(|left| !left.reason.is_empty());
    let mut unfinished = Vec::new();
    for left in left {
        let Departed {
            thread,
            environment,
            label,
            arrived_as,
            ..
        } = left.departed;
        let agent = crate::agents::of_thread(&shared.store.db(), &shared.home, &thread)?;
        let limited = sets::carried(shared, &thread)?.is_some();
        if agent.is_none() && !limited {
            continue;
        }
        let retries = crate::util::lock(&shared.agents.retrying).contains(&thread);
        unfinished.push(UnfinishedMove {
            thread,
            environment,
            label,
            arrived_as,
            agent: agent.map(|agent| agent.title),
            limited,
            reason: left.reason,
            trying: left.state == State::Waits || retries,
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

async fn carry(shared: &Arc<Shared>, departed: &Departed, mut tries: Tries) -> Result<(), String> {
    let mut stopping = shared.stopping.clone();
    let mut wait = FIRST_RETRY;
    loop {
        match deliver(shared, departed, tries).await {
            Ok(delivered) => {
                let left = AtomicBool::new(true);
                retry_until_resumed(&mut stopping, agents::RETRY, || async {
                    let gone = moved_away(shared, departed, &delivered).await?;
                    left.store(gone, Ordering::SeqCst);
                    Ok(())
                })
                .await;
                if left.load(Ordering::SeqCst) {
                    return Ok(());
                }
                continue;
            }
            Err(Failure::Lasting(error)) => {
                return match tell(shared, departed, State::Failed, &error).await {
                    Ok(()) => Err(error),
                    Err(kept) => Err(format!("{error}; {kept}")),
                };
            }
            Err(Failure::Passing(error)) => {
                tries = Tries::UntilArrived;
                let told = tell(shared, departed, State::Waits, &error).await;
                agents::announce(shared);
                eprintln!(
                    "meta: the agent or capability set of thread {} waits to move: {error}{}",
                    departed.thread,
                    told.err().map(|why| format!("; {why}")).unwrap_or_default()
                );
            }
        }
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            () = asked_again(&shared.agents, &departed.handoff) => {}
            _ = stopping.wait_for(|stop| *stop) => return Ok(()),
        }
        wait = (wait * 2).min(LAST_RETRY);
    }
}

#[derive(Default, PartialEq)]
struct Delivered {
    agent: Option<String>,
    tools: Option<CarriedTools>,
}

async fn deliver(
    shared: &Arc<Shared>,
    departed: &Departed,
    tries: Tries,
) -> Result<Delivered, Failure> {
    let thread = &departed.thread;
    let agent = pack_agent(shared, thread).await.map_err(Failure::Lasting)?;
    let tools = sets::carried(shared, thread).map_err(Failure::Lasting)?;
    let delivered = Delivered {
        agent: agent.as_ref().map(|(id, _)| id.clone()),
        tools: tools.clone(),
    };
    if delivered == Delivered::default() {
        return Ok(delivered);
    }
    let linked = hosts::linked_environment(&shared.store.db(), &departed.environment)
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
    let sent = match (agent, tools) {
        (Some((id, agent)), set) => {
            let sent = Sent {
                handoff: departed.handoff.clone(),
                routines: agent.routines.clone(),
                thread: thread.clone(),
                environment: departed.environment.clone(),
                departed_as: departed.arrived_as.clone(),
                ..Default::default()
            };
            let earlier = crate::agents::note_sent(&shared.store.db(), &id, sent)
                .map_err(Failure::Lasting)?;
            let agent = AgentCarry {
                handoff: departed.handoff.clone(),
                set,
                ..agent
            };
            let adopted = other.adopt_agent(&departed.arrived_as, agent).await;
            adopted.map_err(|error| match answered(error) {
                Failure::Lasting(refused) => {
                    let db = shared.store.db();
                    let kept = crate::agents::set_mark(&db, &id, Mark::Sent, earlier.as_deref());
                    Failure::Lasting(match kept {
                        Ok(()) => refused,
                        Err(kept) => format!("{refused}; {kept}"),
                    })
                }
                passing => passing,
            })
        }
        (None, Some(tools)) => {
            let carried = other.carry_tools(&departed.arrived_as, tools).await;
            carried.map_err(answered)
        }
        (None, None) => Ok(()),
    };
    sent.map(|()| delivered)
}

pub(super) async fn adopted(shared: &Shared, sent: &Sent) -> Result<bool, String> {
    let linked = hosts::linked_environment(&shared.store.db(), &sent.environment)?
        .ok_or("The host the thread moved to is not linked here.")?;
    let other = remote::Host::connect_to(&linked.address, &linked.token, &shared.name).await?;
    other.agent_adopted(&sent.departed_as, &sent.handoff).await
}

pub(super) async fn pack_agent(
    shared: &Shared,
    thread: &str,
) -> Result<Option<(String, AgentCarry)>, String> {
    let _serial = shared.agents.serial.lock().await;
    let agent = crate::agents::of_thread(&shared.store.db(), &shared.home, thread)?;
    match agent {
        Some(agent) => {
            let id = agent.id.clone();
            let list = shared.host.scheduled_tasks().await?;
            let mut routines = agents::bound(&list, thread);
            let mut paused = Vec::new();
            if !crate::host::thread_exists(&shared.host.client, thread).await? {
                let seen = crate::agents::seen(&shared.store.db(), &agent.id)?;
                let left = agents::left_behind(shared, &agent, thread, &list, &seen)?;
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

async fn tell(
    shared: &Shared,
    departed: &Departed,
    state: State,
    reason: &str,
) -> Result<(), String> {
    let _serial = shared.agents.serial.lock().await;
    unfinished_moves::tell(&shared.store.db(), &departed.thread, state, reason)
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
    let agent = pack_agent(shared, thread.id()).await?;
    let limited = sets::carried(shared, thread.id())?.is_some();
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

async fn moved_away(
    shared: &Shared,
    departed: &Departed,
    delivered: &Delivered,
) -> Result<bool, String> {
    let _serial = shared.agents.serial.lock().await;
    let thread = &departed.thread;
    let agent = crate::agents::of_thread(&shared.store.db(), &shared.home, thread)?;
    let here = Delivered {
        agent: agent.as_ref().map(|agent| agent.id.clone()),
        tools: sets::carried(shared, thread)?,
    };
    if here != *delivered {
        return Ok(false);
    }
    let Some(agent) = agent else {
        return sets::forget(shared, thread).map(|()| true);
    };
    let sent = crate::agents::sent(&shared.store.db(), &agent.id)?
        .filter(|sent| sent.handoff == departed.handoff)
        .unwrap_or_default();
    details::remove_sent(&shared.host.client, thread, &sent.routines).await?;
    agents::left(shared, &agent).map(|()| true)
}

#[cfg(test)]
mod tests {
    use futures_util::FutureExt;

    use super::*;

    fn handoff(state: &str, id: &str) -> Handoff {
        serde_json::from_value(serde_json::json!({"state": state, "handoffId": id,
            "environmentId": "env-b", "label": "B", "threadId": "thread:import:1",
            "lastError": "refused"}))
        .unwrap()
    }

    #[tokio::test]
    async fn a_carry_is_asked_once_more_by_each_request_while_it_runs() {
        let agents = Watchers::default();
        assert!(begins(&agents, "mine", true));
        let mut asked = std::pin::pin!(asked_again(&agents, "mine"));
        assert!(asked.as_mut().now_or_never().is_none());
        assert!(!begins(&agents, "mine", false));
        assert!(asked.as_mut().now_or_never().is_none());
        assert!(!begins(&agents, "mine", true));
        asked.await;
        assert!(!begins(&agents, "mine", true));
        assert!(!ends(&agents, "mine"), "asked since its last try");
        assert!(ends(&agents, "mine"));
        assert!(begins(&agents, "mine", false));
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
