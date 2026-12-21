use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjType, ROOT, ReadDoc, ScalarValueRef, ValueRef};
use encoding_rs::{Encoding, UTF_8, WINDOWS_1252};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::model::{self, KIND, NAME, PAGES, PARENT, SORT};
use crate::store::{Store, Write};
use crate::workspace::Written;
use crate::{
    Actor, Applied, AreaId, BlockId, Changed, ChartSource, Created, Document, Error, FieldId,
    IndexEntry, IndexWrite, MAX_FIELDS, Mutation, Origin, PageId, Place, Request, SourceId, Target,
    Workspace,
};

pub const MAX_SOURCE_FILE: u64 = 50 * 1024 * 1024;
pub const MAX_SOURCE_CELLS: usize = 1_000_000;
const MAX_HOST: usize = 256;

pub(crate) const SOURCES: &str = "sources";
pub(crate) const REPOSITORY: &str = "repository";
const USED: &str = "used:";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SourceKind {
    File,
    Folder,
    Repository { owner: String, name: String },
}

impl SourceKind {
    fn key(&self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Folder => "folder",
            Self::Repository { .. } => REPOSITORY,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceEntry {
    pub id: SourceId,
    pub parent: Option<PageId>,
    pub name: String,
    pub kind: SourceKind,
    pub protected: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileEntry {
    pub name: String,
    pub folder: bool,
    pub size: u64,
    pub modified: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    pub id: FieldId,
    pub name: String,
    pub number: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceTable {
    pub columns: Vec<Column>,
    pub rows: Vec<Vec<String>>,
    pub comma: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shown {
    Table(SourceTable),
    Text(String),
    Image(Vec<u8>),
    Pdf(Vec<u8>),
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceFile {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub modified: Option<i64>,
    pub shown: Shown,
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
            text: name.to_string(),
        }),
    }
}

pub(crate) fn column_id(name: &str) -> FieldId {
    let digest = Sha256::digest(name.as_bytes());
    let hex: String = digest[..16]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    FieldId::stored(&hex)
}

fn column_ids(names: &[String]) -> Vec<FieldId> {
    let mut taken: HashSet<FieldId> = names.iter().map(|name| column_id(name)).collect();
    let mut seen = HashSet::new();
    let mut copies: HashMap<&str, usize> = HashMap::new();
    names
        .iter()
        .map(|name| {
            if seen.insert(name.as_str()) {
                return column_id(name);
            }
            let copy = copies.entry(name.as_str()).or_insert(2);
            loop {
                let id = column_id(&format!("{name}#{copy}"));
                *copy += 1;
                if taken.insert(id.clone()) {
                    return id;
                }
            }
        })
        .collect()
}

pub(crate) fn number(text: &str, comma: bool) -> Option<f64> {
    let text = text.trim();
    if comma {
        let swapped: String = text
            .chars()
            .map(|char| match char {
                ',' => '.',
                '.' => ',',
                other => other,
            })
            .collect();
        return number(&swapped, false);
    }
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    let grouped = whole.contains(',');
    let groups: Vec<&str> = whole.split(',').collect();
    let whole_ok = if grouped {
        (1..=3).contains(&groups[0].len())
            && groups[1..].iter().all(|group| group.len() == 3)
            && groups
                .iter()
                .all(|group| group.bytes().all(|byte| byte.is_ascii_digit()))
    } else {
        !whole.is_empty() && whole.bytes().all(|byte| byte.is_ascii_digit())
    };
    let fraction_ok = fraction.bytes().all(|byte| byte.is_ascii_digit())
        && !(digits.contains('.') && fraction.is_empty());
    if !whole_ok || !fraction_ok {
        return None;
    }
    text.replace(',', "").parse().ok()
}

fn parse_csv(text: &str, separator: char) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut explicit = false;
    let mut chars = text.chars().peekable();
    while let Some(next) = chars.next() {
        match next {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                cell.push('"');
            }
            '"' if quoted => quoted = false,
            '"' if cell.is_empty() => {
                quoted = true;
                explicit = true;
            }
            '\r' if !quoted => {}
            '\n' if !quoted => {
                if explicit || !row.is_empty() || !cell.is_empty() {
                    row.push(std::mem::take(&mut cell));
                    rows.push(std::mem::take(&mut row));
                }
                explicit = false;
            }
            separator_char if !quoted && separator_char == separator => {
                row.push(std::mem::take(&mut cell));
            }
            other => cell.push(other),
        }
    }
    if explicit || !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows
}

pub(crate) fn table(text: &str, tab: bool) -> Result<SourceTable, Error> {
    let first = text.lines().next().unwrap_or_default();
    let header_width = |separator| parse_csv(first, separator).first().map_or(0, Vec::len);
    let separator = if tab {
        '\t'
    } else if header_width(';') > header_width(',') {
        ';'
    } else {
        ','
    };
    let comma = separator == ';';
    let mut rows = parse_csv(text, separator);
    let header = if rows.is_empty() {
        Vec::new()
    } else {
        rows.remove(0)
    };
    let width = rows.iter().map(Vec::len).fold(header.len(), usize::max);
    if width > MAX_FIELDS || (rows.len() + 1) * width > MAX_SOURCE_CELLS {
        return Err(Error::TooLarge);
    }
    for row in &mut rows {
        row.resize(width, String::new());
    }
    let names: Vec<String> = (0..width)
        .map(|at| {
            header
                .get(at)
                .filter(|name| !name.trim().is_empty())
                .cloned()
                .unwrap_or_else(|| format!("Column {}", at + 1))
        })
        .collect();
    let columns = column_ids(&names)
        .into_iter()
        .zip(names)
        .enumerate()
        .map(|(at, (id, name))| {
            let mut filled = rows
                .iter()
                .map(|row| row[at].trim())
                .filter(|cell| !cell.is_empty());
            let first = filled.next();
            let number = first.is_some_and(|cell| number(cell, comma).is_some())
                && filled.all(|cell| number(cell, comma).is_some());
            Column { id, name, number }
        })
        .collect();
    Ok(SourceTable {
        columns,
        rows,
        comma,
    })
}

fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

fn modified(metadata: &std::fs::Metadata) -> Option<i64> {
    let since = metadata.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    i64::try_from(since.as_millis()).ok()
}

fn read_capped(path: &Path) -> Result<Vec<u8>, Error> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(
        &mut options,
        rustix::fs::OFlags::NONBLOCK.bits() as i32,
    );
    let file = options.open(path).map_err(|_| Error::NotFound)?;
    if !file.metadata().map_err(|_| Error::NotFound)?.is_file() {
        return Err(Error::WrongKind);
    }
    let mut bytes = Vec::new();
    file.take(MAX_SOURCE_FILE + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Error::NotFound)?;
    if bytes.len() as u64 > MAX_SOURCE_FILE {
        return Err(Error::TooLarge);
    }
    Ok(bytes)
}

