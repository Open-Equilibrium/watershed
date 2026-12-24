use std::time::{Duration, Instant};

use liquid_core::{BlockId, Mutation, PageId, Workspace};

use crate::api::replica::LiquidWorkspace;
use crate::api::workspace::BridgeApplied;
use crate::mirror::Mirror;
use crate::replica_store::Replica;
use crate::state::locked;

impl LiquidWorkspace {
    pub(crate) fn new_app(&self, page: &str, name: &str, files: &[(&str, &str)]) -> String {
        let files = files.iter();
        let create = Mutation::CreateApp {
            page: PageId::parse(page).unwrap(),
            after: None,
            name: name.into(),
            entry: "app.ts".into(),
            files: files
                .map(|(path, text)| (path.to_string(), text.to_string()))
                .collect(),
        };
        let applied: BridgeApplied = self.done(create).unwrap().mirror();
        applied.block.unwrap()
    }

    pub(crate) fn with_core<T>(
        &self,
        run: impl FnOnce(&mut Workspace<Replica>) -> T,
    ) -> Result<T, String> {
        Ok(run(&mut self.state()?.workspace))
    }

    pub(crate) fn rest_nothing(&self) {
        self.rest_last_table(Duration::ZERO);
    }

    pub(crate) fn rest_last_table(&self, stays: Duration) {
        let mut inner = locked(&self.inner);
        inner.workspace.set_resting_bytes(0);
        inner.workspace.set_last_table_stays(stays);
    }

    pub(crate) fn is_loaded(&self, page: &PageId) -> bool {
        locked(&self.inner).workspace.is_loaded(page)
    }

    pub(crate) fn is_table_loaded(&self, table: &BlockId) -> bool {
        locked(&self.inner).workspace.is_table_loaded(table)
    }

    pub(crate) fn app_hosted(&self, block: &BlockId) -> bool {
        locked(&self.inner).workspace.app_hosted(block)
    }

    pub(crate) fn view_drivers(&self) -> usize {
        locked(&self.inner).views.len()
    }

    pub(crate) fn settle_reruns(&self) {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let idle = {
                let inner = locked(&self.inner);
                !inner.runner && !inner.subscriptions.has_ready()
            };
            if idle {
                return;
            }
            assert!(Instant::now() < deadline, "the reruns never settle");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    pub(crate) fn lifecycle_markers(&self) -> usize {
        locked(&self.inner).subscriptions.lifecycle_markers()
    }
}
