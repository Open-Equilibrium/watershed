use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use liquid_core::{Document, Error};

use crate::message::message;
use crate::state::{Inner, locked, state_of};

const BETWEEN: Duration = Duration::from_millis(20);

pub(crate) type Waker = Sender<()>;

pub(crate) struct TidyPace {
    pub(crate) quiet: Duration,
    pub(crate) busy: Duration,
    pub(crate) longest: Duration,
}

const PACE: TidyPace = TidyPace {
    quiet: Duration::from_secs(3),
    busy: Duration::from_secs(60),
    longest: Duration::from_secs(600),
};

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Stop {
    Closed,
    Woken,
    Failed(Error),
}

pub(crate) fn start(shared: &Arc<Mutex<Inner>>) -> std::io::Result<()> {
    start_with(shared, PACE, || ())
}

pub(crate) fn start_with(
    shared: &Arc<Mutex<Inner>>,
    pace: TidyPace,
    between: impl Fn() + Send + 'static,
) -> std::io::Result<()> {
    let (waker, woken) = channel();
    let weak = Arc::downgrade(shared);
    std::thread::Builder::new()
        .name("liquid-tidy".into())
        .spawn(move || {
            let tell = |error: Error| {
                eprintln!("the replica stays larger than needed: {}", message(error));
            };
            let goes_on = || pause(&woken);
            run(&woken, &pace, || tidy_while(&weak, goes_on, &between), tell);
        })?;
    let mut inner = locked(shared);
    let _ = waker.send(());
    inner.tidy = Some(waker);
    Ok(())
}

pub(crate) fn run(
    woken: &Receiver<()>,
    pace: &TidyPace,
    mut tidy: impl FnMut() -> Result<(), Stop>,
    mut tell: impl FnMut(Error),
) {
    let mut wait = pace.quiet;
    let mut since = None;
    loop {
        if since.is_none() && woken.recv().is_err() {
            return;
        }
        let begun = *since.get_or_insert_with(Instant::now);
        let left = wait.max(pace.busy).saturating_sub(begun.elapsed());
        match woken.recv_timeout(wait.min(left)) {
            Ok(()) if !left.is_zero() => continue,
            Err(RecvTimeoutError::Disconnected) => return,
            _ => {}
        }
        since = Some(Instant::now());
        match tidy() {
            Ok(()) => {
                wait = pace.quiet;
                since = None;
            }
            Err(Stop::Woken) => {}
            Err(Stop::Closed) => return,
            Err(Stop::Failed(error)) => {
                if wait == pace.quiet {
                    tell(error);
                }
                wait = (wait * 2).min(pace.longest);
            }
        }
    }
}

fn pause(woken: &Receiver<()>) -> bool {
    std::thread::sleep(BETWEEN);
    matches!(woken.try_recv(), Err(TryRecvError::Empty))
}

#[cfg(test)]
pub(crate) fn tidy(shared: &Weak<Mutex<Inner>>, goes_on: impl FnMut() -> bool) -> Result<(), Stop> {
    tidy_while(shared, goes_on, &|| ())
}

fn tidy_while(
    shared: &Weak<Mutex<Inner>>,
    mut goes_on: impl FnMut() -> bool,
    between: &dyn Fn(),
) -> Result<(), Stop> {
    let mut pause = || goes_on().then_some(()).ok_or(Stop::Woken);
    let mut left = Ok(());
    for document in with(shared, |inner| inner.workspace.loose_documents())? {
        match pack(shared, &document, between) {
            Ok(()) | Err(Stop::Failed(Error::NotFound)) => {}
            Err(Stop::Failed(error)) => left = left.and(Err(Stop::Failed(error))),
            stop => return stop,
        }
        pause()?;
    }
    while with(shared, |inner| inner.workspace.tidy_store())? {
        pause()?;
    }
    left
}

fn pack(shared: &Weak<Mutex<Inner>>, document: &Document, between: &dyn Fn()) -> Result<(), Stop> {
    let taken = with(shared, |inner| inner.workspace.loose_document(document))?;
    let open = || {
        between();
        shared.strong_count() > 0
    };
    let packed = taken.packed_while(open).map_err(Stop::Failed)?;
    let packed = packed.ok_or(Stop::Closed)?;
    with(shared, |inner| {
        if !inner.closing {
            inner.workspace.replace_packed(packed)?;
        }
        Ok(())
    })
}

fn with<T>(
    shared: &Weak<Mutex<Inner>>,
    step: impl FnOnce(&mut Inner) -> Result<T, Error>,
) -> Result<T, Stop> {
    let shared = shared.upgrade().ok_or(Stop::Closed)?;
    let state = state_of(&shared).map_err(Error::Storage);
    let stepped = state.and_then(|mut inner| step(&mut inner));
    stepped.map_err(Stop::Failed)
}
