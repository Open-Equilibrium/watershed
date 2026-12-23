use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use automerge::transaction::{CommitOptions, Transactable};
use automerge::{ActorId, AutoCommit, ChangeHash, Patch, ROOT};

use crate::app::{AppRuntime, AppRuntimeSource, Hosted};
use crate::capability::CapabilityRef;
use crate::history::Header;
use crate::id::{random_bytes, taken};
use crate::link_index;
use crate::model::{self, AREAS, NAME, OWNER, PAGES, TABLES};
use crate::order::Order;
use crate::store::{Store, Write};
use crate::{
    Action, ActionId, Actor, AreaId, BlockId, Changed, Created, Document, Error, INDEX_VERSION,
    IndexWrite, Operation, Origin, PageId, Permission, PersonId, RowId, SourceId, comment,
    database,
};

pub const MAX_DEVICE_KEY: usize = 256;

pub const MAX_DEVICE_VALUE: usize = 4_096;

pub const MAX_DEVICE_VALUES: usize = 10_000;

pub struct Workspace<S: Store> {
    pub(crate) store: S,
    pub(crate) device: ActorId,
    owner: PersonId,
    pub(crate) docs: HashMap<Document, Loaded>,
    pub(crate) reading_charts: Vec<(PageId, BlockId)>,
    pub(crate) reading_depth: usize,
    pub(crate) reading_cut: bool,
    pub(crate) app_runtime: Option<AppRuntimeSource>,
    pub(crate) app_hosts: HashMap<BlockId, Hosted>,
    pub(crate) host_epoch: u64,
    pub(crate) checks: HashMap<(String, BlockId), crate::app_check::AppCheck>,
    pub(crate) page_bytes: usize,
    pub(crate) row_pages: HashMap<PageId, (BlockId, RowId)>,
    pub(crate) told: HashSet<ActionId>,
    pub(crate) pending: Vec<Write>,
    pub(crate) joined: Vec<crate::joined_query::Held>,
    pub(crate) commented: Option<comment::Commented>,
}

pub(crate) struct Loaded {
    pub doc: AutoCommit,
    pub(crate) chunks: usize,
    pub(crate) bytes: usize,
    pub(crate) order: Option<Order>,
    pub(crate) databases: HashMap<BlockId, database::Index>,
    pub(crate) fields: Option<(Vec<ChangeHash>, Arc<database::Database>)>,
    pub(crate) begun: Option<Vec<u8>>,
}

impl Loaded {
    pub(crate) fn new(doc: AutoCommit, chunks: usize) -> Self {
        Self {
            doc,
            chunks,
            bytes: 0,
            order: None,
            databases: HashMap::new(),
            fields: None,
            begun: None,
        }
    }

    pub(crate) fn begin(
        device: &ActorId,
        seed: [u8; 16],
        fill: impl FnOnce(&mut AutoCommit) -> Result<(), Error>,
    ) -> Result<Self, Error> {
        let mut doc = model::document(&ActorId::from(&seed[..]));
        fill(&mut doc)?;
        let options = CommitOptions::default().with_time(0);
        let begun = doc
            .commit_with(options)
            .and_then(|hash| Some(doc.get_change_by_hash(&hash)?.bytes().into_owned()))
            .ok_or(Error::NoChange)?;
        Ok(Self {
            begun: Some(begun),
            ..Self::new(model::written_by(device, doc)?, 0)
        })
    }
}

#[derive(Default)]
pub(crate) struct Written {
    pub(crate) created: Option<Created>,
    pub(crate) changed: Vec<Changed>,
    pub(crate) touched: Vec<Document>,
    pub(crate) new: Vec<(Document, AutoCommit)>,
    pub(crate) index: Vec<IndexWrite>,
    pub(crate) taken: Vec<String>,
}

impl Written {
    pub(crate) fn absorb(&mut self, other: Self) {
        self.touched.extend(other.touched);
        self.changed.extend(other.changed);
        self.index.extend(other.index);
        self.new.extend(other.new);
        self.taken.extend(other.taken);
    }

    pub(crate) fn replace(&mut self, item: &CapabilityRef) {
        self.taken.push(item.as_str().to_owned());
    }

    pub(crate) fn new(touched: Document, changed: Changed) -> Self {
        Self {
            created: None,
            changed: vec![changed],
            touched: vec![touched],
            new: Vec::new(),
            index: Vec::new(),
            taken: Vec::new(),
        }
    }

