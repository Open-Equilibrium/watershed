use std::sync::{Arc, Mutex};

use liquid_app_runtime::{AppError, AppErrorKind, Host};
use liquid_core::{Actor, AppCall, BlockId, Origin, PageId, Permission, QueryLease};
use serde_json::Value;

use crate::api::replica::{Inner, STOPPED};
use crate::api::workspace::message;

pub(crate) fn spawn(shared: Arc<Mutex<Inner>>) {
    let fallback = Arc::clone(&shared);
    let started = std::thread::Builder::new()
        .name("liquid-app-reruns".into())
        .spawn(move || drain(shared));
    if started.is_err()
        && let Ok(mut inner) = fallback.lock()
    {
        inner.stop_runner();
    }
}

fn drain(shared: Arc<Mutex<Inner>>) {
    loop {
        let Ok(mut inner) = shared.lock() else {
            return;
        };
        let Some((subscription, page, block, query)) = inner.next_rerun() else {
            return;
        };
        drop(inner);
        let run = execute(&shared, &page, &block, &query);
        let Ok(mut inner) = shared.lock() else {
            return;
        };
        inner.complete_rerun(subscription, &block, run);
    }
}

fn execute(
    shared: &Arc<Mutex<Inner>>,
    page: &PageId,
    block: &BlockId,
    query: &str,
) -> Result<(Vec<BlockId>, String), String> {
    let mut lease = {
        let mut inner = shared.lock().map_err(|_| STOPPED.to_owned())?;
        let call = AppCall {
            actor: Actor::Person(inner.workspace.owner().clone()),
            permission: Permission::Owner,
            origin: Origin::Ui,
        };
        inner
            .workspace
            .lease_query(page, block, &call, query)
            .map_err(message)?
    };
    let mut worker = lease.prepare().map_err(message)?;
    let outcome = {
        let mut host = Reads {
            shared,
            lease: &mut lease,
        };
        worker.call_with(&format!("queries.{query}"), &[], &mut host)
    };
    let mut inner = shared.lock().map_err(|_| STOPPED.to_owned())?;
    let run = inner
        .workspace
        .finish_query(lease, Some(worker), outcome)
        .map_err(message)?;
    Ok((run.reads, run.value.to_string()))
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
