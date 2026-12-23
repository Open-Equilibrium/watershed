use std::collections::VecDeque;
use std::io;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::time::{Instant, Interval, sleep_until};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::{Message, Result, Utf8Bytes};

use crate::util::{IDLE, PING, lock, pings};

const PROBE: Duration = Duration::from_secs(5);

const LARGE: u64 = 64 * 1024;
const BEHIND_LARGE: Duration = Duration::from_secs(PING.as_secs() + 2);

struct Moved {
    heard: Instant,
    written: u64,
    arrived: u64,
}

#[derive(Clone)]
struct Traffic(Arc<Mutex<Moved>>);

impl Traffic {
    fn heard(&self) {
        lock(&self.0).heard = Instant::now();
    }

    fn sent(&self, bytes: usize) {
        lock(&self.0).written += bytes as u64;
    }
}

pub(crate) struct Counted<S> {
    stream: S,
    traffic: Traffic,
}

impl<S> Counted<S> {
    pub fn new(stream: S) -> Self {
        let moved = Moved {
            heard: Instant::now(),
            written: 0,
            arrived: 0,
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

pub(crate) struct Out<S> {
    sink: SplitSink<WebSocketStream<Counted<S>>, Message>,
    traffic: Traffic,
    probes: u64,
    marked: u64,
}

impl<S: AsyncRead + AsyncWrite + Unpin> Out<S> {
    pub async fn send(&mut self, message: Message) -> Result<()> {
        let probe = matches!(message, Message::Ping(_));
        if probe {
            self.probes += 1;
        } else {
            self.sink.send(message).await?;
        }
        let written = lock(&self.traffic.0).written;
        if probe || written - self.marked >= LARGE {
            self.marked = written;
            let mark = [self.probes, written].map(u64::to_be_bytes).concat();
            self.sink.send(Message::Ping(mark.into())).await?;
        }
        Ok(())
    }

    pub async fn close(&mut self) -> Result<()> {
        self.sink.close().await
    }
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
    pub fn split(socket: WebSocketStream<Counted<S>>) -> (Out<S>, Self) {
        let traffic = socket.get_ref().traffic.clone();
        let (sink, frames) = socket.split();
        let out = Out {
            sink,
            traffic: traffic.clone(),
            probes: 0,
            marked: 0,
        };
        let line = Self {
            frames,
            traffic,
            beat: pings(),
            waiting: VecDeque::new(),
            last: 0,
        };
        (out, line)
    }

    pub fn probe(&mut self) -> Message {
        self.last += 1;
        self.waiting.push_back(Probe {
            number: self.last,
            asked: Instant::now(),
        });
        Message::Ping(Vec::new().into())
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
        if let Ok(mark) = <[u8; 16]>::try_from(payload) {
            let mark = u128::from_be_bytes(mark);
            let (number, arrived) = ((mark >> 64) as u64, mark as u64);
            self.waiting.retain(|probe| probe.number > number);
            lock(&self.traffic.0).arrived = arrived;
        }
    }

    fn given_up_at(&self) -> Instant {
        let moved = lock(&self.traffic.0);
        let Some(probe) = self.waiting.front() else {
            return moved.heard + IDLE;
        };
        let more = if moved.written.saturating_sub(moved.arrived) >= LARGE {
            BEHIND_LARGE
        } else {
            Duration::ZERO
        };
        probe.asked.max(moved.heard) + PROBE + more
    }
}
