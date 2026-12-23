use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, Weak};

use tokio::sync::{Notify, OwnedMutexGuard};
use tokio::time::Instant;

use crate::Thread;
use crate::thread::{Held, Leaving, Watching};
use crate::util::lock;

const WAITING: usize = 32;
const RESTING: usize = 3;

type Turn = tokio::sync::Mutex<()>;

#[derive(Clone, Default)]
pub(crate) struct Followed {
    threads: Arc<Mutex<Threads>>,
    turns: Arc<Mutex<HashMap<String, Weak<Turn>>>>,
    left: Arc<Notify>,
}

#[derive(Default)]
struct Threads {
    by_use: Vec<Thread>,
    clients: usize,
}

impl Threads {
    fn used(&mut self, root: &str, id: &str) -> Option<&Thread> {
        let at = self
            .by_use
            .iter()
            .position(|thread| thread.id() == id && thread.root == root)?;
        self.by_use[at..].rotate_left(1);
        self.by_use.last()
    }

    fn trim(&mut self, now: Instant) -> Option<Instant> {
        let mut waiting = WAITING;
        let mut resting = if self.clients == 0 { 0 } else { RESTING };
        let mut next: Option<Instant> = None;
        self.by_use.reverse();
        self.by_use.retain(|thread| {
            let places = match thread.held(now) {
                Held::Watched => return true,
                Held::Until(end) => {
                    next = Some(next.map_or(end, |next| next.min(end)));
                    &mut waiting
                }
                Held::Resting => &mut resting,
            };
            let stays = *places > 0;
            *places -= usize::from(stays);
            stays
        });
        self.by_use.reverse();
        next
    }
}

pub(crate) struct Client(Followed);

impl Drop for Client {
    fn drop(&mut self) {
        let mut threads = self.0.threads();
        threads.clients -= 1;
        threads.trim(Instant::now());
        drop(threads);
        self.0.left.notify_one();
    }
}

impl Followed {
    fn threads(&self) -> MutexGuard<'_, Threads> {
        lock(&self.threads)
    }

    pub(crate) fn join(&self) -> Client {
        self.threads().clients += 1;
        Client(self.clone())
    }

    pub(crate) async fn thread(
        &self,
        root: &str,
        id: &str,
        open: impl Future<Output = Result<Thread, String>>,
    ) -> Result<Thread, String> {
        self.take(root, id, open, Thread::clone).await
    }

    pub(crate) async fn watch(
        &self,
        root: &str,
        id: &str,
        leaving: Leaving,
        open: impl Future<Output = Result<Thread, String>>,
    ) -> Result<(Thread, Watching), String> {
        self.take(root, id, open, |thread| {
            (
                thread.clone(),
                thread.watch(leaving.clone(), self.left.clone()),
            )
        })
        .await
    }

    async fn take<T>(
        &self,
        root: &str,
        id: &str,
        open: impl Future<Output = Result<Thread, String>>,
        take: impl Fn(&Thread) -> T,
    ) -> Result<T, String> {
        let held = || self.threads().used(root, id).map(&take);
        if let Some(taken) = held() {
            return Ok(taken);
        }
        let _turn = self.turn(id).await;
        if let Some(taken) = held() {
            return Ok(taken);
        }
        Ok(self.keep(open.await?, take))
    }

    pub(crate) async fn turn(&self, id: &str) -> OwnedMutexGuard<()> {
        let turn = {
            let mut turns = lock(&self.turns);
            turns.retain(|_, turn| turn.strong_count() > 0);
            let turn = turns
                .get(id)
                .and_then(Weak::upgrade)
                .unwrap_or_else(Arc::default);
            turns.insert(id.to_owned(), Arc::downgrade(&turn));
            turn
        };
        turn.lock_owned().await
    }

    pub(crate) fn keep<T>(&self, thread: Thread, take: impl Fn(&Thread) -> T) -> T {
        self.forget_ended(thread.id());
        let mut threads = self.threads();
        let taken = match threads.used(&thread.root, thread.id()) {
            Some(held) => take(held),
            None => {
                let taken = take(&thread);
                threads.by_use.push(thread);
                taken
            }
        };
        threads.trim(Instant::now());
        taken
    }

    pub(crate) fn forget(&self, id: &str) {
        self.threads().by_use.retain(|thread| thread.id() != id);
    }

    pub(crate) fn forget_ended(&self, id: &str) {
        self.threads()
            .by_use
            .retain(|thread| thread.id() != id || !thread.ended());
    }

    pub(crate) async fn tidy(self) {
        loop {
            let next = self.threads().trim(Instant::now());
            let deadline = async {
                match next {
                    Some(next) => tokio::time::sleep_until(next).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                () = deadline => {}
                () = self.left.notified() => {}
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn held(&self) -> Vec<Thread> {
        self.threads().by_use.clone()
    }
}
