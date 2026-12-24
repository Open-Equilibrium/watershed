use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::state::locked;

const PAUSE: Duration = Duration::from_secs(1);
const LATE: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Awaited {
    Grant { thread: String },
    Proposal { thread: String, id: String },
}

pub(crate) struct Waiting {
    each: Duration,
    due: Mutex<HashMap<Awaited, Instant>>,
}

impl Waiting {
    pub(crate) fn new(each: Duration) -> Self {
        Self {
            each,
            due: Mutex::default(),
        }
    }

    pub(crate) fn again(&self, awaited: Awaited, now: Instant) -> u64 {
        let mut due = locked(&self.due);
        due.retain(|_, until| *until > now);
        due.insert(awaited.clone(), now);
        let waiting = u32::try_from(due.len()).unwrap_or(u32::MAX);
        let pause = PAUSE.max(self.each.saturating_mul(waiting));
        due.insert(awaited, now + pause + LATE);
        u64::try_from(pause.as_millis()).unwrap_or(u64::MAX)
    }

    pub(crate) fn ended(&self, awaited: &Awaited) {
        locked(&self.due).remove(awaited);
    }
}
