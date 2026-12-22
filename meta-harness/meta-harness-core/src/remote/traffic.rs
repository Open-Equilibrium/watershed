use std::collections::VecDeque;
use std::io;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

use futures_util::StreamExt;
use futures_util::stream::SplitStream;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::time::{Instant, Interval, sleep_until};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::{Message, Utf8Bytes};

use crate::util::{IDLE, PING, lock, pings};

const PROBE: Duration = Duration::from_secs(5);

const LARGE: usize = 64 * 1024;
const LARGE_WITHIN: Duration = Duration::from_secs(PING.as_secs() + 2);

struct Moved {
    heard: Instant,
    since: Instant,
    written: usize,
    large: Option<Instant>,
}

#[derive(Clone)]
struct Traffic(Arc<Mutex<Moved>>);

impl Traffic {
    fn heard(&self) {
        lock(&self.0).heard = Instant::now();
    }

    fn sent(&self, bytes: usize) {
        let (now, mut moved) = (Instant::now(), lock(&self.0));
        if now - moved.since > LARGE_WITHIN {
            (moved.since, moved.written) = (now, 0);
        }
        moved.written += bytes;
        if moved.written >= LARGE {
            moved.large = Some(now);
        }
    }
}

pub(crate) struct Counted<S> {
    stream: S,
    traffic: Traffic,
}

impl<S> Counted<S> {
    pub fn new(stream: S) -> Self {
        let now = Instant::now();
        let moved = Moved {
            heard: now,
            since: now,
            written: 0,
            large: None,
        };
        Self {
            stream,
            traffic: Traffic(Arc::new(Mutex::new(moved))),
        }
    }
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

struct Probe {
    number: u64,
    asked: Instant,
}

pub(crate) enum Heard {
    Text(Utf8Bytes),
    Beat,
}

pub(crate) struct Line<S> {
    frames: SplitStream<WebSocketStream<Counted<S>>>,
    traffic: Traffic,
    beat: Interval,
    waiting: VecDeque<Probe>,
    last: u64,
}

impl<S: AsyncRead + AsyncWrite + Unpin> Line<S> {
    pub fn split(
        socket: WebSocketStream<Counted<S>>,
    ) -> (
        futures_util::stream::SplitSink<WebSocketStream<Counted<S>>, Message>,
        Self,
    ) {
        let traffic = socket.get_ref().traffic.clone();
        let (sink, frames) = socket.split();
        let line = Self {
            frames,
            traffic,
            beat: pings(),
            waiting: VecDeque::new(),
            last: 0,
        };
        (sink, line)
    }

    pub fn probe(&mut self) -> Message {
        self.last += 1;
        self.waiting.push_back(Probe {
            number: self.last,
            asked: Instant::now(),
        });
        Message::Ping(self.last.to_be_bytes().to_vec().into())
    }

    pub async fn next(&mut self) -> Option<Heard> {
        loop {
            let end = self.given_up_at();
            tokio::select! {
                biased;
                _ = self.beat.tick() => return Some(Heard::Beat),
                frame = self.frames.next() => match frame {
                    Some(Ok(Message::Text(text))) => return Some(Heard::Text(text)),
                    Some(Ok(Message::Pong(payload))) => self.answered(&payload),
                    Some(Ok(_)) => {}
                    _ => return None,
                },
                () = sleep_until(end) => {
                    if self.given_up_at() <= Instant::now() {
                        return None;
                    }
                }
            }
        }
    }

    fn answered(&mut self, payload: &[u8]) {
        if let Ok(number) = payload.try_into().map(u64::from_be_bytes) {
            self.waiting.retain(|probe| probe.number > number);
        }
    }

    fn given_up_at(&self) -> Instant {
        let moved = lock(&self.traffic.0);
        let Some(probe) = self.waiting.front() else {
            return moved.heard + IDLE;
        };
        let behind_an_upload = moved
            .large
            .is_some_and(|at| at + LARGE_WITHIN > probe.asked);
        let more = if behind_an_upload {
            LARGE_WITHIN
        } else {
            Duration::ZERO
        };
        probe.asked.max(moved.heard) + PROBE + more
    }
}
