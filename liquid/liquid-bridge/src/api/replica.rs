use std::collections::HashMap;
use std::fs::{File, TryLockError};
use std::ops::{Deref, DerefMut};
use std::path::Path;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;

use liquid_app_runtime::Confinement;
use liquid_core::{
    Actor, AgentProfileId, AppCall, AppRuntime, Applied, AreaId, AutomationId, BlockId, Changed,
    Created, Document, Error, FieldId, Found, GroupUnit, Mutation, Origin, PageId, Permission,
    PersonId, ProposalId, Ran, Request, RoleId, RowId, RowQuery, Workspace,
};
use liquid_storage::Sqlite;

use crate::app_view::{self, ViewMsg, ViewThread};
use crate::channel::Channel;
use crate::replica_store::Replica;
use crate::stream::attach_results;
use crate::threads;

use super::automation::{BridgeRan, BridgeWorkspaceAutomation};
use super::calculation::BridgeLine;
use super::chart::BridgeChart;
use super::database::{
    BridgeCell, BridgeDatabase, BridgeGroup, BridgeGroupUnit, BridgeRow, BridgeTab, computed,
    filter, filters, sorts, totals,
};
use super::drawing::BridgeDrawing;
use super::media::BridgeMedia;
use super::role::{BridgeAgentRole, BridgeAllows, BridgeRole, BridgeRoleAllows};
use super::section::BridgeParagraph;
use super::workspace::{
    BridgeAgentGrant, BridgeAnswer, BridgeApp, BridgeAppEntry, BridgeAppView, BridgeApplied,
    BridgeArea, BridgeChange, BridgeDependent, BridgeFound, BridgeHit, BridgeMutation, BridgePage,
    BridgeProposal, BridgeQuery, BridgeQueryKind, BridgeResource, BridgeShown, BridgeTable,
    BridgeView, follows, id, message, window,
};
use crate::frb_generated::StreamSink;
use crate::keys::{DATABASE_FILE, Keychain, Keys, held_key, random_hex, replica_key};
use crate::subscriptions::{AppQuery, Rerun, Settled, Subscriptions, ViewOutcome};
use serde_json::{Value, json};

#[flutter_rust_bridge::frb(opaque)]
pub struct LiquidWorkspace {
    pub(crate) inner: Arc<Mutex<Inner>>,
    pub(crate) read_only: bool,
    pub(crate) channel: Option<Channel>,
    pub(crate) channel_notice: Option<String>,
    pub(crate) liq_notice: Option<String>,
    pub(crate) registry: Option<std::path::PathBuf>,
    pub(crate) owns_threads: bool,
}

impl Drop for LiquidWorkspace {
    fn drop(&mut self) {
        if !self.owns_threads {
            return;
        }
        self.channel = None;
        let views = lock_inner(&self.inner).take_views();
        for view in &views {
            let _ = view.sender.send(ViewMsg::Shutdown);
        }
        for view in views {
            let _ = view.thread.join();
        }
        loop {
            let threads = lock_inner(&self.inner).take_threads();
            if threads.is_empty() {
                break;
            }
            for thread in threads {
                let _ = thread.join();
            }
        }
        lock_inner(&self.inner).close_replica();
    }
}

fn lock_inner(shared: &Arc<Mutex<Inner>>) -> MutexGuard<'_, Inner> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

struct ReplicaLock(File);

pub(crate) fn state_of(shared: &Arc<Mutex<Inner>>) -> Result<State<'_>, String> {
    let guard = shared.lock().map_err(|_| STOPPED.to_string())?;
    Ok(State {
        guard: Some(guard),
        shared,
    })
}

pub(crate) struct State<'a> {
    guard: Option<MutexGuard<'a, Inner>>,
    shared: &'a Arc<Mutex<Inner>>,
}

impl Deref for State<'_> {
    type Target = Inner;

    fn deref(&self) -> &Inner {
        self.guard.as_deref().expect("the guard is held until drop")
    }
}

impl DerefMut for State<'_> {
    fn deref_mut(&mut self) -> &mut Inner {
        self.guard
            .as_deref_mut()
            .expect("the guard is held until drop")
    }
}

impl Drop for State<'_> {
    fn drop(&mut self) {
        let Some(mut guard) = self.guard.take() else {
            return;
        };
        let claimed = guard.claim_runner();
        drop(guard);
        if claimed {
            crate::app_query::start(self.shared);
        }
    }
}

pub(crate) struct Inner {
    pub(crate) workspace: Workspace<Replica>,
    pub(crate) subscriptions: Subscriptions,
    runner: bool,
    views: HashMap<BlockId, ViewThread>,
    threads: Vec<JoinHandle<()>>,
    view_owner: HashMap<i64, BlockId>,
    _lock: Option<ReplicaLock>,
}

impl Drop for ReplicaLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

fn open_lock(path: &Path) -> Result<File, String> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(
        &mut options,
        rustix::fs::OFlags::NOFOLLOW.bits() as i32,
    );
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::custom_flags(&mut options, 0x0020_0000);
    let lock = options
        .open(path)
        .map_err(|error| format!("the replica lock {}: {error}", path.display()))?;
    let plain = lock
        .metadata()
        .map_err(|error| error.to_string())?
        .is_file();
    if !plain {
        return Err(format!(
            "the replica lock {} is no plain file",
            path.display()
        ));
    }
    Ok(lock)
}

