use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};

use automerge::legacy::OpType;
use automerge::{
    ActorId, AutoCommit, Change, ChangeHash, ObjId, ROOT, ReadDoc, ScalarValue, Value,
};

use crate::automation::{ATTENTION, LAST};
use crate::copies::{Copies, Heads, Held, Unit, Units, first_fields};
use crate::database::{CELLS, Database, FIELDS, OPTIONS, any_cell};
use crate::inverse::by_key;
use crate::inverse_staying::{listed, shown};
use crate::joined::{RANKS, own_column, own_value};
use crate::link_index::LINKS;
use crate::model::{BLOCK, BLOCKS, DELETED, PARENT, SORT, TEXT, VIEWS};
use crate::patch::is_mark_key;
use crate::proposal::PROPOSALS;
use crate::review_stand::{Path, cell_of, entries_at, is_aside, read, value_in};
use crate::review_text::excerpt;
use crate::revision::Known;
use crate::revision_changes::{Reading, written_by, written_paths};
use crate::revision_hidden::{Spot, by, spot};
use crate::revision_undo::{reverted_by, undone_by};
use crate::row_page::id_of;
use crate::section::{TextMark, VALUE};
use crate::section_value::REGISTRY;
use crate::store::Store;
use crate::told_name::ToldName;
use crate::workspace::Workspace;
use crate::{
    Action, ActionId, Actor, BlockId, Cell, CopiedRun, Document, Error, Field, FieldId, Operation,
    OptionId, PageId, Permission, RowId, connection,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Went {
    pub title: String,
    pub words: Option<String>,
    pub actions: Vec<ActionId>,
    pub by_others: bool,
}

#[derive(Default)]
pub(crate) struct Stood {
    tables: HashMap<BlockId, Database>,
    titles: HashMap<PageId, String>,
}

type Marked = HashMap<ObjId, HashSet<(String, String)>>;
type Letters = HashMap<Document, HashSet<ObjId>>;

struct Fact {
    path: Path,
    value: Option<ScalarValue>,
    id: ObjId,
}

#[derive(Default)]
struct Text {
    units: Vec<Unit>,
    letters: HashSet<ObjId>,
    marked: Marked,
}

impl Text {
    fn on(doc: &AutoCommit, heads: Heads, copies: &Copies) -> Result<Self, Error> {
        let mut text = Self::default();
        let views = by_key(doc, &ROOT, VIEWS, heads);
        let views = views.map_or_else(Vec::new, |views| listed(doc, &views, heads));
        for (_, view) in views {
            let Some(block) = string(doc, &view, BLOCK, heads) else {
                continue;
            };
            let block = shown(doc, (BLOCKS, &block), heads);
            if let Some(held) = block.and_then(|block| by_key(doc, &block, TEXT, heads)) {
                text.read(Units::read(doc, &held, heads)?, copies);
            }
        }
        Ok(text)
    }

    fn read(&mut self, units: Units, copies: &Copies) {
        for unit in units.items.iter().filter(|unit| !unit.is_blank()) {
            self.letters.extend(copies.line(unit.id.clone()));
        }
        for mark in &units.marks {
            let first = units.items.partition_point(|unit| unit.start < mark.start);
            let inside = units.items[first..].iter();
            let told = marked_as(mark.name(), mark.value());
            for unit in inside.take_while(|unit| unit.start < mark.end) {
                for id in copies.line(unit.id.clone()) {
                    self.marked.entry(id).or_default().insert(told.clone());
                }
            }
        }
        self.units.extend(units.items);
    }

    fn lines(&self, among: impl Fn(&ObjId) -> bool) -> Vec<String> {
        let mut lines = vec![(String::new(), true)];
        for unit in &self.units {
            match &unit.value {
                Held::Scalar(ScalarValue::Str(text)) => {
                    let (line, counts) = lines.last_mut().expect("one");
                    line.push_str(text);
                    *counts &= unit.is_blank() || among(&unit.id);
                }
                value if value.opens() => lines.push((String::new(), true)),
                _ => {}
            }
        }
        lines.retain(|(line, counts)| *counts && !line.trim().is_empty());
        lines.into_iter().map(|(line, _)| line).collect()
    }

    fn words(&self, lost: &HashSet<ObjId>) -> String {
        let mut words = String::new();
        for unit in &self.units {
            match &unit.value {
                Held::Scalar(ScalarValue::Str(text)) if lost.contains(&unit.id) => {
                    words.push_str(&text.replace(VALUE, ""));
                }
                _ if (unit.is_blank() || unit.value.opens())
                    && !words.is_empty()
                    && !words.ends_with(' ') =>
                {
                    words.push(' ');
                }
                _ => {}
            }
        }
        words
    }
}

fn marked_as(name: &str, value: &ScalarValue) -> (String, String) {
    let told = match TextMark::of(name, value) {
        Some(TextMark::Value { formula, .. }) => formula,
        _ => value.to_string(),
    };
    (name.to_owned(), told)
}

fn string(doc: &AutoCommit, entry: &ObjId, key: &str, heads: Heads) -> Option<String> {
    read(doc, entry, key, heads)?.0.into_string().ok()
}

fn lives(doc: &AutoCommit, entry: &ObjId, heads: Heads) -> bool {
    let deleted = read(doc, entry, DELETED, heads);
    deleted.is_none_or(|(value, _)| value.as_bool() == Some(false))
}

fn is_told(document: &Document, path: &[String]) -> bool {
    let first = path.first().map_or("", String::as_str);
    let last = path.last().map_or("", String::as_str);
    let is_record = match document {
        Document::Workspace => {
            [LINKS, PROPOSALS, REGISTRY].contains(&first) || [LAST, ATTENTION].contains(&last)
        }
        _ => {
            let keys: Vec<&str> = path.iter().map(String::as_str).collect();
            (keys.split_last()).is_some_and(|(key, map)| connection::is_link(document, map, key))
        }
    };
    let is_place = [SORT, DELETED].contains(&last) || last.starts_with(RANKS);
    !is_record && !is_place && !is_aside(last)
}

fn holds(text: &str, gone: &HashSet<String>) -> bool {
    let words = text.split(|letter: char| !letter.is_ascii_hexdigit());
    words
        .filter(|word| word.len() == 32)
        .any(|id| gone.contains(id))
}

type Inside = Vec<(String, Held, ObjId)>;

fn inside(doc: &AutoCommit, held: &ObjId, heads: Heads) -> Result<Option<Inside>, Error> {
    if doc.object_type(held)?.is_sequence() {
        let items = Units::read(doc, held, heads)?.items.into_iter();
        let items = items.map(|unit| (String::new(), unit.value, unit.id));
        return Ok(Some(items.collect()));
    }
    let fields = first_fields(doc, held, heads, usize::MAX).into_iter();
    let fields: Inside = fields
        .map(|first| (first.key, first.stood.0, first.stood.1))
        .collect();
    let stays = Held::Scalar(ScalarValue::Boolean(false));
    let is_gone = |(key, value, _): &(String, Held, ObjId)| key == DELETED && *value != stays;
    Ok((!fields.iter().any(is_gone)).then_some(fields))
}

fn within(
    doc: &AutoCommit,
    (path, held): (&mut Path, &ObjId),
    heads: Heads,
    seen: &mut dyn FnMut(&Path, Option<ScalarValue>, ObjId),
) -> Result<(), Error> {
    match inside(doc, held, heads)? {
        Some(held) => each(doc, (path, held), heads, seen),
        None => Ok(()),
    }
}

fn each(
    doc: &AutoCommit,
    (path, held): (&mut Path, Inside),
    heads: Heads,
    seen: &mut dyn FnMut(&Path, Option<ScalarValue>, ObjId),
) -> Result<(), Error> {
    for (key, held, id) in held {
        path.push(key);
        match held {
            Held::Scalar(value) => seen(path, Some(value), id),
            Held::Object(_, object) => {
                if let Some(held) = inside(doc, &object, heads)? {
                    seen(path, None, id);
                    each(doc, (path, held), heads, seen)?;
                }
            }
        }
        path.pop();
    }
    Ok(())
}

fn facts(
    doc: &AutoCommit,
    (mut path, held): (Path, &ObjId),
    heads: Heads,
) -> Result<Vec<Fact>, Error> {
    let mut found = Vec::new();
    within(doc, (&mut path, held), heads, &mut |path, value, id| {
        let path = path.clone();
        found.push(Fact { path, value, id });
    })?;
    Ok(found)
}

struct Wrote {
    last: u64,
    hash: ChangeHash,
    action: usize,
}

struct Search<'a> {
    reverted: HashSet<&'a ActionId>,
    undone: HashSet<&'a ActionId>,
    taken: &'a [Action],
    later: &'a [Action],
    wrote: HashMap<Document, HashMap<ActorId, BTreeMap<u64, Wrote>>>,
    copies: HashMap<Document, Copies>,
    then: HashMap<Document, Vec<ChangeHash>>,
    own: HashMap<Document, (u64, ActorId)>,
    gone: HashSet<String>,
    whole: HashSet<Document>,
    lost: BTreeMap<usize, Letters>,
    missed: bool,
}

