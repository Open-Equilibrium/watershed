use std::cell::OnceCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Weak};
use std::time::Duration;

use automerge::transaction::Transactable;
use automerge::{ActorId, AutoCommit, Change, ChangeHash, Patch, ROOT, ReadDoc};

use crate::app::{AppRuntime, AppRuntimeSource, Hosted};
use crate::history::{DateWriter, Header};
use crate::id::{random_bytes, taken};
use crate::link_index;
use crate::model::{self, AREAS, NAME, OWNER, PAGES, TABLES};
use crate::order::Order;
use crate::past::Followed;
use crate::review::Reviewed;
use crate::root_map;
use crate::store::{KeptKind, Store, Write};
use crate::typing::{Held, Typing};
use crate::workspace_commit::holds_large_change;
use crate::zone::Moment;
#[cfg(any(test, feature = "test-clock"))]
use crate::zone::Zone;
use crate::{
    Action, ActionId, Actor, AreaId, BlockId, Changed, Created, Document, Error, INDEX_VERSION,
    IndexWrite, Operation, Origin, PageId, Permission, PersonId, RowId, SourceId, clock, comment,
    database,
};

pub const MAX_DEVICE_KEY: usize = 256;

pub const MAX_DEVICE_VALUE: usize = 4_096;

pub const MAX_DEVICE_VALUES: usize = 10_000;

pub const RESTING_BYTES: usize = 128 * 1024 * 1024;

pub const LAST_TABLE_STAYS: Duration = Duration::from_secs(60);

const BYTES_PER_DOCUMENT: usize = 150_000;

const BYTES_PER_CHANGE: usize = 170;

const BYTES_PER_OPERATION: usize = 26;

pub struct Workspace<S: Store> {
    pub(crate) store: S,
    pub(crate) base: Option<(u64, Moment, usize)>,
    pub(crate) device: ActorId,
    owner: PersonId,
    pub(crate) docs: HashMap<Document, Loaded>,
    pub(crate) reading_charts: Vec<(PageId, BlockId)>,
    pub(crate) reading_depth: usize,
    pub(crate) reading_cut: bool,
    pub(crate) unread_source: bool,
    pub(crate) files: crate::source_read::FileReads,
    pub(crate) files_due: BTreeSet<(PageId, BlockId)>,
    pub(crate) files_waiting: BTreeSet<(PageId, BlockId)>,
    pub(crate) app_runtime: Option<AppRuntimeSource>,
    pub(crate) app_hosts: HashMap<BlockId, Hosted>,
    pub(crate) app_leases: HashMap<BlockId, u64>,
    pub(crate) opened_apps: Vec<Weak<crate::app::OpenedApp>>,
    pub(crate) used: Option<HashSet<Document>>,
    pub(crate) leased: u64,
    pub(crate) checks: crate::app_checks::Checks,
    pub(crate) page_bytes: usize,
    pub(crate) row_pages: HashMap<PageId, crate::row_page::Home>,
    pub(crate) told: HashSet<ActionId>,
    pub(crate) pending: Vec<Write>,
    pub(crate) pending_quote: Option<String>,
    pub(crate) computer: String,
    pub(crate) replica: Option<String>,
    pub(crate) failed_checks: HashMap<(BlockId, RowId), u32>,
    pub(crate) typing: Option<Typing>,
    pub(crate) held: Option<Held>,
    pub(crate) ended: Vec<Changed>,
    pub(crate) reviewed: Reviewed,
    resting_bytes: usize,
    pub(crate) unpacked: HashSet<Document>,
    last_table: Option<(Document, u64, i64)>,
    last_table_stays: Duration,
    pub(crate) uses: u64,
    pub(crate) joined: Vec<crate::joined_query::Held>,
    pub(crate) week_begins: i64,
    pub(crate) read_at: Option<OnceCell<Moment>>,
    #[cfg(any(test, feature = "test-clock"))]
    pub(crate) stands_in: Option<Zone>,
    pub(crate) past_limit: usize,
    pub(crate) changes: u64,
    pub(crate) last_access_decision: i64,
    pub(crate) writers: Vec<u32>,
    pub(crate) window: u32,
    pub(crate) checked: Option<crate::edit_guard::Checked>,
    pub(crate) range_version: i64,
    pub(crate) reader: Option<Permission>,
    pub(crate) next_date: Option<(u64, String, i64)>,
    pub(crate) commented: Option<comment::Commented>,
    pub(crate) damaged: HashSet<Document>,
    pub(crate) importing: Option<crate::ImportProgress>,
    pub(crate) turn: Option<crate::AgentTurn>,
    pub(crate) turns: HashMap<String, HashMap<String, ActionId>>,
}

