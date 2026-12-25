use std::time::{Duration, Instant};

use liquid_core::{ActionId, AppCall, BlockId, Mutation, Origin, PageId, Permission, Workspace};
use serde_json::Value;

use crate::api::replica::LiquidWorkspace;
use crate::api::workspace::BridgeApplied;
use crate::mirror::Mirror;
use crate::replica_store::Replica;
use crate::state::locked;

const PATIENCE: Duration = Duration::from_secs(20);

pub(crate) struct Progress<T> {
    reached: T,
    until: Instant,
}

impl<T: PartialEq> Progress<T> {
    pub(crate) fn from(reached: T) -> Self {
        Self {
            reached,
            until: Instant::now() + PATIENCE,
        }
    }

    pub(crate) fn stopped(&mut self, now: impl FnOnce() -> T) -> bool {
        if Instant::now() < self.until {
            return false;
        }
        let next = Self::from(now());
        std::mem::replace(self, next).reached == self.reached
    }
}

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

    pub(crate) fn run_app_action(&self, page: &str, app: &str, action: &str, args: Value) {
        let (page, app) = (PageId::parse(page).unwrap(), BlockId::parse(app).unwrap());
        self.change_maybe(|workspace, owner| {
            let call = AppCall {
                actor: owner.clone(),
                permission: Permission::Owner,
                origin: Origin::Ui,
            };
            let run = workspace.run_action(&page, &app, &call, action, args)?;
            Ok(run.applied)
        })
        .unwrap();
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

    pub(crate) fn newest_action(&self) -> Option<ActionId> {
        let newest = locked(&self.inner).workspace.history(None, 1).unwrap();
        newest.into_iter().next().map(|action| action.id)
    }

    pub(crate) fn settle_reruns(&self) {
        let mut progress = Progress::from(self.newest_action());
        loop {
            let idle = {
                let inner = locked(&self.inner);
                !inner.runner && !inner.subscriptions.has_ready()
            };
            if idle {
                return;
            }
            assert!(
                !progress.stopped(|| self.newest_action()),
                "the reruns never settle"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    pub(crate) fn lifecycle_markers(&self) -> usize {
        locked(&self.inner).subscriptions.lifecycle_markers()
    }
}
