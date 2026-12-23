use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use liquid_core::Error;

use crate::state::{Inner, locked};

const QUIET: Duration = Duration::from_secs(3);

const BETWEEN: Duration = Duration::from_millis(20);

pub(crate) type Waker = Sender<()>;

pub(crate) fn start(shared: &Arc<Mutex<Inner>>) -> std::io::Result<()> {
    let (waker, woken) = channel();
    let weak = Arc::downgrade(shared);
    let thread = std::thread::Builder::new()
        .name("liquid-tidy".into())
        .spawn(move || run(&weak, &woken))?;
    let mut inner = locked(shared);
    inner.keep_thread(thread);
    let _ = waker.send(());
    inner.tidy = Some(waker);
    Ok(())
}

fn run(shared: &Weak<Mutex<Inner>>, woken: &Receiver<()>) {
    while woken.recv().is_ok() {
        loop {
            match woken.recv_timeout(QUIET) {
                Ok(()) => {}
                Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => {
                    if tidy(shared, || pause(woken)) != Tidied::Woken {
                        break;
                    }
                }
            }
        }
    }
}

fn pause(woken: &Receiver<()>) -> bool {
    std::thread::sleep(BETWEEN);
    matches!(woken.try_recv(), Err(TryRecvError::Empty))
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Tidied {
    Done,
    Woken,
}

pub(crate) fn tidy(shared: &Weak<Mutex<Inner>>, mut goes_on: impl FnMut() -> bool) -> Tidied {
    let Ok(documents) = with(shared, |inner| inner.workspace.loose_documents()) else {
        return Tidied::Done;
    };
    for document in documents {
        let packed = with(shared, |inner| inner.workspace.loose_document(&document))
            .and_then(liquid_core::LooseDocument::packed);
        if let Ok(packed) = packed {
            let _ = with(shared, |inner| inner.workspace.replace_packed(packed));
        }
        if !goes_on() {
            return Tidied::Woken;
        }
    }
    while with(shared, |inner| inner.workspace.tidy_store()).unwrap_or(false) {
        if !goes_on() {
            return Tidied::Woken;
        }
    }
    Tidied::Done
}

fn with<T>(
    shared: &Weak<Mutex<Inner>>,
    step: impl FnOnce(&mut Inner) -> Result<T, Error>,
) -> Result<T, Error> {
    let shared = shared.upgrade().ok_or(Error::NotFound)?;
    let mut inner = shared
        .lock()
        .map_err(|_| Error::Storage(crate::state::STOPPED.into()))?;
    step(&mut inner)
}
