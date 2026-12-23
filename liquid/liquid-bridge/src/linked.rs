use std::collections::{HashMap, VecDeque};
use std::io::{BufReader, Error, ErrorKind, Read, Write};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use liquid_channel::Failure;
use liquid_core::HeldLink;
use meta_harness_core::DeviceCall;
use meta_harness_core::remote::{DeviceReader, DeviceWriter, Host};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, watch};

use crate::api::session::RUNTIME;
use crate::channel::{self, Caller, SIGN_OF_LIFE};
use crate::state::{Inner, locked};
use crate::stream::{self, Generation};
use crate::threads::Listing;

const SERVED: usize = 2;
const OPEN: usize = 8;
const PER_MINUTE: usize = 120;
const MINUTE: Duration = Duration::from_secs(60);
const SILENCE: Duration = Duration::from_secs(40);
const PAUSE: Duration = Duration::from_secs(1);

static LIMITS: Mutex<Option<HashMap<String, Arc<Limits>>>> = Mutex::new(None);

pub(crate) struct Limits {
    served: Semaphore,
    open: Arc<Semaphore>,
    recent: Mutex<VecDeque<Instant>>,
}

impl Limits {
    pub(crate) fn new() -> Self {
        Self {
            served: Semaphore::new(SERVED),
            open: Arc::new(Semaphore::new(OPEN)),
            recent: Mutex::default(),
        }
    }

    fn of(link: &str) -> Arc<Self> {
        let mut known = locked(&LIMITS);
        let known = known.get_or_insert_default();
        let limits = known.entry(link.to_owned());
        Arc::clone(limits.or_insert_with(|| Arc::new(Self::new())))
    }

    pub(crate) fn admit(&self, now: Instant) -> Result<(), Failure> {
        let mut recent = locked(&self.recent);
        while recent
            .front()
            .is_some_and(|at| now.duration_since(*at) >= MINUTE)
        {
            recent.pop_front();
        }
        if recent.len() >= PER_MINUTE {
            return Err(Failure::limit(
                "busy",
                format!("Liquid answers at most {PER_MINUTE} calls a minute from an agent host."),
                PER_MINUTE,
                None,
            ));
        }
        recent.push_back(now);
        Ok(())
    }
}

pub(crate) struct Link {
    pub(crate) held: HeldLink,
    pub(crate) host: Mutex<Option<String>>,
    pub(crate) listed: Mutex<Option<Listing>>,
    limits: Arc<Limits>,
}

pub(crate) struct Linked {
    pub(crate) link: Arc<Link>,
    answering: Generation,
}

impl Linked {
    pub(crate) fn new(address: &str, token: &str) -> Self {
        let link = liquid_core::link_of(token);
        Self {
            link: Arc::new(Link {
                limits: Limits::of(&link),
                held: HeldLink {
                    address: address.to_owned(),
                    link,
                },
                host: Mutex::default(),
                listed: Mutex::default(),
            }),
            answering: Generation::default(),
        }
    }

    pub(crate) fn answer(
        &self,
        host: Host,
        state: Weak<Mutex<Inner>>,
        mut open: watch::Receiver<()>,
    ) {
        let mut ended = self.answering.replace();
        let link = Arc::clone(&self.link);
        RUNTIME.spawn(async move {
            tokio::select! {
                _ = open.changed() => {}
                () = listen(&host, &link, &state, &mut ended) => {}
            }
        });
    }

    pub(crate) fn stop(&self) {
        self.answering.stop();
    }
}

async fn listen(
    host: &Host,
    link: &Arc<Link>,
    state: &Weak<Mutex<Inner>>,
    ended: &mut watch::Receiver<u64>,
) {
    while let Some(Ok(mut calls)) = stream::reconnect(ended, || host.device_calls()).await {
        loop {
            match stream::until_ended(ended, calls.recv()).await {
                None => return,
                Some(Ok(Some(call))) => {
                    let place = Arc::clone(&link.limits.open).acquire_owned();
                    let Some(Ok(place)) = stream::until_ended(ended, place).await else {
                        return;
                    };
                    let (host, link, state) = (host.clone(), Arc::clone(link), state.clone());
                    tokio::spawn(serve(host, link, state, call, place));
                }
                Some(Ok(None) | Err(_)) => break,
            }
        }
        let pause = tokio::time::sleep(PAUSE);
        if stream::until_ended(ended, pause).await.is_none() {
            return;
        }
    }
}

async fn serve(
    host: Host,
    link: Arc<Link>,
    state: Weak<Mutex<Inner>>,
    call: DeviceCall,
    place: OwnedSemaphorePermit,
) {
    let admitted = link.limits.admit(Instant::now());
    let Ok(line) = host.take_device_call(&call.connection).await else {
        return;
    };
    let (reader, writer) = line.split();
    tokio::task::spawn_blocking(move || {
        let _place = place;
        let mut reader = BufReader::new(Incoming {
            line: reader,
            part: Vec::new(),
            at: 0,
        });
        let out = Mutex::new(Outgoing(writer));
        channel::answered(&out, SIGN_OF_LIFE, || {
            admitted?;
            let _turn = RUNTIME.block_on(link.limits.served.acquire());
            let caller = Caller::Linked {
                link: &link,
                thread: &call.thread,
            };
            channel::call(&mut reader, &out, &state, &caller)
        });
    });
}

fn lost(error: impl std::fmt::Display) -> Error {
    Error::other(error.to_string())
}

fn silent(_: tokio::time::error::Elapsed) -> Error {
    Error::new(ErrorKind::TimedOut, "the agent host fell silent")
}

struct Incoming {
    line: DeviceReader,
    part: Vec<u8>,
    at: usize,
}

impl Read for Incoming {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        while self.at == self.part.len() {
            let next = async { tokio::time::timeout(SILENCE, self.line.read()).await };
            match RUNTIME.block_on(next).map_err(silent)?.map_err(lost)? {
                Some(part) => (self.part, self.at) = (part, 0),
                None => return Ok(0),
            }
        }
        let read = (&self.part[self.at..]).read(into)?;
        self.at += read;
        Ok(read)
    }
}

struct Outgoing(DeviceWriter);

impl Write for Outgoing {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let part = &bytes[..bytes.len().min(64 * 1024)];
        let written = async { tokio::time::timeout(SILENCE, self.0.write(part)).await };
        RUNTIME.block_on(written).map_err(silent)?.map_err(lost)?;
        Ok(part.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