    pub(crate) fn pages(area: &AreaId) -> Self {
        Self::new(Document::Area(area.clone()), Changed::Pages(area.clone()))
    }

    pub(crate) fn source(source: &SourceId, area: AreaId) -> Self {
        Self::new(Document::Source(source.clone()), Changed::Pages(area))
    }

    pub(crate) fn hold(&mut self, document: Document, content: AutoCommit) {
        self.touched.push(document.clone());
        self.new.push((document, content));
    }

    pub(crate) fn views(page: &PageId) -> Self {
        Self::new(Document::Page(page.clone()), Changed::Views(page.clone()))
    }

    pub(crate) fn block(page: &PageId, block: &BlockId) -> Self {
        Self::new(
            Document::Page(page.clone()),
            Changed::Block(page.clone(), block.clone()),
        )
    }

    pub(crate) fn app(block: &BlockId) -> Self {
        Self::new(Document::App(block.clone()), Changed::App(block.clone()))
    }

    pub(crate) fn also(mut self, documents: Vec<Document>) -> Self {
        self.touched.extend(documents);
        self.touched.sort_by_key(Document::key);
        self.touched.dedup();
        self
    }
}

#[derive(Default)]
pub(crate) struct Recorded {
    pub(crate) merged: Vec<(Document, automerge::ChangeHash, Vec<u8>)>,
    pub(crate) writes: Vec<Write>,
    pub(crate) redact: Vec<Action>,
    pub(crate) dropped: Vec<Document>,
}

pub(crate) fn header(action: &Action) -> String {
    serde_json::to_string(&Header::of(action)).expect("a serializable header")
}

impl<S: Store> Workspace<S> {
    pub fn create(owner: PersonId, mut store: S) -> Result<Self, Error> {
        if !store.chunks(&Document::Workspace)?.is_empty() {
            return Err(Error::Storage("the store already holds a Workspace".into()));
        }
        let mut this = Self::with(store, owner.clone())?;
        let mut doc = model::document(&this.device);
        doc.put(ROOT, OWNER, owner.as_str())?;
        model::create_maps(&mut doc, &[AREAS, TABLES])?;
        let action = Action {
            id: ActionId::new()?,
            actor: Actor::Person(owner),
            origin: Origin::Ui,
            permission: Permission::Owner,
            operation: Operation::CreateWorkspace,
            changes: Vec::new(),
            heads: Vec::new(),
            at: 0,
            approver: None,
            quiet: false,
        };
        this.record(
            action,
            &[Document::Workspace],
            vec![(Document::Workspace, doc)],
            Vec::new(),
        )?;
        this.store.index(&[], Some(INDEX_VERSION)).ok();
        Ok(this)
    }

    fn with(store: S, owner: PersonId) -> Result<Self, Error> {
        Ok(Self {
            store,
            device: ActorId::from(&random_bytes()?[..]),
            owner,
            docs: HashMap::new(),
            reading_charts: Vec::new(),
            reading_depth: 0,
            reading_cut: false,
            app_runtime: None,
            app_hosts: HashMap::new(),
            host_epoch: 0,
            checks: HashMap::new(),
            page_bytes: crate::MAX_PAGE_BYTES,
            row_pages: HashMap::new(),
            told: HashSet::new(),
            pending: Vec::new(),
            joined: Vec::new(),
            commented: None,
        })
    }

    pub fn open(store: S) -> Result<Self, Error> {
        let mut this = Self::with(store, PersonId::new(""))?;
        let owner = model::string(this.doc(&Document::Workspace)?, &ROOT, OWNER)
            .ok_or_else(|| Error::Document("the Workspace document names no owner".into()))?;
        this.owner = PersonId::new(owner);
        this.scanning(|w| {
            w.migrate_links().ok();
            w.migrate_sets().ok();
            w.ensure_index()
        })
        .ok();
        this.drop_hostless_agent_grants().ok();
        this.deny_hostless_proposals().ok();
        Ok(this)
    }

    pub fn app_runtime(&self) -> Result<AppRuntime, Error> {
        let source = self
            .app_runtime
            .as_ref()
            .ok_or_else(|| Error::App("the App runtime is not configured".into()))?;
        source()
    }

    pub fn set_app_runtime(&mut self, runtime: AppRuntime) {
        self.set_app_runtime_source(move || Ok(runtime.clone()));
    }

    pub fn set_app_runtime_source(
        &mut self,
        source: impl Fn() -> Result<AppRuntime, Error> + Send + Sync + 'static,
    ) {
        self.app_runtime = Some(Box::new(source));
    }