impl Search<'_> {
    fn heads(&self, document: &Document) -> Heads<'_> {
        self.then.get(document).map(Vec::as_slice)
    }

    fn writer(&self, document: &Document, id: &ObjId) -> Option<&Wrote> {
        let ObjId::Id(counter, by, _) = id else {
            return None;
        };
        let wrote = self.wrote.get(document)?.get(by)?;
        let (_, wrote) = wrote.range(..=counter).next_back()?;
        (*counter <= wrote.last).then_some(wrote)
    }

    fn is_own(&self, document: &Document, id: &ObjId) -> bool {
        let own = self.own.get(document).zip(match id {
            ObjId::Id(counter, by, _) => Some((counter, by)),
            ObjId::Root => None,
        });
        own.is_some_and(|((start, own), (counter, by))| own == by && counter >= start)
    }

    fn blame(&mut self, action: usize, document: &Document, letter: Option<ObjId>) {
        let Action { id, operation, .. } = &self.later[action];
        if self.reverted.contains(id) {
            return;
        }
        if matches!(operation, Operation::Revert { .. }) {
            self.missed = true;
            return;
        }
        let letters = self.lost.entry(action).or_default();
        let letters = letters.entry(document.clone()).or_default();
        letters.extend(letter);
    }

    fn loses(&mut self, doc: &mut AutoCommit, document: &Document, (path, id): (&Path, &ObjId)) {
        let mut id = id.clone();
        if path.last().is_some_and(String::is_empty)
            && let Some(copies) = self.copies.get(document)
        {
            id = copies.origin(&id);
        }
        if self.is_own(document, &id)
            && let Some((_, then)) = value_in(doc, path, self.heads(document))
        {
            id = then;
        }
        while let Some(wrote) = self.writer(document, &id) {
            let (hash, action) = (wrote.hash, wrote.action);
            let Action {
                id: by, operation, ..
            } = &self.later[action];
            let is_reverted = self.reverted.contains(by);
            let is_undone = !is_reverted && self.undone.contains(by);
            let (undone, stands) = match operation {
                _ if is_reverted => (vec![hash], None),
                Operation::Revert { reverted, .. } => {
                    let wrote = self.wrote[document].values().flat_map(BTreeMap::values);
                    let undone = wrote.filter(|one| reverted.contains(&self.later[one.action].id));
                    (undone.map(|undone| undone.hash).collect(), Some([hash]))
                }
                _ if is_undone => (vec![hash], Some([hash])),
                _ => return self.blame(action, document, None),
            };
            if is_reverted {
                self.loses_beside(doc, document, (path, &hash));
            }
            let stands = stands.as_ref().map(|stands| &stands[..]);
            let stands = value_in(doc, path, stands).map(|(value, _)| value);
            let is_gone = path.iter().any(|key| holds(key, &self.gone));
            let older = undone.iter().find_map(|hash| {
                let before = doc.get_change_meta_by_hash(hash)?.deps;
                let (value, older) = value_in(doc, path, Some(&before))?;
                let is_same = stands.as_ref() == Some(&value);
                let is_older = older != id && (is_same != is_reverted || is_reverted && is_gone);
                is_older.then_some(older)
            });
            id = match older {
                Some(older) => older,
                None if is_undone => {
                    let changes = self.taken.iter().flat_map(|action| &action.changes);
                    let mut changes = changes.filter(|(on, _)| on == document);
                    let is_equal_reverted = changes.any(|(_, hash)| {
                        let wrote = value_in(doc, path, Some(std::slice::from_ref(hash)));
                        wrote.map(|(value, _)| value) == stands
                    });
                    let stood = value_in(doc, path, self.heads(document));
                    let is_shown = stood.map(|(value, _)| value) == stands;
                    if is_shown && !is_equal_reverted {
                        self.blame(action, document, None);
                    }
                    return;
                }
                None => return self.missed |= !is_reverted && is_told(document, path),
            };
        }
    }

    fn loses_beside(
        &mut self,
        doc: &mut AutoCommit,
        document: &Document,
        (path, by): (&Path, &ChangeHash),
    ) {
        let before = doc.get_change_meta_by_hash(by).map(|change| change.deps);
        for (beside, id) in entries_at(doc, path, &before.unwrap_or_default()) {
            let stands = |heads| value_in(doc, &beside, heads).is_some();
            let is_gone = beside.iter().any(|key| holds(key, &self.gone));
            if !stands(Some(std::slice::from_ref(by))) && (is_gone || !stands(None)) {
                self.loses(doc, document, (&beside, &id));
            }
        }
    }

    fn loses_replaced(
        &mut self,
        doc: &mut AutoCommit,
        document: &Document,
        (was, now): (&Text, &Text),
    ) -> Result<(), Error> {
        let copies = self.copies.get(document);
        let origin = |id: &ObjId| copies.map_or_else(|| id.clone(), |copies| copies.origin(id));
        let stands: HashSet<ObjId> = was.letters.iter().chain(&now.letters).map(origin).collect();
        let changes = self.wrote.get(document).into_iter();
        let changes = changes.flat_map(HashMap::values).flat_map(BTreeMap::values);
        let (reverted, others): (Vec<&Wrote>, Vec<&Wrote>) =
            changes.partition(|wrote| self.reverted.contains(&self.later[wrote.action].id));
        let mut replaced = Vec::new();
        for wrote in reverted.iter().filter(|_| !others.is_empty()) {
            let change = doc.get_change_meta_by_hash(&wrote.hash);
            let Some(deps) = change.map(|change| change.deps) else {
                continue;
            };
            let at = |heads: &[ChangeHash]| Text::on(doc, Some(heads), &Copies::none());
            let (before, after) = (at(&deps)?, at(&[wrote.hash])?);
            let gone = before.letters.difference(&after.letters).map(origin);
            replaced.extend(gone.filter(|id| !stands.contains(id)));
        }
        for id in replaced {
            if let Some(action) = self.writer(document, &id).map(|wrote| wrote.action) {
                self.blame(action, document, Some(id));
            }
        }
        Ok(())
    }

    fn loses_text(
        &mut self,
        doc: &mut AutoCommit,
        document: &Document,
        (was, now): (&Text, &Text),
    ) -> Result<(), Error> {
        let mut unmarked: Marked = HashMap::new();
        for unit in &was.units {
            let origin = self
                .copies
                .get(document)
                .map(|copies| copies.origin(&unit.id));
            if was.letters.contains(&unit.id) && !now.letters.contains(&unit.id) {
                let wrote = self.writer(document, origin.as_ref().unwrap_or(&unit.id));
                if let Some(action) = wrote.map(|wrote| wrote.action) {
                    self.blame(action, document, Some(unit.id.clone()));
                }
                if let Held::Object(_, object) = &unit.value {
                    let (path, heads) = (vec![String::new()], self.heads(document));
                    let found = facts(doc, (path.clone(), object), heads)?;
                    let first = match origin.as_ref().filter(|origin| **origin != unit.id) {
                        Some(origin) => facts(doc, (path, origin), heads)?,
                        None => Vec::new(),
                    };
                    for Fact { path, value, id } in found {
                        let mut first = first.iter();
                        let first =
                            first.find(|first| (&first.path, &first.value) == (&path, &value));
                        let wrote = self.writer(document, first.map_or(&id, |first| &first.id));
                        if let Some(action) = wrote.map(|wrote| wrote.action) {
                            self.blame(action, document, None);
                        }
                    }
                }
            }
            let mut marks = was.marked.get(&unit.id).cloned().unwrap_or_default();
            let stays = now.marked.get(&unit.id);
            marks.retain(|mark| {
                holds(&mark.1, &self.gone) || !stays.is_some_and(|marks| marks.contains(mark))
            });
            if !marks.is_empty() {
                unmarked.insert(origin.unwrap_or_else(|| unit.id.clone()), marks);
            }
        }
        if !std::ptr::eq(was, now) {
            self.loses_replaced(doc, document, (was, now))?;
        }
        if unmarked.is_empty() {
            return Ok(());
        }
        let changes = self.wrote.get(document).into_iter();
        let changes = changes.flat_map(HashMap::values).flat_map(BTreeMap::values);
        let changes = changes.map(|wrote| {
            let brought_back =
                matches!(self.later[wrote.action].operation, Operation::Revert { .. });
            (brought_back, wrote.action, Reverse(wrote.last), wrote.hash)
        });
        let mut changes: Vec<(bool, usize, Reverse<u64>, ChangeHash)> = changes.collect();
        changes.sort_unstable();
        let mut reading = Reading::default();
        for (_, action, _, hash) in changes {
            let sought: HashSet<&(String, String)> = unmarked.values().flatten().collect();
            if sought.is_empty() {
                break;
            }
            let mut paths: HashSet<Path> = HashSet::new();
            written_by(doc, &hash, &mut reading, |map, _, operation| {
                if matches!(operation, OpType::MarkBegin(mark) if sought.contains(&marked_as(&mark.name, &mark.value)))
                {
                    paths.insert(map.to_vec());
                }
            });
            let Some(change) = doc.get_change_by_hash(&hash).filter(|_| !paths.is_empty()) else {
                continue;
            };
            for path in paths {
                for (id, marks) in added_marks(doc, &change, &path)? {
                    let Some(lost) = unmarked.get_mut(&id) else {
                        continue;
                    };
                    let known = lost.len();
                    lost.retain(|mark| !marks.contains(mark));
                    if lost.len() < known {
                        self.blame(action, document, Some(id));
                    }
                }
            }
        }
        Ok(())
    }
}

