use std::collections::HashSet;
use std::future::Future;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::watch;

use super::{Shared, agents};
use crate::handoff::Handoff;
use crate::hosts;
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
    let task = tokio::spawn({
        let shared = shared.clone();
        async move {
            let departed = depart(&shared, &thread, &handoff, started, tries).await;
            if tries == Tries::Once {
                agents::retried(&shared, thread.id());
            }
            if let Err(error) = departed {
                eprintln!(
                    "meta: the agent of thread {} did not move with it: {error}",
                    thread.id()
                );
            }
        }
    });
    let mut detached = crate::util::lock(&shared.detached);
    detached.retain(|task| !task.is_finished());
    detached.push(task.abort_handle());
}

pub(super) fn resume(shared: &Arc<Shared>) {
    let task = tokio::spawn(rearm(shared.clone()));
    let mut detached = crate::util::lock(&shared.detached);
    detached.retain(|task| !task.is_finished());
    detached.push(task.abort_handle());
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
    if waiting.is_empty() {
        Ok(())
    } else {
        Err(waiting.join("; "))
    }
}

async fn rearm_agent(shared: &Arc<Shared>, agent: &crate::agents::Agent) -> Result<(), String> {
    let project = shared.host.project(Path::new(&agent.root)).await?;
    let thread = project.open(&agent.thread).await?;
    let resume = thread
        .snapshot()
        .handoff
        .filter(|handoff| moving(Some(handoff), None).is_some());
    if let Some(handoff) = resume {
        let failed = crate::agents::move_failed(&shared.store.db(), &agent.id)?;
        let tries = if failed.as_deref() == Some(handoff.handoff_id()) {
            agents::retry_move(shared, &agent.thread).await;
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
            Err(error) => eprintln!("meta: the moves of the agents wait to be resumed: {error}"),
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
                return match agents::stay(shared, thread, handoff.handoff_id()).await {
                    Ok(()) => Err(error),
                    Err(kept) => Err(format!("{error}; {kept}")),
                };
            }
            Err(Failure::Passing(error)) => {
                if tries == Tries::Once {
                    tries = Tries::UntilArrived;
                    if let Err(kept) = agents::answer_lost(shared, thread).await {
                        eprintln!(
                            "meta: the agent of thread {} keeps its failed move: {kept}",
                            thread.id()
                        );
                    }
                }
                eprintln!(
                    "meta: the agent of thread {} waits to move: {error}",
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
    retry_until_resumed(&mut stopping, agents::RETRY, || {
        agents::moved_away(shared, thread)
    })
    .await;
    Ok(())
}

async fn deliver(
    shared: &Arc<Shared>,
    thread: &Thread,
    handoff: &Handoff,
    departed_as: &str,
    tries: Tries,
) -> Result<(), Failure> {
    let Some(mut carried) = agents::carry(shared, thread)
        .await
        .map_err(Failure::Lasting)?
    else {
        return Ok(());
    };
    carried.handoff = handoff.handoff_id().to_owned();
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
    other
        .adopt_agent(departed_as, carried)
        .await
        .map_err(answered)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pending(id: &str) -> Handoff {
        Handoff::Pending {
            handoff_id: id.to_owned(),
            environment_id: "env-b".to_owned(),
            label: "B".to_owned(),
            project_id: None,
            accepted_at: None,
        }
    }

    fn departed(id: &str, thread: &str) -> Handoff {
        Handoff::Departed {
            handoff_id: id.to_owned(),
            environment_id: "env-b".to_owned(),
            label: "B".to_owned(),
            thread_id: thread.to_owned(),
        }
    }

    fn failed() -> Handoff {
        Handoff::Failed {
            handoff_id: "mine".to_owned(),
            environment_id: "env-b".to_owned(),
            label: "B".to_owned(),
            last_error: "refused".to_owned(),
        }
    }

    #[test]
    fn another_moves_outcome_is_ignored_while_this_move_is_pending() {
        let mut seen = false;
        assert!(settled(Some(&departed("other", "t")), "mine", &mut seen, false).is_none());
        assert!(settled(None, "mine", &mut seen, false).is_none());
        assert!(!seen);
        assert!(settled(Some(&pending("mine")), "mine", &mut seen, false).is_none());
        assert!(seen);
    }

    #[test]
    fn this_move_departed_names_the_thread_it_departed_as() {
        let mut seen = true;
        let outcome = settled(
            Some(&departed("mine", "thread:import:1")),
            "mine",
            &mut seen,
            false,
        );
        assert!(matches!(outcome, Some(Settled::Departed(thread)) if thread == "thread:import:1"));
    }

    #[test]
    fn a_failed_move_ends_its_watch_without_a_carry() {
        let mut seen = false;
        assert!(matches!(
            settled(Some(&failed()), "mine", &mut seen, false),
            Some(Settled::Failed)
        ));
    }

    #[test]
    fn a_later_or_cancelled_move_supersedes_this_watch() {
        let mut seen = true;
        assert!(matches!(
            settled(Some(&pending("retry")), "mine", &mut seen, false),
            Some(Settled::Over)
        ));
        assert!(matches!(
            settled(None, "mine", &mut seen, false),
            Some(Settled::Over)
        ));
        assert!(matches!(
            settled(Some(&pending("retry")), "mine", &mut false, true),
            Some(Settled::Over)
        ));
    }

    #[test]
    fn an_agent_is_moving_while_its_move_is_pending_departing_or_departed_and_its_carry_not_failed()
    {
        let departing = Handoff::Departing {
            handoff_id: "mine".to_owned(),
            environment_id: "env-b".to_owned(),
            label: "B".to_owned(),
            project_id: None,
        };
        let departed = departed("mine", "thread:import:1");
        assert_eq!(moving(Some(&pending("mine")), None), Some("B"));
        assert_eq!(moving(Some(&departing), None), Some("B"));
        assert_eq!(moving(Some(&departed), None), Some("B"));
        assert_eq!(moving(Some(&departed), Some("other".to_owned())), Some("B"));
        assert_eq!(moving(Some(&departed), Some("mine".to_owned())), None);
        assert_eq!(moving(Some(&failed()), None), None);
        assert_eq!(
            moving(None, None),
            None,
            "a cancelled move leaves no handoff"
        );
    }
}
