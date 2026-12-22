use std::collections::VecDeque;
use std::io;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::time::Instant;

use crate::util::{IDLE, lock};

const PROBE: Duration = Duration::from_secs(5);

const SLOWEST_UPLOAD: f64 = 128.0 * 1024.0;
const LONGEST_UPLOAD: Duration = Duration::from_secs(32);

struct Moved {
    heard: Instant,
    sent_by: Instant,
    sending: Duration,
}

#[derive(Clone)]
pub(super) struct Traffic(Arc<Mutex<Moved>>);

impl Traffic {
    pub fn new() -> Self {
        let now = Instant::now();
        Self(Arc::new(Mutex::new(Moved {
            heard: now,
            sent_by: now,
            sending: Duration::ZERO,
        })))
    }

    fn heard(&self) {
        lock(&self.0).heard = Instant::now();
    }

    fn sent(&self, bytes: usize) {
        let (now, mut moved) = (Instant::now(), lock(&self.0));
        let takes = Duration::from_secs_f64(bytes as f64 / SLOWEST_UPLOAD);
        let from = moved.sent_by.max(now);
        let until = (from + takes).min(now + LONGEST_UPLOAD);
        moved.sent_by = until;
        moved.sending += until - from;
    }
}

pub(super) struct Counted<S> {
    pub stream: S,
    pub traffic: Traffic,
}

impl<S: AsyncRead + Unpin> AsyncRead for Counted<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buffer.filled().len();
        let read = Pin::new(&mut self.stream).poll_read(context, buffer);
        if buffer.filled().len() > before {
            self.traffic.heard();
        }
        read
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Counted<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        let written = Pin::new(&mut self.stream).poll_write(context, bytes);
        if let Poll::Ready(Ok(count)) = &written {
            self.traffic.sent(*count);
        }
        written
    }

    fn poll_flush(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(context)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(context)
    }
}

pub(super) struct Probes {
    traffic: Traffic,
    waiting: VecDeque<Probe>,
    last: u64,
}

struct Probe {
    number: u64,
    asked: Instant,
    ahead: Duration,
    sending: Duration,
}

impl Probes {
    pub fn new(traffic: Traffic) -> Self {
        Self {
            traffic,
            waiting: VecDeque::new(),
            last: 0,
        }
    }

    pub fn ask(&mut self) -> Vec<u8> {
        self.last += 1;
        let (asked, moved) = (Instant::now(), lock(&self.traffic.0));
        self.waiting.push_back(Probe {
            number: self.last,
            asked,
            ahead: moved.sent_by.saturating_duration_since(asked),
            sending: moved.sending,
        });
        self.last.to_be_bytes().to_vec()
    }

    pub fn answered(&mut self, payload: &[u8]) {
        if let Ok(number) = payload.try_into().map(u64::from_be_bytes) {
            self.waiting.retain(|probe| probe.number > number);
        }
    }

    pub fn given_up_at(&self) -> Instant {
        let moved = lock(&self.traffic.0);
        match self.waiting.front() {
            Some(probe) => {
                let sending = probe.ahead + (moved.sending - probe.sending);
                probe.asked.max(moved.heard) + sending + PROBE
            }
            None => moved.heard + IDLE,
        }
    }
}
