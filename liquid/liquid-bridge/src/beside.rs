use std::sync::Arc;

use liquid_core::{Actor, Applied, Error, ImportProgress, Workspace};

use crate::api::replica::LiquidWorkspace;
use crate::message::message;
use crate::replica_store::Replica;
use crate::stage::{Stage, stale};
use crate::state::{Settles, State, open_state};

type Draft = Workspace<Replica>;

const LARGE: usize = 64;

pub(crate) fn if_large(size: usize) -> Option<ImportProgress> {
    (size >= LARGE).then(ImportProgress::default)
}

impl LiquidWorkspace {
    pub(crate) fn beside<'a, T: Settles>(
        &'a self,
        mut inner: State<'a>,
        large: Option<ImportProgress>,
        mut change: impl FnMut(&mut Draft, &Actor) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let owner = inner.owner();
        if let Some(progress) = large
            && inner.changing.upgrade().is_none()
        {
            let progress = Arc::new(progress);
            inner.changing = Arc::downgrade(&progress);
            for _ in 0..3 {
                if inner.closing {
                    return Err(stale());
                }
                if inner.workspace.typing_held().is_some() {
                    break;
                }
                let stage =
                    Stage::start(&self.inner, inner.workspace.storage(), (*progress).clone())?;
                let mut work = inner.workspace.beside(stage)?;
                drop(inner);
                let result = change(&mut work, &owner);
                inner = open_state(&self.inner).map_err(Error::Storage)?;
                progress.goes_on()?;
                if inner.closing {
                    return Err(stale());
                }
                let typing = inner.workspace.typing_document();
                if !inner.workspace.still_current(&work) || work.storage().stage()?.overlaps(typing)
                {
                    drop(inner);
                    drop(work);
                    inner = self.writable()?;
                    continue;
                }
                if result.is_ok() {
                    let save = |live: &mut _, work: &mut Replica| work.stage()?.publish(live);
                    inner.workspace.publish(&mut work, save)?;
                } else {
                    inner.workspace.remember_refusals(&mut work);
                }
                let done = inner.settle(result);
                drop(inner);
                return done;
            }
            progress.goes_on()?;
        }
        let result = change(&mut inner.workspace, &owner);
        inner.settle(result)
    }

    pub(crate) fn large_with<T>(
        &self,
        large: Option<ImportProgress>,
        change: impl FnMut(&mut Draft, &Actor) -> Result<(Option<Applied>, T), Error>,
    ) -> Result<T, String> {
        self.writable()
            .and_then(|inner| self.beside(inner, large, change))
            .map(|(_, shown)| shown)
            .map_err(message)
    }
}
