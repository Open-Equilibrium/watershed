use std::time::Instant;

use crate::Thread;
use crate::thread::RESUME;

const FOLLOWED: usize = 32;
const RESTING: usize = 3;

struct Entry {
    thread: Thread,
    until: Option<Instant>,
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
            if entry.until.is_none() && !entry.thread.watched() && entry.thread.resumes() {
                entry.until = Some(now + RESUME);
            }
        }
        self.trim(now);
        self.threads.iter().any(|entry| entry.until.is_some())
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
            until: None,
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
            if entry.until.is_some_and(|until| until <= now) || entry.thread.watched() {
                entry.until = None;
            }
        }
        let rests = |entry: &Entry| entry.until.is_none() && !entry.thread.watched();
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