pub(crate) type Nested = HashMap<PageId, Vec<PageId>>;

pub(crate) struct Loaded {
    pub doc: AutoCommit,
    pub(crate) used: u64,
    pub(crate) chunks: usize,
    pub(crate) bytes: usize,
    pub(crate) packed: usize,
    pub(crate) slow: bool,
    pub(crate) uncompressed: usize,
    pub(crate) order: Option<Order>,
    pub(crate) databases: HashMap<BlockId, database::Index>,
    pub(crate) fields: Option<(Vec<ChangeHash>, Arc<database::Database>)>,
    pub(crate) nested: Option<(Vec<ChangeHash>, Arc<Nested>)>,
    pub(crate) past: Option<Followed>,
}

impl Loaded {
    pub(crate) fn new(doc: AutoCommit, chunks: usize) -> Self {
        Self {
            doc,
            used: 0,
            chunks,
            bytes: 0,
            packed: 0,
            slow: false,
            uncompressed: 0,
            order: None,
            databases: HashMap::new(),
            fields: None,
            nested: None,
            past: None,
        }
    }

    pub(crate) fn saved(&self) -> Option<Self> {
        if self.chunks == 0 {
            return None;
        }
        let mut doc = self.doc.clone();
        doc.rollback();
        Some(Self {
            used: self.used,
            bytes: self.bytes,
            packed: self.packed,
            slow: self.slow,
            uncompressed: self.uncompressed,
            ..Self::new(doc, self.chunks)
        })
    }

    pub(crate) fn rests(&self) -> bool {
        self.chunks > 0 && self.doc.pending_ops() == 0
    }

    pub(crate) fn was_packed(&mut self, bytes: usize) {
        self.has_packed(bytes, 0, 0);
    }

    pub(crate) fn has_packed(&mut self, packed: usize, later: usize, later_bytes: usize) {
        self.chunks = 1 + later;
        self.bytes = packed + later_bytes;
        self.packed = packed;
        self.slow &= later > 0;
    }

    pub(crate) fn grew(&mut self, change: &automerge::Change) {
        self.uncompressed += change.raw_bytes().len();
    }

    fn memory(&self) -> usize {
        let held = self.doc.stats();
        BYTES_PER_DOCUMENT
            + held.num_ops as usize * BYTES_PER_OPERATION
            + held.num_changes as usize * BYTES_PER_CHANGE
            + self.uncompressed
            + (self.databases.values().map(database::Index::memory)).sum::<usize>()
    }

    pub(crate) fn unwritten(&mut self, made: ChangeHash) -> Vec<u8> {
        if self.chunks > 0 {
            return Vec::new();
        }
        let mut changes = self.doc.get_changes(&[]);
        changes.retain(|change| change.hash() != made);
        let changes: Vec<&[u8]> = changes.iter().map(Change::raw_bytes).collect();
        changes.concat()
    }
}

#[derive(Default)]
pub(crate) struct Written {
    pub(crate) created: Option<Created>,
    pub(crate) changed: Vec<Changed>,
    pub(crate) touched: Vec<Document>,
    pub(crate) new: Vec<(Document, AutoCommit)>,
    pub(crate) index: Vec<IndexWrite>,
}

impl Written {
    pub(crate) fn absorb(&mut self, other: Self) {
        self.touched.extend(other.touched);
        self.changed.extend(other.changed);
        self.index.extend(other.index);
        self.new.extend(other.new);
    }

