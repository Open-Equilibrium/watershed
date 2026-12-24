use std::collections::HashSet;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use liquid_core::{AppCall, BlockId, Changed, Document, Permission};
use serde_json::Value;

use crate::api::replica::LiquidWorkspace;
use crate::api::workspace::{BridgeChange, BridgeResource, BridgeResourceKind};
use crate::app_view::{self, ViewMsg, ViewThread};
use crate::given::given;
use crate::state::Inner;
use crate::subscriptions::{AppQuery, Rerun, Settled, ViewOutcome};

impl LiquidWorkspace {
    pub(crate) fn watch(
        &self,
        subscription: i64,
        resource: BridgeResource,
        deliver: impl FnMut(BridgeChange) -> bool + Send + 'static,
    ) -> Result<(), String> {
        let mut inner = self.state()?;
        inner
            .subscriptions
            .follow(subscription, resource.normalized(), Box::new(deliver))
    }

    pub(crate) fn watch_app_query(
        &self,
        subscription: i64,
        page: String,
        block: String,
        query: String,
        deliver: impl FnMut(Result<String, String>) -> bool + Send + 'static,
    ) -> Result<(), String> {
        let page = given(&page, "page")?;
        let block = given(&block, "block")?;
        let mut inner = self.state()?;
        let call = inner.owner_call();
        inner.follow_query(
            subscription,
            AppQuery::new(page, block, query, Value::Null, call, Box::new(deliver)),
        )?;
        inner.release_unfollowed();
        Ok(())
    }

    pub(crate) fn watch_app_view(
        &self,
        view: i64,
        page: String,
        block: String,
        role: Option<String>,
        deliver: impl FnMut(ViewOutcome) -> bool + Send + 'static,
    ) -> Result<(), String> {
        let page = given(&page, "page")?;
        let block: BlockId = given(&block, "block")?;
        let permission = match role {
            Some(role) => Permission::Role(given(&role, "role")?),
            None => Permission::Owner,
        };
        let mut inner = self.state()?;
        let call = AppCall {
            permission,
            ..inner.owner_call()
        };
        inner.view_owner.insert(view, block.clone());
        self.send_view(
            &mut inner,
            &block,
            ViewMsg::Open {
                view,
                page,
                block: block.clone(),
                call: Box::new(call),
                deliver: Box::new(deliver),
            },
        )
    }

    #[cfg(test)]
    pub(crate) fn crash_app_view_worker(&self, view: i64) {
        let Ok(inner) = self.state() else {
            return;
        };
        if let Some(driver) = inner
            .view_owner
            .get(&view)
            .and_then(|block| inner.views.get(block))
        {
            let _ = driver.sender.send(ViewMsg::Crash);
        }
    }

    pub(crate) fn send_view(
        &self,
        inner: &mut Inner,
        block: &BlockId,
        message: ViewMsg,
    ) -> Result<(), String> {
        inner
            .view_driver(block, &self.inner)?
            .send(message)
            .map_err(|_| "the App view stopped; open it again".to_owned())
    }
}

impl Inner {
    pub(crate) fn notify_all_of(&mut self, kind: BridgeResourceKind) {
        self.subscriptions.notify(BridgeResource::all_of(kind));
    }

    fn with_shown(&mut self, changed: &[Changed]) -> Vec<Changed> {
        let mut all = changed.to_vec();
        let on_a_page = |change: &Changed| {
            matches!(
                change,
                Changed::Templates | Changed::Views(_) | Changed::Block(..)
            )
        };
        if !changed.iter().any(on_a_page) {
            return all;
        }
        for page in self.subscriptions.pages() {
            let shown = self.workspace.changed_with_template(&page, changed);
            let shown = shown.unwrap_or_else(|_| vec![Changed::Views(page)]);
            all.extend(shown.into_iter().filter(|more| !changed.contains(more)));
        }
        all
    }

