use std::path::{Path, PathBuf};

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ROOT, ReadDoc, ScalarValueRef, ValueRef};
use serde::{Deserialize, Serialize};

use crate::model::{self, AREAS, KIND, NAME, PURGED};
use crate::root_map;
use crate::store::{Store, Write};
use crate::workspace::Written;
use crate::{
    Actor, Applied, AreaId, BlockId, Changed, ChartSource, Created, Document, Error, IndexEntry,
    IndexWrite, Mutation, Origin, PageId, Place, Request, Shown, SourceFile, SourceId, SourceTable,
    Target, Workspace, read_source,
};

const MAX_HOST: usize = 256;

pub(crate) const SOURCES: &str = "sources";
const FILE: &str = "file";
const FOLDER: &str = "folder";
pub(crate) const REPOSITORY: &str = "repository";
pub(crate) const REPO_OWNER: &str = "repository-owner";
pub(crate) const USED: &str = "used:";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SourceKind {
    File,
    Folder,
    Repository { owner: String, name: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceEntry {
    pub id: SourceId,
    pub parent: Option<PageId>,
    pub name: String,
    pub kind: SourceKind,
    pub protected: bool,
    pub gone: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceUser {
    pub page: PageId,
    pub block: BlockId,
}

pub(crate) fn source_entry(source: &SourceId, name: Option<&str>) -> IndexWrite {
    IndexWrite {
        found: crate::Found::Source,
        id: source.to_string(),
        entry: name.map(|name| IndexEntry {
            page: None,
            table: None,
            text: name.to_string(),
        }),
    }
}

pub(crate) fn live_ids(doc: &AutoCommit) -> Vec<String> {
    model::sorted(doc, SOURCES)
        .into_iter()
        .filter(|entry| entry.get(PURGED).is_none())
        .map(|entry| entry.id)
        .collect()
}

pub(crate) fn split_purged(doc: &AutoCommit) -> (Vec<SourceId>, Vec<SourceId>) {
    let ids = model::placements(doc, SOURCES).into_iter();
    ids.map(|(id, _, _)| SourceId::stored(&id))
        .partition(|id| model::is_purged(doc, SOURCES, id.as_str()))
}

pub(crate) fn delete_under(doc: &mut AutoCommit, pages: &[PageId]) -> Result<Vec<SourceId>, Error> {
    let under = |parent: &str| pages.iter().any(|page| page.as_str() == parent);
    let mut gone = model::sorted(doc, SOURCES);
    gone.retain(|source| source.get(model::PARENT).is_some_and(under));
    for source in &gone {
        let entry = model::live(doc, SOURCES, &source.id).ok_or(Error::NotFound)?;
        model::mark_deleted(doc, &entry)?;
    }
    Ok(gone
        .iter()
        .map(|entry| SourceId::stored(&entry.id))
        .collect())
}

impl<S: Store> Workspace<S> {
    pub fn sources(&mut self, area: &AreaId) -> Result<Vec<SourceEntry>, Error> {
        let mut placed = self.placed_sources(area)?;
        placed.retain(|source| !source.gone);
        Ok(placed)
    }

    pub fn placed_sources(&mut self, area: &AreaId) -> Result<Vec<SourceEntry>, Error> {
        let doc = self.doc(&Document::Area(area.clone()))?;
        let placed = model::sorted(doc, SOURCES).into_iter();
        let placed: Vec<_> = placed
            .map(|entry| (model::parent_of(doc, &entry).map(PageId::stored), entry))
            .collect();
        placed
            .into_iter()
            .map(|(parent, entry)| {
                let id = SourceId::stored(&entry.id);
                let gone = entry.get(PURGED).is_some();
                let (name, kind) = if gone {
                    (String::new(), SourceKind::File)
                } else {
                    self.source_content(&id)?
                };
                Ok(SourceEntry {
                    id,
                    parent,
                    name,
                    kind,
                    protected: entry.get(crate::role::PROTECTED) == Some("true"),
                    gone,
                })
            })
            .collect()
    }

    pub(crate) fn source_content(
        &mut self,
        source: &SourceId,
    ) -> Result<(String, SourceKind), Error> {
        let doc = self.doc(&Document::Source(source.clone()))?;
        let name = model::string(doc, &ROOT, NAME).unwrap_or_default();
        let kind = match model::string(doc, &ROOT, KIND).as_deref() {
            Some(FOLDER) => SourceKind::Folder,
            Some(REPOSITORY) => SourceKind::Repository {
                owner: model::string(doc, &ROOT, REPO_OWNER).unwrap_or_default(),
                name: name.clone(),
            },
            _ => SourceKind::File,
        };
        Ok((name, kind))
    }

    pub(crate) fn migrate_sources(&mut self) -> Result<(), Error> {
        let device = self.device.clone();
        let mut writes = Vec::new();
        for area in self.areas()? {
            let document = Document::Area(area.id);
            let doc = self.doc(&document)?;
            let Some(map) = model::child(doc, &ROOT, SOURCES) else {
                continue;
            };
            let before = writes.len();
            for id in doc.keys(&map).collect::<Vec<_>>() {
                let Some(entry) = model::child(doc, &map, &id) else {
                    continue;
                };
                if model::string(doc, &entry, NAME).is_none() {
                    continue;
                }
                let mut content = root_map::document(root_map::SOURCE, &device);
                content.put(ROOT, KIND, FILE)?;
                for key in doc.keys(&entry).collect::<Vec<_>>() {
                    if (key == NAME || key == KIND || key.starts_with(USED))
                        && let Some(value) = model::string(doc, &entry, &key)
                    {
                        content.put(ROOT, key.as_str(), value)?;
                        doc.delete(&entry, key)?;
                    }
                }
                writes.push(Write::Replace {
                    document: Document::Source(SourceId::stored(&id)),
                    snapshot: content.save(),
                });
            }
            if writes.len() > before {
                writes.push(Write::Replace {
                    snapshot: doc.save(),
                    document: document.clone(),
                });
                self.docs.remove(&document);
            }
        }
        if writes.is_empty() {
            return Ok(());
        }
        self.store.migrate(&writes)
    }

    pub(crate) fn source_index(&mut self, source: &SourceId) -> IndexWrite {
        let text = self.source_text(source).ok();
        source_entry(source, text.as_deref())
    }

    fn source_text(&mut self, source: &SourceId) -> Result<String, Error> {
        self.area_of_source(source)?;
        let (name, kind) = self.source_content(source)?;
        let mut words = vec![name];
        if let SourceKind::Repository { owner, .. } = kind {
            words.push(owner);
        }
        words.extend(self.source_tabs(source)?.into_iter().map(|tab| tab.name));
        Ok(words.join(" "))
    }

    pub fn source_path(&mut self, source: &SourceId) -> Result<Option<String>, Error> {
        self.store.source_path(source)
    }

    pub fn read_through(&mut self, source: &SourceId) -> Result<Option<String>, Error> {
        self.store.read_through(source)
    }

    pub fn set_read_through(
        &mut self,
        actor: &crate::Actor,
        source: &SourceId,
        host: Option<&str>,
    ) -> Result<(), Error> {
        self.permit(actor)?;
        self.area_of_source(source)?;
        self.repository_of(source)?;
        if host.is_some_and(|host| host.is_empty() || host.len() > MAX_HOST) {
            return Err(Error::WrongKind);
        }
        self.store.set_read_through(source, host)
    }

    pub fn add_source(
        &mut self,
        actor: &Actor,
        area: &AreaId,
        parent: Option<&PageId>,
        path: &str,
    ) -> Result<Applied, Error> {
        let metadata = std::fs::metadata(path).map_err(|_| Error::NotFound)?;
        let name = Path::new(path)
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or(Error::NotFound)?
            .to_string();
        let kind = if metadata.is_dir() {
            SourceKind::Folder
        } else {
            SourceKind::File
        };
        let applied = self.apply(Request {
            actor: actor.clone(),
            origin: Origin::Ui,
            mutation: Mutation::AddSource {
                area: area.clone(),
                parent: parent.cloned(),
                name,
                kind,
            },
        })?;
        if let Some(Created::Source(source)) = &applied.created {
            self.store.locate(source, path)?;
        }
        Ok(applied)
    }

    pub fn locate_source(
        &mut self,
        actor: &Actor,
        source: &SourceId,
        path: &str,
    ) -> Result<(), Error> {
        self.permit(actor)?;
        self.area_of_source(source)?;
        std::fs::metadata(path).map_err(|_| Error::NotFound)?;
        self.store.locate(source, path)
    }

    pub fn source_root(&mut self, source: &SourceId) -> Result<PathBuf, Error> {
        self.area_of_source(source)?;
        let path = self.store.source_path(source)?.ok_or(Error::NotFound)?;
        Ok(PathBuf::from(path))
    }

    pub fn source_file(&mut self, source: &SourceId, inside: &str) -> Result<SourceFile, Error> {
        read_source(&self.source_root(source)?, inside)
    }

    pub(crate) fn source_table(
        &mut self,
        source: &SourceId,
    ) -> Result<(String, SourceTable), Error> {
        let file = self.source_file(source, "");
        let table = file.and_then(|file| match file.shown {
            Shown::Table(table) => Ok((file.name, table)),
            _ => Err(Error::WrongKind),
        });
        self.unread_source |= table.is_err() && self.area_of_source(source) != Err(Error::NotFound);
        if let (Some(files), Ok((_, table))) = (&mut self.read_files, &table)
            && !files.contains_key(source)
        {
            files.insert(source.clone(), table.fingerprint());
        }
        table
    }

    pub fn source_users(&mut self, source: &SourceId) -> Result<Vec<SourceUser>, Error> {
        self.area_of_source(source)?;
        let mut users = Vec::new();
        for (block, page) in self.named_users(source)? {
            let reads = match self.chart(&page, &block) {
                Ok(Some(chart)) => chart.setup.source == Some(ChartSource::Source(source.clone())),
                _ => false,
            };
            if reads
                && self
                    .views(&page, 0, usize::MAX)
                    .is_ok_and(|views| views.iter().any(|view| view.block == block))
            {
                users.push(SourceUser { page, block });
            }
        }
        Ok(users)
    }

    fn named_users(&mut self, source: &SourceId) -> Result<Vec<(BlockId, PageId)>, Error> {
        let doc = self.doc(&Document::Source(source.clone()))?;
        let named = doc.map_range(&ROOT, ..).filter_map(|item| {
            let block = item.key.strip_prefix(USED)?;
            let ValueRef::Scalar(ScalarValueRef::Str(page)) = item.value else {
                return None;
            };
            Some((BlockId::stored(block), PageId::stored(&page)))
        });
        Ok(named.collect())
    }

    pub(crate) fn drawn_from(
        &mut self,
        source: &SourceId,
    ) -> impl Iterator<Item = Changed> + use<S> {
        let users = self.named_users(source).unwrap_or_default().into_iter();
        let charts = users.map(|(block, page)| Changed::Block(page, block));
        std::iter::once(Changed::Source(source.clone())).chain(charts)
    }

    pub(crate) fn area_holding_source(&mut self, source: &SourceId) -> Result<AreaId, Error> {
        let held = self.area_holding(SOURCES, source.as_str());
        if held.is_err() && self.held(&Document::Source(source.clone()))?.is_none() {
            return Err(Error::NotFound);
        }
        self.unread_source |= held.is_err();
        held?.ok_or(Error::NotFound)
    }

    pub(crate) fn area_of_source(&mut self, source: &SourceId) -> Result<AreaId, Error> {
        let area = self.area_holding_source(source)?;
        let doc = self.doc(&Document::Workspace)?;
        model::live(doc, AREAS, area.as_str()).ok_or(Error::NotFound)?;
        let doc = self.doc(&Document::Area(area.clone()))?;
        model::live(doc, SOURCES, source.as_str()).ok_or(Error::NotFound)?;
        if model::is_purged(doc, SOURCES, source.as_str()) {
            return Err(Error::NotFound);
        }
        Ok(area)
    }

    pub(crate) fn any_source_name(&mut self, source: &SourceId) -> Option<String> {
        let doc = self.doc(&Document::Source(source.clone())).ok()?;
        model::string(doc, &ROOT, NAME)
    }

    pub(crate) fn source_name(&mut self, source: &SourceId) -> Result<String, Error> {
        self.area_of_source(source)?;
        self.source_content(source).map(|(name, _)| name)
    }

    pub(crate) fn write_add_source(
        &mut self,
        area: &AreaId,
        parent: Option<&PageId>,
        name: &str,
        kind: &SourceKind,
    ) -> Result<Written, Error> {
        let kind = match kind {
            SourceKind::File => FILE,
            SourceKind::Folder => FOLDER,
            SourceKind::Repository { .. } => return Err(Error::WrongKind),
        };
        let mut content = root_map::document(root_map::SOURCE, &self.device);
        content.put(ROOT, NAME, name)?;
        content.put(ROOT, KIND, kind)?;
        let mut written = Written::pages(area);
        let id = self.place_source(area, parent, content, &mut written)?;
        written.created = Some(Created::Source(id));
        Ok(written)
    }

    pub(crate) fn place_source(
        &mut self,
        area: &AreaId,
        parent: Option<&PageId>,
        content: AutoCommit,
        written: &mut Written,
    ) -> Result<SourceId, Error> {
        let id = SourceId::new()?;
        let doc = self.doc(&Document::Area(area.clone()))?;
        let parent = model::live_parent(doc, parent)?;
        let map = model::top(doc, SOURCES)?;
        model::insert_under(doc, &map, id.as_str(), parent, Place::Last, &[])?;
        written.hold(Document::Source(id.clone()), content);
        Ok(id)
    }

    pub(crate) fn write_rename_source(
        &mut self,
        source: &SourceId,
        name: &str,
    ) -> Result<Written, Error> {
        let area = self.area_of_source(source)?;
        if let (_, SourceKind::Repository { .. }) = self.source_content(source)? {
            return Err(Error::WrongKind);
        }
        let content = self.doc(&Document::Source(source.clone()))?;
        content.put(ROOT, NAME, name)?;
        Ok(Written::source(source, area))
    }

    pub(crate) fn write_remove_source(&mut self, source: &SourceId) -> Result<Written, Error> {
        let area = self.area_holding_source(source)?;
        let doc = self.doc(&Document::Area(area.clone()))?;
        let entry = model::live(doc, SOURCES, source.as_str()).ok_or(Error::NotFound)?;
        model::mark_deleted(doc, &entry)?;
        let mut written = Written::pages(&area);
        written.index.push(source_entry(source, None));
        written.changed.extend(self.drawn_from(source));
        self.grants_left(&[Target::Source(source.clone())], &mut written)?;
        Ok(written)
    }

    pub(crate) fn write_move_source(
        &mut self,
        source: &SourceId,
        parent: Option<&PageId>,
        place: Place<&SourceId>,
    ) -> Result<Written, Error> {
        let area = self.area_of_source(source)?;
        let doc = self.doc(&Document::Area(area.clone()))?;
        let parent = model::live_parent(doc, parent)?;
        let map = model::top(doc, SOURCES)?;
        let place = place.map(SourceId::as_str);
        model::move_under(doc, &map, source.as_str(), parent, place)?;
        Ok(Written::pages(&area))
    }

    pub(crate) fn use_source(
        &mut self,
        source: &SourceId,
        page: &PageId,
        block: &BlockId,
        used: bool,
    ) -> Result<Written, Error> {
        let area = match self.area_holding_source(source) {
            Err(Error::NotFound) => return Err(Error::NotFound),
            area => area.ok(),
        };
        let content = self.doc(&Document::Source(source.clone()))?;
        let key = format!("{USED}{block}");
        if used {
            if model::string(content, &ROOT, &key).as_deref() != Some(page.as_str()) {
                content.put(ROOT, key, page.as_str())?;
            }
        } else if content.get(ROOT, key.as_str())?.is_some() {
            content.delete(ROOT, key)?;
        }
        Ok(match area {
            Some(area) => Written::source(source, area),
            None => Written::default().also(vec![Document::Source(source.clone())]),
        })
    }
}
