use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt as _;
use serde::Deserialize as _;
use serde_json::Value;
use tokio::sync::watch;
use tokio::time::{sleep, timeout};

use super::Shared;
use super::carry::LAST_RETRY;
use crate::handoff::Handoff;
use crate::{hosts, remote, util::TIMEOUT};

const FIRST_RETRY: Duration = Duration::from_secs(1);
const AT_ONCE: usize = 8;

type Departed = HashMap<String, Handoff>;

fn departed_in(shell: &Value) -> Departed {
    let threads = crate::host::each(&shell["snapshot"]["threads"]);
    let departed = threads.filter_map(|thread| {
        let handoff = Handoff::deserialize(&thread["handoff"]).ok()?;
        let departed = matches!(handoff, Handoff::Departed { .. });
        departed.then_some((thread["id"].as_str()?.to_owned(), handoff))
    });
    departed.collect()
}

pub(super) async fn keep_told(shared: Arc<Shared>) {
    let (found, departed) = watch::channel(Departed::new());
    let following = shared.host.client.follow_shell(|shell| {
        let now = departed_in(shell);
        found.send_if_modified(|known| {
            let changed = *known != now;
            *known = now;
            changed
        });
    });
    tokio::select! {
        () = following => {}
        () = until_told(departed, |departed| tell(&shared, departed)) => {}
    }
}

async fn until_told<F, Fut>(mut departed: watch::Receiver<Departed>, mut tell: F)
where
    F: FnMut(Departed) -> Fut,
    Fut: Future<Output = Result<(), String>>,
{
    let (mut wait, mut said) = (FIRST_RETRY, None);
    loop {
        let now = departed.borrow_and_update().clone();
        let waiting = tell(now).await.err();
        if waiting != said
            && let Some(error) = &waiting
        {
            eprintln!("meta: threads that moved away have no Workspace there yet: {error}");
        }
        let retries = waiting.is_some();
        said = waiting;
        tokio::select! {
            changed = departed.changed() => match changed {
                Ok(()) => wait = FIRST_RETRY,
                Err(_) => return,
            },
            () = sleep(wait), if retries => wait = (wait * 2).min(LAST_RETRY),
        }
    }
}

async fn tell(shared: &Shared, departed: Departed) -> Result<(), String> {
    let handoffs = departed.iter();
    let handoffs = handoffs.map(|(thread, by)| (thread.clone(), by.handoff_id().to_owned()));
    let untold = shared.device_threads.untold(&handoffs.collect())?;
    let telling = untold.into_iter().map(async |thread| {
        let told = timeout(TIMEOUT, free_there(shared, &thread, &departed[&thread])).await;
        let told = told.unwrap_or_else(|_| Err("the other host did not answer in time".to_owned()));
        told.err().map(|error| format!("{thread}: {error}"))
    });
    let waiting = futures_util::stream::iter(telling).buffer_unordered(AT_ONCE);
    let mut waiting: Vec<_> = waiting.filter_map(std::future::ready).collect().await;
    waiting.sort();
    if waiting.is_empty() {
        Ok(())
    } else {
        Err(waiting.join("; "))
    }
}

async fn free_there(shared: &Shared, thread: &str, handoff: &Handoff) -> Result<(), String> {
    let Handoff::Departed { thread_id, .. } = handoff else {
        return Ok(());
    };
    if !shared.device_calls_of(thread).await?.stay_here() {
        return Err("it is not known to be free here".to_owned());
    }
    let linked = hosts::linked_environment(&shared.store.db(), handoff.environment_id())?
        .ok_or("the host it moved to is not linked here")?;
    let other = remote::Host::connect_to(&linked.address, &linked.token, &shared.name).await?;
    other.free_device_calls(thread_id).await?;
    shared.device_threads.told(thread, handoff.handoff_id())
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use serde_json::json;
    use tokio::time::Instant;

    use super::*;

    fn moved(state: &str) -> Departed {
        let handoff = json!({"state": state, "handoffId": "move", "environmentId": "env-b",
            "label": "B", "threadId": "thread:import:1", "lastError": "refused"});
        departed_in(&json!({"snapshot": {"threads": [
            {"id": "stays", "handoff": null}, {"id": "moved", "handoff": handoff}]}}))
    }

    #[tokio::test(start_paused = true)]
    async fn a_move_is_told_again_after_every_error_until_it_was_heard() {
        assert!(moved("departing").is_empty());
        let (found, departed) = watch::channel(moved("departed"));
        let (started, tries) = (Instant::now(), RefCell::new(Vec::new()));
        let telling = until_told(departed, |departed: Departed| {
            let mut tries = tries.borrow_mut();
            tries.push((started.elapsed().as_secs(), departed.len()));
            std::future::ready(if tries.len() < 12 || departed.is_empty() {
                Err("Meta-Harness speaks API version 53.".to_owned())
            } else {
                Ok(())
            })
        });
        let changing = async {
            sleep(Duration::from_secs(3600)).await;
            found.send_replace(Departed::new());
            sleep(Duration::from_secs(1)).await;
            drop(found);
        };
        tokio::join!(telling, changing);
        let tries = tries.into_inner();
        let at: Vec<_> = tries.iter().map(|(at, _)| *at).collect();
        assert_eq!(
            at,
            [0, 1, 3, 7, 15, 31, 63, 127, 255, 511, 811, 1111, 3600, 3601]
        );
        assert_eq!(tries[12].1, 0, "a change is looked at right away");
    }
}
