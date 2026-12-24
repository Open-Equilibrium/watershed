use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use crate::state::{Inner, locked, open_state};

const PAUSE: Duration = Duration::from_secs(1);
const LONGEST_PAUSE: Duration = Duration::from_secs(60);

pub(crate) fn start(shared: &Arc<Mutex<Inner>>) -> std::io::Result<()> {
    let (waker, woken) = channel();
    let weak = Arc::downgrade(shared);
    let thread = std::thread::Builder::new()
        .name("liquid-typing".into())
        .spawn(move || {
            let mut pause = PAUSE;
            run(&woken, || rest(&weak, &mut pause));
        })?;
    let mut inner = locked(shared);
    inner.keep_thread(thread);
    let _ = waker.send(());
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

pub(crate) fn rest(shared: &Weak<Mutex<Inner>>, pause: &mut Duration) -> Option<Duration> {
    let shared = shared.upgrade()?;
    let mut inner = open_state(&shared).ok()?;
    let typing = rest_typing(&mut inner, pause);
    if inner.workspace.last_table_leaves_in() == Some(Duration::ZERO) {
        inner.release_unfollowed();
    }
    let table = inner.workspace.last_table_leaves_in();
    typing.into_iter().chain(table).min()
}

fn rest_typing(inner: &mut Inner, pause: &mut Duration) -> Option<Duration> {
    let held = inner.workspace.typing_held().is_some();
    if !held {
        *pause = PAUSE;
        let left = inner.workspace.typing_rests_in()?;
        if !left.is_zero() {
            return Some(left);
        }
    }
    if inner.finish_typing().is_ok() {
        inner.release_unfollowed();
        return None;
    }
    let next = *pause;
    *pause = (next * 2).min(LONGEST_PAUSE);
    Some(next)
}