    pub fn into_store(self) -> S {
        self.store
    }

    pub fn replace_store(&mut self, store: S) -> S {
        std::mem::replace(&mut self.store, store)
    }

    pub fn owner(&self) -> &PersonId {
        &self.owner
    }

    pub fn remembered(&mut self, key: &str) -> Result<Option<String>, Error> {
        self.store.remembered(key)
    }

    pub fn remember(&mut self, key: &str, value: Option<&str>) -> Result<(), Error> {
        if key.len() > MAX_DEVICE_KEY || value.is_some_and(|value| value.len() > MAX_DEVICE_VALUE) {
            return Err(Error::TooLong);
        }
        self.store.remember(key, value, MAX_DEVICE_VALUES)
    }

    pub(crate) fn table_name(&mut self, table: &BlockId) -> Result<Option<String>, Error> {
        let doc = self.doc(&Document::Workspace)?;
        Ok(model::live(doc, TABLES, table.as_str())
            .map(|entry| model::string(doc, &entry, NAME).unwrap_or_default()))
    }

    pub fn is_loaded(&self, page: &PageId) -> bool {
        self.docs.contains_key(&Document::Page(page.clone()))
    }

    pub fn is_table_loaded(&self, table: &BlockId) -> bool {
        self.docs.contains_key(&Document::Table(table.clone()))
    }

    pub fn is_app_loaded(&self, block: &BlockId) -> bool {
        self.docs.contains_key(&Document::App(block.clone()))
    }

    pub fn close_page(&mut self, page: &PageId) {
        self.docs.remove(&Document::Page(page.clone()));
    }

    pub fn retain_loaded(&mut self, mut keep: impl FnMut(&Document) -> bool) {
        let mut kept: HashSet<BlockId> = HashSet::new();
        let mut others: Vec<BlockId> = Vec::new();
        self.docs.retain(|document, _| {
            let keeps =
                matches!(document, Document::Workspace | Document::Area(_)) || keep(document);
            match document {
                Document::Table(table) if keeps => kept.insert(table.clone()),
                Document::Table(table) => {
                    others.push(table.clone());
                    return true;
                }
                _ => false,
            };
            keeps
        });
        if !kept.is_empty()
            && !others.is_empty()
            && let Some(workspace) = self.docs.get(&Document::Workspace)
        {
            let linking: HashSet<BlockId> = kept
                .iter()
                .flat_map(|table| link_index::linkers(&workspace.doc, table))
                .collect();
            others.retain(|table| {
                !linking.contains(table)
                    && !link_index::linkers(&workspace.doc, table)
                        .iter()
                        .any(|linker| kept.contains(linker))
            });
        }
        for table in others {
            self.docs.remove(&Document::Table(table));
        }
        let docs = &self.docs;
        self.joined.retain(|held| {
            let mut members = held.plan.members.iter();
            members.all(|member| docs.contains_key(&Document::Table(member.id.clone())))
        });
    }

    pub(crate) fn visiting<T, E>(
        &mut self,
        document: Document,
        read: impl FnOnce(&mut Self) -> Result<T, E>,
    ) -> Result<T, E> {
        let loaded = self.docs.contains_key(&document);
        let found = read(self);
        if !loaded {
            self.docs.remove(&document);
        }
        found
    }

    pub(crate) fn scanning<T, E>(
        &mut self,
        read: impl FnOnce(&mut Self) -> Result<T, E>,
    ) -> Result<T, E> {
        let loaded: HashSet<Document> = self.docs.keys().cloned().collect();
        let found = read(self);
        self.retain_loaded(|document| loaded.contains(document));
        found
    }

    pub(crate) fn page(&mut self, page: &PageId) -> Result<(&mut AutoCommit, &mut Order), Error> {
        let document = Document::Page(page.clone());
        self.doc(&document)?;
        let loaded = self.docs.get_mut(&document).expect("loaded above");
        let order = loaded.order.get_or_insert_with(|| Order::read(&loaded.doc));
        Ok((&mut loaded.doc, order))
    }

    pub(crate) fn database_index(
        &mut self,
        block: &BlockId,
    ) -> Result<(&mut AutoCommit, &mut database::Index), Error> {
        let document = Document::Table(block.clone());
        self.doc(&document)?;
        let loaded = self.docs.get_mut(&document).expect("loaded above");
        if !loaded.databases.contains_key(block) {
            let index = database::Index::read(&loaded.doc, block)?;
            loaded.databases.insert(block.clone(), index);
        }
        let index = loaded.databases.get_mut(block).expect("read above");
        Ok((&mut loaded.doc, index))
    }