fn decode(bytes: &[u8]) -> String {
    match Encoding::for_bom(bytes) {
        Some((encoding, bom)) if encoding != UTF_8 => encoding
            .decode_without_bom_handling(&bytes[bom..])
            .0
            .into_owned(),
        Some((_, bom)) => utf8_or_windows_1252(&bytes[bom..]),
        None => utf8_or_windows_1252(bytes),
    }
}

fn utf8_or_windows_1252(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(_) => WINDOWS_1252
            .decode_without_bom_handling(bytes)
            .0
            .into_owned(),
    }
}

fn shown(path: &Path, size: u64) -> Result<Shown, Error> {
    let extension = extension(path);
    let text = |path: &Path| read_capped(path).map(|bytes| decode(&bytes));
    Ok(match extension.as_str() {
        "csv" | "tsv" => Shown::Table(table(&text(path)?, extension == "tsv")?),
        "txt" | "md" | "markdown" => Shown::Text(text(path)?),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "heic" | "pdf" if size > MAX_SOURCE_FILE => {
            return Err(Error::TooLarge);
        }
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "heic" => Shown::Image(read_capped(path)?),
        "pdf" => Shown::Pdf(read_capped(path)?),
        _ => Shown::Other,
    })
}

fn within(root: &Path, inside: &str) -> Result<PathBuf, Error> {
    if inside.is_empty() {
        return Ok(root.to_path_buf());
    }
    let relative = Path::new(inside);
    if !relative
        .components()
        .all(|component| matches!(component, Component::Normal(_)))
    {
        return Err(Error::NotFound);
    }
    let base = root.canonicalize().map_err(|_| Error::NotFound)?;
    let path = base
        .join(relative)
        .canonicalize()
        .map_err(|_| Error::NotFound)?;
    if !path.starts_with(&base) {
        return Err(Error::NotFound);
    }
    Ok(path)
}

