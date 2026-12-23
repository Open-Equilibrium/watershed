use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use liquid_core::{Document, Error};

use crate::message::message;
use crate::state::{Inner, STOPPED, locked};

const BETWEEN: Duration = Duration::from_millis(20);

pub(crate) type Waker = Sender<()>;

pub(crate) struct Pace {
    pub(crate) quiet: Duration,
    pub(crate) longest: Duration,
}

const PACE: Pace = Pace {
    quiet: Duration::from_secs(3),
    longest: Duration::from_secs(600),
};

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Stop {
    Closed,
    Woken,
    Failed(Error),
}

pub(crate) fn start(shared: &Arc<Mutex<Inner>>) -> std::io::Result<()> {
    let (waker, woken) = channel();
    let weak = Arc::downgrade(shared);
    let thread = std::thread::Builder::new()
        .name("liquid-tidy".into())
        .spawn(move || {
            let tell = |error: Error| {
                eprintln!("the replica stays larger than needed: {}", message(error));
            };
            run(&woken, &PACE, || tidy(&weak, || pause(&woken)), tell);
        })?;
    let mut inner = locked(shared);
    inner.keep_thread(thread);
    let _ = waker.send(());
    inner.tidy = Some(waker);
    Ok(())
}

pub(crate) fn run(
    woken: &Receiver<()>,
    pace: &Pace,
    mut tidy: impl FnMut() -> Result<(), Stop>,
    mut tell: impl FnMut(Error),
) {
    let mut wait = pace.quiet;
    let mut waiting = false;
    loop {
        if !waiting && woken.recv().is_err() {
            return;
        }
        waiting = true;
        match woken.recv_timeout(wait) {
            Ok(()) => continue,
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
        }
        match tidy() {
            Ok(()) => {
                wait = pace.quiet;
                waiting = false;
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

pub(crate) fn tidy(
    shared: &Weak<Mutex<Inner>>,
    mut goes_on: impl FnMut() -> bool,
) -> Result<(), Stop> {
    let mut pause = || goes_on().then_some(()).ok_or(Stop::Woken);
    let mut left = Ok(());
    for document in with(shared, |inner| inner.workspace.loose_documents())? {
        match pack(shared, &document) {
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

fn pack(shared: &Weak<Mutex<Inner>>, document: &Document) -> Result<(), Stop> {
    let taken = with(shared, |inner| inner.workspace.loose_document(document))?;
    let packed = taken.packed().map_err(Stop::Failed)?;
    with(shared, |inner| inner.workspace.replace_packed(packed)).map(drop)
}

fn with<T>(
    shared: &Weak<Mutex<Inner>>,
    step: impl FnOnce(&mut Inner) -> Result<T, Error>,
) -> Result<T, Stop> {
    let shared = shared.upgrade().ok_or(Stop::Closed)?;
    let step = match shared.lock() {
        Ok(mut inner) => step(&mut inner),
        Err(_) => Err(Error::Storage(STOPPED.into())),
    };
    step.map_err(Stop::Failed)
}