    pub(crate) fn new(touched: Document, changed: Changed) -> Self {
        Self {
            created: None,
            changed: vec![changed],
            touched: vec![touched],
            new: Vec::new(),
            index: Vec::new(),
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
    pub(crate) app_pressed: bool,
    pub(crate) merged: Vec<(Document, automerge::ChangeHash, Vec<u8>)>,
    pub(crate) writes: Vec<Write>,
    pub(crate) redact: Vec<Action>,
    pub(crate) dropped: Vec<Document>,
    pub(crate) noted: Vec<Document>,
    pub(crate) edited: Vec<(BlockId, RowId)>,
}

pub(crate) fn header(action: &Action, date_writer: Option<DateWriter>) -> String {
    serde_json::to_string(&Header::of(action, date_writer)).expect("a serializable header")
}

fn table_of(document: &Document) -> Option<&BlockId> {
    match document {
        Document::Table(table) => Some(table),
        _ => None,
    }
}

impl<S: Store> Workspace<S> {
    pub fn create(owner: PersonId, mut store: S) -> Result<Self, Error> {
        if !store.chunks(&Document::Workspace)?.is_empty() {
            return Err(Error::Storage("the store already holds a Workspace".into()));
        }
        let mut this = Self::with(store, owner.clone())?;
        let mut doc = root_map::document(root_map::WORKSPACE, &this.device);
        doc.put(ROOT, OWNER, owner.as_str())?;
        let action = Action {
            id: ActionId::new()?,
            actor: Actor::Person(owner),
            origin: Origin::Ui,
            permission: Permission::Owner,
            operation: Operation::CreateWorkspace,
            changes: Vec::new(),
            heads: Vec::new(),
            at: 0,
            began: None,
            approver: None,
            quiet: false,
            turn: None,
        };
        this.record(
            action,
            &[Document::Workspace],
            vec![(Document::Workspace, doc)],
            Vec::new(),
            &mut Vec::new(),
        )?;
        let _ = this.store.index(&[], Some(INDEX_VERSION));
        Ok(this)
    }

    fn with(store: S, owner: PersonId) -> Result<Self, Error> {
        Ok(Self {
            store,
            base: None,
            device: ActorId::from(&random_bytes()?[..]),
            owner,
            docs: HashMap::new(),
            reading_charts: Vec::new(),
            reading_depth: 0,
            reading_cut: false,
            unread_source: false,
            files: crate::source_read::FileReads::default(),
            files_due: BTreeSet::new(),
            files_waiting: BTreeSet::new(),
            app_runtime: None,
            app_hosts: HashMap::new(),
            app_leases: HashMap::new(),
            opened_apps: Vec::new(),
            used: None,
            leased: 0,
            checks: crate::app_checks::Checks::default(),
            page_bytes: crate::MAX_PAGE_BYTES,
            row_pages: HashMap::new(),
            told: HashSet::new(),
            pending: Vec::new(),
            pending_quote: None,
            computer: String::new(),
            replica: None,
            failed_checks: HashMap::new(),
            typing: None,
            importing: None,
            turn: None,
            turns: HashMap::new(),
            held: None,
            ended: Vec::new(),
            reviewed: Reviewed::default(),
            resting_bytes: RESTING_BYTES,
            unpacked: HashSet::new(),
            last_table: None,
            last_table_stays: LAST_TABLE_STAYS,
            uses: 0,
            joined: Vec::new(),
            week_begins: 0,
            read_at: None,
            #[cfg(test)]
            stands_in: Some(Zone::UTC),
            #[cfg(all(feature = "test-clock", not(test)))]
            stands_in: None,
            past_limit: crate::MAX_PAST_BYTES,
            changes: 0,
            last_access_decision: crate::clock::now_ms(),
            writers: Vec::new(),
            window: 0,
            checked: None,
            range_version: 0,
            reader: Some(Permission::Owner),
            next_date: None,
            commented: None,
            damaged: HashSet::new(),
        })
    }

    pub fn open(store: S) -> Result<Self, Error> {
        Self::opened(store, Self::ensure_index)
    }

    pub fn open_unsearched(store: S) -> Result<Self, Error> {
        Self::opened(store, |_| Ok(()))
    }

    fn opened(
        store: S,
        prepare: impl FnOnce(&mut Self) -> Result<(), Error>,
    ) -> Result<Self, Error> {
        let mut this = Self::with(store, PersonId::new(""))?;
        let owner = model::string(this.doc(&Document::Workspace)?, &ROOT, OWNER)
            .ok_or_else(|| Error::Document("the Workspace document names no owner".into()))?;
        this.owner = PersonId::new(owner);
        this.resume_typing(prepare);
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

    pub fn remember_refusals(&mut self, work: &mut Self) {
        self.told.extend(work.told.drain());
    }

    pub fn storage(&mut self) -> &mut S {
        &mut self.store
    }

    pub fn beside(&self, store: S) -> Result<Self, Error> {
        self.not_held()?;
        if !store.staged() {
            return Err(Error::NotAllowed);
        }
        let mut work = Self::with(store, self.owner.clone())?;
        work.base = Some((self.changes, self.moment(), self.writers.len()));
        work.device = self.device.clone();
        work.computer = self.computer.clone();
        work.replica = self.replica.clone();
        work.week_begins = self.week_begins;
        work.reader = self.reader.clone();
        work.page_bytes = self.page_bytes;
        work.past_limit = self.past_limit;
        work.row_pages = self.row_pages.clone();
        work.told = self.told.clone();
        work.damaged = self.damaged.clone();
        work.changes = self.changes;
        work.window = self.window;
        work.writers.clone_from(&self.writers);
        work.next_date = self.next_date.clone();
        work.turn = self.turn.clone();
        work.turns = self.turns.clone();
        #[cfg(any(test, feature = "test-clock"))]
        {
            work.stands_in = self.stands_in.clone();
        }
        Ok(work)
    }

    pub fn typing_document(&self) -> Option<Document> {
        self.typing.as_ref().map(|t| Document::Page(t.page.clone()))
    }

    pub fn still_current(&self, work: &Self) -> bool {
        let now = self.moment();
        self.held.is_none()
            && self.device == work.device
            && self.computer == work.computer
            && self.week_begins == work.week_begins
            && work
                .base
                .as_ref()
                .is_some_and(|(_, at, _)| now.zone == at.zone && now.day() == at.day())
    }

    pub fn publish(
        &mut self,
        work: &mut Self,
        save: impl FnOnce(&mut S, &mut S) -> Result<HashSet<Document>, Error>,
    ) -> Result<(), Error> {
        if !self.still_current(work) {
            return Err(Error::Refused("The Workspace changed. Try again.".into()));
        }
        let (base, _, start) = work.base.take().ok_or(Error::NotAllowed)?;
        let documents = save(&mut self.store, &mut work.store)?;
        if self.changes == base {
            self.next_date = work.next_date.take();
        } else {
            self.next_date = None;
        }
        if documents.is_empty() && base == work.changes {
            return Ok(());
        }
        for document in documents {
            let previous = self.docs.remove(&document);
            if let Some(mut loaded) = work.docs.remove(&document) {
                self.uses += 1;
                loaded.used = self.uses;
                self.docs.insert(document.clone(), loaded);
            }
            if let Some(previous) = previous {
                work.docs.insert(document, previous);
            }
        }
        self.changes += work.changes - base;
        self.last_access_decision = self.last_access_decision.max(work.last_access_decision);
        self.writers.extend_from_slice(&work.writers[start..]);
        self.replica = work.replica.take();
        self.row_pages.clear();
        self.files_waiting.append(&mut work.files_waiting);
        self.told.extend(work.told.drain());
        self.turns.extend(work.turns.drain());
        self.joined.clear();
        self.commented = None;
        self.reviewed = Reviewed::default();
        Ok(())
    }

    pub fn into_store(self) -> S {
        self.store
    }

    pub fn replace_store(&mut self, store: S) -> S {
        self.docs.clear();
        self.typing = None;
        self.held = None;
        self.ended.clear();
        self.last_access_decision = crate::clock::now_ms();
        self.turns.clear();
        self.joined.clear();
        self.reviewed = Reviewed::default();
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

    pub fn favorites(&mut self) -> Result<Vec<String>, Error> {
        let kept = self.store.kept_under(KeptKind::Favorite, "")?;
        Ok(kept.into_iter().map(|(_, value)| value).collect())
    }

    pub fn keep_favorite(&mut self, id: String, value: Option<String>) -> Result<(), Error> {
        self.store.migrate(&[Write::Keep {
            kind: KeptKind::Favorite,
            id,
            value,
        }])
    }

    pub(crate) fn table_name(&mut self, table: &BlockId) -> Result<Option<String>, Error> {
        let doc = self.doc(&Document::Workspace)?;
        Ok(model::shown(doc, TABLES, table.as_str())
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
        self.unload(&Document::Page(page.clone()));
    }

    pub fn retain_loaded(&mut self, keep: impl FnMut(&Document) -> bool) {
        for document in self.unkept(keep) {
            self.unload(&document);
        }
        self.keep_joined();
    }

    fn keep_joined(&mut self) {
        let docs = &self.docs;
        self.joined.retain(|held| {
            let mut members = held.plan.members.iter();
            members.all(|member| docs.contains_key(&Document::Table(member.id.clone())))
        });
    }

    pub fn rest_unkept(&mut self, keep: impl FnMut(&Document) -> bool) -> bool {
        let known = self.unpacked.len();
        let mut resting = Vec::new();
        for document in self.unkept(keep) {
            let rests = matches!(document, Document::Page(_) | Document::Table(_));
            match self
                .docs
                .get(&document)
                .filter(|loaded| rests && loaded.rests())
            {
                Some(loaded) => resting.push((loaded.used, document)),
                None => drop(self.unload(&document)),
            }
        }
        resting.sort_unstable_by_key(|(used, _)| *used);
        let table = |(_, document): &(u64, Document)| matches!(document, Document::Table(_));
        let seen = self.last_table.take();
        if let Some(at) = resting.iter().rposition(table) {
            let now = clock::now_ms();
            let (used, document) = resting[at].clone();
            let since = seen
                .filter(|(_, seen, since)| *seen == used && *since <= now)
                .map_or(now, |(.., since)| since);
            if !self.leaves_in(since, now).is_zero() {
                resting.remove(at);
            }
            self.last_table = Some((document, used, since));
        }
        let mut held = self.loaded_bytes();
        for (_, document) in resting {
            if held <= self.resting_bytes {
                break;
            }
            held -= self.unload(&document);
        }
        self.keep_joined();
        self.unpacked.len() > known
    }

    fn unload(&mut self, document: &Document) -> usize {
        let Some(gone) = self.docs.remove(document) else {
            return 0;
        };
        match gone.reads_slowly() {
            true => self.unpacked.insert(document.clone()),
            false => self.unpacked.remove(document),
        };
        gone.memory()
    }

    pub fn last_table_leaves_in(&self) -> Option<Duration> {
        let (document, _, since) = self.last_table.as_ref()?;
        if !self.docs.contains_key(document) || self.loaded_bytes() <= self.resting_bytes {
            return None;
        }
        Some(self.leaves_in(*since, clock::now_ms()))
    }

    fn leaves_in(&self, since: i64, now: i64) -> Duration {
        let quiet = u64::try_from(now - since).unwrap_or(u64::MAX);
        self.last_table_stays
            .saturating_sub(Duration::from_millis(quiet))
    }

    pub fn loaded_bytes(&self) -> usize {
        self.docs.values().map(Loaded::memory).sum()
    }

    pub fn set_resting_bytes(&mut self, bytes: usize) {
        self.resting_bytes = bytes;
    }

    pub fn set_last_table_stays(&mut self, stays: Duration) {
        self.last_table_stays = stays;
    }

    fn unkept(&self, mut keep: impl FnMut(&Document) -> bool) -> Vec<Document> {
        let typed = self.typing.as_ref().map(|open| &open.page);
        let (kept, mut others): (Vec<&Document>, Vec<&Document>) =
            self.docs.keys().partition(|document| {
                let read = |loaded: &Loaded| loaded.past.as_ref().is_some_and(Followed::is_read);
                matches!(document, Document::Workspace | Document::Area(_))
                    || self.docs.get(document).is_some_and(read)
                    || matches!(document, Document::Page(page) if Some(page) == typed)
                    || keep(document)
            });
        let kept: HashSet<&BlockId> = kept.into_iter().filter_map(table_of).collect();
        if !kept.is_empty()
            && others.iter().any(|document| table_of(document).is_some())
            && let Some(workspace) = self.docs.get(&Document::Workspace)
        {
            let linking: HashSet<BlockId> = kept
                .iter()
                .flat_map(|table| link_index::linkers(&workspace.doc, table))
                .collect();
            others.retain(|document| {
                table_of(document).is_none_or(|table| {
                    !linking.contains(table)
                        && !link_index::linkers(&workspace.doc, table)
                            .iter()
                            .any(|linker| kept.contains(linker))
                })
            });
        }
        others.into_iter().cloned().collect()
    }

    pub(crate) fn visiting<T, E>(
        &mut self,
        document: Document,
        read: impl FnOnce(&mut Self) -> Result<T, E>,
    ) -> Result<T, E> {
        let loaded = self.docs.contains_key(&document);
        let found = read(self);
        if !loaded {
            self.unload(&document);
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

    fn begun_doc(&mut self, document: &Document) -> Result<Loaded, Error> {
        let chunks = self.store.chunks(document)?;
        match document {
            _ if !chunks.is_empty() => {
                let mut doc = model::load(&chunks.concat(), &self.device)?;
                Ok(Loaded {
                    bytes: chunks.iter().map(Vec::len).sum(),
                    packed: chunks[0].len(),
                    slow: chunks[1..].iter().any(|chunk| holds_large_change(chunk)),
                    uncompressed: doc.save_nocompress().len(),
                    ..Loaded::new(doc, chunks.len())
                })
            }
            Document::Page(page) => self.unwritten_row_page(page),
            Document::Comments(page) => comment::begin(&self.device, page),
            _ => Err(Error::NotFound),
        }
    }

    pub(crate) fn doc(&mut self, document: &Document) -> Result<&mut AutoCommit, Error> {
        if let Some(used) = &mut self.used
            && !used.contains(document)
        {
            used.insert(document.clone());
        }
        if !self.docs.contains_key(document) {
            let begun = self.begun_doc(document);
            match &begun {
                Ok(_) => self.damaged.remove(document),
                Err(Error::NotFound) => false,
                Err(_) => self.damaged.insert(document.clone()),
            };
            self.docs.insert(document.clone(), begun?);
            self.show_draft(document);
        }
        self.uses += 1;
        let loaded = self.docs.get_mut(document).expect("loaded above");
        loaded.used = self.uses;
        Ok(&mut loaded.doc)
    }

    pub(crate) fn was_about(&mut self, table: &BlockId) {
        if let Some(loaded) = self.docs.get_mut(&Document::Table(table.clone())) {
            self.uses += 1;
            loaded.used = self.uses;
        }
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
        let found = self.area_of_row_page(page);
        if found == Err(Error::NotFound)
            && unread.is_some()
            && let Some(area) = self.area_with(page)?
            && self.area_lives(&area)?
            && model::live(
                self.doc(&Document::Area(area.clone()))?,
                PAGES,
                page.as_str(),
            )
            .is_some()
        {
            return Ok(area);
        }
        found
    }

    pub(crate) fn area_lives(&mut self, area: &AreaId) -> Result<bool, Error> {
        let workspace = self.doc(&Document::Workspace)?;
        Ok(model::live(workspace, AREAS, area.as_str()).is_some())
    }

    pub(crate) fn page_lives(&mut self, page: &PageId) -> Result<bool, Error> {
        match self.area_of(page) {
            Ok(_) => Ok(true),
            Err(Error::NotFound) => Ok(false),
            Err(unreadable) => Err(unreadable),
        }
    }

    pub(crate) fn is_gone_from(&mut self, page: &PageId, home: Option<&PageId>) -> bool {
        if home == Some(page) {
            return false;
        }
        let lives = self.page_lives(page);
        self.unread_source |= lives.is_err();
        lives == Ok(false)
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