pub fn list_source(root: &Path, inside: &str) -> Result<Vec<FileEntry>, Error> {
    let folder = within(root, inside)?;
    let mut listed = Vec::new();
    for item in std::fs::read_dir(&folder).map_err(|_| Error::NotFound)? {
        let Ok(item) = item else { continue };
        let name = item.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let Ok(metadata) = item.metadata() else {
            continue;
        };
        listed.push(FileEntry {
            folder: metadata.is_dir(),
            size: if metadata.is_dir() { 0 } else { metadata.len() },
            modified: modified(&metadata),
            name,
        });
    }
    listed.sort_by(|a, b| {
        b.folder
            .cmp(&a.folder)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(listed)
}

pub fn read_source(root: &Path, inside: &str) -> Result<SourceFile, Error> {
    let path = within(root, inside)?;
    let metadata = std::fs::metadata(&path).map_err(|_| Error::NotFound)?;
    if !metadata.is_file() {
        return Err(Error::WrongKind);
    }
    Ok(SourceFile {
        name: path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default(),
        path: path.to_string_lossy().into_owned(),
        size: metadata.len(),
        modified: modified(&metadata),
        shown: shown(&path, metadata.len())?,
    })
}

pub(crate) fn place_source(
    doc: &mut AutoCommit,
    parent: Option<&PageId>,
    id: &SourceId,
) -> Result<(), Error> {
    let map = sources_map(doc)?;
    let siblings: Vec<_> = model::sorted_in(doc, &map)
        .into_iter()
        .filter(|entry| entry.get(PARENT) == parent.map(PageId::as_str))
        .collect();
    let last = siblings.last().map(|entry| entry.id.as_str());
    let sort = model::sort_after(&siblings, last)?;
    let mut fields = vec![(SORT, sort.as_str())];
    if let Some(parent) = parent {
        fields.push((PARENT, parent.as_str()));
    }
    model::insert_in(doc, &map, id.as_str(), &fields)?;
    Ok(())
}

fn sources_map(doc: &mut AutoCommit) -> Result<automerge::ObjId, Error> {
    match model::child(doc, &ROOT, SOURCES) {
        Some(map) => Ok(map),
        None => Ok(doc.put_object(ROOT, SOURCES, ObjType::Map)?),
    }
}

pub(crate) fn live_ids(doc: &AutoCommit) -> Vec<String> {
    model::sorted(doc, SOURCES)
        .into_iter()
        .map(|entry| entry.id)
        .collect()
}

pub(crate) fn delete_under(doc: &mut AutoCommit, pages: &[PageId]) -> Result<Vec<SourceId>, Error> {
    let map = sources_map(doc)?;
    let under: Vec<String> = model::sorted_in(doc, &map)
        .into_iter()
        .filter(|source| {
            source
                .get(PARENT)
                .is_some_and(|parent| pages.iter().any(|page| page.as_str() == parent))
        })
        .map(|source| source.id)
        .collect();
    for source in &under {
        if let Some(entry) = model::live_in(doc, &map, source) {
            model::mark_deleted(doc, &entry)?;
        }
    }
    Ok(under
        .iter()
        .map(|source| SourceId::stored(source))
        .collect())
}

impl<S: Store> Workspace<S> {
    pub fn sources(&mut self, area: &AreaId) -> Result<Vec<SourceEntry>, Error> {
        let placed = model::sorted(self.doc(&Document::Area(area.clone()))?, SOURCES);
        placed
            .into_iter()
            .map(|entry| {
                let id = SourceId::stored(&entry.id);
                let (name, kind) = self.source_content(&id)?;
                Ok(SourceEntry {
                    id,
                    parent: entry.get(PARENT).map(PageId::stored),
                    name,
                    kind,
                    protected: entry.get(crate::role::PROTECTED) == Some("true"),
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
            Some("folder") => SourceKind::Folder,
            Some(REPOSITORY) => SourceKind::Repository {
                owner: model::string(doc, &ROOT, crate::source_repository::REPO_OWNER)
                    .unwrap_or_default(),
                name: name.clone(),
            },
            _ => SourceKind::File,
        };
        Ok((name, kind))
    }

    pub(crate) fn migrate_sources(&mut self) -> Result<(), Error> {
        let device = self.device.clone();
        let mut writes = Vec::new();
        let mut moved = Vec::new();
        for area in self.areas()? {
            let document = Document::Area(area.id.clone());
            let doc = self.doc(&document)?;
            let Some(map) = model::child(doc, &ROOT, SOURCES) else {
                continue;
            };
            let ids: Vec<String> = doc
                .map_range(&map, ..)
                .map(|item| item.key.to_string())
                .collect();
            let mut area_moved = false;
            for id in ids {
                let Some(entry) = model::child(doc, &map, &id) else {
                    continue;
                };
                let Some(name) = model::string(doc, &entry, NAME) else {
                    continue;
                };
                let kind = model::string(doc, &entry, KIND)
                    .unwrap_or_else(|| SourceKind::File.key().to_string());
                let used: Vec<(String, String)> = doc
                    .map_range(&entry, ..)
                    .filter_map(|item| {
                        let ValueRef::Scalar(ScalarValueRef::Str(page)) = item.value else {
                            return None;
                        };
                        item.key
                            .starts_with(USED)
                            .then(|| (item.key.to_string(), page.to_string()))
                    })
                    .collect();
                let mut content = model::document(&device);
                content.put(ROOT, NAME, name.as_str())?;
                content.put(ROOT, KIND, kind.as_str())?;
                for (key, page) in &used {
                    content.put(ROOT, key.as_str(), page.as_str())?;
                }
                writes.push(Write::Replace {
                    document: Document::Source(SourceId::stored(&id)),
                    snapshot: content.save(),
                });
                for key in [NAME, KIND]
                    .into_iter()
                    .chain(used.iter().map(|(key, _)| key.as_str()))
                {
                    doc.delete(&entry, key)?;
                }
                area_moved = true;
            }
            if area_moved {
                writes.push(Write::Replace {
                    document: document.clone(),
                    snapshot: doc.save(),
                });
                moved.push(document);
            }
        }
        for document in &moved {
            self.docs.remove(document);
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
            self.store.locate(source, Some(path))?;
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
        self.store.locate(source, Some(path))
    }

    pub fn source_root(&mut self, source: &SourceId) -> Result<PathBuf, Error> {
        self.area_of_source(source)?;
        let path = self.store.source_path(source)?.ok_or(Error::NotFound)?;
        Ok(PathBuf::from(path))
    }

    pub fn source_entries(
        &mut self,
        source: &SourceId,
        inside: &str,
    ) -> Result<Vec<FileEntry>, Error> {
        list_source(&self.source_root(source)?, inside)
    }

    pub fn source_file(&mut self, source: &SourceId, inside: &str) -> Result<SourceFile, Error> {
        read_source(&self.source_root(source)?, inside)
    }

    pub(crate) fn source_table(
        &mut self,
        source: &SourceId,
    ) -> Result<(String, SourceTable), Error> {
        let file = self.source_file(source, "")?;
        match file.shown {
            Shown::Table(table) => Ok((file.name, table)),
            _ => Err(Error::WrongKind),
        }
    }

    pub fn source_users(&mut self, source: &SourceId) -> Result<Vec<SourceUser>, Error> {
        self.area_of_source(source)?;
        let doc = self.doc(&Document::Source(source.clone()))?;
        let used: Vec<(BlockId, PageId)> = doc
            .map_range(&ROOT, ..)
            .filter_map(|item| {
                let block = item.key.strip_prefix(USED)?;
                let ValueRef::Scalar(ScalarValueRef::Str(page)) = item.value else {
                    return None;
                };
                Some((BlockId::stored(block), PageId::stored(&page)))
            })
            .collect();
        let mut users = Vec::new();
        for (block, page) in used {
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

    pub(crate) fn area_holding_source(&mut self, source: &SourceId) -> Result<AreaId, Error> {
        for area in model::areas(self.doc(&Document::Workspace)?) {
            let doc = self.doc(&Document::Area(area.id.clone()))?;
            if let Some(map) = model::child(doc, &ROOT, SOURCES)
                && model::child(doc, &map, source.as_str()).is_some()
            {
                return Ok(area.id);
            }
        }
        Err(Error::NotFound)
    }

    pub(crate) fn area_of_source(&mut self, source: &SourceId) -> Result<AreaId, Error> {
        let area = self.area_holding_source(source)?;
        let doc = self.doc(&Document::Area(area.clone()))?;
        let map = model::child(doc, &ROOT, SOURCES).ok_or(Error::NotFound)?;
        model::live_in(doc, &map, source.as_str()).ok_or(Error::NotFound)?;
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
        kind: SourceKind,
    ) -> Result<Written, Error> {
        if matches!(kind, SourceKind::Repository { .. }) {
            return Err(Error::WrongKind);
        }
        let id = SourceId::new()?;
        let doc = self.doc(&Document::Area(area.clone()))?;
        if let Some(parent) = parent {
            model::live(doc, PAGES, parent.as_str()).ok_or(Error::NotFound)?;
        }
        place_source(doc, parent, &id)?;
        let mut content = model::document(&self.device);
        content.put(ROOT, NAME, name)?;
        content.put(ROOT, KIND, kind.key())?;
        let mut written = Written::new(Document::Area(area.clone()), Changed::Pages(area.clone()));
        written.touched.push(Document::Source(id.clone()));
        written.created = Some(Created::Source(id.clone()));
        written.new.push((Document::Source(id), content));
        Ok(written)
    }

    pub(crate) fn write_source(
        &mut self,
        source: &SourceId,
        name: Option<&str>,
    ) -> Result<Written, Error> {
        let area = self.area_of_source(source)?;
        match name {
            Some(_)
                if matches!(
                    self.source_content(source)?.1,
                    SourceKind::Repository { .. }
                ) =>
            {
                Err(Error::WrongKind)
            }
            Some(name) => {
                let content = self.doc(&Document::Source(source.clone()))?;
                content.put(ROOT, NAME, name)?;
                Ok(Written::new(
                    Document::Source(source.clone()),
                    Changed::Pages(area),
                ))
            }
            None => {
                let doc = self.doc(&Document::Area(area.clone()))?;
                let map = sources_map(doc)?;
                let entry = model::live_in(doc, &map, source.as_str()).ok_or(Error::NotFound)?;
                model::mark_deleted(doc, &entry)?;
                let mut written = Written::new(Document::Area(area.clone()), Changed::Pages(area));
                self.grants_left(&[Target::Source(source.clone())], &mut written)?;
                Ok(written)
            }
        }
    }

    pub(crate) fn write_move_source(
        &mut self,
        source: &SourceId,
        parent: Option<&PageId>,
        place: Place<&SourceId>,
    ) -> Result<Written, Error> {
        let area = self.area_of_source(source)?;
        let doc = self.doc(&Document::Area(area.clone()))?;
        if let Some(parent) = parent {
            model::live(doc, PAGES, parent.as_str()).ok_or(Error::NotFound)?;
        }
        let map = sources_map(doc)?;
        let entry = model::live_in(doc, &map, source.as_str()).ok_or(Error::NotFound)?;
        let siblings: Vec<_> = model::sorted_in(doc, &map)
            .into_iter()
            .filter(|known| {
                known.id != source.as_str() && known.get(PARENT) == parent.map(PageId::as_str)
            })
            .collect();
        let place = place.map(SourceId::as_str);
        let sort = model::sort_at(&siblings, place)?;
        match parent {
            Some(parent) => doc.put(&entry, PARENT, parent.as_str())?,
            None if doc.get(&entry, PARENT)?.is_some() => doc.delete(&entry, PARENT)?,
            None => {}
        }
        doc.put(&entry, SORT, sort)?;
        Ok(Written::new(
            Document::Area(area.clone()),
            Changed::Pages(area),
        ))
    }

    pub(crate) fn use_source(
        &mut self,
        source: &SourceId,
        page: &PageId,
        block: &BlockId,
        used: bool,
    ) -> Result<Written, Error> {
        let area = self.area_holding_source(source)?;
        let content = self.doc(&Document::Source(source.clone()))?;
        let key = format!("{USED}{block}");
        if used {
            content.put(ROOT, key.as_str(), page.as_str())?;
        } else if content.get(ROOT, key.as_str())?.is_some() {
            content.delete(ROOT, key.as_str())?;
        }
        Ok(Written::new(
            Document::Source(source.clone()),
            Changed::Pages(area),
        ))
    }
}
