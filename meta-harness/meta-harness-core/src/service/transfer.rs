use std::sync::Arc;
use tokio::sync::OwnedMutexGuard;

use super::{Session, Shared, adoption, agents, carry};
use crate::Thread;
use crate::arrival::{
    self, AutomationTransferStatus as Status,
    transfer::{self, Transfer},
};

pub(super) struct Destination {
    pub thread: Thread,
    serial: OwnedMutexGuard<()>,
    _turn: OwnedMutexGuard<()>,
}

impl Destination {
    pub(super) async fn lock(shared: &Shared, thread: Thread) -> Result<Self, DestinationError> {
        let serial = shared.agents.serial.clone().lock_owned().await;
        let turn = shared.followed.turn(thread.id()).await;
        if Session::destination_root(shared, thread.id()).await? != thread.root || thread.deleted()
        {
            return Err(DestinationError::Temporary(
                "The receiving thread changed.".into(),
            ));
        }
        Ok(Self {
            thread,
            serial,
            _turn: turn,
        })
    }
}

pub(super) async fn submit(
    shared: &Arc<Shared>,
    destination: Destination,
    transfer: Transfer,
) -> Result<Status, String> {
    let known = transfer.accept(&shared.store.db())?;
    if let Some(state) = known {
        if state == Status::Succeeded {
            let waiting = arrival::awaiting_introduction(
                &shared.store.db(),
                destination.thread.id(),
                &transfer.carry.handoff,
            )?;
            if let Some(id) = waiting.filter(|id| !shared.agents.watches(id)) {
                adoption::begin(shared, id, destination.serial).await;
            }
        }
        return Ok(state);
    }
    let own = shared.clone();
    run(
        shared,
        async move { execute(&own, destination, transfer).await },
    )
    .await?;
    Ok(Status::Succeeded)
}

pub(super) async fn run(
    shared: &Shared,
    work: impl Future<Output = Result<(), String>> + Send + 'static,
) -> Result<(), String> {
    carry::detach(shared, work)
        .await
        .map_err(|_| "The transfer was interrupted.")?
}

async fn execute(
    shared: &Arc<Shared>,
    destination: Destination,
    transfer: Transfer,
) -> Result<(), String> {
    let Destination {
        thread,
        serial,
        _turn,
    } = destination;
    let result = adoption::adopt(
        shared,
        &thread.root,
        &thread,
        transfer.carry,
        transfer.sender.access,
        &transfer.job,
        serial,
    )
    .await;
    if result.is_ok() {
        carry::onward(shared, thread.id());
    } else if failed(shared, &transfer.job, thread.id()).is_err() {
        let (own, id) = (shared.clone(), thread.id().to_owned());
        carry::detach(shared, async move {
            let mut stopping = own.stopping.clone();
            carry::retry_until_resumed(&mut stopping, agents::RETRY, || {
                std::future::ready(failed(&own, &transfer.job, &id))
            })
            .await;
        });
        return Err(transfer::PENDING.into());
    }
    result
}

fn failed(shared: &Shared, job: &str, thread: &str) -> Result<(), String> {
    let db = shared.store.db();
    let status = if arrival::unfinished(&db, thread)?.is_some() {
        Status::Unconfirmed
    } else {
        Status::Failed
    };
    transfer::finish(&db, job, status)
}

pub(super) fn resume(shared: &Arc<Shared>) -> Result<(), String> {
    for job in transfer::pending(&shared.store.db())? {
        let own = shared.clone();
        carry::detach(shared, async move {
            let mut stopped = own.stopping.clone();
            carry::retry_until_resumed(&mut stopped, agents::RETRY, || recover(&own, &job)).await;
        });
    }
    Ok(())
}

pub(super) enum DestinationError {
    Temporary(String),
    Lost(&'static str),
}

impl From<String> for DestinationError {
    fn from(error: String) -> Self {
        Self::Temporary(error)
    }
}

impl From<DestinationError> for String {
    fn from(error: DestinationError) -> Self {
        match error {
            DestinationError::Temporary(error) => error,
            DestinationError::Lost(reason) => reason.into(),
        }
    }
}

async fn recover(shared: &Arc<Shared>, job: &str) -> Result<(), String> {
    let Some(transfer) = transfer::load(&shared.store.db(), job)? else {
        return Ok(());
    };
    if !transfer.authorized(&shared.store.db())? {
        return failed(shared, job, &transfer.thread);
    }
    let (sender, thread) = (&transfer.sender, &transfer.thread);
    let destination = Session::received(shared, &sender.client, sender.access, thread).await;
    let destination = match destination {
        Ok(found) => found,
        Err(DestinationError::Temporary(error)) => return Err(error),
        Err(DestinationError::Lost(_)) => return failed(shared, job, &transfer.thread),
    };
    if transfer.accept(&shared.store.db())? != Some(Status::Pending) {
        return Ok(());
    }
    let _ = execute(shared, destination, transfer).await;
    Ok(())
}
