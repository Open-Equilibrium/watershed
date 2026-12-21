use std::sync::{Arc, Mutex};

use liquid_app_runtime::{AppError, AppErrorKind, Host};
use liquid_core::{BlockId, QueryLease};
use serde_json::Value;

use crate::message::message;
use crate::state::{Inner, STOPPED, locked};
use crate::subscriptions::{Rerun, Settled};

const ABANDONED: &str = "the App query stopped";

pub(crate) fn start(shared: &Arc<Mutex<Inner>>) {
    let runner = Arc::clone(shared);
    match std::thread::Builder::new()
        .name("liquid-app-reruns".into())
        .spawn(move || drain(runner))
    {
        Ok(thread) => locked(shared).keep_thread(thread),
        Err(_) => locked(shared).stop_runner(),
    }
}

fn drain(shared: Arc<Mutex<Inner>>) {
    drain_with(shared, execute);
}

pub(crate) fn drain_with(
    shared: Arc<Mutex<Inner>>,
    run: impl Fn(&Arc<Mutex<Inner>>, &Rerun) -> Settled,
) {
    loop {
        let next = locked(&shared).next_rerun();
        let Some(rerun) = next else {
            return;
        };
        let mut taken = Taken {
            shared: &shared,
            rerun: Some((rerun.subscription, rerun.block.clone())),
        };
        let outcome = run(&shared, &rerun);
        taken.rerun = None;
        locked(&shared).complete_rerun(rerun.subscription, &rerun.block, outcome);
    }
}

struct Taken<'a> {
    shared: &'a Arc<Mutex<Inner>>,
    rerun: Option<(i64, BlockId)>,
}

impl Drop for Taken<'_> {
    fn drop(&mut self) {
        let Some((subscription, block)) = self.rerun.take() else {
            return;
        };
        let mut inner = locked(self.shared);
        inner.complete_rerun(subscription, &block, (None, Err(ABANDONED.to_owned())));
        inner.stop_runner();
        let claimed = inner.claim_runner();
        drop(inner);
        if claimed {
            start(self.shared);
        }
    }
}

fn execute(shared: &Arc<Mutex<Inner>>, rerun: &Rerun) -> Settled {
    let query = rerun.query.as_str();
    let leased = shared
        .lock()
        .map_err(|_| STOPPED.to_owned())
        .and_then(|mut inner| {
            inner
                .workspace
                .lease_query(
                    &rerun.page,
                    &rerun.block,
                    &rerun.call,
                    query,
                    rerun.args.clone(),
                )
                .map_err(message)
        });
    let mut lease = match leased {
        Ok(lease) => lease,
        Err(error) => return (None, Err(error)),
    };
    let mut worker = match lease.prepare() {
        Ok(worker) => worker,
        Err(error) => return (None, Err(message(error))),
    };
    let outcome = {
        let mut host = Reads {
            shared,
            lease: &mut lease,
        };
        worker.call_with(
            &format!("queries.{query}"),
            std::slice::from_ref(&rerun.args),
            &mut host,
        )
    };
    let reads = lease.reads().to_vec();
    let finished = shared
        .lock()
        .map_err(|_| STOPPED.to_owned())
        .and_then(|mut inner| {
            inner
                .workspace
                .finish_query(lease, Some(worker), outcome)
                .map_err(message)
        });
    match finished {
        Ok(run) => (Some(run.reads), Ok(run.value.to_string())),
        Err(error) => (Some(reads), Err(error)),
    }
}

struct Reads<'a> {
    shared: &'a Arc<Mutex<Inner>>,
    lease: &'a mut QueryLease,
}

impl Host for Reads<'_> {
    fn request(&mut self, request: &Value) -> Result<Value, AppError> {
        let mut inner = self
            .shared
            .lock()
            .map_err(|_| AppError::new(AppErrorKind::Worker, STOPPED))?;
        inner.workspace.query_read(self.lease, request)
    }
}
