use std::sync::{Arc, Mutex};

use tokio::sync::watch;

use crate::state::locked;
use crate::threads::Listing;

#[derive(Clone)]
pub(crate) struct Life(Arc<watch::Sender<bool>>);

impl Life {
    pub(crate) fn new() -> Self {
        Self(Arc::new(watch::channel(false).0))
    }

    pub(crate) fn end(&self) {
        self.0.send_replace(true);
    }

    pub(crate) fn over(&self) -> bool {
        *self.0.borrow()
    }

    pub(crate) fn follow(&self) -> watch::Receiver<bool> {
        self.0.subscribe()
    }

    pub(crate) async fn ended(&self) {
        let _ = self.follow().wait_for(|over| *over).await;
    }

    pub(crate) async fn during<T>(&self, work: impl Future<Output = T>) -> Option<T> {
        tokio::select! {
            biased;
            () = self.ended() => None,
            done = work => Some(done),
        }
    }

    fn shared(&self) -> bool {
        Arc::strong_count(&self.0) > 1
    }
}

struct Call {
    thread: String,
    at: i64,
    life: Life,
}

pub(crate) struct Calls {
    pub(crate) life: Life,
    running: Mutex<Vec<Call>>,
}

impl Calls {
    pub(crate) fn new() -> Self {
        Self {
            life: Life::new(),
            running: Mutex::default(),
        }
    }

    pub(crate) fn accept(&self, thread: &str, at: i64) -> Option<Life> {
        let mut running = locked(&self.running);
        if self.life.over() {
            return None;
        }
        running.retain(|call| call.life.shared());
        let life = Life::new();
        running.push(Call {
            thread: thread.to_owned(),
            at,
            life: life.clone(),
        });
        Some(life)
    }

    pub(crate) fn end_unlisted(&self, listing: &Listing) {
        for call in locked(&self.running).iter() {
            if call.at < listing.at && !listing.live.contains(&call.thread) {
                call.life.end();
            }
        }
    }

    pub(crate) fn end(&self) {
        self.life.end();
        for call in locked(&self.running).drain(..) {
            call.life.end();
        }
    }
}
