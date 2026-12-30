use std::sync::Arc;
use std::time::Duration;

use super::{Shared, adoption, agents, carry};
use crate::agents::{
    self as records, Agent, Elsewhere, ElsewhereStanding, GivenUpState, Mark, Sent,
};
use crate::arrival::transfer;
use crate::{hosts, remote};

const EVERY: Duration = Duration::from_secs(60);
const NOT_LINKED: &str = "The host the thread moved to is not linked here.";
const NOT_REACHED: &str = "Could not reach Meta-Harness: it did not answer in time.";
pub(super) const SLOW: &str = "The other host did not say in time whether the agent is there.";
pub(super) const DELETED: &str = "The thread moved here is not listed. It was deleted.";
pub(super) const OTHER_LINK: &str =
    "This thread did not arrive from the linked environment that paired this host.";
pub(super) const OTHER_SESSION: &str =
    "This thread did not arrive through this host's own T3 session.";
const NEVER_SAYS: [&str; 5] = [
    DELETED,
    OTHER_LINK,
    OTHER_SESSION,
    transfer::OTHER_SENDER,
    adoption::FORGOTTEN,
];
const SETTLED: &str = "This move is settled already. Look at the agent again.";

pub(super) async fn ask(shared: &Shared, sent: &Sent) -> Result<bool, String> {
    let linked = hosts::linked_environment(&shared.store.db(), &sent.environment)?;
    let linked = linked.ok_or(NOT_LINKED)?;
    let other = remote::Host::connect_to(&linked.address, &linked.token, &shared.name);
    let other = tokio::time::timeout(agents::RETRY, other).await;
    let other = other.unwrap_or_else(|_| Err(NOT_REACHED.to_owned()))?;
    let answer = other.agent_adopted(&sent.departed_as, &sent.handoff, &sent.job);
    let answer = tokio::time::timeout(agents::RETRY, answer).await;
    answer.unwrap_or_else(|_| Err(SLOW.to_owned()))
}

pub(super) fn unknown(error: &str) -> ElsewhereStanding {
    match error {
        NOT_LINKED => ElsewhereStanding::Unlinked,
        _ if remote::connection_lost(error) => ElsewhereStanding::Silent,
        _ if NEVER_SAYS.contains(&error) => ElsewhereStanding::Forgotten,
        _ => ElsewhereStanding::Unclear,
    }
}

fn host_of(shared: &Shared, sent: &Sent) -> Result<String, String> {
    let linked = hosts::linked_environment(&shared.store.db(), &sent.environment)?;
    Ok(match linked {
        Some(linked) => linked.name,
        None if sent.label.is_empty() => "The other host".to_owned(),
        None => sent.label.clone(),
    })
}

fn went_on_without(shared: &Shared, agent: &Agent) -> Result<Option<Sent>, String> {
    let sent = records::sent(&shared.store.db(), &agent.id)?;
    Ok(sent.filter(|sent| sent.thread != agent.thread))
}

pub(super) async fn hear(shared: &Shared, agent: Option<&Agent>) -> Result<(), String> {
    let Some(agent) = agent else { return Ok(()) };
    if let Some(sent) = went_on_without(shared, agent)?
        && !matches!(shared.agents.heard(&sent.job), Some(Ok(_)))
    {
        let answer = ask(shared, &sent).await;
        shared.agents.hears(&sent.job, answer);
    }
    Ok(())
}

pub(super) fn standing(shared: &Shared, agent: &Agent) -> Result<Option<Elsewhere>, String> {
    let given_up = records::given_up(&shared.store.db(), &agent.id)?;
    let mut back = given_up
        .into_iter()
        .filter(|one| matches!(one.state, GivenUpState::Arrived | GivenUpState::Paused));
    let (sent, standing) = if let Some(back) = back.next() {
        (back.sent, ElsewhereStanding::Arrived)
    } else {
        let Some(sent) = went_on_without(shared, agent)? else {
            return Ok(None);
        };
        let standing = match shared.agents.heard(&sent.job) {
            Some(Ok(true)) => ElsewhereStanding::Arrived,
            Some(Err(error)) => unknown(&error),
            Some(Ok(false)) | None => return Ok(None),
        };
        (sent, standing)
    };
    Ok(Some(Elsewhere {
        host: host_of(shared, &sent)?,
        job: sent.job,
        standing,
    }))
}

