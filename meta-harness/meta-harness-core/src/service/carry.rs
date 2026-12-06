use std::sync::Arc;

use super::{Shared, agents};
use crate::handoff::Handoff;
use crate::hosts;
use crate::remote;
use crate::thread::Thread;

/// Watches a thread that T3 is moving to `environment` and, once T3 reports it departed, copies
/// the thread's persistent agent (memory files and routines) to the host there over the host
/// link. The agent leaves this host only after that copy succeeded.
pub(super) fn once_departed(shared: Arc<Shared>, thread: Thread, environment: String) {
    let task = tokio::spawn({
        let shared = shared.clone();
        async move {
            if let Err(error) = depart(&shared, &thread, &environment).await {
                eprintln!(
                    "meta: the agent of thread {} did not move with it: {error}",
                    thread.id()
                );
            }
        }
    });
    crate::util::lock(&shared.detached).push(task.abort_handle());
}

async fn depart(shared: &Arc<Shared>, thread: &Thread, environment: &str) -> Result<(), String> {
    let (_, mut events) = thread.subscribe();
    let mut seen = false;
    loop {
        match thread.snapshot().handoff {
            Some(Handoff::Departed { thread_id, .. }) => {
                return carry(shared, thread, environment, &thread_id).await;
            }
            Some(Handoff::Failed { .. }) => return Ok(()),
            Some(_) => seen = true,
            None if seen => return Ok(()),
            None => {}
        }
        if events.recv().await.is_none() {
            return Ok(());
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
