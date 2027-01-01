use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Weak};

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId, ObjType, ROOT, ReadDoc};
use liquid_app_runtime::{AppError, AppSource, AppWorker, Confinement, LoadReport};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::app_draft::{AppDraft, AppVersion, connect};
use crate::app_files::{AppFiles, put_files, read_files};
use crate::model::{self, APP, APPS, AREA, NAME, PAGE, SORT, TABLES, TITLE, VIEWS};
use crate::order::Order;
use crate::root_map;
use crate::store::Store;
use crate::workspace::{Loaded, Workspace, Written};
use crate::{
    ActionId, Actor, AreaId, BlockId, BlockKind, Changed, Created, Document, Error, FieldKind,
    Limit, MAX_FIELDS, Mutation, Origin, PageId, Permission, View, ViewId,
};

pub(crate) fn row_link(href: &str) -> Option<(&str, crate::RowId)> {
    if href.len() > crate::address_kind::LONGEST_ADDRESS {
        return None;
    }
    let (alias, id) = href.strip_prefix("row:")?.rsplit_once('/')?;
    Some((alias, crate::RowId::parse(id)?))
}

pub(crate) const ENTRY: &str = "entry";
pub(crate) const CONNECTIONS: &str = "connections";
pub(crate) const OWNING_APP: &str = "app";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppBlock {
    pub entry: String,
    pub files: AppFiles,
    pub connections: BTreeMap<String, BlockId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppSummary {
    pub actions: Vec<AppAction>,
    pub connections: Vec<AppConnection>,
    pub declaration: Value,
    pub draft: Option<AppDraft>,
    pub versions: Vec<AppVersion>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppAction {
    pub name: String,
    pub description: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppConnection {
    pub alias: String,
    pub table: Option<BlockId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppEntry {
    pub id: BlockId,
    pub page: PageId,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppRuntime {
    pub program: PathBuf,
    pub confinement: Confinement,
}

pub(crate) type AppRuntimeSource = Box<dyn Fn() -> Result<AppRuntime, Error> + Send + Sync>;

impl AppRuntime {
    pub(crate) fn load(
        &self,
        entry: &str,
        app: AppSource,
    ) -> Result<(AppWorker, LoadReport), Error> {
        let mut worker = AppWorker::spawn(&self.program, self.confinement).map_err(app_error)?;
        let report = worker.load(entry, app).map_err(app_error)?;
        Ok((worker, report))
    }
}

pub struct AppLoad {
    runtime: AppRuntime,
    entry: String,
    source: AppSource,
}

pub struct OpenedApp {
    entry: String,
    source: AppSource,
    declaration: Result<Declaration, Error>,
}

impl AppLoad {
    pub fn run(self) -> OpenedApp {
        let loaded = self.runtime.load(&self.entry, self.source.clone());
        OpenedApp {
            declaration: loaded.and_then(|(_, report)| Declaration::read(report.declaration)),
            entry: self.entry,
            source: self.source,
        }
    }
}

pub(crate) struct Hosted {
    pub(crate) worker: AppWorker,
    pub(crate) declaration: Declaration,
}

impl Hosted {
    pub(crate) fn runs(&self, app: &AppBlock) -> bool {
        self.worker.loads(&app.entry, &app.files.source())
    }

    pub(crate) fn ready(
        cached: Option<Self>,
        runtime: impl FnOnce() -> Result<AppRuntime, Error>,
        app: &AppBlock,
    ) -> Result<Self, Error> {
        let source = app.files.source();
        let (worker, report) = match cached {
            Some(hosted) if hosted.worker.loads(&app.entry, &source) => return Ok(hosted),
            Some(mut hosted) => {
                let report = hosted.worker.load(&app.entry, source).map_err(app_error)?;
                (hosted.worker, report)
            }
            None => runtime()?.load(&app.entry, source)?,
        };
        Ok(Self {
            worker,
            declaration: Declaration::read(report.declaration)?,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppCall {
    pub actor: Actor,
    pub permission: Permission,
    pub origin: Origin,
}

pub fn read_set_touched(reads: &[BlockId], changed: &[Changed]) -> bool {
    changed
        .iter()
        .any(|change| matches!(change, Changed::Table(table) if reads.contains(table)))
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct Declaration {
    pub tables: Vec<DeclaredTable>,
    #[serde(default)]
    pub connections: Vec<String>,
    pub queries: Vec<String>,
    pub actions: Vec<DeclaredAction>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct DeclaredTable {
    pub name: String,
    pub fields: Vec<DeclaredField>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct DeclaredField {
    pub name: String,
    pub kind: String,
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub several: Option<bool>,
    #[serde(default)]
    pub formula: String,
    #[serde(default)]
    pub table: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct DeclaredAction {
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub args: Vec<DeclaredField>,
}

impl Declaration {
    pub(crate) fn read(value: Value) -> Result<Self, Error> {
        let declaration: Self = serde_json::from_value(value).map_err(|_| {
            Error::App("the App's entry file must default-export its app declaration".into())
        })?;
        declaration.check()?;
        Ok(declaration)
    }

    pub(crate) fn require_connection(&self, alias: &str) -> Result<(), Error> {
        if self.connections.iter().any(|known| known == alias) {
            Ok(())
        } else {
            Err(Error::App(format!(
                "the App declares no connection named {alias}"
            )))
        }
    }

    fn check(&self) -> Result<(), Error> {
        let mut tables = HashSet::new();
        for table in &self.tables {
            if !tables.insert(table.name.as_str()) {
                return Err(Error::App(format!("two Tables are named {}", table.name)));
            }
            if table.fields.len() > MAX_FIELDS {
                return Err(Error::Limit(Limit {
                    name: "MAX_FIELDS",
                    value: MAX_FIELDS,
                }));
            }
            let mut fields = HashSet::new();
            for field in &table.fields {
                if !fields.insert(field.name.as_str()) {
                    return Err(Error::App(format!(
                        "two fields of {} are named {}",
                        table.name, field.name
                    )));
                }
                kind_of(&field.kind)?;
                if field.kind == "link"
                    && !self.tables.iter().any(|known| known.name == field.table)
                {
                    return Err(Error::App(format!(
                        "the link field {} names no Table of this App",
                        field.name
                    )));
                }
            }
        }
        if let Some(alias) = self
            .connections
            .iter()
            .find(|alias| tables.contains(alias.as_str()))
        {
            return Err(Error::App(format!(
                "{alias} names both a Table and a connection of this App"
            )));
        }
        for action in &self.actions {
            for arg in &action.args {
                if !matches!(
                    arg.kind.as_str(),
                    "text" | "number" | "date" | "checkbox" | "select"
                ) {
                    return Err(Error::App(format!(
                        "argument {} cannot take a {}",
                        arg.name, arg.kind
                    )));
                }
            }
        }
        Ok(())
    }
}

pub(crate) fn kind_of(name: &str) -> Result<FieldKind, Error> {
    match crate::FieldKind::of(name) {
        Some(FieldKind::Id) => Err(Error::App("an App cannot declare an ID field".into())),
        Some(kind) => Ok(kind),
        None => Err(Error::App(format!("no field kind named {name}"))),
    }
}

pub(crate) fn app_error(error: AppError) -> Error {
    Error::App(error.message().to_owned())
}

pub(crate) fn check_files(entry: &str, files: &AppFiles) -> Result<(), Error> {
    if !files.texts.contains_key(entry) {
        return Err(Error::App(format!("the App has no entry file {entry}")));
    }
    files.check()
}

pub(crate) fn validate_args(declared: &[DeclaredField], value: &Value) -> Result<(), Error> {
    let object = value
        .as_object()
        .ok_or_else(|| Error::App("the arguments are named values".into()))?;
    if let Some(name) = object
        .keys()
        .find(|name| !declared.iter().any(|arg| arg.name == **name))
    {
        return Err(Error::App(format!("argument {name} is not declared")));
    }
    for arg in declared {
        let given = object
            .get(&arg.name)
            .ok_or_else(|| Error::App(format!("argument {} is missing", arg.name)))?;
        let fits = match arg.kind.as_str() {
            "text" | "date" => given.is_string(),
            "number" => given.is_number(),
            "checkbox" => given.is_boolean(),
            "select" => {
                let known = |option: &Value| {
                    let option = option.as_str();
                    option.is_some_and(|option| arg.options.iter().any(|known| known == option))
                };
                match given {
                    Value::Array(chosen) if arg.several == Some(true) => chosen.iter().all(known),
                    given => arg.several != Some(true) && known(given),
                }
            }
            _ => false,
        };
        if !fits {
            return Err(Error::App(format!(
                "argument {} must be a {}",
                arg.name, arg.kind
            )));
        }
    }
    Ok(())
}

pub(crate) fn put_connections(
    doc: &mut AutoCommit,
    parent: &ObjId,
    bindings: &BTreeMap<String, BlockId>,
) -> Result<(), Error> {
    let map = match model::child(doc, parent, CONNECTIONS) {
        Some(map) => map,
        None => doc.put_object(parent, CONNECTIONS, ObjType::Map)?,
    };
    let held = read_connections(doc, parent);
    for alias in held.keys().filter(|alias| !bindings.contains_key(*alias)) {
        doc.delete(&map, alias)?;
    }
    for (alias, table) in bindings {
        if held.get(alias) != Some(table) {
            doc.put(&map, alias, table.as_str())?;
        }
    }
    Ok(())
}

pub(crate) fn read_connections(doc: &AutoCommit, app: &ObjId) -> BTreeMap<String, BlockId> {
    let Some(map) = model::child(doc, app, CONNECTIONS) else {
        return BTreeMap::new();
    };
    doc.map_range(&map, ..)
        .filter_map(|item| {
            let table = model::string(doc, &map, &item.key)?;
            Some((item.key.to_string(), BlockId::stored(&table)))
        })
        .collect()
}

impl<S: Store> Workspace<S> {
    pub fn app(&mut self, page: &PageId, block: &BlockId) -> Result<AppBlock, Error> {
        self.app_on(page, block)?;
        let doc = self.app_doc(block)?;
        Ok(AppBlock {
            entry: model::string(doc, &ROOT, ENTRY).unwrap_or_default(),
            files: read_files(doc, &ROOT)?,
            connections: read_connections(doc, &ROOT),
        })
    }

    pub fn app_row(
        &mut self,
        viewer: &Permission,
        page: &PageId,
        block: &BlockId,
        href: &str,
    ) -> Result<Option<crate::RowPlace>, Error> {
        let Some((alias, row)) = row_link(href) else {
            return Ok(None);
        };
        if !self.app_readable(viewer, block)? {
            return Ok(None);
        }
        let app = self.app(page, block)?;
        let Some(table) = app.connections.get(alias) else {
            return Ok(None);
        };
        if !self
            .permission_allows(viewer, &crate::role::Scope::Table(table.clone()))?
            .read
            || self
                .declared(block, &app)?
                .require_connection(alias)
                .is_err()
        {
            return Ok(None);
        }
        match self.row_page(table, &row) {
            Ok(page) => Ok(self.row_place(&page)?.filter(|place| {
                place.table == *table && place.row == row && place.moved_to.is_none()
            })),
            Err(Error::NotFound) => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub fn app_summary(&mut self, page: &PageId, block: &BlockId) -> Result<AppSummary, Error> {
        let app = self.app(page, block)?;
        self.summarize_app(block, &app)
    }

    pub fn app_view_summary(
        &mut self,
        page: &PageId,
        block: &BlockId,
        view: &ViewId,
    ) -> Result<(AppSummary, usize), Error> {
        let placed = self.view(page, view)?.ok_or(Error::NotFound)?;
        if placed.kind != BlockKind::App || placed.block != *block {
            return Err(Error::NotFound);
        }
        let draft = self.app_draft(block)?;
        Ok((self.app_edits(block, draft)?, self.app_views(block)?.len()))
    }

    pub fn agent_draft(&mut self, block: &BlockId) -> Result<Option<AppSummary>, Error> {
        let listed = self.doc(&Document::Workspace)?;
        if model::live(listed, APPS, block.as_str()).is_none() {
            return Ok(None);
        }
        let Some(draft) = self
            .app_draft(block)?
            .filter(|draft| draft.thread.is_some())
        else {
            return Ok(None);
        };
        self.app_edits(block, Some(draft)).map(Some)
    }

    fn app_edits(&mut self, block: &BlockId, draft: Option<AppDraft>) -> Result<AppSummary, Error> {
        Ok(AppSummary {
            declaration: Value::Null,
            draft,
            versions: self.app_versions(block)?,
            actions: Vec::new(),
            connections: Vec::new(),
        })
    }

    pub(crate) fn summarize_app(
        &mut self,
        block: &BlockId,
        app: &AppBlock,
    ) -> Result<AppSummary, Error> {
        let draft = self.app_draft(block)?;
        let versions = self.app_versions(block)?;
        let declaration = self.declared(block, app)?;
        let actions = declaration.actions.iter().map(|action| AppAction {
            name: action.name.clone(),
            description: action.description.clone(),
        });
        let connections = declaration.connections.iter().map(|alias| AppConnection {
            alias: alias.clone(),
            table: app.connections.get(alias).cloned(),
        });
        Ok(AppSummary {
            declaration: serde_json::to_value(&declaration).unwrap_or(Value::Null),
            draft,
            versions,
            actions: actions.collect(),
            connections: connections.collect(),
        })
    }

    pub fn app_hosted(&self, block: &BlockId) -> bool {
        self.app_hosts.contains_key(block)
    }

    pub fn retain_apps(&mut self, keep: impl Fn(&BlockId) -> bool) {
        self.app_hosts.retain(|block, _| keep(block));
        self.app_leases.retain(|block, _| keep(block));
    }

    pub fn release_app(&mut self, block: &BlockId) {
        self.app_hosts.remove(block);
        self.app_leases.remove(block);
    }

    pub fn apps(&mut self) -> Result<Vec<AppEntry>, Error> {
        let doc = self.doc(&Document::Workspace)?;
        Ok(model::sorted(doc, APPS)
            .into_iter()
            .map(|entry| AppEntry {
                id: BlockId::stored(&entry.id),
                page: PageId::stored(entry.get(PAGE).unwrap_or_default()),
                name: entry.get(NAME).unwrap_or_default().to_owned(),
            })
            .collect())
    }

    pub(crate) fn app_doc(&mut self, block: &BlockId) -> Result<&mut AutoCommit, Error> {
        self.doc(&Document::App(block.clone()))
    }

    pub(crate) fn app_on(&mut self, page: &PageId, block: &BlockId) -> Result<(), Error> {
        let shown = self.views(page, 0, usize::MAX)?;
        if shown
            .iter()
            .any(|view| view.kind == BlockKind::App && view.block == *block)
        {
            Ok(())
        } else {
            Err(Error::NotFound)
        }
    }

    pub(crate) fn app_area(&mut self, block: &BlockId) -> Result<AreaId, Error> {
        let doc = self.app_doc(block)?;
        let area = model::string(doc, &ROOT, AREA).ok_or(Error::NotFound)?;
        Ok(AreaId::stored(&area))
    }

    pub(crate) fn app_views(&mut self, app: &BlockId) -> Result<Vec<(ViewId, PageId)>, Error> {
        let doc = self.app_doc(app)?;
        Ok(model::sorted(doc, VIEWS)
            .into_iter()
            .map(|entry| {
                (
                    ViewId::stored(&entry.id),
                    PageId::stored(entry.get(PAGE).unwrap_or_default()),
                )
            })
            .collect())
    }

    pub(crate) fn register_app(
        &mut self,
        app: &BlockId,
        page: &PageId,
        name: &str,
    ) -> Result<Written, Error> {
        let doc = self.doc(&Document::Workspace)?;
        let map = model::top(doc, APPS)?;
        if model::live_in(doc, &map, app.as_str()).is_some() {
            return Ok(Written::default());
        }
        let fields = [(PAGE, page.as_str()), (NAME, name)];
        match model::child(doc, &map, app.as_str()) {
            Some(entry) => {
                model::revive(doc, &entry)?;
                for (key, value) in fields {
                    if model::string(doc, &entry, key).as_deref() != Some(value) {
                        doc.put(&entry, key, value)?;
                    }
                }
            }
            None => {
                model::insert_in(doc, &map, app.as_str(), &fields)?;
            }
        }
        Ok(Written::new(Document::Workspace, Changed::Apps))
    }

    pub(crate) fn register_page_apps(&mut self, page: &PageId) -> Result<Written, Error> {
        let shown: Vec<(BlockId, String)> = Order::read(self.page_doc(page)?)
            .window(0, usize::MAX)
            .into_iter()
            .filter(|view| view.kind == BlockKind::App)
            .map(|view| (view.block, view.title))
            .collect();
        let mut written = Written::default();
        for (app, name) in shown {
            written.absorb(self.register_app(&app, page, &name)?);
        }
        Ok(written)
    }

    pub(crate) fn rename_app(&mut self, app: &BlockId, name: &str) -> Result<Written, Error> {
        let doc = self.doc(&Document::Workspace)?;
        let Some(entry) = model::live(doc, APPS, app.as_str()) else {
            return Ok(Written::default());
        };
        if model::string(doc, &entry, NAME).as_deref() == Some(name) {
            return Ok(Written::default());
        }
        doc.put(&entry, NAME, name)?;
        Ok(Written::new(Document::Workspace, Changed::Apps))
    }

    pub(crate) fn repoint_app(
        &mut self,
        app: &BlockId,
        from: &PageId,
        to: &PageId,
    ) -> Result<Written, Error> {
        let doc = self.doc(&Document::Workspace)?;
        let Some(entry) = model::live(doc, APPS, app.as_str()) else {
            return Ok(Written::default());
        };
        if model::string(doc, &entry, PAGE).as_deref() != Some(from.as_str()) {
            return Ok(Written::default());
        }
        doc.put(&entry, PAGE, to.as_str())?;
        Ok(Written::new(Document::Workspace, Changed::Apps))
    }

    pub(crate) fn unregister_app(&mut self, app: &BlockId) -> Result<Written, Error> {
        let doc = self.doc(&Document::Workspace)?;
        let Some(entry) = model::live(doc, APPS, app.as_str()) else {
            return Ok(Written::default());
        };
        model::mark_deleted(doc, &entry)?;
        Ok(Written::new(Document::Workspace, Changed::Apps))
    }

    fn declared(&mut self, block: &BlockId, app: &AppBlock) -> Result<Declaration, Error> {
        if let Some(opened) = self.loaded_ahead(&app.entry, &app.files) {
            return opened.declaration.clone();
        }
        let hosted = Hosted::ready(self.app_hosts.remove(block), || self.app_runtime(), app)?;
        let declaration = hosted.declaration.clone();
        self.app_hosts.insert(block.clone(), hosted);
        Ok(declaration)
    }

    pub(crate) fn open_app(&self, entry: &str, files: &AppFiles) -> Result<Declaration, Error> {
        match self.loaded_ahead(entry, files) {
            Some(opened) => opened.declaration.clone(),
            None => self.load(entry, files)?.run().declaration,
        }
    }

    fn load(&self, entry: &str, files: &AppFiles) -> Result<AppLoad, Error> {
        Ok(AppLoad {
            runtime: self.app_runtime()?,
            entry: entry.to_owned(),
            source: files.source(),
        })
    }

    fn loaded_ahead(&self, entry: &str, files: &AppFiles) -> Option<Arc<OpenedApp>> {
        let opened = self.opened_apps.iter().filter_map(Weak::upgrade);
        let mut opened = opened.filter(|opened| opened.entry == entry);
        opened.find(|opened| opened.source == files.source())
    }

    pub fn expect_app(&mut self, opened: &Arc<OpenedApp>) {
        self.opened_apps.retain(|held| held.strong_count() > 0);
        self.opened_apps.push(Arc::downgrade(opened));
    }

    pub fn app_to_read(
        &mut self,
        page: &PageId,
        block: &BlockId,
    ) -> Result<Option<AppLoad>, Error> {
        let app = self.app(page, block)?;
        match self.app_hosts.get(block) {
            Some(hosted) if hosted.runs(&app) => Ok(None),
            _ => self.load(&app.entry, &app.files).map(Some),
        }
    }

    pub fn app_to_write(&mut self, mutation: &Mutation) -> Result<Option<AppLoad>, Error> {
        let of = |app: AppBlock| (app.entry, app.files);
        let (entry, files) = match mutation {
            Mutation::BindAppConnection { page, block, .. } => self.app(page, block).map(of)?,
            Mutation::SetAppDraftConnection { page, block, .. } => self
                .source_to_apply(page, block, None)
                .or_else(|_| self.app(page, block).map(of))?,
            Mutation::ApplyAppDraft { page, block, .. } => {
                self.source_to_apply(page, block, None)?
            }
            Mutation::RestoreAppVersion {
                page,
                block,
                action: Some(action),
                ..
            } => self.source_to_apply(page, block, Some(action))?,
            _ => return Ok(None),
        };
        self.load(&entry, &files).map(Some)
    }

    pub fn app_to_apply(
        &mut self,
        page: &PageId,
        block: &BlockId,
        version: Option<&ActionId>,
    ) -> Result<AppLoad, Error> {
        let (entry, files) = self.source_to_apply(page, block, version)?;
        self.load(&entry, &files)
    }

    pub(crate) fn app_readable(
        &mut self,
        permission: &Permission,
        block: &BlockId,
    ) -> Result<bool, Error> {
        let area = self.app_area(block)?;
        Ok(self.app_allows(permission, &area, block, None)?.read)
    }

    pub(crate) fn place_app_view(
        &mut self,
        page: &PageId,
        after: Option<&ViewId>,
        app: &BlockId,
        view: &ViewId,
        title: &str,
    ) -> Result<Written, Error> {
        let (doc, order) = self.page(page)?;
        let key = order.key_after(after)?;
        model::insert(
            doc,
            VIEWS,
            view.as_str(),
            &[(APP, app.as_str()), (TITLE, title), (SORT, &key)],
        )?;
        order.insert(
            key,
            View {
                id: view.clone(),
                block: app.clone(),
                title: title.to_string(),
                kind: BlockKind::App,
                tabs: Vec::new(),
                joined: None,
                tile: None,
            },
        );
        let mut written = Written::views(page);
        written.created = Some(Created::Block {
            block: app.clone(),
            view: view.clone(),
        });
        Ok(written)
    }

    pub(crate) fn new_app_document(
        &self,
        entry: &str,
        files: &AppFiles,
    ) -> Result<AutoCommit, Error> {
        let mut doc = root_map::document(root_map::APP, &self.device);
        doc.put(ROOT, ENTRY, entry)?;
        put_files(&mut doc, &ROOT, files)?;
        Ok(doc)
    }

    pub(crate) fn place_new_app(
        &mut self,
        page: &PageId,
        after: Option<&ViewId>,
        app: &BlockId,
        name: &str,
        mut doc: AutoCommit,
        mut written: Written,
    ) -> Result<Written, Error> {
        let view = ViewId::new()?;
        model::insert(&mut doc, VIEWS, view.as_str(), &[(PAGE, page.as_str())])?;
        written.new.push((Document::App(app.clone()), doc));
        written.absorb(Written::app(app));
        let mut placed = self.place_app_view(page, after, app, &view, name)?;
        placed.absorb(written);
        Ok(placed)
    }

    pub(crate) fn write_create_app(
        &mut self,
        page: &PageId,
        after: Option<&ViewId>,
        name: &str,
        entry: &str,
        files: &BTreeMap<String, String>,
    ) -> Result<Written, Error> {
        let files = &AppFiles {
            texts: files.clone(),
            ..AppFiles::default()
        };
        check_files(entry, files)?;
        let area = self.area_of(page)?;
        let template = self.template_of(page)?;
        let declaration = self.open_app(entry, files)?;
        let app = BlockId::new()?;
        let mut doc = self.new_app_document(entry, files)?;
        doc.put(ROOT, AREA, area.as_str())?;
        let mut written = self.place_new_app(page, after, &app, name, doc, Written::default())?;
        written.absorb(self.reconcile_app(&app, &area, &declaration, false, template.as_ref())?);
        written.absorb(self.register_app(&app, page, name)?);
        Ok(written)
    }

    pub(crate) fn write_add_app_view(
        &mut self,
        page: &PageId,
        after: Option<&ViewId>,
        app: &BlockId,
        title: &str,
    ) -> Result<Written, Error> {
        let template = self.template_of(page)?;
        for table in self.app_uses(app)? {
            self.stays_in_template(&table, template.as_ref())?;
        }
        let view = ViewId::new()?;
        let doc = self.app_doc(app)?;
        model::insert(doc, VIEWS, view.as_str(), &[(PAGE, page.as_str())])?;
        let mut written = self.place_app_view(page, after, app, &view, title)?;
        written.touched.push(Document::App(app.clone()));
        written.changed.push(Changed::App(app.clone()));
        written.absorb(self.register_app(app, page, title)?);
        Ok(written)
    }

    pub(crate) fn write_bind_app_connection(
        &mut self,
        page: &PageId,
        block: &BlockId,
        alias: &str,
        table: &BlockId,
    ) -> Result<Written, Error> {
        self.table_doc(table)?;
        let app = self.app(page, block)?;
        let template = self.app_template(block)?;
        self.stays_in_template(table, template.as_ref())?;
        self.declared(block, &app)?.require_connection(alias)?;
        self.end_checks(block);
        let doc = self.app_doc(block)?;
        let mut connections = read_connections(doc, &ROOT);
        connections.insert(alias.to_owned(), table.clone());
        connect(doc, &connections)?;
        Ok(Written::app(block))
    }

    pub(crate) fn write_unbind_app_connection(
        &mut self,
        page: &PageId,
        block: &BlockId,
        alias: &str,
    ) -> Result<Written, Error> {
        self.app_on(page, block)?;
        let doc = self.app_doc(block)?;
        let mut connections = read_connections(doc, &ROOT);
        if connections.remove(alias).is_none() {
            return Err(Error::NoChange);
        }
        self.end_checks(block);
        let doc = self.app_doc(block)?;
        connect(doc, &connections)?;
        Ok(Written::app(block))
    }

    pub(crate) fn release_absent_apps(&mut self) {
        let docs = &self.docs;
        self.app_hosts.retain(|block, _| app_live(docs, block));
    }

    pub(crate) fn app_tables(&mut self, app: &BlockId) -> Result<Vec<BlockId>, Error> {
        let doc = self.doc(&Document::Workspace)?;
        let Some(map) = model::child(doc, &ROOT, TABLES) else {
            return Ok(Vec::new());
        };
        Ok(doc
            .map_range(&map, ..)
            .filter(|item| {
                model::string(doc, &item.id(), OWNING_APP).as_deref() == Some(app.as_str())
            })
            .map(|item| BlockId::stored(item.key.as_ref()))
            .collect())
    }

    pub(crate) fn owned_tables(&mut self, app: &BlockId) -> Result<Vec<(BlockId, String)>, Error> {
        let doc = self.doc(&crate::Document::Workspace)?;
        Ok(model::sorted(doc, TABLES)
            .into_iter()
            .filter(|entry| entry.get(OWNING_APP) == Some(app.as_str()))
            .map(|entry| {
                (
                    BlockId::stored(&entry.id),
                    entry.get(model::NAME).unwrap_or_default().to_owned(),
                )
            })
            .collect())
    }
}

pub(crate) fn app_live(docs: &HashMap<Document, Loaded>, block: &BlockId) -> bool {
    docs.get(&Document::App(block.clone()))
        .is_some_and(|loaded| !model::sorted(&loaded.doc, VIEWS).is_empty())
}
