use std::collections::BTreeMap;

use liquid_app_runtime::{AppError, AppErrorKind, Host, ViewRequest};
use serde_json::{Value, json};

use crate::app::Declaration;
use crate::workspace::{Loaded, Workspace};
use crate::{AppBlock, AppCall, AppRuntime, BlockId, Error, MemoryStore, PageId};

pub(crate) struct AppCopy {
    fork: Workspace<MemoryStore>,
    page: PageId,
    block: BlockId,
    call: AppCall,
    pub(crate) watched: BTreeMap<u64, (String, Value)>,
    pub(crate) actions: usize,
}

pub(crate) fn error_text(error: Error) -> String {
    liquid_channel::Failure::from(error).error
}

fn refusal(error: Error) -> AppError {
    AppError::new(AppErrorKind::Run, error_text(error))
}

impl AppCopy {
    pub(crate) fn new(
        fork: Workspace<MemoryStore>,
        page: PageId,
        block: BlockId,
        call: AppCall,
    ) -> Self {
        Self {
            fork,
            page,
            block,
            call,
            watched: BTreeMap::new(),
            actions: 0,
        }
    }

    pub(crate) fn runtime_and_app(&mut self) -> Result<(AppRuntime, AppBlock), Error> {
        let runtime = self.fork.app_runtime()?;
        Ok((runtime, self.fork.app(&self.page, &self.block)?))
    }

    pub(crate) fn reconcile(&mut self, declaration: Value) -> Result<(), Error> {
        let declared = Declaration::read(declaration)?;
        let area = self.fork.app_area(&self.block)?;
        let written = self
            .fork
            .reconcile_app(&self.block, &area, &declared, true)?;
        for (document, doc) in written.new {
            self.fork.docs.insert(document, Loaded::new(doc, 0));
        }
        Ok(())
    }

    pub(crate) fn query(&mut self, name: &str, args: Value) -> Result<Value, AppError> {
        self.fork
            .run_query_with(&self.page, &self.block, &self.call, name, args)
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
            ViewRequest::Action { name, args } => {
                let run = self
                    .fork
                    .run_action(&self.page, &self.block, &self.call, &name, args)
                    .map_err(refusal)?;
                self.actions += 1;
                Ok(run.value)
            }
        }
    }
}
