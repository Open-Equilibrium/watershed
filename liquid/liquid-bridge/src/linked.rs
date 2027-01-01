use std::collections::{HashMap, VecDeque};
use std::io::{BufReader, Error, ErrorKind, Read, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use liquid_channel::Failure;
use liquid_core::{HeldLink, Lister};
use meta_harness_core::DeviceCall;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use crate::api::session::RUNTIME;
use crate::channel::{self, Caller, SIGN_OF_LIFE, stopped};
use crate::life::{Calls, Life};
use crate::state::{Door, Inner, locked};
use crate::stream;
use crate::threads::{self, Listing};
use crate::waiting::Waiting;
use crate::wire::{Wire, turn_on};

const SERVED: usize = 2;
const OPEN: usize = 8;
const PER_MINUTE: usize = 120;
const WAITING_PER_MINUTE: u32 = 60;
const MINUTE: Duration = Duration::from_secs(60);
const SILENCE: Duration = Duration::from_secs(40);
const PAUSE: Duration = Duration::from_secs(1);
const LAST_WORDS: Duration = Duration::from_secs(2);

pub(crate) static LIMITS: Mutex<Option<HashMap<String, Arc<Limits>>>> = Mutex::new(None);

pub(crate) struct Limits {
    served: Semaphore,
    open: Arc<Semaphore>,
    pub(crate) recent: Mutex<VecDeque<Instant>>,
    pub(crate) waiting: Waiting,
}

impl Limits {
    pub(crate) fn new() -> Self {
        Self {
            served: Semaphore::new(SERVED),
            open: Arc::new(Semaphore::new(OPEN)),
            recent: Mutex::default(),
            waiting: Waiting::new(MINUTE / WAITING_PER_MINUTE),
        }
    }

    pub(crate) fn of(link: &str) -> Arc<Self> {
        let mut known = locked(&LIMITS);
        let known = known.get_or_insert_default();
        let now = Instant::now();
        known.retain(|_, limits| Arc::strong_count(limits) > 1 || !limits.idle(now));
        let limits = known.entry(link.to_owned());
        Arc::clone(limits.or_insert_with(|| Arc::new(Self::new())))
    }

    fn idle(&self, now: Instant) -> bool {
        let newest = locked(&self.recent).back().copied();
        newest.is_none_or(|at| now.duration_since(at) >= MINUTE)
    }

    pub(crate) fn admit(&self, clock: impl FnOnce() -> Instant) -> Result<(), Failure> {
        let mut recent = locked(&self.recent);
        let now = clock();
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
    pub(crate) listed: Mutex<Option<Listing>>,
    pub(crate) limits: Arc<Limits>,
    answering: Mutex<Option<Arc<Answering>>>,
}

pub(crate) struct Answering {
    calls: Calls,
    door: Door,
}

impl Answering {
    pub(crate) fn end(&self) {
        self.calls.end();
    }
}

impl Link {
    pub(crate) fn heard(&self, listing: Listing) {
        {
            let mut listed = locked(&self.listed);
            if listed.as_ref().is_none_or(|known| known.at <= listing.at) {
                *listed = Some(listing.clone());
            }
        }
        let answering = locked(&self.answering).clone();
        let Some(answering) = answering.filter(|answering| !answering.calls.life.over()) else {
            return;
        };
        if let Ok(workspace) = answering.door.open()
            && let Ok(mut inner) = workspace.state()
        {
            let _ = inner.end_unlisted(&listing, Lister::Over(&self.held.link));
        }
        answering.calls.end_unlisted(&listing);
    }
}

pub(crate) struct Linked {
    pub(crate) link: Arc<Link>,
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
                listed: Mutex::default(),
                answering: Mutex::default(),
            }),
        }
    }

    pub(crate) fn answer(&self, wire: impl Wire, door: Door, inner: &mut Inner) {
        self.stop();
        let answering = Arc::new(Answering {
            calls: Calls::new(),
            door,
        });
        *locked(&self.link.answering) = Some(Arc::clone(&answering));
        let link = self.link.held.link.clone();
        if let Some(earlier) = inner.answering.insert(link, Arc::clone(&answering)) {
            earlier.end();
        }
        RUNTIME.spawn(listen(wire, Arc::clone(&self.link), answering));
    }

    pub(crate) fn stop(&self) {
        if let Some(answering) = locked(&self.link.answering).take() {
            answering.end();
        }
    }
}

impl Drop for Linked {
    fn drop(&mut self) {
        self.stop();
    }
}

