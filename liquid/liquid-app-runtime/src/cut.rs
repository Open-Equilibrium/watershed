use crate::{
    AppError,
    error::{limit, worker},
};
use std::{
    cell::RefCell,
    sync::mpsc::{Receiver, RecvTimeoutError},
    time::{Duration, Instant},
};

const LOOK: Duration = Duration::from_millis(20);
const QUICK: Duration = Duration::from_millis(3);

type Cut = Box<dyn Fn() -> Option<AppError>>;

thread_local! {
    static CUTS: RefCell<Vec<Cut>> = const { RefCell::new(Vec::new()) };
}

struct Within;

impl Drop for Within {
    fn drop(&mut self) {
        drop(CUTS.with_borrow_mut(Vec::pop));
    }
}

fn cut_by<T>(cut: Cut, work: impl FnOnce() -> T) -> T {
    CUTS.with_borrow_mut(|cuts| cuts.push(cut));
    let _within = Within;
    work()
}

pub fn until<T>(over: impl Fn() -> bool + 'static, work: impl FnOnce() -> T) -> T {
    let cut = move || over().then(|| worker("Liquid ended the work of this App"));
    cut_by(Box::new(cut), work)
}

pub fn at_most<T>(wait: Duration, work: impl FnOnce() -> T) -> T {
    let end = Instant::now() + wait;
    let late = move || {
        let seconds = wait.as_secs_f32();
        let told = format!("one check, press or picture of an App takes at most {seconds} seconds");
        (Instant::now() >= end).then(|| limit(told))
    };
    cut_by(Box::new(late), work)
}

pub(crate) fn check() -> Result<(), AppError> {
    CUTS.with_borrow(|cuts| cuts.iter().find_map(|cut| cut()))
        .map_or(Ok(()), Err)
}

pub(crate) fn receive<T>(
    from: &Receiver<T>,
    deadline: Instant,
    late: impl FnOnce() -> AppError,
    waits: &mut dyn FnMut(),
) -> Result<Option<T>, AppError> {
    let look = match CUTS.with_borrow(Vec::is_empty) {
        true => Duration::MAX,
        false => LOOK,
    };
    let mut quick = true;
    loop {
        check()?;
        let left = deadline.saturating_duration_since(Instant::now());
        match from.recv_timeout(left.min(if quick { QUICK } else { look })) {
            Ok(received) => return Ok(Some(received)),
            Err(RecvTimeoutError::Disconnected) => return Ok(None),
            Err(RecvTimeoutError::Timeout) if Instant::now() >= deadline => return Err(late()),
            Err(RecvTimeoutError::Timeout) if quick => {
                quick = false;
                waits();
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}
