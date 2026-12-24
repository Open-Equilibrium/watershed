use std::sync::{Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use liquid_channel::Failure;

use crate::life::Life;
use crate::state::locked;

const LOOK: Duration = Duration::from_millis(50);

#[derive(Default)]
struct Queue {
    taken: bool,
    next: u64,
    waiting: Vec<(bool, u64)>,
}

#[derive(Default)]
pub(crate) struct Turns {
    queue: Mutex<Queue>,
    freed: Condvar,
}

pub(crate) struct Turn<'a>(&'a Turns);

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        locked(&self.0.queue).taken = false;
        self.0.freed.notify_all();
    }
}

struct Place<'a>(&'a Turns, (bool, u64));

impl Drop for Place<'_> {
    fn drop(&mut self) {
        locked(&self.0.queue).waiting.retain(|at| *at != self.1);
        self.0.freed.notify_all();
    }
}

impl Turns {
    pub(crate) const fn new() -> Self {
        Self {
            queue: Mutex::new(Queue {
                taken: false,
                next: 0,
                waiting: Vec::new(),
            }),
            freed: Condvar::new(),
        }
    }

    pub(crate) fn take(
        &self,
        linked: bool,
        end: Instant,
        life: &Life,
    ) -> Result<Turn<'_>, Failure> {
        let place = {
            let mut queue = locked(&self.queue);
            let at = (linked, queue.next);
            queue.next += 1;
            queue.waiting.push(at);
            Place(self, at)
        };
        loop {
            let mut queue = locked(&self.queue);
            if life.over() {
                return Err(crate::channel::stopped());
            }
            if !queue.taken && queue.waiting.iter().min() == Some(&place.1) {
                queue.taken = true;
                return Ok(Turn(self));
            }
            if Instant::now() >= end {
                let busy = "Liquid draws other Apps right now. Try again.";
                return Err(Failure::new("busy", busy));
            }
            let waited = self.freed.wait_timeout(queue, LOOK);
            drop(waited.unwrap_or_else(PoisonError::into_inner));
        }
    }

    #[cfg(test)]
    pub(crate) fn waiting(&self) -> usize {
        locked(&self.queue).waiting.len()
    }
}
