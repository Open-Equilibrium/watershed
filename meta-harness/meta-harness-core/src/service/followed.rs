use std::time::Instant;

use crate::Thread;
use crate::thread::RESUME;
use crate::util::IDLE;

const FOLLOWED: usize = 32;
const RESTING: usize = 3;

struct Entry {
    thread: Thread,
    left: Option<Instant>,
    lost: bool,
}

impl Entry {
    fn look(&mut self, now: Instant) {
        if self.thread.watched() {
            (self.left, self.lost) = (None, false);
        } else if self.thread.resumes() {
            self.left.get_or_insert(now);
        }
    }

    fn waits(&self, now: Instant) -> bool {
        let wait = if self.lost { RESUME } else { IDLE };
        self.left.is_some_and(|left| now < left + wait)
    }
}

#[derive(Default)]
pub(crate) struct Followed {
    threads: Vec<Entry>,
    clients: usize,
}

impl Followed {
    pub(crate) fn join(&mut self) {
        self.clients += 1;
    }

    pub(crate) fn leave(&mut self, now: Instant) -> bool {
        self.clients = self.clients.saturating_sub(1);
        self.threads.retain(|entry| !entry.thread.ended());
        for entry in &mut self.threads {
            entry.look(now);
            entry.lost |= entry.waits(now);
        }
        self.trim(now);
        self.threads.iter().any(|entry| entry.waits(now))
    }

    pub(crate) fn find(&mut self, matches: impl Fn(&Thread) -> bool) -> Option<Thread> {
        let at = self
            .threads
            .iter()
            .position(|entry| matches(&entry.thread))?;
        let entry = self.threads.remove(at);
        let thread = entry.thread.clone();
        self.threads.push(entry);
        Some(thread)
    }

    pub(crate) fn keep(&mut self, thread: Thread, now: Instant) {
        self.forget(thread.id());
        self.threads.push(Entry {
            thread,
            left: None,
            lost: false,
        });
        self.trim(now);
    }

    pub(crate) fn forget(&mut self, id: &str) {
        self.threads.retain(|entry| entry.thread.id() != id);
    }

    pub(crate) fn forget_ended(&mut self, id: &str) {
        self.threads
            .retain(|entry| entry.thread.id() != id || !entry.thread.ended());
    }

    pub(crate) fn trim(&mut self, now: Instant) {
        for entry in &mut self.threads {
            entry.look(now);
        }
        let rests = |entry: &Entry| !entry.waits(now) && !entry.thread.watched();
        let allowed = if self.clients == 0 { 0 } else { RESTING };
        let resting = self.threads.iter().filter(|entry| rests(entry)).count();
        let mut excess = resting.saturating_sub(allowed);
        self.threads.retain(|entry| {
            let goes = excess > 0 && rests(entry);
            excess -= usize::from(goes);
            !goes
        });
        let most = FOLLOWED * self.clients.max(1);
        self.threads
            .drain(..self.threads.len().saturating_sub(most));
    }

    #[cfg(test)]
    pub(crate) fn ids(&self) -> Vec<&str> {
        self.threads.iter().map(|entry| entry.thread.id()).collect()
    }
}
