use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId, ObjType, ROOT, ReadDoc, ValueRef};
use liquid_app_runtime::{AppError, AppWorker, Confinement};
use serde::Deserialize;
use serde_json::Value;

use crate::model::{self, APPS, BLOCKS, KIND, NAME, PAGE, TABLES};
use crate::order::Order;
use crate::store::Store;
use crate::workspace::{Workspace, Written};
use crate::{
    Actor, BlockId, BlockKind, Changed, Created, Document, Error, FieldKind, MAX_FIELDS, Origin,
    PageId, Permission, ViewId,
};

pub const MAX_APP_BYTES: usize = 1024 * 1024;

const ENTRY: &str = "entry";
const FILES: &str = "files";
const CONNECTIONS: &str = "connections";
pub(crate) const OWNING_APP: &str = "app";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppBlock {
    pub entry: String,
    pub files: BTreeMap<String, String>,
    pub connections: BTreeMap<String, BlockId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppSummary {
    pub actions: Vec<AppAction>,
    pub connections: Vec<AppConnection>,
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

pub(crate) struct Hosted {
    pub(crate) worker: AppWorker,
    pub(crate) declaration: Declaration,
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

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct Declaration {
    pub tables: Vec<DeclaredTable>,
    #[serde(default)]
    pub connections: Vec<String>,
    pub queries: Vec<String>,
    pub actions: Vec<DeclaredAction>,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct DeclaredTable {
    pub name: String,
    pub fields: Vec<DeclaredField>,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct DeclaredField {
    pub name: String,
    pub kind: String,
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default)]
    pub formula: String,
    #[serde(default)]
    pub table: String,
}

#[derive(Clone, Debug, Deserialize)]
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

    fn check(&self) -> Result<(), Error> {
        let mut tables = HashSet::new();
        for table in &self.tables {
            if !tables.insert(table.name.as_str()) {
                return Err(Error::App(format!("two Tables are named {}", table.name)));
            }
            if table.fields.len() > MAX_FIELDS {
                return Err(Error::TooMany);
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
    Ok(match name {
        "text" => FieldKind::Text,
        "number" => FieldKind::Number,
        "select" => FieldKind::Select,
        "date" => FieldKind::Date,
        "checkbox" => FieldKind::Checkbox,
        "file" => FieldKind::File,
        "formula" => FieldKind::Formula,
        "button" => FieldKind::Button,
        "link" => FieldKind::Link,
        other => return Err(Error::App(format!("no field kind named {other}"))),
    })
}

pub(crate) fn app_error(error: AppError) -> Error {
    Error::App(error.message().to_owned())
}

pub(crate) fn check_files(entry: &str, files: &BTreeMap<String, String>) -> Result<(), Error> {
    if !files.contains_key(entry) {
        return Err(Error::App(format!("the App has no entry file {entry}")));
    }
    if files.values().map(String::len).sum::<usize>() > MAX_APP_BYTES {
        return Err(Error::TooLarge);
    }
    Ok(())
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
            "select" => given
                .as_str()
                .is_some_and(|option| arg.options.iter().any(|known| known == option)),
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

fn put_files(
    doc: &mut AutoCommit,
    app: &ObjId,
    files: &BTreeMap<String, String>,
) -> Result<(), Error> {
    let map = match model::child(doc, app, FILES) {
        Some(map) => map,
        None => doc.put_object(app, FILES, ObjType::Map)?,
    };
    let stored: Vec<String> = doc
        .map_range(&map, ..)
        .map(|item| item.key.to_string())
        .collect();
    for path in stored {
        if !files.contains_key(&path) {
            doc.delete(&map, path.as_str())?;
        }
    }
    for (path, text) in files {
        match model::child(doc, &map, path) {
            Some(file) => doc.update_text(&file, text)?,
            None => {
                let file = doc.put_object(&map, path.as_str(), ObjType::Text)?;
                doc.splice_text(&file, 0, 0, text)?;
            }
        }
    }
    Ok(())
}

fn read_files(doc: &AutoCommit, app: &ObjId) -> Result<BTreeMap<String, String>, Error> {
    let Some(map) = model::child(doc, app, FILES) else {
        return Ok(BTreeMap::new());
    };
    let mut files = BTreeMap::new();
    for item in doc.map_range(&map, ..) {
        if let ValueRef::Object(ObjType::Text) = item.value {
            files.insert(item.key.to_string(), doc.text(item.id())?);
        }
    }
    Ok(files)
}

fn read_connections(doc: &AutoCommit, app: &ObjId) -> BTreeMap<String, BlockId> {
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
        let doc = self.page_doc(page)?;
        let app = model::of_kind(doc, block.as_str(), BlockKind::App).ok_or(Error::NotFound)?;
        Ok(AppBlock {
            entry: model::string(doc, &app, ENTRY).unwrap_or_default(),
            files: read_files(doc, &app)?,
            connections: read_connections(doc, &app),
        })
    }

    pub fn app_summary(&mut self, page: &PageId, block: &BlockId) -> Result<AppSummary, Error> {
        let app = self.app(page, block)?;
        self.hosting(block, &app, |_, hosted| {
            Ok(AppSummary {
                actions: hosted
                    .declaration
                    .actions
                    .iter()
                    .map(|action| AppAction {
                        name: action.name.clone(),
                        description: action.description.clone(),
                    })
                    .collect(),
                connections: hosted
                    .declaration
                    .connections
                    .iter()
                    .map(|alias| AppConnection {
                        alias: alias.clone(),
                        table: app.connections.get(alias).cloned(),
                    })
                    .collect(),
            })
        })
    }

    pub fn app_hosted(&self, block: &BlockId) -> bool {
        self.app_hosts.contains_key(block)
    }

    pub fn release_app(&mut self, block: &BlockId) {
        self.app_hosts.remove(block);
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

    pub(crate) fn register_apps(&mut self, page: &PageId) -> Result<Written, Error> {
        let shown: Vec<(BlockId, String)> = {
            let views = Order::read(self.page_doc(page)?).window(0, usize::MAX);
            let mut shown: Vec<(BlockId, String)> = Vec::new();
            for view in views {
                if view.kind == BlockKind::App && !shown.iter().any(|(id, _)| *id == view.block) {
                    shown.push((view.block, view.title));
                }
            }
            shown
        };
        let doc = self.doc(&Document::Workspace)?;
        let map = match model::child(doc, &ROOT, APPS) {
            Some(map) => map,
            None if shown.is_empty() => return Ok(Written::default()),
            None => doc.put_object(ROOT, APPS, ObjType::Map)?,
        };
        let mut changed = false;
        for (block, name) in &shown {
            match model::live_in(doc, &map, block.as_str()) {
                Some(entry) => {
                    if model::string(doc, &entry, PAGE).as_deref() != Some(page.as_str()) {
                        doc.put(&entry, PAGE, page.as_str())?;
                        changed = true;
                    }
                    if model::string(doc, &entry, NAME).as_deref() != Some(name.as_str()) {
                        doc.put(&entry, NAME, name.as_str())?;
                        changed = true;
                    }
                }
                None => {
                    model::insert_in(
                        doc,
                        &map,
                        block.as_str(),
                        &[(PAGE, page.as_str()), (NAME, name.as_str())],
                    )?;
                    changed = true;
                }
            }
        }
        for entry in model::sorted_in(doc, &map) {
            let listed = shown.iter().any(|(block, _)| block.as_str() == entry.id);
            if !listed
                && entry.get(PAGE) == Some(page.as_str())
                && let Some(obj) = model::live_in(doc, &map, &entry.id)
            {
                model::mark_deleted(doc, &obj)?;
                changed = true;
            }
        }
        Ok(if changed {
            Written::new(Document::Workspace, Changed::Apps)
        } else {
            Written::default()
        })
    }

    pub(crate) fn unregister_app(&mut self, app: &BlockId) -> Result<Written, Error> {
        let doc = self.doc(&Document::Workspace)?;
        let Some(map) = model::child(doc, &ROOT, APPS) else {
            return Ok(Written::default());
        };
        let Some(entry) = model::live_in(doc, &map, app.as_str()) else {
            return Ok(Written::default());
        };
        model::mark_deleted(doc, &entry)?;
        Ok(Written::new(Document::Workspace, Changed::Apps))
    }

    pub(crate) fn hosting<T>(
        &mut self,
        block: &BlockId,
        app: &AppBlock,
        run: impl FnOnce(&mut Self, &mut Hosted) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let mut hosted = match self.app_hosts.remove(block) {
            Some(mut hosted) => {
                if !hosted.worker.loads(&app.entry, &app.files) {
                    let report = hosted
                        .worker
                        .load(&app.entry, app.files.clone())
                        .map_err(app_error)?;
                    hosted.declaration = Declaration::read(report.declaration)?;
                }
                hosted
            }
            None => {
                let (worker, declaration) = self.open_app(&app.entry, app.files.clone())?;
                Hosted {
                    worker,
                    declaration,
                }
            }
        };
        let outcome = run(self, &mut hosted);
        self.app_hosts.insert(block.clone(), hosted);
        outcome
    }

    pub(crate) fn open_app(
        &self,
        entry: &str,
        files: BTreeMap<String, String>,
    ) -> Result<(AppWorker, Declaration), Error> {
        let runtime = self.app_runtime()?;
        let mut worker =
            AppWorker::spawn(&runtime.program, runtime.confinement).map_err(app_error)?;
        let report = worker.load(entry, files).map_err(app_error)?;
        Ok((worker, Declaration::read(report.declaration)?))
    }

    pub(crate) fn write_create_app(
        &mut self,
        page: &PageId,
        after: Option<&ViewId>,
        entry: &str,
        files: &BTreeMap<String, String>,
    ) -> Result<Written, Error> {
        check_files(entry, files)?;
        let area = self.area_of(page)?;
        let (_, declaration) = self.open_app(entry, files.clone())?;
        let mut written = self.add_block(page, after, BlockKind::App, |doc, block| {
            let app = model::insert(
                doc,
                BLOCKS,
                block.as_str(),
                &[(KIND, "app"), (ENTRY, entry)],
            )?;
            put_files(doc, &app, files)
        })?;
        let block = match &written.created {
            Some(Created::Block { block, .. }) => block.clone(),
            _ => return Err(Error::NotFound),
        };
        let declared = self.reconcile_app(&block, &area, &declaration, false)?;
        written.absorb(declared);
        written.absorb(self.register_apps(page)?);
        Ok(written)
    }

    pub(crate) fn write_set_app_files(
        &mut self,
        page: &PageId,
        block: &BlockId,
        entry: &str,
        files: &BTreeMap<String, String>,
        confirm: bool,
    ) -> Result<Written, Error> {
        check_files(entry, files)?;
        let area = self.area_of(page)?;
        let (_, declaration) = self.open_app(entry, files.clone())?;
        let doc = self.page_doc(page)?;
        let app = model::of_kind(doc, block.as_str(), BlockKind::App).ok_or(Error::NotFound)?;
        doc.put(&app, ENTRY, entry)?;
        put_files(doc, &app, files)?;
        let mut written = Written::block(page, block);
        let declared = self.reconcile_app(block, &area, &declaration, confirm)?;
        written.absorb(declared);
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
        self.hosting(block, &app, |_, hosted| {
            if hosted
                .declaration
                .connections
                .iter()
                .any(|known| known == alias)
            {
                Ok(())
            } else {
                Err(Error::App(format!(
                    "the App declares no connection named {alias}"
                )))
            }
        })?;
        let doc = self.page_doc(page)?;
        let app = model::of_kind(doc, block.as_str(), BlockKind::App).ok_or(Error::NotFound)?;
        let map = match model::child(doc, &app, CONNECTIONS) {
            Some(map) => map,
            None => doc.put_object(&app, CONNECTIONS, ObjType::Map)?,
        };
        doc.put(&map, alias, table.as_str())?;
        Ok(Written::block(page, block))
    }

    pub(crate) fn write_unbind_app_connection(
        &mut self,
        page: &PageId,
        block: &BlockId,
        alias: &str,
    ) -> Result<Written, Error> {
        let doc = self.page_doc(page)?;
        let app = model::of_kind(doc, block.as_str(), BlockKind::App).ok_or(Error::NotFound)?;
        let map = model::child(doc, &app, CONNECTIONS).ok_or(Error::NoChange)?;
        if model::string(doc, &map, alias).is_none() {
            return Err(Error::NoChange);
        }
        doc.delete(&map, alias)?;
        Ok(Written::block(page, block))
    }

    pub(crate) fn release_absent_apps(&mut self) {
        let docs = &self.docs;
        self.app_hosts.retain(|block, _| {
            docs.iter().any(|(document, loaded)| {
                matches!(document, Document::Page(_))
                    && model::of_kind(&loaded.doc, block.as_str(), BlockKind::App).is_some()
            })
        });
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
            .map(|item| BlockId::stored(&item.key.to_string()))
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