const LOCK_PATIENCE: std::time::Duration = std::time::Duration::from_millis(500);

fn has_data(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|metadata| metadata.len() > 0)
}

fn sidecar(path: &Path, suffix: &str) -> std::path::PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

const CHOSEN: &str = ".chosen-";

fn sweep_staging(dir: &Path, keep: Option<&Path>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let keep = keep.and_then(|file| std::fs::canonicalize(file).ok());
    let prefix = format!("{DATABASE_FILE}{CHOSEN}");
    for entry in entries.flatten() {
        let name = entry.file_name();
        let staged = name
            .to_str()
            .and_then(|name| name.strip_prefix(prefix.as_str()))
            .is_some_and(|hex| {
                hex.len() == 32 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            });
        let kept = keep.as_deref().is_some_and(|file| {
            std::fs::canonicalize(entry.path()).is_ok_and(|folder| file.starts_with(folder))
        });
        if staged && !kept && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

fn take_lock(lock: &File) -> Result<(), String> {
    let since = std::time::Instant::now();
    loop {
        match lock.try_lock() {
            Ok(()) => return Ok(()),
            Err(TryLockError::WouldBlock) if since.elapsed() < LOCK_PATIENCE => {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(TryLockError::WouldBlock) => {
                return Err("another Liquid session holds this replica".into());
            }
            Err(TryLockError::Error(error)) => return Err(error.to_string()),
        }
    }
}

fn installed_app_runtime() -> Result<AppRuntime, Error> {
    let executable = std::env::current_exe().map_err(|error| Error::App(error.to_string()))?;
    app_runtime_beside(&executable)
}

pub(crate) fn app_runtime_beside(executable: &Path) -> Result<AppRuntime, Error> {
    if !cfg!(target_os = "macos") {
        return Err(Error::App("Apps need macOS for now".into()));
    }
    let program = liquid_app_runtime::worker_program(executable)
        .ok()
        .filter(|program| program.is_file())
        .ok_or_else(|| Error::App("the App worker is missing from the app".into()))?;
    Ok(AppRuntime {
        program,
        confinement: Confinement::Seatbelt,
    })
}

#[cfg(test)]
impl LiquidWorkspace {
    pub(crate) fn with_core<T>(
        &self,
        run: impl FnOnce(&mut Workspace<Replica>) -> T,
    ) -> Result<T, String> {
        Ok(run(&mut self.state()?.workspace))
    }
}

pub(crate) const STOPPED: &str =
    "the Workspace stopped after an internal error; quit and reopen Liquid";

impl LiquidWorkspace {
    pub(super) fn state(&self) -> Result<State<'_>, String> {
        state_of(&self.inner)
    }

    pub fn open(dir: String) -> Result<LiquidWorkspace, String> {
        let dir = Path::new(&dir);
        std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
        let mut workspace = Self::open_with(dir, &Keychain)?;
        workspace.serve_or_note(liquid_channel::socket_path());
        workspace.point_liq();
        Ok(workspace)
    }

    pub(crate) fn shared(inner: Arc<Mutex<Inner>>) -> Self {
        Self {
            inner,
            read_only: false,
            channel: None,
            channel_notice: None,
            liq_notice: None,
            registry: None,
            owns_threads: false,
        }
    }

    pub(crate) fn serve_or_note(&mut self, path: Result<std::path::PathBuf, String>) {
        let reason = match path {
            Ok(path) => match self.serve(&path) {
                Ok(()) => return,
                Err(reason) => {
                    let _ = std::fs::write(liquid_channel::off_path(&path), &reason);
                    reason
                }
            },
            Err(reason) => reason,
        };
        self.channel_notice = Some(reason);
    }

    pub fn channel_notice(&self) -> Option<String> {
        self.channel_notice.clone()
    }

    pub(crate) fn registered_profile(&self, thread: &str) -> Option<AgentProfileId> {
        threads::profile_of(self.registry.as_deref()?, thread)
    }

    pub(crate) fn point_liq(&mut self) {
        self.liq_notice = match liquid_channel::liq_link() {
            Ok(link) => match std::env::current_exe() {
                Ok(executable) => {
                    crate::channel::link_liq(&link, &executable.with_file_name("liq"))
                }
                Err(error) => Some(format!("Liquid could not link liq: {error}")),
            },
            Err(reason) => Some(format!("Liquid could not link liq: {reason}")),
        };
    }

    pub fn liq_notice(&self) -> Option<String> {
        self.liq_notice.clone()
    }

    #[flutter_rust_bridge::frb(sync)]
    pub fn built_in_agent(&self) -> String {
        liquid_core::LIQUID_AI.to_owned()
    }

    pub fn missing_file(dir: String) -> Result<Option<String>, String> {
        Self::missing_with(Path::new(&dir), &Keychain)
    }

    pub fn adopt_file(dir: String, file: String) -> Result<(), String> {
        Self::adopt_with(Path::new(&dir), Path::new(&file), &Keychain)
    }

    #[flutter_rust_bridge::frb(ignore)]
    pub(crate) fn missing_with(dir: &Path, keys: &dyn Keys) -> Result<Option<String>, String> {
        let path = dir.join(DATABASE_FILE);
        if has_data(&path) || held_key(dir, keys)?.is_none() {
            return Ok(None);
        }
        Ok(Some(path.display().to_string()))
    }

    #[flutter_rust_bridge::frb(ignore)]
    pub(crate) fn adopt_with(dir: &Path, file: &Path, keys: &dyn Keys) -> Result<(), String> {
        let lock = open_lock(&dir.join("replica.lock"))?;
        take_lock(&lock)?;
        sweep_staging(dir, Some(file));
        let path = dir.join(DATABASE_FILE);
        if has_data(&path) {
            return Err(format!("the Workspace file {} is present", path.display()));
        }
        let key = held_key(dir, keys)?
            .ok_or_else(|| "the keychain holds no key for this Workspace".to_string())?;
        let staging = dir.join(format!("{DATABASE_FILE}{CHOSEN}{}", random_hex()?));
        std::fs::create_dir(&staging).map_err(|error| error.to_string())?;
        let adopted = Self::stage(&staging, file, &key, &path);
        let _ = std::fs::remove_dir_all(&staging);
        adopted
    }

    fn stage(staging: &Path, file: &Path, key: &[u8; 32], path: &Path) -> Result<(), String> {
        let staged = staging.join(DATABASE_FILE);
        Sqlite::snapshot(file, key, &staged)
            .map_err(|error| format!("the chosen file {}: {}", file.display(), message(error)))?;
        Sqlite::open(&staged, key)
            .map_err(message)
            .and_then(|disk| {
                Workspace::open(Replica::Disk(disk))
                    .map(drop)
                    .map_err(message)
            })
            .map_err(|error| format!("the chosen file is not this Workspace's: {error}"))?;
        let _ = std::fs::remove_file(sidecar(path, "-wal"));
        let _ = std::fs::remove_file(sidecar(path, "-shm"));
        std::fs::rename(&staged, path).map_err(|error| error.to_string())
    }

    #[flutter_rust_bridge::frb(ignore)]
    pub(crate) fn open_with(dir: &Path, keys: &dyn Keys) -> Result<LiquidWorkspace, String> {
        Self::open_at(dir, keys, installed_app_runtime)
    }

    #[flutter_rust_bridge::frb(ignore)]
    pub(crate) fn open_at(
        dir: &Path,
        keys: &dyn Keys,
        runtime: impl Fn() -> Result<AppRuntime, Error> + Send + Sync + 'static,
    ) -> Result<LiquidWorkspace, String> {
        std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
        let lock = open_lock(&dir.join("replica.lock"))?;
        take_lock(&lock)?;
        sweep_staging(dir, None);
        let path = dir.join(DATABASE_FILE);
        let key = replica_key(dir, keys, has_data(&path))?;
        let disk = Replica::Disk(Sqlite::open(&path, &key).map_err(message)?);
        let mut workspace = match Workspace::open(disk) {
            Ok(workspace) => workspace,
            Err(Error::NotFound) => {
                let store = Replica::Disk(Sqlite::open(&path, &key).map_err(message)?);
                Workspace::create(PersonId::new(random_hex()?), store).map_err(message)?
            }
            Err(error) => return Err(message(error)),
        };
        workspace.set_app_runtime_source(runtime);
        Ok(Self {
            inner: Arc::new(Mutex::new(Inner {
                workspace,
                subscriptions: Subscriptions::default(),
                runner: false,
                views: HashMap::new(),
                threads: Vec::new(),
                view_owner: HashMap::new(),
                _lock: Some(ReplicaLock(lock)),
            })),
            read_only: false,
            channel: None,
            channel_notice: None,
            liq_notice: None,
            registry: None,
            owns_threads: true,
        })
    }

    #[flutter_rust_bridge::frb(ignore)]
    pub(crate) fn version(documents: Vec<(Document, Vec<u8>)>) -> Result<LiquidWorkspace, String> {
        let store = Replica::Version(Box::new(liquid_core::MemoryStore::holding(documents)));
        let mut workspace = Workspace::open(store).map_err(message)?;
        workspace.set_app_runtime_source(installed_app_runtime);
        Ok(Self {
            inner: Arc::new(Mutex::new(Inner {
                workspace,
                subscriptions: Subscriptions::default(),
                runner: false,
                views: HashMap::new(),
                threads: Vec::new(),
                view_owner: HashMap::new(),
                _lock: None,
            })),
            read_only: true,
            channel: None,
            channel_notice: None,
            liq_notice: None,
            registry: None,
            owns_threads: true,
        })
    }

    #[flutter_rust_bridge::frb(ignore)]
    pub(crate) fn change(
        &self,
        change: impl FnOnce(&mut Workspace<Replica>, &Actor) -> Result<Applied, Error>,
    ) -> Result<String, Error> {
        if self.read_only {
            return Err(Error::NotAllowed);
        }
        let mut inner = self.state().map_err(Error::Storage)?;
        let actor = Actor::Person(inner.workspace.owner().clone());
        let applied = change(&mut inner.workspace, &actor);
        if let Ok(applied) = &applied {
            inner.notify(&applied.changed);
        }
        inner.release_unfollowed();
        applied.map(|applied| applied.action.to_string())
    }

    #[flutter_rust_bridge::frb(ignore)]
    pub(crate) fn change_maybe(
        &self,
        change: impl FnOnce(&mut Workspace<Replica>, &Actor) -> Result<Option<Applied>, Error>,
    ) -> Result<bool, String> {
        let mut done = false;
        let outcome = self.change(|workspace, actor| match change(workspace, actor)? {
            Some(applied) => {
                done = true;
                Ok(applied)
            }
            None => Err(Error::NoChange),
        });
        match outcome {
            Ok(_) => Ok(done),
            Err(Error::NoChange) => Ok(false),
            Err(error) => Err(message(error)),
        }
    }

    pub fn apply(&self, mutation: BridgeMutation) -> Result<BridgeApplied, String> {
        self.apply_core(mutation.to_core()?)
    }

    #[flutter_rust_bridge::frb(ignore)]
    pub(crate) fn apply_core(&self, mutation: Mutation) -> Result<BridgeApplied, String> {
        let actor = Actor::Person(self.state()?.workspace.owner().clone());
        self.apply_as(actor, Origin::Ui, mutation)
    }

    #[flutter_rust_bridge::frb(ignore)]
    pub(crate) fn apply_as(
        &self,
        actor: Actor,
        origin: Origin,
        mutation: Mutation,
    ) -> Result<BridgeApplied, String> {
        if self.read_only {
            return Err("a version is read-only".into());
        }
        let mut inner = self.state()?;
        let result = inner.workspace.apply(Request {
            actor,
            origin,
            mutation,
        });
        let applied = match result {
            Ok(applied) => applied,
            Err(error) => {
                inner.release_unfollowed();
                return Err(message(error));
            }
        };
        let changed: Vec<Changed> = applied
            .changed
            .iter()
            .chain(applied.ran.iter().flat_map(|ran| &ran.changed))
            .cloned()
            .collect();
        inner.notify(&changed);
        inner.release_unfollowed();
        let mut answer = BridgeApplied {
            action: applied.action.to_string(),
            area: None,
            page: None,
            block: None,
            view: None,
            field: None,
            row: None,
            option: None,
            tab: None,
            elements: Vec::new(),
            line: None,
            automation: None,
            role: None,
            ran: applied.ran.into_iter().map(BridgeRan::of).collect(),
        };
        match applied.created {
            Some(Created::Area(area)) => answer.area = Some(area.to_string()),
            Some(Created::Page(page)) => answer.page = Some(page.to_string()),
            Some(Created::Block { block, view }) => {
                answer.block = Some(block.to_string());
                answer.view = Some(view.to_string());
            }
            Some(Created::Table(table) | Created::Code(table)) => {
                answer.block = Some(table.to_string());
            }
            Some(Created::Field(field)) => answer.field = Some(field.to_string()),
            Some(Created::Row(row)) => answer.row = Some(row.to_string()),
            Some(Created::Option(option)) => answer.option = Some(option.to_string()),
            Some(Created::Tab(tab)) => answer.tab = Some(tab.to_string()),
            Some(Created::Line(line)) => answer.line = Some(line.to_string()),
            Some(Created::Automation(automation)) => {
                answer.automation = Some(automation.to_string());
            }
            Some(Created::Role(role)) => answer.role = Some(role.to_string()),
            Some(
                Created::Source(_)
                | Created::Sources(_)
                | Created::SourceTab(_)
                | Created::Proposal(_),
            ) => {}
            Some(Created::Elements(elements)) => {
                answer.elements = elements.iter().map(ToString::to_string).collect();
            }
            None => {}
        }
        Ok(answer)
    }

    pub fn press(
        &self,
        table: String,
        row: String,
        field: String,
    ) -> Result<Vec<BridgeRan>, String> {
        let table = id(&Some(table), BlockId::parse, "table")?;
        let row = id(&Some(row), RowId::parse, "row")?;
        let field = id(&Some(field), FieldId::parse, "field")?;
        let mut inner = self.state()?;
        let actor = Actor::Person(inner.workspace.owner().clone());
        let ran = inner.workspace.press(&actor, &table, &row, &field);
        inner.reported(ran)
    }

    pub fn test(&self, automation: String) -> Result<BridgeRan, String> {
        let automation = id(&Some(automation), AutomationId::parse, "automation")?;
        let mut inner = self.state()?;
        let actor = Actor::Person(inner.workspace.owner().clone());
        let ran = inner
            .workspace
            .test(&actor, &automation)
            .map(|ran| vec![ran]);
        Ok(inner.reported(ran)?.remove(0))
    }

    pub fn approve(&self, proposal: String) -> Result<String, String> {
        let proposal = id(&Some(proposal), ProposalId::parse, "proposal")?;
        self.change(|workspace, actor| workspace.approve(actor, &Permission::Owner, &proposal))
            .map_err(message)
    }

    pub fn deny(&self, proposal: String) -> Result<String, String> {
        let proposal = id(&Some(proposal), ProposalId::parse, "proposal")?;
        self.change(|workspace, actor| workspace.deny(actor, &Permission::Owner, &proposal))
            .map_err(message)
    }

    pub fn allow_agent_grant(
        &self,
        thread: String,
        profile: String,
        role: String,
        area: Option<String>,
        expires: Option<i64>,
    ) -> Result<String, String> {
        let role = id(&Some(role), RoleId::parse, "role")?;
        let area = area
            .map(|area| id(&Some(area), AreaId::parse, "area"))
            .transpose()?;
        let profile = self
            .registered_profile(&thread)
            .unwrap_or_else(|| AgentProfileId::new(profile));
        self.change(|workspace, actor| {
            workspace.apply(Request {
                actor: actor.clone(),
                origin: Origin::Ui,
                mutation: Mutation::AllowAgentGrant {
                    thread,
                    profile,
                    role,
                    area,
                    expires,
                },
            })
        })
        .map_err(message)
    }

    pub fn deny_agent_grant(&self, thread: String) -> Result<String, String> {
        self.grant_change(Mutation::DenyAgentGrant { thread })
    }

    pub fn revoke_agent_grant(&self, thread: String) -> Result<String, String> {
        self.grant_change(Mutation::RevokeAgentGrant { thread })
    }

    fn grant_change(&self, mutation: Mutation) -> Result<String, String> {
        self.change(|workspace, actor| {
            workspace.apply(Request {
                actor: actor.clone(),
                origin: Origin::Ui,
                mutation,
            })
        })
        .map_err(message)
    }

    pub fn remembered(&self, key: String) -> Result<Option<String>, String> {
        self.state()?.workspace.remembered(&key).map_err(message)
    }

    pub fn remember(&self, key: String, value: Option<String>) -> Result<(), String> {
        let mut inner = self.state()?;
        inner
            .workspace
            .remember(&key, value.as_deref())
            .map_err(message)
    }

    pub fn query(&self, query: BridgeQuery) -> Result<BridgeAnswer, String> {
        let mut inner = self.state()?;
        let (start, limit) = window(query.start, query.limit)?;
        let result = Self::read(
            &mut inner.workspace,
            self.registry.as_deref(),
            &query,
            start,
            limit,
        );
        inner.release_unfollowed();
        result
    }

    fn read(
        workspace: &mut Workspace<Replica>,
        registry: Option<&Path>,
        query: &BridgeQuery,
        start: usize,
        limit: usize,
    ) -> Result<BridgeAnswer, String> {
        let mut answer = BridgeAnswer {
            dependents: Vec::new(),
            apps: Vec::new(),
            app: None,
            proposals: Vec::new(),
            agent_grants: Vec::new(),
            agent_roles: Vec::new(),
            formulas: Vec::new(),
            areas: Vec::new(),
            pages: Vec::new(),
            views: Vec::new(),
            count: 0,
            arranged: false,
            text: None,
            section: Vec::new(),
            language: None,
            media: None,
            drawing: None,
            database: None,
            rows: Vec::new(),
            groups: Vec::new(),
            hits: Vec::new(),
            tables: Vec::new(),
            shown: Vec::new(),
            icon: None,
            lines: Vec::new(),
            totals: Vec::new(),
            chart: None,
            follows: Vec::new(),
            automations: Vec::new(),
            roles: Vec::new(),
            allows: Vec::new(),
        };
        match query.kind {
            BridgeQueryKind::Workspace => {
                let (name, icon) = workspace.name_and_icon().map_err(message)?;
                answer.text = Some(name);
                answer.icon = Some(icon);
            }
            BridgeQueryKind::Areas => {
                let areas = workspace.areas().map_err(message)?;
                answer.count = areas.len() as i64;
                answer.areas = areas
                    .into_iter()
                    .skip(start)
                    .take(limit)
                    .map(|area| BridgeArea {
                        id: area.id.to_string(),
                        name: area.name,
                    })
                    .collect();
            }
            BridgeQueryKind::Pages => {
                let area = id(&query.area, AreaId::parse, "area")?;
                let pages = match query.page {
                    Some(_) => workspace
                        .page_entry(&area, &id(&query.page, PageId::parse, "page")?)
                        .map_err(message)?
                        .into_iter()
                        .collect(),
                    None => workspace.pages(&area).map_err(message)?,
                };
                answer.count = pages.len() as i64;
                answer.pages = pages
                    .into_iter()
                    .skip(start)
                    .take(limit)
                    .map(|page| BridgePage {
                        id: page.id.to_string(),
                        parent: page.parent.map(|parent| parent.to_string()),
                        title: page.title,
                        icon: page.icon,
                        template: page.template,
                        protected: page.protected,
                    })
                    .collect();
            }
            BridgeQueryKind::Views => {
                let page = id(&query.page, PageId::parse, "page")?;
                answer.count = workspace.view_count(&page).map_err(message)? as i64;
                answer.arranged = workspace.arranged(&page).map_err(message)?;
                answer.views = workspace
                    .views(&page, start, limit)
                    .map_err(message)?
                    .into_iter()
                    .map(BridgeView::of)
                    .collect();
            }
            BridgeQueryKind::Section => {
                let page = id(&query.page, PageId::parse, "page")?;
                let block = id(&query.block, BlockId::parse, "block")?;
                answer.section = workspace
                    .section(&page, &block)
                    .map_err(message)?
                    .unwrap_or_default()
                    .iter()
                    .map(BridgeParagraph::of)
                    .collect();
            }
            BridgeQueryKind::TableDependents => {
                let block = id(&query.block, BlockId::parse, "block")?;
                answer.dependents = workspace
                    .table_dependents(&block)
                    .map_err(message)?
                    .into_iter()
                    .map(BridgeDependent::of)
                    .collect();
            }
            BridgeQueryKind::BlockMarkdown => {
                let page = id(&query.page, PageId::parse, "page")?;
                let block = id(&query.block, BlockId::parse, "block")?;
                answer.text = Some(workspace.block_markdown(&page, &block).map_err(message)?);
            }
            BridgeQueryKind::Code => {
                let page = id(&query.page, PageId::parse, "page")?;
                let block = id(&query.block, BlockId::parse, "block")?;
                if let Some(code) = workspace.code(&page, &block).map_err(message)? {
                    answer.text = Some(code.text);
                    answer.language = Some(code.language);
                }
            }
            BridgeQueryKind::Math => {
                let page = id(&query.page, PageId::parse, "page")?;
                let block = id(&query.block, BlockId::parse, "block")?;
                answer.text = workspace.math(&page, &block).map_err(message)?;
            }
            BridgeQueryKind::Media => {
                let page = id(&query.page, PageId::parse, "page")?;
                let block = id(&query.block, BlockId::parse, "block")?;
                answer.media = workspace
                    .media(&page, &block)
                    .map_err(message)?
                    .map(BridgeMedia::of);
            }
            BridgeQueryKind::Drawing => {
                let page = id(&query.page, PageId::parse, "page")?;
                let block = id(&query.block, BlockId::parse, "block")?;
                let pages = u32::try_from(start).unwrap_or(u32::MAX)
                    ..u32::try_from(start.saturating_add(limit)).unwrap_or(u32::MAX);
                answer.drawing = workspace
                    .drawing(&page, &block, pages)
                    .map_err(message)?
                    .map(BridgeDrawing::of);
            }
            BridgeQueryKind::Calculation => {
                let page = id(&query.page, PageId::parse, "page")?;
                let block = id(&query.block, BlockId::parse, "block")?;
                if let Some(calculation) = workspace.calculation(&page, &block).map_err(message)? {
                    answer.follows = follows(&calculation.uses);
                    answer.lines = calculation.lines.into_iter().map(BridgeLine::of).collect();
                }
            }
            BridgeQueryKind::Chart => {
                let page = id(&query.page, PageId::parse, "page")?;
                let block = id(&query.block, BlockId::parse, "block")?;
                if let Some(chart) = workspace.chart(&page, &block).map_err(message)? {
                    answer.follows = follows(&chart.uses);
                    answer.chart = Some(BridgeChart::of(chart));
                }
            }
            BridgeQueryKind::Database => {
                let block = id(&query.block, BlockId::parse, "block")?;
                answer.database = workspace
                    .database(&block)
                    .map_err(message)?
                    .map(BridgeDatabase::of);
            }
            BridgeQueryKind::Rows => {
                let block = id(&query.block, BlockId::parse, "block")?;
                let rows = workspace
                    .rows(&block, &row_query(query, start, limit)?)
                    .map_err(message)?;
                answer.totals = computed(&rows.totals);
                answer.follows = follows(&rows.uses);
                answer.count = rows.count as i64;
                answer.rows = rows.rows.into_iter().map(BridgeRow::of).collect();
            }
            BridgeQueryKind::Search => {
                let text = query.search.as_deref().unwrap_or_default();
                for (found, shown) in [
                    (Found::Page, BridgeFound::Page),
                    (Found::Table, BridgeFound::Table),
                    (Found::Text, BridgeFound::Text),
                    (Found::Source, BridgeFound::Source),
                    (Found::Row, BridgeFound::Row),
                    (Found::Media, BridgeFound::Media),
                ] {
                    for hit in workspace.search(text, found, limit).map_err(message)? {
                        answer.hits.push(BridgeHit {
                            found: shown,
                            id: hit.id,
                            page: hit.page.map(|page| page.to_string()),
                            text: hit.text,
                        });
                    }
                }
            }
            BridgeQueryKind::Groups => {
                let block = id(&query.block, BlockId::parse, "block")?;
                let field = id(&query.field, FieldId::parse, "field")?;
                answer.groups = workspace
                    .groups(&block, &row_query(query, start, limit)?, &field)
                    .map_err(message)?
                    .into_iter()
                    .map(|group| BridgeGroup {
                        value: BridgeCell::of(&group.value),
                        count: group.count as i64,
                        totals: computed(&group.totals),
                        rows: group.rows.into_iter().map(BridgeRow::of).collect(),
                    })
                    .collect();
            }
            BridgeQueryKind::Tables => {
                let tables = workspace.tables().map_err(message)?;
                answer.count = tables.len() as i64;
                answer.tables = tables
                    .into_iter()
                    .skip(start)
                    .take(limit)
                    .map(|table| BridgeTable {
                        id: table.id.to_string(),
                        area: table.area.to_string(),
                        name: table.name,
                        icon: table.icon,
                        protected: table.protected,
                    })
                    .collect();
            }
            BridgeQueryKind::Automations => {
                let automations = workspace.automations().map_err(message)?;
                answer.count = automations.len() as i64;
                answer.automations = automations
                    .into_iter()
                    .skip(start)
                    .take(limit)
                    .map(BridgeWorkspaceAutomation::of)
                    .collect();
            }
            BridgeQueryKind::Apps => {
                answer.apps = workspace
                    .apps()
                    .map_err(message)?
                    .into_iter()
                    .map(|app| BridgeAppEntry {
                        id: app.id.to_string(),
                        page: app.page.to_string(),
                        name: app.name,
                    })
                    .collect();
            }
            BridgeQueryKind::App => {
                let page = id(&query.page, PageId::parse, "page")?;
                let block = id(&query.block, BlockId::parse, "block")?;
                answer.app = Some(BridgeApp::of(
                    workspace.app_summary(&page, &block).map_err(message)?,
                ));
            }
            BridgeQueryKind::Roles => {
                let roles = workspace.roles().map_err(message)?;
                answer.count = roles.len() as i64;
                answer.roles = roles
                    .into_iter()
                    .skip(start)
                    .take(limit)
                    .map(BridgeRole::of)
                    .collect();
            }
            BridgeQueryKind::Proposals => {
                answer.proposals = workspace
                    .proposals()
                    .map_err(message)?
                    .into_iter()
                    .map(BridgeProposal::of)
                    .collect();
            }
            BridgeQueryKind::AgentGrants => {
                answer.agent_grants = workspace
                    .agent_grants()
                    .map_err(message)?
                    .into_iter()
                    .map(|mut grant| {
                        if let Some(folder) = registry
                            && let Some(profile) = threads::profile_of(folder, &grant.thread)
                        {
                            grant.profile = profile;
                        }
                        BridgeAgentGrant::of(grant)
                    })
                    .collect();
            }
            BridgeQueryKind::AgentRoles => {
                answer.agent_roles = workspace
                    .agent_roles()
                    .map_err(message)?
                    .into_iter()
                    .map(|(agent, role)| BridgeAgentRole {
                        agent: agent.to_string(),
                        role: role.to_string(),
                    })
                    .collect();
            }
            BridgeQueryKind::Formulas => {
                let block = id(&query.block, BlockId::parse, "block")?;
                let values = workspace.formula_last_values(&block).map_err(message)?;
                answer.formulas = computed(&values);
            }
            BridgeQueryKind::Allows => {
                let block = id(&query.block, BlockId::parse, "block")?;
                for role in workspace.roles().map_err(message)? {
                    let allows = workspace.allows(&role.id, &block).map_err(message)?;
                    answer.allows.push(BridgeRoleAllows {
                        role: role.id.to_string(),
                        allows: BridgeAllows::of(allows),
                    });
                }
            }
            BridgeQueryKind::TableViews => {
                let block = id(&query.block, BlockId::parse, "block")?;
                let shown = workspace.table_views(&block).map_err(message)?;
                answer.count = shown.len() as i64;
                let mut listed = Vec::new();
                for (page, view) in shown.into_iter().skip(start).take(limit) {
                    let Some(shown) = workspace.view(&page, &view).map_err(message)? else {
                        continue;
                    };
                    listed.push(BridgeShown {
                        page: page.to_string(),
                        view: view.to_string(),
                        title: shown.title,
                        tabs: shown.tabs.iter().map(BridgeTab::of).collect(),
                    });
                }
                answer.shown = listed;
            }
        }
        Ok(answer)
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

    #[flutter_rust_bridge::frb(ignore)]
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

    pub fn close(&self, subscription: i64) {
        let Ok(mut inner) = self.state() else {
            return;
        };
        inner.close(subscription);
    }

    pub fn subscribe_app_query(
        &self,
        subscription: i64,
        page: String,
        block: String,
        query: String,
        sink: StreamSink<String>,
    ) -> Result<(), String> {
        attach_results(sink, |deliver| {
            self.watch_app_query(subscription, page, block, query, deliver)
        })
    }

    #[flutter_rust_bridge::frb(ignore)]
    pub(crate) fn watch_app_query(
        &self,
        subscription: i64,
        page: String,
        block: String,
        query: String,
        deliver: impl FnMut(Result<String, String>) -> bool + Send + 'static,
    ) -> Result<(), String> {
        let page = id(&Some(page), PageId::parse, "page")?;
        let block = id(&Some(block), BlockId::parse, "block")?;
        let mut inner = self.state()?;
        let call = inner.owner_call();
        inner.follow_query(
            subscription,
            AppQuery::new(page, block, query, Value::Null, call, Box::new(deliver)),
        )?;
        inner.release_unfollowed();
        Ok(())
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
            self.watch_app_view(view, page, block, role, move |outcome| {
                deliver(Ok(BridgeAppView::of(outcome)))
            })
        })
    }

    #[flutter_rust_bridge::frb(ignore)]
    pub(crate) fn watch_app_view(
        &self,
        view: i64,
        page: String,
        block: String,
        role: Option<String>,
        deliver: impl FnMut(ViewOutcome) -> bool + Send + 'static,
    ) -> Result<(), String> {
        let page = id(&Some(page), PageId::parse, "page")?;
        let block = id(&Some(block), BlockId::parse, "block")?;
        let permission = match role {
            Some(role) => Permission::Role(id(&Some(role), RoleId::parse, "role")?),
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
                call,
                deliver: Box::new(deliver),
            },
        )
    }

    pub fn send_app_event(&self, view: i64, handler_id: i64, value: String) -> Result<(), String> {
        let value: Value = serde_json::from_str(&value).map_err(|error| error.to_string())?;
        let handler = u64::try_from(handler_id).map_err(|error| error.to_string())?;
        let mut inner = self.state()?;
        let block = inner
            .view_owner
            .get(&view)
            .cloned()
            .ok_or_else(|| "the App view is not open".to_owned())?;
        self.send_view(
            &mut inner,
            &block,
            ViewMsg::Event {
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
        let page = id(&Some(page), PageId::parse, "page")?;
        let block = id(&Some(block), BlockId::parse, "block")?;
        let mut inner = self.state()?;
        let app = inner.workspace.app(&page, &block).map_err(message)?;
        Ok(json!({"entry": app.entry, "files": app.files}).to_string())
    }

    pub fn app_drops(
        &self,
        page: String,
        block: String,
        version: Option<i64>,
    ) -> Result<Vec<String>, String> {
        let page = id(&Some(page), PageId::parse, "page")?;
        let block = id(&Some(block), BlockId::parse, "block")?;
        let version = version
            .map(u32::try_from)
            .transpose()
            .map_err(|_| "no such version".to_owned())?;
        let mut inner = self.state()?;
        inner
            .workspace
            .app_drops(&page, &block, version)
            .map_err(message)
    }

    fn send_view(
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

    pub fn confirm_app_query(&self, subscription: i64, applied: i64) {
        let Ok(mut inner) = self.state() else {
            return;
        };
        inner.confirm_query(subscription, applied);
    }

    pub fn run_app_action(
        &self,
        page: String,
        block: String,
        action: String,
        args: String,
    ) -> Result<String, String> {
        let page = id(&Some(page), PageId::parse, "page")?;
        let block = id(&Some(block), BlockId::parse, "block")?;
        let args: serde_json::Value =
            serde_json::from_str(&args).map_err(|error| error.to_string())?;
        let mut value = None;
        self.change_maybe(|workspace, actor| {
            let call = AppCall {
                actor: actor.clone(),
                permission: Permission::Owner,
                origin: Origin::Ui,
            };
            let run = workspace.run_action(&page, &block, &call, &action, args)?;
            value = Some(run.value.to_string());
            Ok(run.applied)
        })?;
        value.ok_or_else(|| "the App action did not run".to_owned())
    }
}

#[cfg(test)]
impl LiquidWorkspace {
    pub(crate) fn is_loaded(&self, page: &PageId) -> bool {
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        inner.workspace.is_loaded(page)
    }

    pub(crate) fn is_table_loaded(&self, table: &BlockId) -> bool {
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        inner.workspace.is_table_loaded(table)
    }

    pub(crate) fn app_hosted(&self, block: &BlockId) -> bool {
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        inner.workspace.app_hosted(block)
    }

    #[cfg(test)]
    pub(crate) fn view_drivers(&self) -> usize {
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        inner.views.len()
    }

    pub(crate) fn settle_reruns(&self) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        loop {
            let idle = {
                let inner = self
                    .inner
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                !inner.runner && !inner.subscriptions.has_ready()
            };
            if idle {
                return;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "the reruns never settle"
            );
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    pub(crate) fn lifecycle_markers(&self) -> usize {
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        inner.subscriptions.lifecycle_markers()
    }
}

impl Inner {
    fn reported(&mut self, ran: Result<Vec<Ran>, Error>) -> Result<Vec<BridgeRan>, String> {
        let ran = match ran {
            Ok(ran) => ran,
            Err(error) => {
                self.release_unfollowed();
                return Err(message(error));
            }
        };
        let changed: Vec<Changed> = ran
            .iter()
            .flat_map(|ran| ran.changed.iter().cloned())
            .collect();
        self.notify(&changed);
        self.release_unfollowed();
        Ok(ran.into_iter().map(BridgeRan::of).collect())
    }

    pub(crate) fn notify(&mut self, changed: &[Changed]) {
        for change in changed {
            self.subscriptions.notify(BridgeResource::of(change));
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

    fn end_view_driver(&mut self, block: &BlockId) {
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

    pub(crate) fn take_threads(&mut self) -> Vec<JoinHandle<()>> {
        std::mem::take(&mut self.threads)
    }

    fn close_replica(&mut self) {
        drop(self.workspace.replace_store(Replica::Closed));
    }

    #[cfg(test)]
    pub(crate) fn runner_claimed(&self) -> bool {
        self.runner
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

    pub(crate) fn owner_call(&self) -> AppCall {
        AppCall {
            actor: Actor::Person(self.workspace.owner().clone()),
            permission: Permission::Owner,
            origin: Origin::Ui,
        }
    }

    fn release_app(&mut self, block: &BlockId) {
        if !self.subscriptions.follows_app(block) {
            self.workspace.release_app(block);
        }
    }

    pub(crate) fn release_unfollowed(&mut self) {
        let subscriptions = &self.subscriptions;
        let views = &self.views;
        self.workspace.retain_loaded(|document| match document {
            Document::Page(page) => subscriptions.follows(page),
            Document::Table(table) => subscriptions.follows_table(table),
            Document::App(block) => subscriptions.follows_app(block) || views.contains_key(block),
            _ => true,
        });
    }
}

fn row_query(query: &BridgeQuery, start: usize, limit: usize) -> Result<RowQuery, String> {
    if let Some(search) = &query.search
        && search.chars().count() > liquid_core::MAX_FILTER_TEXT
    {
        return Err("the search is too long".into());
    }
    Ok(RowQuery {
        sorts: sorts(&query.sorts)?,
        filters: filters(&query.filters)?,
        within: query.within.as_ref().map(filter).transpose()?,
        start,
        limit,
        unit: query
            .group_unit
            .map_or(GroupUnit::default(), BridgeGroupUnit::to_core),
        search: query.search.clone(),
        totals: totals(&query.totals)?,
    })
}
