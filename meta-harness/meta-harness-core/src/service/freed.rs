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
use crate::t3::Client;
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
    follow_departed(&shared.host.client, |departed| tell(&shared, departed)).await;
}

async fn follow_departed<F, Fut>(client: &Client, tell: F)
where
    F: FnMut(Departed) -> Fut,
    Fut: Future<Output = Result<(), String>>,
{
    let (found, departed) = watch::channel(None);
    let following = client.follow_shell(|shell| {
        let now = departed_in(shell);
        found.send_if_modified(|known| {
            let changed = known.as_ref() != Some(&now);
            *known = Some(now);
            changed
        });
    });
    tokio::select! {
        () = following => {}
        () = until_told(departed, tell) => {}
    }
}

async fn until_told<F, Fut>(mut departed: watch::Receiver<Option<Departed>>, mut tell: F)
where
    F: FnMut(Departed) -> Fut,
    Fut: Future<Output = Result<(), String>>,
{
    let (mut wait, mut said) = (FIRST_RETRY, None);
    loop {
        let now = departed.wait_for(Option::is_some).await;
        let Some(now) = now.ok().and_then(|now| now.clone()) else {
            return;
        };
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

fn moves(departed: &Departed) -> HashMap<String, String> {
    let moves = departed.iter();
    let moves = moves.map(|(thread, by)| (thread.clone(), by.handoff_id().to_owned()));
    moves.collect()
}

async fn tell(shared: &Shared, departed: Departed) -> Result<(), String> {
    let untold = shared.device_threads.untold(&moves(&departed))?;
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

pub(super) async fn may_move(
    shared: &Shared,
    thread: &str,
    environment: &str,
) -> Result<(), String> {
    let calls = shared.device_calls_of(thread).await;
    if calls.is_ok_and(|calls| calls.stay_here()) {
        return Ok(());
    }
    let linked = hosts::linked_environment(&shared.store.db(), environment)?.ok_or(
        "This thread was not moved: this host is not linked to the other one, so the version of \
         Meta-Harness there could not be read. Link the other host here, then move the thread again.",
    )?;
    let there = remote::Host::connect_to(&linked.address, &linked.token, &shared.name).await;
    let Err(error) = there else {
        return Ok(());
    };
    let name = linked.name;
    Err(match remote::spoken_version(&error) {
        Some(version) if version > crate::api::API_VERSION => format!(
            "This thread was not moved: {name} has a newer Meta-Harness. Update Meta-Harness on \
             this host, then move the thread again."
        ),
        Some(_) => format!(
            "This thread was not moved: {name} has an older Meta-Harness. Update Meta-Harness on \
             {name}, then move the thread again."
        ),
        None => format!(
            "This thread was not moved: the version of Meta-Harness on {name} could not be read. \
             Update Meta-Harness on {name} and check that it runs, then move the thread again."
        ),
    })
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
    use crate::device_threads::DeviceThreads;
    use crate::t3::SHELL;
    use crate::tests::fake_t3::{Fake, chunk, ok};
    use crate::tests::{Dir, within};

    fn shell(state: &str) -> Value {
        let handoff = json!({"state": state, "handoffId": "move", "environmentId": "env-b",
            "label": "B", "threadId": "thread:import:1", "lastError": "refused"});
        json!({"snapshot": {"threads": [
            {"id": "stays", "handoff": null}, {"id": "moved", "handoff": handoff}]}})
    }

    fn moved(state: &str) -> Departed {
        departed_in(&shell(state))
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_move_that_was_told_is_not_told_again_after_a_restart() {
        let dir = Dir::new();
        let kept = || DeviceThreads::new(&dir, "/opt/mh/bin/meta".into());
        kept().told("moved", "move").unwrap();
        let mut listed = shell("departed");
        listed["kind"] = json!("snapshot");
        listed["snapshot"]["projects"] = json!([]);
        let fake = Fake::start(move |tag, _, id| match tag {
            SHELL => vec![chunk(id, vec![listed.clone()])],
            _ => vec![ok(id, json!({}))],
        })
        .await;
        let client = fake.client().await;
        let (threads, looked) = (kept(), watch::channel(None).0);
        let telling = follow_departed(&client, |departed| {
            let untold = threads.untold(&moves(&departed)).unwrap();
            if departed.contains_key("moved") {
                looked.send_replace(Some(untold));
            }
            std::future::ready(Ok(()))
        });
        let mut news = looked.subscribe();
        tokio::select! {
            () = telling => panic!("the thread list ended"),
            untold = within("the threads", news.wait_for(Option::is_some)) => {
                assert!(untold.unwrap().as_ref().unwrap().is_empty(), "it is told again");
            }
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_move_is_told_again_after_every_error_until_it_was_heard() {
        assert!(moved("departing").is_empty());
        let (found, departed) = watch::channel(Some(moved("departed")));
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
            found.send_replace(Some(Departed::new()));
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
