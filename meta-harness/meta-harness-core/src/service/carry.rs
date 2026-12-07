use std::path::Path;
use std::sync::Arc;

use super::{Shared, agents};
use crate::handoff::Handoff;
use crate::hosts;
use crate::remote;
use crate::thread::Thread;

pub(super) fn once_departed(
    shared: Arc<Shared>,
    thread: Thread,
    environment: String,
    handoff_id: String,
) {
    let task = tokio::spawn({
        let shared = shared.clone();
        async move {
            if let Err(error) = depart(&shared, &thread, &environment, &handoff_id).await {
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

pub(crate) fn resumable(handoff: &Handoff) -> Option<(String, String)> {
    match handoff {
        Handoff::Pending {
            handoff_id,
            environment_id,
            ..
        }
        | Handoff::Departing {
            handoff_id,
            environment_id,
            ..
        }
        | Handoff::Departed {
            handoff_id,
            environment_id,
            ..
        } => Some((handoff_id.clone(), environment_id.clone())),
        Handoff::Failed { .. } => None,
    }
}

async fn rearm(shared: Arc<Shared>) {
    let listed = match crate::agents::list(&shared.store.db(), &shared.home) {
        Ok(listed) => listed,
        Err(error) => return eprintln!("meta: the moves of the agents are not resumed: {error}"),
    };
    for agent in listed {
        let opened = match shared.host.project(Path::new(&agent.root)).await {
            Ok(project) => project.open(&agent.thread).await,
            Err(error) => Err(error),
        };
        let thread = match opened {
            Ok(thread) => thread,
            Err(error) => {
                eprintln!("meta: the agent {} is not resumed: {error}", agent.name);
                continue;
            }
        };
        let resume = thread.snapshot().handoff.as_ref().and_then(resumable);
        if let Some((handoff_id, environment_id)) = resume {
            once_departed(shared.clone(), thread, environment_id, handoff_id);
        }
    }
}

pub(crate) enum Settled {
    Departed(String),
    Failed,
    Over,
}

fn settled(handoff: Option<&Handoff>, handoff_id: &str, seen: &mut bool) -> Option<Settled> {
    match handoff {
        Some(handoff) if handoff.handoff_id() == handoff_id => match handoff {
            Handoff::Departed { thread_id, .. } => Some(Settled::Departed(thread_id.clone())),
            Handoff::Failed { .. } => Some(Settled::Failed),
            Handoff::Pending { .. } | Handoff::Departing { .. } => {
                *seen = true;
                None
            }
        },
        Some(_) | None if *seen => Some(Settled::Over),
        Some(_) | None => None,
    }
}

async fn depart(
    shared: &Arc<Shared>,
    thread: &Thread,
    environment: &str,
    handoff_id: &str,
) -> Result<(), String> {
    match settle(thread, handoff_id).await? {
        Settled::Departed(departed_as) => carry(shared, thread, environment, &departed_as).await,
        Settled::Failed | Settled::Over => Ok(()),
    }
}

pub(crate) async fn settle(thread: &Thread, handoff_id: &str) -> Result<Settled, String> {
    let mut seen = false;
    loop {
        let (snapshot, mut events) = thread.subscribe();
        let mut current = snapshot.handoff;
        loop {
            if let Some(outcome) = settled(current.as_ref(), handoff_id, &mut seen) {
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

async fn carry(
    shared: &Arc<Shared>,
    thread: &Thread,
    environment: &str,
    departed_as: &str,
) -> Result<(), String> {
    let Some(carried) = agents::carry(shared, thread).await? else {
        return Ok(());
    };
    let linked = hosts::linked_environment(&shared.store.db(), environment)?
        .ok_or("The host the thread moved to is not linked here.")?;
    let other = remote::Host::connect_to(&linked.address, &linked.token, &shared.name).await?;
    other.adopt_agent(departed_as, carried).await?;
    agents::moved_away(shared, thread).await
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

    #[test]
    fn another_moves_outcome_is_ignored_while_this_move_is_pending() {
        let mut seen = false;
        assert!(settled(Some(&departed("other", "t")), "mine", &mut seen).is_none());
        assert!(settled(None, "mine", &mut seen).is_none());
        assert!(!seen);
        assert!(settled(Some(&pending("mine")), "mine", &mut seen).is_none());
        assert!(seen);
    }

    #[test]
    fn this_move_departed_names_the_thread_it_departed_as() {
        let mut seen = true;
        let outcome = settled(
            Some(&departed("mine", "thread:import:1")),
            "mine",
            &mut seen,
        );
        assert!(matches!(outcome, Some(Settled::Departed(thread)) if thread == "thread:import:1"));
    }

    #[test]
    fn a_failed_move_ends_its_watch_without_a_carry() {
        let failed = Handoff::Failed {
            handoff_id: "mine".to_owned(),
            environment_id: "env-b".to_owned(),
            label: "B".to_owned(),
            last_error: "refused".to_owned(),
        };
        let mut seen = false;
        assert!(matches!(
            settled(Some(&failed), "mine", &mut seen),
            Some(Settled::Failed)
        ));
    }

    #[test]
    fn a_later_or_cancelled_move_supersedes_this_watch() {
        let mut seen = true;
        assert!(matches!(
            settled(Some(&pending("retry")), "mine", &mut seen),
            Some(Settled::Over)
        ));
        assert!(matches!(
            settled(None, "mine", &mut seen),
            Some(Settled::Over)
        ));
    }

    #[test]
    fn a_restart_resumes_a_move_that_is_pending_or_departed_but_not_a_failed_one() {
        let expected = Some(("mine".to_owned(), "env-b".to_owned()));
        assert_eq!(resumable(&pending("mine")), expected);
        assert_eq!(resumable(&departed("mine", "thread:import:1")), expected);
        let failed = Handoff::Failed {
            handoff_id: "mine".to_owned(),
            environment_id: "env-b".to_owned(),
            label: "B".to_owned(),
            last_error: "refused".to_owned(),
        };
        assert_eq!(resumable(&failed), None);
    }
}
