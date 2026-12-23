use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use tokio::sync::Notify;

use crate::util::lock;

pub(crate) const MOST_BYTES: usize = 8 * 1024 * 1024;
const MOST_ITEMS: usize = 4_096;

struct Queue<T> {
    items: VecDeque<(T, usize)>,
    bytes: usize,
    room: usize,
    open: bool,
}

struct Shared<T> {
    queue: Mutex<Queue<T>>,
    changed: Notify,
}

pub(crate) struct Sender<T>(Arc<Shared<T>>);

pub struct Receiver<T>(Arc<Shared<T>>);

pub(crate) fn backlog<T>(room: usize) -> (Sender<T>, Receiver<T>) {
    let shared = Arc::new(Shared {
        queue: Mutex::new(Queue {
            items: VecDeque::new(),
            bytes: 0,
            room,
            open: true,
        }),
        changed: Notify::new(),
    });
    (Sender(shared.clone()), Receiver(shared))
}

impl<T> Sender<T> {
    pub fn send(&self, item: T, bytes: usize) -> bool {
        let mut queue = lock(&self.0.queue);
        let full = queue.items.len() >= MOST_ITEMS || queue.bytes + bytes > queue.room;
        if !queue.open || full && !queue.items.is_empty() {
            return false;
        }
        queue.bytes += bytes;
        queue.items.push_back((item, bytes));
        self.0.changed.notify_one();
        true
    }

    pub fn send_all(&self, items: &[(T, usize)]) -> bool
    where
        T: Clone,
    {
        let mut items = items.iter().cloned();
        items.all(|(item, bytes)| self.send(item, bytes))
    }

    pub fn clear(&self) {
        let mut queue = lock(&self.0.queue);
        queue.items = VecDeque::new();
        queue.bytes = 0;
    }

    pub fn is_closed(&self) -> bool {
        !lock(&self.0.queue).open
    }
}

impl<T> Drop for Sender<T> {
    fn drop(&mut self) {
        lock(&self.0.queue).open = false;
        self.0.changed.notify_one();
    }
}

impl<T> Receiver<T> {
    pub async fn recv(&mut self) -> Option<T> {
        loop {
            if let Some(item) = self.try_recv() {
                return Some(item);
            }
            if !lock(&self.0.queue).open {
                return self.try_recv();
            }
            self.0.changed.notified().await;
        }
    }

    pub(crate) fn try_recv(&mut self) -> Option<T> {
        let mut queue = lock(&self.0.queue);
        let (item, bytes) = queue.items.pop_front()?;
        queue.bytes -= bytes;
        Some(item)
    }
}

impl<T> Drop for Receiver<T> {
    fn drop(&mut self) {
        let mut queue = lock(&self.0.queue);
        queue.open = false;
        queue.items = VecDeque::new();
    }
}