fn added_marks(doc: &AutoCommit, change: &Change, path: &[String]) -> Result<Marked, Error> {
    let at = |heads: &[ChangeHash]| -> Result<Marked, Error> {
        let mut text = Text::default();
        if let Some((Value::Object(_), held)) = value_in(doc, path, Some(heads)) {
            text.read(Units::read(doc, &held, Some(heads))?, &Copies::none());
        }
        Ok(text.marked)
    };
    let (before, mut after) = (at(change.deps())?, at(&[change.hash()])?);
    for (id, marks) in &mut after {
        if let Some(had) = before.get(id) {
            marks.retain(|mark| !had.contains(mark));
        }
    }
    Ok(after)
}

fn earlier_gone(pages: &HashMap<Document, OnPage>) -> Vec<(PageId, String)> {
    let mut before: Vec<String> = pages
        .values()
        .flat_map(|page| page.before.clone())
        .collect();
    let returned = pages.values().flat_map(|page| {
        let came = |id: &ObjId| !page.was.letters.contains(id);
        page.now.lines(came)
    });
    let mut returned: Vec<String> = returned.collect();
    let mut gone = Vec::new();
    for (document, page) in pages {
        for line in page.was.lines(|id| !page.now.letters.contains(id)) {
            let Some(at) = before.iter().position(|known| *known == line) else {
                continue;
            };
            before.swap_remove(at);
            if let Some(at) = returned.iter().position(|back| back.contains(&line)) {
                returned[at] = returned[at].replacen(&line, "", 1);
            } else if let Document::Page(id) = document {
                gone.push((id.clone(), line));
            }
        }
    }
    gone.sort_unstable();
    gone
}