    pub(crate) fn notify(&mut self, changed: &[Changed]) {
        if let Some(waker) = self.tidy.as_ref().filter(|_| !changed.is_empty()) {
            let _ = waker.send(());
        }
        let changed = &self.with_shown(changed);
        for change in changed {
            self.subscriptions.notify(BridgeResource::of(change));
            if let Changed::Comments(_, Some(table)) = change {
                let table = Changed::Table(table.clone());
                self.subscriptions.notify(BridgeResource::of(&table));
            }
            if let Changed::Block(_, block) | Changed::App(block) = change
                && let Some(view) = self.views.get(block)
            {
                let _ = view.sender.send(ViewMsg::Changed);
            }
        }
        let due = self.subscriptions.due(changed);
        self.subscriptions.schedule(&due);
    }

    pub(crate) fn follow_query(
        &mut self,
        subscription: i64,
        query: AppQuery,
    ) -> Result<(), String> {
        if self.subscriptions.take_closed(subscription) {
            return Ok(());
        }
        if self.subscriptions.is_open(subscription) {
            return Err(format!("subscription {subscription} is already open"));
        }
        self.subscriptions.start_query(subscription, query);
        Ok(())
    }

    pub(crate) fn view_driver(
        &mut self,
        block: &BlockId,
        shared: &Arc<Mutex<Inner>>,
    ) -> Result<Sender<ViewMsg>, String> {
        if let Some(view) = self.views.get(block) {
            return Ok(view.sender.clone());
        }
        let view = app_view::spawn(Arc::downgrade(shared)).map_err(|error| error.to_string())?;
        let sender = view.sender.clone();
        self.views.insert(block.clone(), view);
        Ok(sender)
    }

    pub(crate) fn take_views(&mut self) -> Vec<ViewThread> {
        self.views.drain().map(|(_, view)| view).collect()
    }

    pub(crate) fn end_view_driver(&mut self, block: &BlockId) {
        if let Some(view) = self.views.remove(block) {
            let _ = view.sender.send(ViewMsg::Shutdown);
            self.keep_thread(view.thread);
        }
        self.release_app(block);
        self.release_unfollowed();
    }

    pub(crate) fn keep_thread(&mut self, thread: JoinHandle<()>) {
        self.threads.retain(|thread| !thread.is_finished());
        self.threads.push(thread);
    }

    pub(crate) fn claim_runner(&mut self) -> bool {
        if self.runner || !self.subscriptions.has_ready() {
            return false;
        }
        self.runner = true;
        true
    }

    pub(crate) fn next_rerun(&mut self) -> Option<Rerun> {
        let next = self.subscriptions.next_ready();
        if next.is_none() {
            self.runner = false;
        }
        next
    }

    pub(crate) fn stop_runner(&mut self) {
        self.runner = false;
    }

    pub(crate) fn complete_rerun(&mut self, subscription: i64, block: &BlockId, run: Settled) {
        self.subscriptions.complete(subscription, run);
        self.release_app(block);
        self.release_unfollowed();
    }

    pub(crate) fn close(&mut self, subscription: i64) {
        match self.subscriptions.take_query(subscription) {
            Some(query) => self.release_app(&query.block),
            None => {
                self.subscriptions.close(subscription);
            }
        }
        self.release_unfollowed();
    }

    pub(crate) fn confirm_query(&mut self, subscription: i64, applied: i64) {
        let applied = u64::try_from(applied).unwrap_or(0);
        if let Some(block) = self.subscriptions.confirm(subscription, applied) {
            self.release_app(&block);
        }
        self.release_unfollowed();
    }

    fn release_app(&mut self, block: &BlockId) {
        if !self.subscriptions.follows_app(block) {
            self.workspace.release_app(block);
        }
    }

    pub(crate) fn release_unfollowed(&mut self) {
        let (subscriptions, workspace) = (&self.subscriptions, &self.workspace);
        self.charted.retain(|block, charted| {
            subscriptions.follows(&charted.page) && workspace.reads_past(&charted.page, block)
        });
        let charted = self.charted.values().flat_map(|chart| &chart.tables);
        let charted: HashSet<&BlockId> = charted.collect();
        let views = &self.views;
        let app = |block: &BlockId| subscriptions.follows_app(block) || views.contains_key(block);
        self.workspace.rest_unkept(|document| match document {
            Document::Page(page) | Document::Comments(page) => subscriptions.follows(page),
            Document::Table(table) => subscriptions.follows_table(table) || charted.contains(table),
            Document::App(block) => app(block),
            _ => true,
        });
        self.workspace.retain_apps(app);
    }
}
