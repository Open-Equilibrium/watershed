use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use liquid_core::Changed;

use crate::state::{Door, locked};
use crate::threads;

pub(crate) const PAUSE: Duration = Duration::from_secs(1);
const MISSED: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Awaited {
    Grant { thread: String },
    Proposal { thread: String, id: String },
}

struct Ask {
    until: Instant,
    raised: bool,
    asking: usize,
}

pub(crate) struct Waiting {
    each: Duration,
    asks: Mutex<HashMap<Awaited, Ask>>,
}

impl Waiting {
    pub(crate) fn new(each: Duration) -> Self {
        Self {
            each,
            asks: Mutex::default(),
        }
    }

    pub(crate) fn hears(&self, awaited: Awaited) -> Asking<'_> {
        if let Some(ask) = locked(&self.asks).get_mut(&awaited) {
            ask.asking += 1;
        }
        Asking(self, awaited)
    }

    pub(crate) fn again(&self, awaited: Awaited, raised: bool, now: Instant) -> u64 {
        let mut asks = locked(&self.asks);
        asks.retain(|_, ask| ask.raised || ask.asking > 0 || ask.until > now);
        let ask = asks.entry(awaited.clone()).or_insert(Ask {
            until: now,
            raised: false,
            asking: 0,
        });
        ask.raised |= raised;
        let waiting = u32::try_from(asks.len()).unwrap_or(u32::MAX);
        let pause = PAUSE.max(self.each.saturating_mul(waiting));
        if let Some(ask) = asks.get_mut(&awaited) {
            ask.until = now + pause + MISSED;
        }
        u64::try_from(pause.as_millis()).unwrap_or(u64::MAX)
    }

    pub(crate) fn ended(&self, awaited: &Awaited) {
        locked(&self.asks).remove(awaited);
    }

    pub(crate) fn turned_away(&self, now: Instant) {
        for ask in locked(&self.asks).values_mut() {
            ask.until = ask.until.max(now + MISSED);
        }
    }

    pub(crate) fn holds_requests(&self) -> bool {
        locked(&self.asks).values().any(|ask| ask.raised)
    }

    pub(crate) fn given_up(&self, now: Instant) -> Vec<String> {
        let over = |ask: &Ask| ask.raised && ask.asking == 0 && ask.until <= now;
        let asks = locked(&self.asks);
        let given_up = asks.iter().filter(|(_, ask)| over(ask));
        given_up
            .filter_map(|(awaited, _)| match awaited {
                Awaited::Grant { thread } => Some(thread.clone()),
                Awaited::Proposal { .. } => None,
            })
            .collect()
    }
}

pub(crate) struct Asking<'a>(&'a Waiting, Awaited);

impl Drop for Asking<'_> {
    fn drop(&mut self) {
        if let Some(ask) = locked(&self.0.asks).get_mut(&self.1) {
            ask.asking = ask.asking.saturating_sub(1);
        }
    }
}

pub(crate) fn withdraw_given_up(door: &Door, waiting: &Waiting) {
    if waiting.given_up(Instant::now()).is_empty() {
        return;
    }
    let (Some(host), Ok(workspace)) = (threads::host(), door.open()) else {
        return;
    };
    let Ok(mut inner) = workspace.state() else {
        return;
    };
    for thread in waiting.given_up(Instant::now()) {
        if let Ok(withdrawn) = inner.workspace.withdraw_agent_request(&host, &thread) {
            waiting.ended(&Awaited::Grant { thread });
            if withdrawn {
                inner.notify(&[Changed::Workspace]);
            }
        }
    }
}