struct OnPage {
    before: Vec<String>,
    was: Text,
    now: Text,
}

impl<S: Store> Workspace<S> {
    pub(crate) fn as_stood(&mut self, stepped: &[Document]) -> Result<Stood, Error> {
        let mut stood = Stood::default();
        for area in self.all_areas()? {
            let pages = self.pages(&area.id).unwrap_or_default();
            let titles = pages.into_iter().map(|page| (page.id, page.title));
            stood.titles.extend(titles);
        }
        for document in stepped {
            if let Document::Table(table) = document
                && let Some(known) = self.database(table)?
            {
                stood.tables.insert(table.clone(), known);
            }
        }
        Ok(stood)
    }

    fn wrote<'a>(
        &mut self,
        (reverted, later): (&'a [Action], &'a [Action]),
    ) -> Result<Search<'a>, Error> {
        let mut wrote: HashMap<Document, HashMap<ActorId, BTreeMap<u64, Wrote>>> = HashMap::new();
        let mut copies: HashMap<Document, Copies> = HashMap::new();
        let mut missed = false;
        for (at, action) in later.iter().enumerate() {
            if let Operation::Revert { copied, .. } = &action.operation {
                for run in copied {
                    let copies = copies.entry(run.document.clone());
                    copies.or_insert_with(Copies::none).follow(run);
                }
            }
            for (document, hash) in &action.changes {
                let doc = self.held(document);
                missed |= doc.is_err();
                let Ok(Some(doc)) = doc else {
                    continue;
                };
                let change = doc.get_change_meta_by_hash(hash);
                if let Some(change) = change.filter(|change| change.start_op <= change.max_op) {
                    let by = wrote.entry(document.clone()).or_default();
                    let by = by.entry(change.actor.into_owned()).or_default();
                    let made = Wrote {
                        last: change.max_op,
                        hash: *hash,
                        action: at,
                    };
                    by.insert(change.start_op, made);
                }
            }
        }
        Ok(Search {
            reverted: reverted.iter().map(|action| &action.id).collect(),
            taken: reverted,
            undone: undone_by(later.iter().filter_map(reverted_by)),
            later,
            wrote,
            copies,
            then: HashMap::new(),
            own: HashMap::new(),
            gone: HashSet::new(),
            whole: HashSet::new(),
            lost: BTreeMap::new(),
            missed,
        })
    }

    pub(crate) fn went(
        &mut self,
        (actor, revert): (&Actor, &ActionId),
        (reverted, later): (&[Action], &[Action]),
        copied: &[CopiedRun],
        stood: &Stood,
    ) -> Result<(Vec<Went>, bool), Error> {
        let mut search = self.wrote((reverted, later))?;
        let changes = self
            .actions(std::slice::from_ref(revert))?
            .remove(0)
            .changes;
        let mut queue: Vec<(Document, Path)> = Vec::new();
        let mut pages: HashMap<Document, OnPage> = HashMap::new();
        for (document, hash) in &changes {
            let doc = self.doc(document)?;
            let Some(own) = doc.get_change_meta_by_hash(hash) else {
                search.missed = true;
                continue;
            };
            let (then, by) = (own.deps, (own.start_op, own.actor.into_owned()));
            search.own.insert(document.clone(), by);
            search.then.insert(document.clone(), then.clone());
            let heads = Some(&then[..]);
            for mut path in written_paths(doc, hash) {
                if path.last().is_some_and(|key| is_mark_key(key)) {
                    continue;
                }
                path.pop_if(|last| last == DELETED);
                let Some((value, id)) = value_in(doc, &path, heads) else {
                    continue;
                };
                let now = value_in(doc, &path, None);
                let stays = now.is_some_and(|(now, by)| match value.is_object() {
                    true => by == id && lives(doc, &id, None),
                    false => by == id || now == value,
                });
                let mut above =
                    (1..=path.len()).filter_map(|end| value_in(doc, &path[..end], heads));
                if stays || above.any(|(value, id)| value.is_object() && !lives(doc, &id, heads)) {
                    continue;
                }
                match value.is_object() {
                    true => queue.push((document.clone(), path)),
                    false => search.loses(doc, document, (&path, &id)),
                }
            }
            if matches!(document, Document::Page(_)) {
                let mut copies = Copies::none();
                let copied = copied.iter().filter(|run| run.document == *document);
                copied.for_each(|run| copies.follow(run));
                let changes = reverted.iter().flat_map(|action| &action.changes);
                let changes = changes.filter(|(changed, _)| changed == document);
                let changes = changes.filter_map(|(_, hash)| {
                    let change = doc.get_change_meta_by_hash(hash)?;
                    Some((change.start_op, change.deps))
                });
                let first = changes.min_by_key(|(start, _)| *start);
                let first = first.map(|(_, deps)| deps).unwrap_or_default();
                let before = Text::on(doc, Some(&first), &Copies::none())?;
                let on = OnPage {
                    before: before.lines(|_| true),
                    was: Text::on(doc, heads, &Copies::none())?,
                    now: Text::on(doc, None, &copies)?,
                };
                pages.insert(document.clone(), on);
            }
        }
        for (table, was) in &stood.tables {
            self.misreads(&mut search, table, was, &mut queue)?;
        }
        loop {
            while let Some((document, path)) = queue.pop() {
                self.visiting(document.clone(), |workspace| {
                    workspace.goes(&mut search, (document, path), &mut queue)
                })?;
            }
            let documents: Vec<Document> = search.wrote.keys().cloned().collect();
            for document in documents {
                if !search.whole.contains(&document) {
                    self.visiting(document.clone(), |workspace| {
                        workspace.breaks(&mut search, &document, (&pages, &mut queue))
                    })?;
                }
            }
            if queue.is_empty() {
                break;
            }
        }
        let went = self.went_of(&search, (actor, &pages), stood)?;
        Ok((went, search.missed))
    }

    fn misreads(
        &mut self,
        search: &mut Search,
        table: &BlockId,
        was: &Database,
        queue: &mut Vec<(Document, Path)>,
    ) -> Result<(), Error> {
        let now = self.database(table)?;
        let now = now.map_or_else(Vec::new, |known| known.fields);
        let turned = was.fields.iter().filter_map(|was| {
            let now = now.iter().find(|now| now.id == was.id)?;
            let is_same = (now.kind, now.several) == (was.kind, was.several);
            (!is_same).then_some((was.id.as_str(), (was, now)))
        });
        let turned: HashMap<&str, (&Field, &Field)> = turned.collect();
        if turned.is_empty() {
            return Ok(());
        }
        let document = Document::Table(table.clone());
        for (field, (was, now)) in &turned {
            if !was.options.is_empty() && now.options.is_empty() {
                let path = [BLOCKS, table.as_str(), FIELDS, field, OPTIONS];
                queue.push((document.clone(), path.map(str::to_owned).into()));
            }
        }
        let doc = self.doc(&document)?;
        let mut found = Vec::new();
        within(doc, (&mut Vec::new(), &ROOT), None, &mut |path, _, id| {
            if cell_of(path).is_some_and(|(_, field)| turned.contains_key(field)) {
                found.push((path.clone(), id));
            }
        })?;
        for (path, id) in found {
            let Some((row, field)) = cell_of(&path) else {
                continue;
            };
            let Some((was, now)) = turned.get(field) else {
                continue;
            };
            let shown = |field| match any_cell(doc, table, &RowId::stored(row), field)? {
                Cell::Links(rows) => Some((String::new(), rows)),
                cell => Some((cell.text(field), Vec::new())),
            };
            if shown(was) != shown(now) {
                search.loses(doc, &document, (&path, &id));
            }
        }
        Ok(())
    }

    fn goes(
        &mut self,
        search: &mut Search,
        (document, path): (Document, Path),
        queue: &mut Vec<(Document, Path)>,
    ) -> Result<(), Error> {
        if path.is_empty() && !search.whole.insert(document.clone()) {
            return Ok(());
        }
        let Some(doc) = self.held(&document)? else {
            return Ok(());
        };
        let heads = search.heads(&document);
        let Some((_, held)) = value_in(doc, &path, heads) else {
            return Ok(());
        };
        let mut found = vec![Fact {
            path: path.clone(),
            value: None,
            id: held.clone(),
        }];
        found.extend(facts(doc, (path.clone(), &held), heads)?);
        if path.is_empty() && matches!(document, Document::Page(_)) {
            let was = Text::on(doc, heads, &Copies::none())?;
            search.loses_text(doc, &document, (&was, &Text::default()))?;
        }
        let mut elsewhere: Option<Path> = None;
        for Fact { path, value, id } in found {
            if elsewhere.as_ref().is_some_and(|row| path.starts_with(row)) {
                continue;
            }
            let is_entry = value.is_none() && !path.iter().any(|key| key == CELLS);
            if is_entry && let Some(last) = path.last().filter(|last| !last.is_empty()) {
                if let Some(spot) = spot(&document, &path)
                    && spot != Spot::Document(document.clone())
                    && (path.len() == 2 || path.len() == 4 && matches!(spot, Spot::Row(..)))
                {
                    if self.shows(&spot)? {
                        elsewhere = Some(path);
                        continue;
                    }
                    let content = match spot {
                        Spot::Row(table, row) => Document::Page(id_of(&table, &row)),
                        Spot::Document(content) => content,
                        _ => document.clone(),
                    };
                    if let Document::Page(page) = &content {
                        search.gone.insert(page.to_string());
                        queue.push((Document::Comments(page.clone()), Vec::new()));
                    }
                    if content != document {
                        queue.push((content, Vec::new()));
                    }
                }
                if let Document::Table(table) = &document {
                    match path.get(path.len().saturating_sub(2)).map(String::as_str) {
                        Some(FIELDS) => {
                            let field = own_column(table, &FieldId::stored(last));
                            search.gone.insert(field.to_string());
                        }
                        Some(OPTIONS) => {
                            let option = own_value(table, &OptionId::stored(last));
                            search.gone.insert(option.to_string());
                        }
                        _ => {}
                    }
                }
                search.gone.insert(last.clone());
            }
            let is_letter = value.is_some() && path.last().is_some_and(String::is_empty);
            if !(is_letter && matches!(document, Document::Page(_))) {
                let doc = self.doc(&document)?;
                search.loses(doc, &document, (&path, &id));
            }
        }
        Ok(())
    }

    fn breaks(
        &mut self,
        search: &mut Search,
        document: &Document,
        (pages, queue): (&HashMap<Document, OnPage>, &mut Vec<(Document, Path)>),
    ) -> Result<(), Error> {
        let Some(doc) = self.held(document)? else {
            return Ok(());
        };
        if let Some(page) = pages.get(document) {
            search.loses_text(doc, document, (&page.was, &page.now))?;
        }
        if search.gone.is_empty() {
            return Ok(());
        }
        let heads = search.heads(document);
        if matches!(document, Document::Page(_)) && !pages.contains_key(document) {
            let was = Text::on(doc, heads, &Copies::none())?;
            search.loses_text(doc, document, (&was, &was))?;
        }
        let mut found = Vec::new();
        within(
            doc,
            (&mut Vec::new(), &ROOT),
            None,
            &mut |path, value, id| {
                let names = |text: &str| holds(text, &search.gone);
                let named = matches!(&value, Some(ScalarValue::Str(text)) if names(text));
                if (named || path.last().is_some_and(|key| names(key))) && is_told(document, path) {
                    found.push((path.clone(), id));
                }
            },
        )?;
        for (path, id) in found {
            search.loses(self.doc(document)?, document, (&path, &id));
            if let (Document::Area(_), [_, page, key]) = (document, &path[..])
                && key == PARENT
                && !search.gone.contains(page)
                && !self.page_lives(&PageId::stored(page))?
            {
                queue.push((document.clone(), path[..2].to_vec()));
            }
        }
        Ok(())
    }

    fn went_of(
        &mut self,
        search: &Search,
        (actor, pages): (&Actor, &HashMap<Document, OnPage>),
        stood: &Stood,
    ) -> Result<Vec<Went>, Error> {
        let mut known = Known::default();
        let lost = search.lost.iter().rev();
        let lost: Vec<(&Action, &Letters)> =
            lost.map(|(at, lost)| (&search.later[*at], lost)).collect();
        let actions: Vec<&Action> = lost.iter().map(|(action, _)| *action).collect();
        let lost = lost.into_iter().map(|lost| (&lost.0.id, lost));
        let lost: HashMap<&ActionId, (&Action, &Letters)> = lost.collect();
        let mut named: Vec<Went> = Vec::new();
        for (title, actions) in
            self.action_titles(&actions, &stood.tables, (&stood.titles, &mut known))?
        {
            match named.iter_mut().find(|known| known.title == title) {
                Some(known) => known.actions.extend(actions),
                None => named.push(Went {
                    title,
                    words: None,
                    actions,
                    by_others: false,
                }),
            }
        }
        for went in &mut named {
            let mut letters = Letters::new();
            for (action, lost) in went.actions.iter().filter_map(|id| lost.get(id)) {
                went.by_others |= by(action) != actor;
                for (document, lost) in *lost {
                    let known = letters.entry(document.clone()).or_default();
                    known.extend(lost.iter().cloned());
                }
            }
            let words = letters.iter().filter_map(|(document, lost)| {
                let page = pages.get(document)?;
                Some(page.was.words(lost))
            });
            let mut words: Vec<String> = words.collect();
            words.sort_unstable();
            let words = words.join(" ");
            went.words = (!words.trim().is_empty()).then(|| excerpt(&words));
        }
        for (page, line) in earlier_gone(pages) {
            let title = format!("Earlier text on {}", ToldName::Page(page).later());
            named.push(Went {
                title: self.names_told(&Permission::Owner, &title, &stood.titles, &mut known),
                words: Some(excerpt(&line)),
                actions: Vec::new(),
                by_others: false,
            });
        }
        Ok(named)
    }
}