async fn listen<W: Wire>(wire: W, link: Arc<Link>, answering: Arc<Answering>) {
    let life = &answering.calls.life;
    let mut ended = life.follow();
    while !life.over()
        && let Some(Ok(mut calls)) = stream::reconnect(&mut ended, || wire.calls()).await
    {
        while let Some(Ok(Some(call))) = life.during(W::next(&mut calls)).await {
            let Some(call_life) = answering.calls.accept(&call.thread, threads::now_ms()) else {
                return;
            };
            let place = Arc::clone(&link.limits.open).acquire_owned();
            if let Some(Ok(place)) = call_life.during(place).await {
                let served = Served {
                    link: Arc::clone(&link),
                    door: answering.door.clone(),
                    call,
                    life: call_life,
                    place,
                };
                tokio::spawn(served.over(wire.clone()));
            }
        }
        if life.during(tokio::time::sleep(PAUSE)).await.is_none() {
            return;
        }
    }
}

struct Served {
    link: Arc<Link>,
    door: Door,
    call: DeviceCall,
    life: Life,
    place: OwnedSemaphorePermit,
}

impl Served {
    async fn over<W: Wire>(self, wire: W) {
        let admitted = self.link.limits.admit(Instant::now);
        let line = wire.take(&self.call.connection);
        let Some(Ok((reader, writer))) = self.life.during(line).await else {
            return;
        };
        tokio::task::spawn_blocking(move || self.serve(&wire, (reader, writer), admitted));
    }

    fn serve<W: Wire>(
        self,
        wire: &W,
        (reader, writer): (W::Reader, W::Writer),
        admitted: Result<(), Failure>,
    ) {
        let Self {
            link,
            door,
            call,
            life,
            place,
        } = self;
        let _place = place;
        let mut reader = BufReader::new(Incoming::<W> {
            line: reader,
            life: life.clone(),
            part: Vec::new(),
            at: 0,
        });
        let out = Mutex::new(Outgoing::<W> {
            line: writer,
            life: life.clone(),
            until: None,
        });
        let caller = Caller::Linked {
            link: &link,
            thread: &call.thread,
            life: &life,
            turn: &|thread| turn_on(wire, thread),
        };
        channel::answered(&out, SIGN_OF_LIFE, || {
            admitted?;
            let turn = RUNTIME.block_on(life.during(link.limits.served.acquire()));
            match turn {
                None => Err(stopped()),
                Some(_turn) => channel::call(&mut reader, &out, &door, &caller),
            }
            .map_err(|failure| caller.refusal(&door, failure))
        });
    }
}

fn lost(error: impl std::fmt::Display) -> Error {
    Error::other(error.to_string())
}

fn silent(_: tokio::time::error::Elapsed) -> Error {
    Error::new(ErrorKind::TimedOut, "the agent host fell silent")
}

fn ended() -> Error {
    Error::new(ErrorKind::ConnectionAborted, "the call was ended")
}

struct Incoming<W: Wire> {
    line: W::Reader,
    life: Life,
    part: Vec<u8>,
    at: usize,
}

impl<W: Wire> Read for Incoming<W> {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        while self.at == self.part.len() {
            let next = async { tokio::time::timeout(SILENCE, W::read(&mut self.line)).await };
            let next = RUNTIME.block_on(self.life.during(next)).ok_or_else(ended)?;
            match next.map_err(silent)?.map_err(lost)? {
                Some(part) => (self.part, self.at) = (part, 0),
                None => return Ok(0),
            }
        }
        let read = (&self.part[self.at..]).read(into)?;
        self.at += read;
        Ok(read)
    }
}

pub(crate) struct Outgoing<W: Wire> {
    pub(crate) line: W::Writer,
    pub(crate) life: Life,
    pub(crate) until: Option<tokio::time::Instant>,
}

impl<W: Wire> Write for Outgoing<W> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let part = &bytes[..bytes.len().min(64 * 1024)];
        let (life, until) = (&self.life, &mut self.until);
        let over = async {
            life.ended().await;
            let end = until.get_or_insert_with(|| tokio::time::Instant::now() + LAST_WORDS);
            if tokio::time::Instant::now() < *end {
                tokio::time::sleep_until(*end).await;
            }
        };
        let line = &mut self.line;
        let written = RUNTIME.block_on(async {
            tokio::select! {
                biased;
                () = over => None,
                written = tokio::time::timeout(SILENCE, W::write(line, part)) => Some(written),
            }
        });
        written.ok_or_else(ended)?.map_err(silent)?.map_err(lost)?;
        Ok(part.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
