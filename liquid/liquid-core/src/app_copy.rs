use std::collections::BTreeMap;

use liquid_app_runtime::{AppError, AppErrorKind, Host, ViewRequest};
use serde_json::{Value, json};

use crate::app::Declaration;
use crate::workspace::Workspace;
use crate::{AppBlock, AppCall, AppRuntime, BlockId, Document, Error, MemoryStore, PageId};

pub(crate) const ON_COPY: &str = "the draft's copy, no real data";

pub(crate) struct AppCopy {
    fork: Workspace<MemoryStore>,
    page: PageId,
    block: BlockId,
    call: AppCall,
    pub(crate) watched: BTreeMap<u64, (String, Value)>,
    pub(crate) growth: Option<crate::app_run::Growth>,
    pub(crate) actions: usize,
}

pub(crate) fn error_text(error: Error) -> String {
    liquid_channel::Failure::from(error).error
}

fn refusal(error: Error) -> AppError {
    AppError::new(AppErrorKind::Run, error_text(error))
}

#[derive(Clone)]
pub(crate) struct CopySource {
    pub(crate) documents: Vec<(Document, Vec<u8>)>,
    pub(crate) runtime: AppRuntime,
    pub(crate) page: PageId,
    pub(crate) block: BlockId,
    pub(crate) call: AppCall,
}

impl CopySource {
    pub(crate) fn open(self) -> Result<AppCopy, Error> {
        let mut fork = Workspace::open_unsearched(MemoryStore::holding(self.documents))?;
        fork.set_app_runtime(self.runtime);
        Ok(AppCopy {
            fork,
            page: self.page,
            block: self.block,
            call: self.call,
            watched: BTreeMap::new(),
            growth: None,
            actions: 0,
        })
    }
}

impl AppCopy {
    pub(crate) fn runtime_and_app(&mut self) -> Result<(AppRuntime, AppBlock), Error> {
        let runtime = self.fork.app_runtime()?;
        Ok((runtime, self.fork.app(&self.page, &self.block)?))
    }

    pub(crate) fn reconcile(&mut self, declaration: Value) -> Result<(), Error> {
        let declared = Declaration::read(declaration)?;
        let area = self.fork.app_area(&self.block)?;
        let written = self
            .fork
            .reconcile_app(&self.block, &area, &declared, true, None)?;
        self.fork.rehearse_tables(&self.block, &self.call, written)
    }

    pub(crate) fn query(&mut self, name: &str, args: Value) -> Result<Value, AppError> {
        let mut lease = self
            .fork
            .lease_query(&self.page, &self.block, &self.call, name, args)
            .map_err(refusal)?;
        lease.growth = self.growth.take();
        let run = self.fork.run_lease(&mut lease);
        self.growth = lease.growth.take();
        let (worker, outcome) = run.map_err(refusal)?;
        self.fork
            .finish_query(lease, Some(worker), outcome)
            .map(|run| run.value)
            .map_err(refusal)
    }
}

impl Host for AppCopy {
    fn request(&mut self, request: &Value) -> Result<Value, AppError> {
        match ViewRequest::parse(request)? {
            ViewRequest::Watch { slot, name, args } => {
                self.watched.insert(slot, (name.clone(), args.clone()));
                Ok(json!({"value": self.query(&name, args)?}))
            }
            ViewRequest::Action { name, args, .. } => {
                let value = self
                    .fork
                    .rehearse_action(&self.page, &self.block, &self.call, &name, args)
                    .map_err(refusal)?;
                self.actions += 1;
                Ok(value)
            }
        }
    }
}
