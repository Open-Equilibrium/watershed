use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use liquid_app_runtime::SentTree;
use liquid_core::{
    AgentProfileId, Applied, BlockId, BlockTurn, Changed, Error, LocalModel, Mutation, PageId,
    Permission, ProposalId,
};
use serde_json::{Value, json};

use crate::answers::Asked;
use crate::app_action::load_ahead;
use crate::app_view::ViewMsg;
use crate::channel::Channel;
use crate::frb_generated::StreamSink;
use crate::given::given;
use crate::keys::REPLICA_KEYS;
use crate::life::Life;
use crate::message::message;
use crate::mirror::{Mirror, applied};
use crate::pieces::Pieces;
use crate::state::{Inner, names_files, stamped};
use crate::stream::attach_results;
use crate::threads;

use super::automation::BridgeRan;
use super::hosts::computer_name;
use super::local_model::built_in_model;
use super::workspace::{
    BridgeAnswer, BridgeAppDrops, BridgeAppFonts, BridgeAppPicture, BridgeAppView, BridgeApplied,
    BridgeChange, BridgeMutation, BridgeMutationKind, BridgeQuery, BridgeQueryKind, BridgeResource,
};

#[flutter_rust_bridge::frb(opaque)]
pub struct LiquidWorkspace {
    pub(crate) inner: Arc<Mutex<Inner>>,
    pub(crate) created: bool,
    pub(crate) read_only: bool,
    pub(crate) channel: Option<Channel>,
    pub(crate) channel_notice: Option<String>,
    pub(crate) liq_notice: Option<String>,
    pub(crate) registry: Option<PathBuf>,
    pub(crate) owns_threads: bool,
    pub(crate) window: u32,
    pub(crate) life: Life,
    pub(crate) model: Option<Arc<dyn LocalModel>>,
    pub(crate) pieces: Pieces,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BridgeCleanup {
    pub workspace: String,
    pub store: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BridgeUnopenedWhy {
    Missing,
    Newer,
    Older,
    Deleting,
    Held,
    NoKey,
    WrongKey,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BridgeUnopened {
    pub why: BridgeUnopenedWhy,
    pub text: String,
    pub untouched: bool,
}

pub fn workspace_trash_key_unavailable(dir: String) -> bool {
    LiquidWorkspace::trash_key_unavailable(Path::new(&dir), &REPLICA_KEYS)
}

impl LiquidWorkspace {
    pub fn open(
        dir: String,
        week_begins: i64,
        create: bool,
    ) -> Result<LiquidWorkspace, BridgeUnopened> {
        let dir = Path::new(&dir);
        let mut workspace = Self::open_local(dir, &REPLICA_KEYS, create)?;
        workspace.state()?.workspace.begin_weeks(week_begins);
        workspace.serve_or_note(
            liquid_channel::socket_path().and_then(|path| Ok((path, crate::threads::folder()?))),
        );
        workspace.point_liq();
        if let Some(model) = built_in_model() {
            workspace.attach_model(model, &computer_name());
        }
        Ok(workspace)
    }

    pub fn stop_change(&self) {
        if let Ok(inner) = self.inner.lock()
            && let Some(progress) = inner.changing.upgrade()
        {
            progress.cancel();
        }
    }

    pub fn channel_notice(&self) -> Option<String> {
        self.channel_notice.clone()
    }

    pub fn liq_notice(&self) -> Option<String> {
        self.liq_notice.clone()
    }

    #[flutter_rust_bridge::frb(sync)]
    pub fn built_in_agent(&self) -> String {
        liquid_core::LIQUID_AI.to_owned()
    }

    pub fn adopt_file(dir: String, file: String) -> Result<(), String> {
        Self::adopt_with(Path::new(&dir), Path::new(&file), &REPLICA_KEYS)
    }

    pub fn trash_workspace(&self, from: String, to: String) -> Result<(), String> {
        self.move_open(Path::new(&from), Path::new(&to))
    }

    pub fn restore_workspace(from: String, to: String) -> Result<(), String> {
        Self::restore_folder(Path::new(&from), Path::new(&to))
    }

    pub fn delete_trashed_workspace(
        dir: String,
        resume: bool,
        removed: Option<BridgeCleanup>,
    ) -> Result<Option<BridgeCleanup>, String> {
        Self::empty_trashed(Path::new(&dir), &REPLICA_KEYS, resume, removed.as_ref())
    }

    pub fn delete_older(
        dir: String,
        removed: Option<BridgeCleanup>,
    ) -> Result<Option<BridgeCleanup>, String> {
        Self::delete_older_with(Path::new(&dir), &REPLICA_KEYS, removed.as_ref())
    }

    pub fn apply(&self, mutation: BridgeMutation) -> Result<BridgeApplied, String> {
        use BridgeMutationKind::{
            ApplyAppDraft, BindAppConnection, ChangeValues, EditSection, LinkRow,
            RestoreAppVersion, SetAppDraftConnection, SetAutomationOn, SetCell,
        };
        let guarded = matches!(
            mutation.kind,
            ApplyAppDraft | RestoreAppVersion | SetAutomationOn
        );
        let _opened = match mutation.kind {
            ApplyAppDraft | BindAppConnection | RestoreAppVersion | SetAppDraftConnection => {
                let change = mutation.to_core()?;
                load_ahead(&self.inner, |inner| inner.workspace.app_to_write(&change))
            }
            _ => None,
        };
        if mutation.named.is_some() || guarded {
            let mut change = mutation.to_core()?;
            return self
                .change_at(|workspace, owner| {
                    workspace.check_edit(
                        mutation.version,
                        &mut change,
                        mutation.field.as_deref(),
                    )?;
                    let request = liquid_core::Request {
                        actor: owner.clone(),
                        origin: liquid_core::Origin::Ui,
                        mutation: change,
                    };
                    workspace.apply_named(request, mutation.named.as_deref().unwrap_or_default())
                })
                .map(stamped)
                .or_else(|error| match error {
                    Error::NoChange => Ok(applied(String::new())),
                    error => Err(message(error)),
                });
        }
        let done = match mutation.kind {
            LinkRow => self.link_row(&mutation),
            ChangeValues if names_files(&mutation) => self.change_files(&mutation),
            _ => self.mutate_at(mutation.to_core()?, Some(&mutation)),
        };
        match (done, mutation.kind) {
            (Err(Error::NoChange), ChangeValues | EditSection | LinkRow | SetCell) => {
                Ok(applied(String::new()))
            }
            (done, _) => done.map(stamped).map_err(message),
        }
    }

    pub fn press(
        &self,
        table: String,
        row: String,
        field: String,
    ) -> Result<Vec<BridgeRan>, String> {
        let (table, row) = (given(&table, "table")?, given(&row, "row")?);
        let field = given(&field, "field")?;
        let mut inner = self.writable().map_err(message)?;
        let owner = inner.owner();
        let ran = inner.workspace.press(&owner, &table, &row, &field);
        inner.settle(ran).map(Mirror::mirror).map_err(message)
    }

    pub fn test(&self, automation: String) -> Result<BridgeRan, String> {
        let automation = given(&automation, "automation")?;
        let mut inner = self.writable().map_err(message)?;
        let owner = inner.owner();
        let ran = inner.workspace.test(&owner, &automation);
        inner.settle(ran).map(Mirror::mirror).map_err(message)
    }

    pub fn approve(
        &self,
        proposal: String,
        told: Option<String>,
    ) -> Result<Option<String>, String> {
        let proposal: ProposalId = given(&proposal, "proposal")?;
        let told = told.as_deref();
        match self.change(|workspace, owner| {
            workspace.approve_told(owner, &Permission::Owner, &proposal, told)
        }) {
            Ok(applied) => Ok(Some(acted(applied))),
            Err(Error::Loses) => Ok(None),
            Err(error) => Err(message(error)),
        }
    }

    pub fn deny(&self, proposal: String) -> Result<String, String> {
        let proposal: ProposalId = given(&proposal, "proposal")?;
        self.change(|workspace, owner| workspace.deny(owner, &Permission::Owner, &proposal))
            .map(acted)
            .map_err(message)
    }

    pub fn allow_agent_grant(
        &self,
        host: String,
        thread: String,
        profile: String,
        role: String,
        area: Option<String>,
        expires: Option<i64>,
    ) -> Result<String, String> {
        let registered = self
            .registry
            .as_deref()
            .and_then(|registry| threads::profile_on(registry, &host, &thread));
        self.done(Mutation::AllowAgentGrant {
            host,
            thread,
            profile: registered.unwrap_or_else(|| AgentProfileId::new(profile)),
            role: given(&role, "role")?,
            area: given(&area, "area")?,
            expires,
        })
        .map(acted)
    }

    pub fn deny_agent_grant(&self, host: String, thread: String) -> Result<String, String> {
        self.done(Mutation::DenyAgentGrant { host, thread })
            .map(acted)
    }

    pub fn revoke_agent_grant(&self, host: String, thread: String) -> Result<String, String> {
        self.done(Mutation::RevokeAgentGrant { host, thread })
            .map(acted)
    }

    pub fn block_turns(
        &self,
        page: String,
        views: Vec<String>,
    ) -> Result<Vec<(BlockTurn, bool)>, String> {
        let page = given(&page, "page")?;
        let views = crate::given::each_given(&views, "view")?;
        self.ask(|workspace| workspace.block_turns(&page, &views))
    }

    #[flutter_rust_bridge::frb(sync)]
    pub fn was_created(&self) -> bool {
        self.created
    }

    pub fn local_id(&self) -> Result<String, String> {
        let inner = self.state()?;
        let (_, id) = inner.session.as_ref().ok_or("No open Workspace")?;
        Ok(id.clone())
    }

    pub fn web_store(&self) -> Result<String, String> {
        let inner = self.writable().map_err(message)?;
        let (lock, id) = inner.session.as_ref().ok_or("No open Workspace")?;
        lock.web_store(id)
    }

    pub fn remembered(&self, key: String) -> Result<Option<String>, String> {
        self.ask(|workspace| workspace.remembered(&key))
    }

    pub fn remember(&self, key: String, value: Option<String>) -> Result<(), String> {
        self.ask(|workspace| workspace.remember(&key, value.as_deref()))
    }

    pub fn favorites(&self) -> Result<Vec<String>, String> {
        self.ask(|workspace| workspace.favorites())
    }

    pub fn keep_favorite(&self, id: String, value: Option<String>) -> Result<(), String> {
        self.ask(|workspace| workspace.keep_favorite(id, value))
    }

    pub fn day_began(&self) -> Result<(), String> {
        let mut inner = self.state()?;
        inner.notify(&[Changed::Today]);
        self.compute_values(&mut inner, |workspace| workspace.day_began())
    }

    pub fn query(&self, query: BridgeQuery) -> Result<BridgeAnswer, String> {
        let asked = Asked::new(&query)?;
        let mut _opened = None;
        match query.kind {
            BridgeQueryKind::App if query.view.is_none() => {
                let (page, block) = (given(&query.page, "page")?, given(&query.block, "block")?);
                let to_read = |inner: &mut Inner| inner.workspace.app_to_read(&page, &block);
                _opened = load_ahead(&self.inner, to_read);
            }
            BridgeQueryKind::Chart => return asked.chart(self),
            BridgeQueryKind::ChartMoves => return asked.chart_moves(self),
            _ => {}
        }
        let mut inner = self.state()?;
        let mut answer = asked.answer(&mut inner.workspace, self.registry.as_deref());
        if let (BridgeQueryKind::Workspace, Ok(answer)) = (query.kind, &mut answer) {
            answer.unsaved = inner.workspace.tell_held().map(message);
        }
        if let Ok(answer) = &mut answer {
            answer.revision = inner.workspace.edit_revision();
        }
        if matches!(
            query.kind,
            BridgeQueryKind::Section
                | BridgeQueryKind::Code
                | BridgeQueryKind::Math
                | BridgeQueryKind::BlockMarkdown
        ) && let Ok(answer) = &mut answer
        {
            let resource = BridgeResource::of(&Changed::Block(
                given(&query.page, "page")?,
                given(&query.block, "block")?,
            ));
            answer
                .drawn_from
                .push(inner.subscriptions.standing(resource));
        }
        inner.release_unfollowed();
        answer
    }

    pub fn subscribe(
        &self,
        subscription: i64,
        resource: BridgeResource,
        sink: StreamSink<BridgeChange>,
    ) -> Result<(), String> {
        let refused = sink.clone();
        let watched = self.watch(subscription, resource, move |change| {
            sink.add(change).is_ok()
        });
        if let Err(error) = watched {
            let _ = refused.add_error(error);
        }
        Ok(())
    }

    pub fn close(&self, subscription: i64) {
        if let Ok(mut inner) = self.state() {
            inner.close(subscription);
        }
    }

    pub fn open_app_view(
        &self,
        view: i64,
        page: String,
        block: String,
        role: Option<String>,
        sink: StreamSink<BridgeAppView>,
    ) -> Result<(), String> {
        attach_results(sink, |mut deliver| {
            let mut sent = SentTree::default();
            self.watch_app_view(view, page, block, role, move |outcome| {
                deliver(Ok(outcome.mirror(&mut sent)))
            })
        })
    }

    pub fn send_app_event(&self, view: i64, handler_id: i64, value: String) -> Result<(), String> {
        let mut value: Value = serde_json::from_str(&value).map_err(|error| error.to_string())?;
        let event = value.as_object_mut();
        let interval = event.and_then(|event| event.remove("interval")).is_some();
        let handler = u64::try_from(handler_id).map_err(|error| error.to_string())?;
        let mut inner = self.state()?;
        let block = inner
            .view_owner
            .get(&view)
            .cloned()
            .ok_or_else(|| "the App view is not open".to_owned())?;
        let tick = interval.then(|| Arc::new(()));
        if let Some(tick) = &tick {
            let timer = (view, value["opened"].as_u64(), handler);
            inner.ticks.retain(|_, tick| tick.strong_count() > 0);
            if inner.ticks.contains_key(&timer) {
                return Ok(());
            }
            inner.ticks.insert(timer, Arc::downgrade(tick));
        }
        let asked = inner
            .views
            .get(&block)
            .filter(|_| value["sent"].is_object());
        let asked = asked.and_then(|view| view.asked.upgrade());
        self.send_view(
            &mut inner,
            &block,
            ViewMsg::Event {
                tick,
                asked,
                view,
                handler,
                value,
            },
        )
    }

    pub fn confirm_app_view(&self, view: i64, applied: i64) {
        let Ok(mut inner) = self.state() else {
            return;
        };
        let Some(block) = inner.view_owner.get(&view).cloned() else {
            return;
        };
        let applied = u64::try_from(applied).unwrap_or(0);
        let _ = self.send_view(&mut inner, &block, ViewMsg::Confirm { view, applied });
    }

    pub fn close_app_view(&self, view: i64) {
        let Ok(mut inner) = self.state() else {
            return;
        };
        let Some(block) = inner.view_owner.remove(&view) else {
            return;
        };
        let _ = self.send_view(&mut inner, &block, ViewMsg::Close { view });
        if !inner.view_owner.values().any(|owner| *owner == block) {
            inner.end_view_driver(&block);
        }
    }

    pub fn app_files(&self, page: String, block: String) -> Result<String, String> {
        let (page, block) = app_at(&page, &block)?;
        let app = self.ask(|workspace| workspace.app(&page, &block))?;
        Ok(json!({"entry": app.entry, "files": app.files.described()}).to_string())
    }

    pub fn app_fonts(
        &self,
        page: String,
        block: String,
        files: Vec<String>,
        held: Vec<String>,
    ) -> Result<BridgeAppFonts, String> {
        let (page, block) = app_at(&page, &block)?;
        let app = self.ask(|workspace| workspace.app(&page, &block))?;
        let runtime = self.ask(|workspace| workspace.app_runtime())?;
        let family = runtime.font_family(&app, &files, &held, |font| self.asset_bytes(font));
        family.map(|family| family.mirror()).map_err(message)
    }

    pub fn app_picture(
        &self,
        page: String,
        block: String,
        path: String,
    ) -> Result<Option<BridgeAppPicture>, String> {
        let (page, block) = app_at(&page, &block)?;
        let app = self.ask(|workspace| workspace.app(&page, &block))?;
        let Some((asset, (width, height))) = app.files.picture(&path) else {
            return Ok(None);
        };
        let bytes = self.asset_bytes(asset).map_err(message)?;
        Ok(Some(BridgeAppPicture {
            bytes,
            width: width.into(),
            height: height.into(),
        }))
    }

    pub fn app_drops(
        &self,
        page: String,
        block: String,
        version: Option<String>,
    ) -> Result<BridgeAppDrops, String> {
        let (page, block) = app_at(&page, &block)?;
        let version = version.map(|id| given(&Some(id), "version")).transpose()?;
        let _opened = load_ahead(&self.inner, |inner| {
            let to_apply = inner
                .workspace
                .app_to_apply(&page, &block, version.as_ref());
            to_apply.map(Some)
        });
        self.ask(|workspace| workspace.app_drops(&page, &block, version.as_ref()))
            .map(Mirror::mirror)
    }
}

fn app_at(page: &String, block: &String) -> Result<(PageId, BlockId), String> {
    Ok((given(page, "page")?, given(block, "block")?))
}

fn acted(applied: Applied) -> String {
    applied.action.mirror()
}