pub(super) fn not_elsewhere(shared: &Shared, agent: &Agent) -> Result<(), String> {
    let title = &agent.title;
    let sent = records::sent(&shared.store.db(), &agent.id)?;
    if let Some(sent) = sent {
        let heard = shared.agents.heard(&sent.job);
        if sent.thread == agent.thread || heard.is_none() {
            return Err(agents::unheard(agent));
        }
        if heard == Some(Ok(false)) {
            records::set_mark(&shared.store.db(), &agent.id, Mark::Sent, None)?;
        }
    }
    let Some(Elsewhere { host, standing, .. }) = standing(shared, agent)? else {
        return Ok(());
    };
    Err(match standing {
        ElsewhereStanding::Arrived => {
            format!("{title} arrived on {host}. Start its routines there.")
        }
        ElsewhereStanding::Silent => format!(
            "{host} did not answer whether {title} is there already. The routines stay paused, so \
             that none runs on both hosts. If {host} is gone, say so in Liquid."
        ),
        ElsewhereStanding::Unlinked => format!(
            "{host} is not linked here, so it cannot say whether {title} is there. The routines \
             stay paused, so that none runs on both hosts. If {host} is gone, say so in Liquid."
        ),
        ElsewhereStanding::Unclear => format!(
            "{host} answers, but cannot say yet whether {title} is there. The routines stay \
             paused, so that none runs on both hosts. Try again later, or update Meta-Harness on \
             {host}."
        ),
        ElsewhereStanding::Forgotten => format!(
            "{host} can no longer say whether {title} is there. The routines stay paused, so that \
             none runs on both hosts. Look there. If {title} is not there, unlink {host} here and \
             try again."
        ),
    })
}

pub(super) fn go_on_without(shared: &Shared, agent: &Agent, job: &str) -> Result<(), String> {
    let sent = went_on_without(shared, agent)?;
    let sent = sent.filter(|sent| sent.job == job).ok_or(SETTLED)?;
    let silent = [ElsewhereStanding::Silent, ElsewhereStanding::Unlinked];
    match shared.agents.heard(job) {
        Some(Err(error)) if silent.contains(&unknown(&error)) => {
            records::give_up(&mut shared.store.db(), &agent.id, &sent)
        }
        _ => {
            not_elsewhere(shared, agent)?;
            Err(format!(
                "{} answered: {} is not there. Its routines can be started here.",
                host_of(shared, &sent)?,
                agent.title
            ))
        }
    }
}

pub(super) async fn keep_asking(shared: Arc<Shared>) {
    let mut stopping = shared.stopping.clone();
    loop {
        if let Err(error) = ask_again(&shared).await {
            eprintln!("meta: whether agents arrived on other hosts is not known yet: {error}");
        }
        tokio::select! {
            () = tokio::time::sleep(EVERY) => {}
            _ = stopping.wait_for(|stop| *stop) => return,
        }
    }
}

async fn ask_again(shared: &Shared) -> Result<(), String> {
    let agents = records::list(&shared.store.db(), &shared.home)?;
    for agent in agents {
        let before = standing(shared, &agent)?;
        hear(shared, Some(&agent)).await?;
        let given_up = records::given_up(&shared.store.db(), &agent.id)?;
        for given_up in given_up {
            let arrived = match given_up.state {
                GivenUpState::Stated => ask(shared, &given_up.sent).await,
                GivenUpState::Arrived => Ok(true),
                GivenUpState::Absent | GivenUpState::Paused => continue,
            };
            let settle = |state| {
                let db = shared.store.db();
                records::settle_given_up(&db, &agent.id, &given_up.sent.job, state)
            };
            match arrived {
                Ok(true) => {
                    settle(GivenUpState::Arrived)?;
                    let _serial = shared.agents.serial.lock().await;
                    match carry::pause_again(shared, &agent.id, &given_up.sent.carried).await {
                        Ok(()) => settle(GivenUpState::Paused)?,
                        Err(error) => eprintln!(
                            "meta: the routines of {} are not paused again yet: {error}",
                            agent.name
                        ),
                    }
                }
                Ok(false) => settle(GivenUpState::Absent)?,
                Err(_) => {}
            }
        }
        if standing(shared, &agent)? != before {
            agents::announce(shared);
        }
    }
    Ok(())
}
