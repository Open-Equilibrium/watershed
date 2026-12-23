use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};

use tokio::sync::Notify;
use tokio::time::Instant;

use super::told::RESUME;
use super::{State, Thread};

#[derive(Default)]
pub(super) struct Watch {
    clients: usize,
    lost: Option<Instant>,
}

impl Watch {
    pub fn came_back(&mut self) {
        self.lost = None;
    }

    pub fn needed(&self, now: Instant) -> bool {
        self.clients > 0 || self.waits_until(now).is_some()
    }

    fn waits_until(&self, now: Instant) -> Option<Instant> {
        self.lost.map(|lost| lost + RESUME).filter(|end| now < *end)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Held {
    Watched,
    Until(Instant),
    Resting,
}

#[derive(Clone, Default)]
pub(crate) struct Leaving(Arc<AtomicBool>);

impl Leaving {
    pub(crate) fn on_purpose(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

pub(crate) struct Watching {
    state: Weak<Mutex<State>>,
    leaving: Leaving,
    left: Arc<Notify>,
}

impl Drop for Watching {
    fn drop(&mut self) {
        if let Some(state) = self.state.upgrade() {
            let mut state = crate::util::lock(&state);
            state.watch.clients -= 1;
            if !self.leaving.0.load(Ordering::Relaxed) {
                state.watch.lost = Some(Instant::now());
            }
        }
        self.left.notify_one();
    }
}

impl Thread {
    pub(crate) fn watch(&self, leaving: Leaving, left: Arc<Notify>) -> Watching {
        let mut state = self.state();
        state.watch.clients += 1;
        Watching {
            state: Arc::downgrade(&self.state),
            leaving,
            left,
        }
    }

    pub(crate) fn held(&self, now: Instant) -> Held {
        let mut state = self.state();
        super::stream::followed(&mut state, now);
        if state.watch.clients > 0 {
            return Held::Watched;
        }
        match state.watch.waits_until(now) {
            Some(end) if !state.ended => Held::Until(end),
            _ => Held::Resting,
        }
    }

    #[cfg(test)]
    pub(crate) fn recorded(&self) -> Option<super::StreamPoint> {
        self.state().told.as_ref().map(super::Told::point)
    }

    #[cfg(test)]
    pub(crate) fn listeners(&self) -> usize {
        self.state().subscribers.len()
    }
}
