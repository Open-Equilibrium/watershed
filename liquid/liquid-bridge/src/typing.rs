use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use crate::state::{Inner, locked, open_state};

pub(crate) fn start(shared: &Arc<Mutex<Inner>>) -> std::io::Result<()> {
    let (waker, woken) = channel();
    let weak = Arc::downgrade(shared);
    let thread = std::thread::Builder::new()
        .name("liquid-typing".into())
        .spawn(move || run(&woken, || rest(&weak)))?;
    let mut inner = locked(shared);
    inner.keep_thread(thread);
    inner.typing = Some(waker);
    Ok(())
}

fn run(woken: &Receiver<()>, mut rest: impl FnMut() -> Option<Duration>) {
    while woken.recv().is_ok() {
        while let Some(left) = rest() {
            if woken.recv_timeout(left) == Err(RecvTimeoutError::Disconnected) {
                return;
            }
        }
    }
}

fn rest(shared: &Weak<Mutex<Inner>>) -> Option<Duration> {
    let shared = shared.upgrade()?;
    let mut inner = open_state(&shared).ok()?;
    let left = inner.workspace.typing_rests_in()?;
    if left.is_zero() {
        let _ = inner.finish_typing();
        inner.release_unfollowed();
        return None;
    }
    Some(left)
}
