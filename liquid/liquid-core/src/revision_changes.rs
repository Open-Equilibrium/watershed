use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::ops::Range;

use automerge::legacy::{Key, ObjectId, OpId, OpType};
use automerge::transaction::Transactable;
use automerge::{AutoCommit, Change, ChangeHash, ObjType, Prop, ROOT, ReadDoc, Value};

use crate::comment::COMMENTS;
use crate::comparison::{Comparison, Content, Seen, Shown, ShownCell};
use crate::database::{self, Named};
use crate::dry_run::{Staged, Staging};
use crate::model::{
    self, APP, AREAS, BLOCK, BLOCKS, KIND, NAME, PAGES, SORT, TABLE, TABLES, TEXT, TITLE, VIEWS,
};
use crate::patch::{Holders, LOOKED_UP};
use crate::revision::content_purged;
use crate::row_move::moved_row;
use crate::store::Store;
use crate::workspace::Workspace;
use crate::{
    Action, ActionId, BlockId, Cell, Changed, Document, Error, FieldId, Mutation, Operation,
    PageId, ProposalId, RowId, patch, values,
};

pub(crate) const LIMIT: usize = 300;
pub(crate) const CONTEXT: usize = 40;
const SKIP: &[&str] = &[
    "sort",
    "deleted",
    "kind",
    "tile",
    "row-sort",
    "row-filter",
    "id",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObjectChange {
    pub kind: String,
    pub name: String,
    pub before: Option<String>,
    pub after: Option<String>,
    pub values_before: Vec<Range<usize>>,
    pub values_after: Vec<Range<usize>>,
    pub place: ChangePlace,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChangePlace {
    pub page: Option<PageId>,
    pub block: Option<BlockId>,
    pub row: Option<RowId>,
    pub field: Option<FieldId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProposedChanges {
    pub changes: Vec<ObjectChange>,
    pub follows: Vec<Changed>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Target {
    Block(String),
    Page(String),
    Row(String, String),
    Field(String, String),
    Table(String),
    Area(String),
    Comment(String),
    View(String, String),
}

impl Target {
    pub(crate) fn place(&self) -> ChangePlace {
        let mut place = ChangePlace::default();
        let (block, row, field) = match self {
            Self::Page(page) => {
                place.page = Some(PageId::stored(page));
                return place;
            }
            Self::Area(_) | Self::Comment(_) => return place,
            Self::Block(block) | Self::Table(block) | Self::View(_, block) => (block, None, None),
            Self::Row(table, row) => (table, Some(row), None),
            Self::Field(table, field) => (table, None, Some(field)),
        };
        place.block = Some(BlockId::stored(block));
        place.row = row.map(|row| RowId::stored(row));
        place.field = field.map(|field| FieldId::stored(field));
        place
    }
}

fn key(prop: &Prop) -> String {
    match prop {
        Prop::Map(key) => key.clone(),
        Prop::Seq(at) => at.to_string(),
    }
}

fn keys(path: &[(automerge::ObjId, Prop)], last: Option<&str>) -> Vec<String> {
    path.iter()
        .map(|(_, prop)| key(prop))
        .chain(last.map(str::to_string))
        .collect()
}

pub(crate) fn paths_of(patches: &[automerge::Patch]) -> Vec<Vec<String>> {
    let mut found: Vec<Vec<String>> = Vec::new();
    let mut seen = HashSet::new();
    for patch in patches {
        if patch::is_mark(patch) {
            continue;
        }
        let last = match &patch.action {
            automerge::PatchAction::PutMap { key, .. }
            | automerge::PatchAction::DeleteMap { key } => Some(key.as_str()),
            _ => None,
        };
        let path = keys(&patch.path, last);
        if seen.insert(path.clone()) {
            found.push(path);
        }
    }
    found
}

pub(crate) fn places(
    doc: &mut AutoCommit,
    hash: &ChangeHash,
) -> (Vec<ChangeHash>, Vec<Vec<String>>) {
    let Some(change) = doc.get_change_by_hash(hash) else {
        return (Vec::new(), Vec::new());
    };
    let found = paths_of(&patch::places_of_change(doc, &change));
    (change.deps().to_vec(), found)
}

pub(crate) fn written(
    doc: &mut AutoCommit,
    hash: &ChangeHash,
) -> Option<Vec<(Vec<String>, OpType)>> {
    let mut found = Vec::new();
    let is_known = written_by(doc, hash, &mut Reading::default(), |map, key, action| {
        let path = map.iter().map(String::as_str).chain(key);
        found.push((path.map(str::to_owned).collect(), action.clone()));
    });
    is_known.then_some(found)
}

#[derive(Default)]
pub(crate) struct Reading {
    holders: Holders,
    newer: HashMap<ChangeHash, Change>,
    read: usize,
}

impl Reading {
    fn change(&mut self, doc: &mut AutoCommit, hash: &ChangeHash) -> Option<Change> {
        let known = self.newer.remove(hash);
        let change = known.or_else(|| ReadDoc::get_change_by_hash(&*doc, hash))?;
        self.read += 1;
        if self.read == LOOKED_UP && doc.pending_ops() == 0 {
            let newer = doc.get_changes(change.deps()).into_iter();
            self.newer = newer.map(|change| (change.hash(), change)).collect();
        }
        Some(change)
    }
}

pub(crate) fn written_by(
    doc: &mut AutoCommit,
    hash: &ChangeHash,
    reading: &mut Reading,
    mut each: impl FnMut(&[String], Option<&str>, &OpType),
) -> bool {
    let Some(change) = reading.change(doc, hash) else {
        return false;
    };
    let mut above: HashMap<ObjectId, Vec<String>> = HashMap::new();
    for (id, operation) in (change.start_op().get()..).zip(change.decode().operations) {
        let path = above.entry(operation.obj).or_insert_with_key(|object| {
            let object = patch::object(object);
            let path = reading.holders.path(doc, &object);
            if path.iter().all(|(_, prop)| matches!(prop, Prop::Map(_))) {
                return keys(&path, None);
            }
            let then = doc.parents_at(object, change.deps());
            then.map_or_else(|_| Vec::new(), |then| keys(&then.path(), None))
        });
        let last = match &operation.key {
            Key::Map(last) => Some(last.as_str()),
            Key::Seq(_) => None,
        };
        each(path, last, &operation.action);
        if matches!(operation.action, OpType::Make(_)) {
            let mut path = path.clone();
            path.push(last.unwrap_or_default().to_owned());
            above.insert(ObjectId::Id(OpId(id, change.actor_id().clone())), path);
        }
    }
    true
}

pub(crate) fn written_paths(doc: &mut AutoCommit, hash: &ChangeHash) -> HashSet<Vec<String>> {
    written_within(doc, hash, &mut Reading::default())
}

pub(crate) fn written_within(
    doc: &mut AutoCommit,
    hash: &ChangeHash,
    reading: &mut Reading,
) -> HashSet<Vec<String>> {
    let mut found = HashSet::new();
    written_by(doc, hash, reading, |map, key, _| {
        if key.is_some() || !found.contains(map) {
            found.insert(
                map.iter()
                    .map(String::as_str)
                    .chain(key)
                    .map(str::to_owned)
                    .collect(),
            );
        }
    });
    found
}

fn shown_by(doc: &AutoCommit, view: &str) -> Option<String> {
    let view = model::child(doc, &model::child(doc, &ROOT, VIEWS)?, view)?;
    [TABLE, APP, BLOCK]
        .iter()
        .find_map(|key| model::string(doc, &view, key))
}

fn target(doc: &AutoCommit, document: &Document, keys: &[String]) -> Option<Target> {
    let at = |index: usize| keys.get(index).cloned();
    match (document, keys.first().map(String::as_str)) {
        (Document::Page(_), Some(BLOCKS)) => at(1).map(Target::Block),
        (Document::Page(_), Some(VIEWS)) => {
            let view = at(1)?;
            let block = shown_by(doc, &view)?;
            Some(Target::View(view, block))
        }
        (Document::Area(_), Some(PAGES)) => at(1).map(Target::Page),
        (Document::App(app), _) => Some(Target::Block(app.to_string())),
        (Document::Code(code), _) => Some(Target::Block(code.to_string())),
        (Document::Comments(_), Some(COMMENTS)) => at(1).map(Target::Comment),
        (Document::Table(_), Some(BLOCKS)) => {
            let table = at(1)?;
            match (at(2).as_deref(), at(3)) {
                (Some("rows"), Some(row)) => Some(Target::Row(table, row)),
                (Some("fields"), Some(field)) => Some(Target::Field(table, field)),
                (Some(key), None) if let Some(row) = moved_row(key) => {
                    Some(Target::Row(table, row.to_string()))
                }
                _ => Some(Target::Table(table)),
            }
        }
        (Document::Workspace, Some(TABLES)) => at(1).map(Target::Table),
        (Document::Workspace, Some(AREAS)) => at(1).map(Target::Area),
        _ => None,
    }
}

fn scalars(doc: &AutoCommit, obj: &automerge::ObjId, out: &mut Vec<String>) {
    let Ok(kind) = doc.object_type(obj) else {
        return;
    };
    match kind {
        ObjType::Text => out.push(doc.text(obj).unwrap_or_default()),
        ObjType::Map | ObjType::Table => {
            for item in doc.map_range(obj, ..) {
                if SKIP.contains(&item.key.as_ref()) {
                    continue;
                }
                let child = item.id();
                match item.value.into_value() {
                    Value::Object(_) => scalars(doc, &child, out),
                    Value::Scalar(value) => match value.as_ref() {
                        automerge::ScalarValue::Str(text) if !text.is_empty() => {
                            out.push(text.to_string());
                        }
                        automerge::ScalarValue::F64(number) => out.push(number.to_string()),
                        automerge::ScalarValue::Int(number) => out.push(number.to_string()),
                        _ => {}
                    },
                }
            }
        }
        ObjType::List => {
            for item in doc.list_range(obj, ..) {
                let child = item.id();
                if let Value::Object(_) = item.value.into_value() {
                    scalars(doc, &child, out);
                }
            }
        }
    }
}

pub(crate) fn object(doc: &AutoCommit, path: &[&str]) -> Option<automerge::ObjId> {
    let mut obj = ROOT;
    for key in path {
        obj = model::child(doc, &obj, key)?;
    }
    (!model::deleted(doc, &obj)).then_some(obj)
}

fn block_kind(name: Option<&str>) -> &'static str {
    match name {
        Some("section") => "Text",
        Some("code") => "Code",
        Some("math") => "Math",
        Some("media") => "Media",
        Some("whiteboard") => "Whiteboard",
        Some("calculation") => "Calculation",
        Some("chart") => "Chart",
        Some("conversation") => "Conversation",
        Some("embed") => "Embed",
        Some("database") => "Table",
        _ => "Block",
    }
}

fn shown_row(
    doc: &AutoCommit,
    table: &str,
    row: &str,
    name: &mut dyn FnMut(Named) -> String,
) -> Option<Vec<ShownCell>> {
    let cells = database::row_cells(doc, &BlockId::stored(table), &RowId::stored(row))?;
    let shown = cells.into_iter().filter_map(|(field, cell)| {
        let text = match (&cell, &field.link) {
            (Cell::Empty | Cell::Checkbox(false), _) => return None,
            (Cell::Checkbox(true), _) => String::new(),
            (Cell::Links(rows), Some(target)) => {
                let titles: Vec<String> = rows
                    .iter()
                    .map(|row| name(Named::Row(target, row)))
                    .collect();
                values::join_names(titles.iter().map(String::as_str))
            }
            _ => cell.text(&field),
        };
        Some(ShownCell {
            field: field.id,
            name: field.name,
            cell,
            text,
        })
    });
    Some(shown.collect())
}

fn summary(
    doc: &AutoCommit,
    target: &Target,
    name: &mut dyn FnMut(Named) -> String,
) -> Option<Shown> {
    let mut ending = "";
    let shown = |kind, content| {
        Some(Shown {
            kind,
            content,
            ending: "",
        })
    };
    let (kind, text) = match target {
        Target::Block(block) => {
            let obj = object(doc, &[BLOCKS, block])?;
            let kind = block_kind(model::string(doc, &obj, KIND).as_deref());
            let text = match kind {
                "Text" => {
                    return shown(kind, Content::Paragraphs(model::section(doc, block)?));
                }
                "Whiteboard" => {
                    let count =
                        model::child(doc, &obj, crate::drawing::ELEMENTS).map_or(0, |elements| {
                            doc.map_range(&elements, ..)
                                .filter(|item| !model::deleted(doc, &item.id()))
                                .count()
                        });
                    return shown(kind, Content::Drawing(count));
                }
                "Code" => model::code(doc, block)?.text,
                "Math" => model::math(doc, block)?,
                "Media" => model::media(doc, block)?.name,
                "Conversation" => crate::conversation::title(doc, &BlockId::stored(block)),
                "Embed" => [NAME, crate::embed::ADDRESS]
                    .into_iter()
                    .filter_map(|key| model::string(doc, &obj, key))
                    .collect::<Vec<_>>()
                    .join(" "),
                _ => {
                    let mut out = Vec::new();
                    scalars(doc, &obj, &mut out);
                    out.join(", ")
                }
            };
            (kind, text)
        }
        Target::Page(page) => {
            let obj = object(doc, &[PAGES, page])?;
            ("Page", model::string(doc, &obj, TITLE).unwrap_or_default())
        }
        Target::Row(table, row) => {
            return shown("Row", Content::Cells(shown_row(doc, table, row, name)?));
        }
        Target::Field(table, field) => {
            object(doc, &[BLOCKS, table, "fields", field])?;
            let text = database::shown_field(doc, &BlockId::stored(table), field, name)?;
            ("Field", text)
        }
        Target::Table(table) => {
            let obj = object(doc, &[TABLES, table]).or_else(|| object(doc, &[BLOCKS, table]))?;
            ("Table", model::string(doc, &obj, NAME).unwrap_or_default())
        }
        Target::Area(area) => {
            let obj = object(doc, &[AREAS, area])?;
            ("Area", model::string(doc, &obj, NAME).unwrap_or_default())
        }
        Target::Comment(comment) => {
            let obj = object(doc, &[COMMENTS, comment])?;
            if crate::comment::is_resolved(doc, &obj) {
                ending = " (resolved)";
            }
            ("Comment", model::string(doc, &obj, TEXT)?)
        }
        Target::View(view, block) => {
            let view = object(doc, &[VIEWS, view])?;
            let shows = |key| model::string(doc, &view, key).is_some();
            if shows(TABLE) {
                ("Table", name(Named::Table(&BlockId::stored(block))))
            } else if shows(APP) {
                ("App", model::string(doc, &view, TITLE).unwrap_or_default())
            } else {
                ("", String::new())
            }
        }
    };
    let content = Content::Text(text);
    Some(Shown {
        kind,
        content,
        ending,
    })
}

fn targets(
    document: &Document,
    doc: &mut AutoCommit,
    hash: &ChangeHash,
) -> (Vec<ChangeHash>, Vec<Target>) {
    let Some(change) = doc.get_change_meta_by_hash(hash) else {
        return (Vec::new(), Vec::new());
    };
    let deps = change.deps.to_vec();
    let mut written = written(doc, hash).unwrap_or_default();
    written.retain(|(path, _)| !path.last().is_some_and(|key| patch::is_mark_key(key)));
    let mut seen = HashSet::new();
    let found = written
        .iter()
        .filter_map(|(path, _)| target(doc, document, path));
    let found = found.filter(|target| seen.insert(target.clone()));
    (deps, found.collect())
}

fn in_shown_order(doc: &AutoCommit, mut found: Vec<Target>) -> Vec<Target> {
    found.sort_by_cached_key(|target| {
        let (rank, path) = match target {
            Target::Table(table) => (0, vec![TABLES, table]),
            Target::Field(table, field) => (1, vec![BLOCKS, table, "fields", field]),
            Target::Row(table, row) => (2, vec![BLOCKS, table, "rows", row]),
            Target::Block(block) => (0, vec![BLOCKS, block]),
            Target::View(view, _) => (0, vec![VIEWS, view]),
            Target::Page(page) => (0, vec![PAGES, page]),
            Target::Area(area) => (0, vec![AREAS, area]),
            Target::Comment(comment) => (1, vec![COMMENTS, comment]),
        };
        let mut steps = path.iter();
        let entry = steps.try_fold(ROOT, |obj, key| model::child(doc, &obj, key));
        let sort = entry.and_then(|entry| model::string(doc, &entry, SORT));
        let id = path.last().map(|id| (*id).to_owned());
        (rank, sort, id)
    });
    found
}

type NameKey = (BlockId, Option<String>, Option<RowId>);

fn key_of(named: &Named) -> NameKey {
    match *named {
        Named::Table(table) => (table.clone(), None, None),
        Named::Field(table, field) => (table.clone(), Some(field.to_string()), None),
        Named::Row(table, row) => (table.clone(), None, Some(row.clone())),
    }
}

fn named_by((table, field, row): &NameKey) -> Named<'_> {
    match (field, row) {
        (Some(field), _) => Named::Field(table, field),
        (None, Some(row)) => Named::Row(table, row),
        (None, None) => Named::Table(table),
    }
}

struct Step<'a> {
    document: &'a Document,
    hash: ChangeHash,
    deps: Vec<ChangeHash>,
    found: Vec<Target>,
}

impl<S: Store> Workspace<S> {
    fn change_name(&mut self, named: &Named) -> Result<String, Error> {
        let found = match named {
            Named::Table(table) => self.table_name(table),
            Named::Field(table, id) => {
                let fields = self.database(table)?.map(|table| table.fields);
                let mut fields = fields.unwrap_or_default().into_iter();
                let field = fields.find(|field| field.id.as_str() == *id);
                return Ok(field.map(|field| field.name).unwrap_or_default());
            }
            Named::Row(table, row) => self.row_title(table, row).map(Some),
        };
        let shown = match found {
            Err(Error::NotFound) => None,
            found => found?.filter(|shown| !shown.is_empty()),
        };
        Ok(shown.unwrap_or_else(|| "Untitled".into()))
    }

    fn titled(&mut self, actions: &[Action]) -> Result<HashSet<String>, Error> {
        let mut titled = HashSet::new();
        for (document, hash) in actions.iter().flat_map(|action| &action.changes) {
            if let Document::Area(_) = document
                && let Some(doc) = self.held(document)?
            {
                let written = written_paths(doc, hash).into_iter();
                titled.extend(written.filter_map(|path| match &path[..] {
                    [pages, page, title] if pages == PAGES && title == TITLE => Some(page.clone()),
                    _ => None,
                }));
            }
        }
        Ok(titled)
    }

    fn compare(
        &mut self,
        doc: &mut AutoCommit,
        step: &Step,
        ends: impl Fn(&Target) -> bool,
        titled: &HashSet<String>,
        compared: &mut Comparison,
    ) -> Result<(), Error> {
        let mut found = step.found.clone();
        found.retain(|target| ends(target) || !compared.position.contains_key(target));
        if found.is_empty() {
            return Ok(());
        }
        let titles: HashMap<String, String> = found
            .iter()
            .filter_map(|target| match target {
                Target::Page(page) if !titled.contains(page) => {
                    let entry = model::child(doc, &ROOT, PAGES)
                        .and_then(|pages| model::child(doc, &pages, page))?;
                    Some((page.clone(), model::string(doc, &entry, TITLE)?))
                }
                _ => None,
            })
            .collect();
        model::show_at(doc, &[step.hash])?;
        let found = in_shown_order(doc, found);
        let mut failed = Ok(());
        let mut name = |named: Named| {
            self.change_name(&named).unwrap_or_else(|error| {
                failed = Err(error);
                String::new()
            })
        };
        let mut summary = |doc: &AutoCommit, target: &Target| {
            let mut shown = summary(doc, target, &mut name)?;
            if let Target::Page(page) = target
                && let Some(title) = titles.get(page)
            {
                shown.content = Content::Text(title.clone());
            }
            Some(shown)
        };
        let mut new = Vec::new();
        for target in found {
            let next = compared.seen.len();
            let at = *compared.position.entry(target.clone()).or_insert(next);
            if at == next {
                compared.seen.push(Seen {
                    target: target.clone(),
                    document: step.document.clone(),
                    before: None,
                    after: None,
                });
            }
            if ends(&target) {
                compared.seen[at].after = summary(doc, &target);
            }
            if at == next {
                new.push((at, target));
            }
        }
        if !new.is_empty() {
            model::show_at(doc, &step.deps)?;
        }
        for (at, target) in new {
            compared.seen[at].before = summary(doc, &target);
        }
        doc.integrate();
        failed
    }

    pub fn changes(&mut self, ids: &[ActionId]) -> Result<Vec<ObjectChange>, Error> {
        Ok(self.comparing(ids)?.told().0)
    }

    pub(crate) fn comparing(&mut self, ids: &[ActionId]) -> Result<Comparison, Error> {
        let mut actions = self.actions(ids)?;
        actions.retain(|action| !content_purged(action));
        let titled = self.titled(&actions)?;
        let mut copies: HashMap<&Document, AutoCommit> = HashMap::new();
        let mut steps = Vec::new();
        let mut last = HashMap::new();
        for (document, hash) in actions.iter().rev().flat_map(|action| &action.changes) {
            let doc = match copies.entry(document) {
                Entry::Occupied(copy) => copy.into_mut(),
                Entry::Vacant(place) => match self.held(document)? {
                    Some(doc) => place.insert(doc.clone()),
                    None => continue,
                },
            };
            let (deps, mut found) = targets(document, doc, hash);
            found.retain(|target| match target {
                Target::Table(table) => !model::is_purged(doc, TABLES, table),
                Target::Page(page) => !model::is_purged(doc, PAGES, page),
                _ => true,
            });
            last.extend(found.iter().map(|target| (target.clone(), steps.len())));
            let hash = *hash;
            steps.push(Step {
                document,
                hash,
                deps,
                found,
            });
        }
        let mut compared = Comparison::default();
        for (at, step) in steps.iter().enumerate() {
            let Some(doc) = copies.get_mut(step.document) else {
                continue;
            };
            let ends = |target: &Target| last.get(target) == Some(&at);
            self.compare(doc, step, ends, &titled, &mut compared)?;
        }
        Ok(compared)
    }

    pub fn proposed_changes(&mut self, proposal: &ProposalId) -> Result<ProposedChanges, Error> {
        let steps = self.stored_proposal(proposal)?.steps;
        let passages = match steps.iter().map(|step| &step.mutation).collect::<Vec<_>>()[..] {
            [
                Mutation::EditPage {
                    page,
                    passages,
                    hidden,
                    ..
                },
            ] => Some(self.passages_told(page, passages, hidden)?),
            _ => None,
        };
        let mut after = Vec::new();
        let look = |workspace: &mut Self, after: &mut Vec<_>, staged: &mut Staged| {
            let mut names: HashMap<NameKey, String> = HashMap::new();
            let mut failed = Ok(());
            let mut name = |named: Named| {
                let known = names.entry(key_of(&named));
                let found = known.or_insert_with(|| {
                    workspace.change_name(&named).unwrap_or_else(|error| {
                        failed = Err(error);
                        String::new()
                    })
                });
                found.clone()
            };
            for Staging {
                document,
                doc,
                hash,
            } in &mut staged.documents
            {
                let (_, found) = targets(document, doc, hash);
                for target in in_shown_order(doc, found) {
                    let shown = summary(doc, &target, &mut name);
                    after.push((document.clone(), target, shown));
                }
            }
            failed?;
            Ok(std::mem::take(&mut staged.changed))
        };
        let follows = self.dry_run(&steps, &mut after, |_, _, _, _| Ok(()), look)?;
        let mut names = HashMap::new();
        let mut compared = Comparison::default();
        for (document, target, after) in after {
            let before = self.shown_now(&document, &target, &mut names)?;
            compared.seen.push(Seen {
                target,
                document,
                before,
                after,
            });
        }
        Ok(ProposedChanges {
            changes: passages.unwrap_or_else(|| {
                let alone = compared
                    .seen
                    .iter()
                    .filter(|seen| compared.told_alone(seen));
                alone.filter_map(|seen| seen.whole(LIMIT)).collect()
            }),
            follows,
        })
    }

    fn shown_now(
        &mut self,
        document: &Document,
        target: &Target,
        names: &mut HashMap<NameKey, String>,
    ) -> Result<Option<Shown>, Error> {
        let doc = match self.doc(document) {
            Err(Error::NotFound) => return Ok(None),
            doc => doc?,
        };
        let mut unread = Vec::new();
        let shown = summary(doc, target, &mut |named| {
            let key = key_of(&named);
            let known = names.get(&key).cloned();
            known.unwrap_or_else(|| {
                unread.push(key);
                String::new()
            })
        });
        if unread.is_empty() {
            return Ok(shown);
        }
        for key in unread {
            let name = self.change_name(&named_by(&key))?;
            names.insert(key, name);
        }
        let mut known = |named: Named| names.get(&key_of(&named)).cloned().unwrap_or_default();
        Ok(summary(self.doc(document)?, target, &mut known))
    }

    pub(crate) fn touches_block(&mut self, action: &Action, block: &BlockId) -> bool {
        action.changes.iter().any(|(document, hash)| {
            self.doc(document).is_ok_and(|doc| {
                written_paths(doc, hash)
                    .iter()
                    .filter_map(|path| target(doc, document, path))
                    .any(|target| match target {
                        Target::Block(id) | Target::Table(id) => id == block.as_str(),
                        Target::Row(table, _) | Target::Field(table, _) => table == block.as_str(),
                        _ => false,
                    })
            })
        })
    }

    pub(crate) fn retitles(&mut self, action: &Action, page: &PageId) -> Result<bool, Error> {
        match &action.operation {
            Operation::Mutation(Mutation::RenamePage { page: renamed, .. }) => {
                return Ok(renamed == page);
            }
            Operation::Revert { purged: false, .. }
            | Operation::Run { .. }
            | Operation::App { .. } => {}
            _ => return Ok(false),
        }
        for (document, hash) in &action.changes {
            if !matches!(document, Document::Area(_)) {
                continue;
            }
            let doc = self.doc(document)?;
            let Some(entry) = object(doc, &[PAGES, page.as_str()]) else {
                continue;
            };
            let Some(change) = doc.get_change_meta_by_hash(hash) else {
                continue;
            };
            let deps = change.deps.to_vec();
            let title = |heads: &[ChangeHash]| {
                let found = doc.get_at(&entry, TITLE, heads).ok().flatten();
                found.and_then(|(title, _)| title.as_str().map(str::to_string))
            };
            let (before, after) = (title(&deps), title(&[*hash]));
            if before.is_some() && after.is_some() && before != after {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(crate) fn touches_row(
        &mut self,
        action: &Action,
        table: &BlockId,
        row: &RowId,
    ) -> Result<bool, Error> {
        for (document, hash) in &action.changes {
            if matches!(document, Document::Table(changed) if changed == table)
                && targets(document, self.doc(document)?, hash)
                    .1
                    .iter()
                    .any(|target| matches!(target, Target::Row(_, id) if id == row.as_str()))
            {
                return Ok(true);
            }
        }
        Ok(false)
    }
}
