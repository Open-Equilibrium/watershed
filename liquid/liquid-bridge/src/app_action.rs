use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use liquid_app_runtime::{AppError, AppErrorKind, Host};
use liquid_core::{ActionRun, AppLease, AppLoad, Error, OpenedApp};
use liquid_storage::Watch;
use serde_json::Value;

use crate::message::message;
use crate::stage::stale;
use crate::state::{Inner, State, open_state, state_of};

const TRIES: usize = 3;
const HOLDS: Duration = Duration::from_millis(20);

pub(crate) fn act<T, E: From<Error>>(
    shared: &Arc<Mutex<Inner>>,
    asked: bool,
    lease: impl Fn(&mut Inner) -> Result<AppLease, E>,
    done: impl FnOnce(&mut Inner, ActionRun) -> Result<T, E>,
) -> Result<T, E> {
    let mut tries = 0;
    loop {
        let mut inner = state_of(shared).map_err(Error::Storage)?;
        let alone = tries == TRIES || inner.workspace.typing_held().is_some();
        let watch = inner.workspace.storage().disk()?.watch();
        let leased = lease(&mut inner);
        if leased.is_err() {
            inner.release_unfollowed();
        }
        let mut turn = Turn {
            shared,
            lease: leased?,
            inner: Some(inner),
            watch,
            alone,
            stale: false,
            held: Duration::ZERO,
            since: Instant::now(),
        };
        if !turn.lease.is_ready() {
            turn.leave();
        }
        let prepared = turn.lease.prepare().map(|mut worker| {
            let (export, args) = turn.lease.export();
            let outcome = worker.call_with(&export, &[args], &mut turn);
            (worker, outcome)
        });
        turn.enter()?;
        let Turn {
            inner,
            mut lease,
            stale,
            ..
        } = turn;
        let mut inner = inner.expect("entered above");
        if stale {
            let worker = prepared.ok().map(|(worker, _)| worker);
            inner.workspace.keep_host(&mut lease, worker);
            tries += 1;
            continue;
        }
        let run = prepared.and_then(|(worker, outcome)| {
            let workspace = &mut inner.workspace;
            workspace.finish_action(lease, Some(worker), outcome, asked)
        });
        let done = run.map_err(E::from).and_then(|run| done(&mut inner, run));
        inner.release_unfollowed();
        return done;
    }
}

struct Turn<'a> {
    shared: &'a Arc<Mutex<Inner>>,
    lease: AppLease,
    inner: Option<State<'a>>,
    watch: Watch,
    alone: bool,
    stale: bool,
    held: Duration,
    since: Instant,
}

impl Turn<'_> {
    fn enter(&mut self) -> Result<&mut Inner, Error> {
        if self.inner.is_none() {
            let mut inner = state_of(self.shared).map_err(Error::Storage)?;
            self.since = Instant::now();
            let used = self.lease.uses();
            self.stale |= used.is_some_and(|used| self.watch.overlaps(used, false))
                || !inner.workspace.still_holds(&self.lease);
            if !self.stale {
                inner.workspace.set_back(&mut self.lease);
            }
            self.inner = Some(inner);
        }
        Ok(self.inner.as_mut().expect("entered above"))
    }

    fn leave(&mut self) {
        if !self.alone
            && let Some(mut inner) = self.inner.take()
        {
            self.held += self.since.elapsed();
            if !self.stale {
                inner.workspace.set_aside(&mut self.lease);
            }
        }
    }
}

impl Host for Turn<'_> {
    fn request(&mut self, request: &Value) -> Result<Value, AppError> {
        let broken = |error: Error| AppError::new(AppErrorKind::Run, message(error));
        self.enter().map_err(broken)?;
        if self.stale {
            self.leave();
            return Err(broken(stale()));
        }
        let inner = self.inner.as_mut().expect("entered above");
        let answer = inner.workspace.answer_app(&mut self.lease, request);
        if self.held + self.since.elapsed() > HOLDS {
            self.leave();
        }
        answer
    }

    fn waits(&mut self) {
        self.leave();
    }
}

pub(crate) fn load_ahead<E>(
    shared: &Arc<Mutex<Inner>>,
    app: impl FnOnce(&mut Inner) -> Result<Option<AppLoad>, E>,
) -> Option<Arc<OpenedApp>> {
    let load = app(&mut *open_state(shared).ok()?).ok()??;
    let opened = Arc::new(load.run());
    let mut inner = open_state(shared).ok()?;
    inner.workspace.expect_app(&opened);
    Some(opened)
}