    pub(crate) fn is_stored(&mut self, document: &Document) -> Result<bool, Error> {
        Ok(!self.store.chunks(document)?.is_empty())
    }

    pub(crate) fn doc(&mut self, document: &Document) -> Result<&mut AutoCommit, Error> {
        if !self.docs.contains_key(document) {
            let chunks = self.store.chunks(document)?;
            let loaded = match document {
                _ if !chunks.is_empty() => Loaded {
                    bytes: chunks.iter().map(Vec::len).sum(),
                    ..Loaded::new(model::load(&chunks.concat(), &self.device)?, chunks.len())
                },
                Document::Page(page) => self.unwritten_row_page(page)?,
                Document::Comments(page) => comment::begin(&self.device, page)?,
                _ => return Err(Error::NotFound),
            };
            self.docs.insert(document.clone(), loaded);
        }
        Ok(&mut self.docs.get_mut(document).expect("loaded above").doc)
    }

    pub(crate) fn held(&mut self, document: &Document) -> Result<Option<&mut AutoCommit>, Error> {
        match self.doc(document) {
            Ok(doc) => Ok(Some(doc)),
            Err(Error::NotFound) => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub(crate) fn patches_of(
        &mut self,
        document: &Document,
        hash: &ChangeHash,
    ) -> Result<Option<Vec<Patch>>, Error> {
        let Some(doc) = self.held(document)? else {
            return Ok(None);
        };
        let Some(change) = doc.get_change_by_hash(hash) else {
            return Ok(None);
        };
        Ok(Some(crate::patch::of_change(doc, &change)))
    }

    pub(crate) fn permit(&self, actor: &Actor) -> Result<Permission, Error> {
        match actor {
            Actor::Person(person) if *person == self.owner => Ok(Permission::Owner),
            _ => Err(Error::NotAllowed),
        }
    }

    pub(crate) fn fresh_id<T: Clone>(
        &mut self,
        requested: Option<&T>,
        document: fn(T) -> Document,
        new: fn() -> Result<T, Error>,
    ) -> Result<T, Error> {
        let Some(id) = requested else {
            return new();
        };
        let document = document(id.clone());
        let held = matches!(&document, Document::Page(page) if self.row_pages.contains_key(page));
        if !held && self.store.chunks(&document)?.is_empty() {
            Ok(id.clone())
        } else {
            Err(taken())
        }
    }

    pub(crate) fn area_of(&mut self, page: &PageId) -> Result<AreaId, Error> {
        if self.row_pages.contains_key(page) {
            return self.area_of_row_page(page);
        }
        let mut unread = None;
        for area in model::areas(self.doc(&Document::Workspace)?) {
            match self.doc(&Document::Area(area.id.clone())) {
                Ok(doc) if model::live(doc, PAGES, page.as_str()).is_some() => return Ok(area.id),
                Ok(_) | Err(Error::NotFound) => {}
                Err(error) => unread = Some(error),
            }
        }
        match (self.area_of_row_page(page), unread) {
            (Err(Error::NotFound), Some(error)) => Err(error),
            (found, _) => found,
        }
    }

    pub(crate) fn page_lives(&mut self, page: &PageId) -> Result<bool, Error> {
        match self.area_of(page) {
            Ok(_) => Ok(true),
            Err(Error::NotFound) => Ok(false),
            Err(unreadable) => Err(unreadable),
        }
    }

    fn area_of_row_page(&mut self, page: &PageId) -> Result<AreaId, Error> {
        let table = self.table_of_row_page(page)?.ok_or(Error::NotFound)?;
        self.live_table_area(&table)
    }

    pub(crate) fn table_doc(&mut self, table: &BlockId) -> Result<&mut AutoCommit, Error> {
        if self.table_name(table)?.is_none() {
            return Err(Error::NotFound);
        }
        self.doc(&Document::Table(table.clone()))
    }

    pub(crate) fn table_index(
        &mut self,
        block: &BlockId,
    ) -> Result<(&mut AutoCommit, &mut database::Index), Error> {
        self.table_doc(block)?;
        self.database_index(block)
    }

    pub(crate) fn page_doc(&mut self, page: &PageId) -> Result<&mut AutoCommit, Error> {
        self.doc(&Document::Page(page.clone()))
    }
}
