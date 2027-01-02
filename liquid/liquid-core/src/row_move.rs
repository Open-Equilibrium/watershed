use std::collections::{BTreeMap, HashMap, HashSet};

use automerge::legacy::Key;
use automerge::transaction::Transactable;
use automerge::{AutoCommit, Change, ReadDoc};
use serde::{Deserialize, Serialize};

use crate::ai_mark::{AiMark, Chance, Choice, MarkState, choices};
use crate::database::CELLS;
use crate::database::{self, Database, Index};
use crate::editors::Credits;
use crate::markdown::Line;
use crate::model::{self, DELETED, SORT};
use crate::numbering;
use crate::shown_id::NumberedId;
use crate::store::Store;
use crate::template_write::Spot;
use crate::values;
use crate::workspace::{Workspace, Written};
use crate::workspace_markdown::PAGE_LINK;
use crate::workspace_table::table_changed;
use crate::{
    BlockId, Cell, Changed, Created, Document, Error, Field, FieldId, FieldKind, Match, OptionId,
    PageId, Permission, Place, RowId, RowPlace, TextMark, TextStyle, ViewId,
};

pub const MAX_MOVED_ROWS: usize = 1_000;

const MOVED: &str = "moved:";
const KEPT_PAGE: &str = "kept-page";
const KEPT_ID: &str = "kept-id";
pub(crate) const CAME_FROM: &str = "came-from";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FieldMove {
    Into {
        field: FieldId,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        options: Vec<(OptionId, OptionId)>,
    },
    Add,
    Page,
    LeaveOut,
}

pub(crate) type RowAt = (BlockId, RowId);
pub(crate) type MovedOn = HashMap<String, Vec<RowAt>>;
type Matching = Vec<(FieldId, FieldMove)>;
type Shown = Vec<(String, Option<PageId>)>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Moved {
    pub(crate) to: RowAt,
    pub(crate) fields: Matching,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) closed: Option<PageId>,
}

impl Moved {
    pub(crate) fn link(to: RowAt) -> Self {
        Self {
            to,
            fields: Vec::new(),
            closed: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Kept {
    pub(crate) page: Option<PageId>,
    pub(crate) id: Option<NumberedId>,
    pub(crate) from: Vec<RowAt>,
}

impl Kept {
    pub(crate) fn read(entry: &model::Entry) -> Option<Box<Self>> {
        let from = entry.get(CAME_FROM)?;
        Some(Box::new(Self {
            page: entry.get(KEPT_PAGE).map(PageId::stored),
            id: entry.get(KEPT_ID).and_then(NumberedId::kept),
            from: serde_json::from_str(from).unwrap_or_default(),
        }))
    }
}

pub(crate) fn moved_key(row: &RowId) -> String {
    format!("{MOVED}{row}")
}

pub(crate) fn moved_row(key: &str) -> Option<RowId> {
    key.strip_prefix(MOVED).map(RowId::stored)
}

pub(crate) fn moved(doc: &AutoCommit, table: &BlockId, row: &RowId) -> Option<Moved> {
    let entry = database::any_entry(doc, table)?;
    serde_json::from_str(&model::string(doc, &entry, &moved_key(row))?).ok()
}

pub(crate) fn all_moved(doc: &AutoCommit, table: &BlockId) -> Vec<(RowId, RowAt)> {
    let Some(entry) = database::any_entry(doc, table) else {
        return Vec::new();
    };
    let end = format!("{}\u{7f}", MOVED);
    let keys: Vec<String> = doc
        .map_range(&entry, MOVED.to_owned()..end)
        .map(|item| item.key.to_string())
        .collect();
    keys.iter()
        .filter_map(|key| {
            let row = moved_row(key)?;
            let moved = moved(doc, table, &row)?;
            Some((row, moved.to))
        })
        .collect()
}

pub(crate) fn copied_links(doc: &AutoCommit, table: &BlockId) -> Vec<(RowId, RowAt)> {
    let mut links = all_moved(doc, table);
    links.retain(|(row, _)| database::any_row(doc, table, row).is_none());
    links
}

pub(crate) fn closed_as(doc: &AutoCommit, table: &BlockId, page: &PageId) -> Option<RowId> {
    let mut rows = all_moved(doc, table).into_iter().map(|(row, _)| row);
    rows.find(|row| moved(doc, table, row).is_some_and(|moved| moved.closed.as_ref() == Some(page)))
}

pub(crate) fn kept(doc: &AutoCommit, table: &BlockId, row: &RowId) -> Option<Box<Kept>> {
    let read = |entry: &automerge::ObjId, key| model::string(doc, entry, key);
    let entry = database::any_row(doc, table, row)?;
    Some(Box::new(Kept {
        from: serde_json::from_str(&read(&entry, CAME_FROM)?).unwrap_or_default(),
        page: read(&entry, KEPT_PAGE).map(|page| PageId::stored(&page)),
        id: read(&entry, KEPT_ID).and_then(|id| NumberedId::kept(&id)),
    }))
}

pub(crate) fn moved_since(doc: &AutoCommit, table: &BlockId, past: &AutoCommit) -> HashSet<RowId> {
    let before: HashSet<_> = all_moved(past, table).into_iter().collect();
    let now: HashSet<_> = all_moved(doc, table).into_iter().collect();
    let mut rows: HashSet<_> = before
        .symmetric_difference(&now)
        .map(|(row, _)| row.clone())
        .collect();
    for row in came_in(past, table).into_iter().chain(came_in(doc, table)) {
        if database::any_row(past, table, &row).is_some_and(|entry| model::is_undone(past, &entry))
            || kept(past, table, &row) != kept(doc, table, &row)
        {
            rows.insert(row);
        }
    }
    rows
}

pub(crate) fn left_alone(
    doc: &AutoCommit,
    table: &BlockId,
    changes: &[Change],
) -> Vec<(&'static str, String)> {
    let mut rows: HashSet<RowId> = all_moved(doc, table)
        .into_iter()
        .map(|(row, _)| row)
        .collect();
    if !rows.is_empty() {
        for operation in changes.iter().flat_map(|change| change.decode().operations) {
            if let Key::Map(key) = &operation.key
                && let Some(row) = moved_row(key)
            {
                rows.remove(&row);
            }
        }
    }
    let rows = rows.into_iter();
    rows.map(|row| (database::ROWS, row.to_string())).collect()
}

pub(crate) fn came_in(doc: &AutoCommit, table: &BlockId) -> Vec<RowId> {
    database::any_rows(doc, table)
        .into_iter()
        .filter(|(_, entry)| matches!(doc.get(entry, CAME_FROM), Ok(Some(_))))
        .map(|(row, _)| row)
        .collect()
}

pub(crate) fn point(
    doc: &mut AutoCommit,
    table: &BlockId,
    row: &RowId,
    moved: &Moved,
) -> Result<(), Error> {
    let entry = database::any_entry(doc, table).ok_or(Error::NotFound)?;
    let stored = serde_json::to_string(moved).map_err(|_| Error::WrongKind)?;
    doc.put(&entry, moved_key(row), stored)?;
    if let Some(entry) = database::any_row(doc, table, row)
        && !model::deleted(doc, &entry)
    {
        model::mark_deleted(doc, &entry)?;
    }
    Ok(())
}

fn set_or_clear(
    doc: &mut AutoCommit,
    entry: &automerge::ObjId,
    key: &str,
    value: Option<String>,
) -> Result<(), Error> {
    match value {
        Some(value) => doc.put(entry, key, value)?,
        None if doc.get(entry, key)?.is_some() => doc.delete(entry, key)?,
        None => {}
    }
    Ok(())
}

fn take_in(
    doc: &mut AutoCommit,
    index: &mut Index,
    table: &BlockId,
    known: Option<&RowId>,
    kept: &Kept,
    credits: &Credits,
    written: bool,
) -> Result<RowId, Error> {
    if index.awaits_numbers() {
        numbering::number_rows(doc, index, table, None)?;
    }
    let block = database::entry(doc, table)?;
    let rows = database::map(doc, &block, database::ROWS)?;
    let sort = index.key_at(Place::Last)?;
    let row = known.cloned().map_or_else(RowId::new, Ok)?;
    let entry = match model::child(doc, &rows, row.as_str()) {
        Some(entry) => {
            doc.put(&entry, SORT, sort)?;
            doc.put(&entry, DELETED, false)?;
            entry
        }
        None => {
            let entry = model::insert_in(doc, &rows, row.as_str(), &[(SORT, &sort)])?;
            doc.put_object(&entry, CELLS, automerge::ObjType::Map)?;
            entry
        }
    };
    set_or_clear(doc, &block, &moved_key(&row), None)?;
    let page = kept.page.as_ref().map(PageId::to_string);
    set_or_clear(doc, &entry, KEPT_PAGE, page)?;
    credits.write(doc, &entry)?;
    set_or_clear(
        doc,
        &entry,
        KEPT_ID,
        kept.id.as_ref().map(NumberedId::to_string),
    )?;
    let from = serde_json::to_string(&kept.from).map_err(|_| Error::WrongKind)?;
    set_or_clear(doc, &entry, CAME_FROM, Some(from))?;
    if written || doc.get(&entry, model::WRITTEN)?.is_some() {
        doc.put(&entry, model::WRITTEN, written)?;
    }
    if kept.id.is_none()
        && index.shows_ids()
        && !numbering::number_of(doc, &block, &entry)?.is_some()
    {
        numbering::number_row(doc, &block, &entry)?;
    }
    index.reread(doc, table, std::slice::from_ref(&row))?;
    Ok(row)
}

pub(crate) struct Carried {
    pub(crate) taken: Option<Cell>,
    pub(crate) left: Option<Cell>,
}

impl Carried {
    fn whole(cell: Cell) -> Self {
        Self {
            taken: Some(cell),
            left: None,
        }
    }

    fn nothing(cell: &Cell) -> Self {
        Self {
            taken: None,
            left: Some(cell.clone()),
        }
    }
}

pub(crate) fn carried(
    (from, cell, shown): (&Field, &Cell, &str),
    (to, options): (&Field, &[(OptionId, OptionId)]),
) -> Carried {
    match (cell, to.kind) {
        (Cell::Select(_) | Cell::Options(_), FieldKind::Select) => {
            let lands = |option: &str| {
                let chosen = options.iter().find(|(from, _)| from.as_str() == option);
                let chosen = chosen.map(|(_, to)| to.clone());
                let chosen = chosen.filter(|chosen| to.options.iter().any(|to| to.id == *chosen));
                chosen.or_else(|| {
                    let known = from
                        .options
                        .iter()
                        .find(|known| known.id.as_str() == option)?;
                    to.option_like(&known.name)
                })
            };
            let mut landed = Vec::new();
            let mut left = Vec::new();
            for option in values::ids(cell) {
                match lands(option) {
                    Some(to) => landed.push(to.to_string()),
                    None => left.push(option),
                }
            }
            let landed = values::distinct(landed.iter().map(String::as_str));
            if landed.is_empty() || !has_room(to, landed.len()) {
                return Carried::nothing(cell);
            }
            Carried {
                taken: Some(values::holding(to.kind, to.several, &landed)),
                left: Some(values::holding(from.kind, left.len() > 1, &left))
                    .filter(|left| *left != Cell::Empty),
            }
        }
        (_, FieldKind::Text) => Carried::whole(Cell::Text(shown.to_owned())),
        (Cell::Links(linked), FieldKind::Link) if !has_room(to, linked.len()) => {
            Carried::nothing(cell)
        }
        (Cell::Agent(_), FieldKind::Agent) => Carried::whole(cell.clone()),
        (cell, kind) if database::of_kind(kind, cell) => Carried::whole(cell.clone()),
        _ => Carried::nothing(cell),
    }
}

pub(crate) fn has_room(field: &Field, values: usize) -> bool {
    values <= if field.several { values::MAX_VALUES } else { 1 }
}

pub(crate) struct Landing {
    pub(crate) field: FieldId,
    pub(crate) cell: Cell,
    pub(crate) by_ai: Vec<String>,
    pub(crate) mark: Option<AiMark>,
}

impl Landing {
    pub(crate) fn empty(field: &FieldId) -> Self {
        Self {
            field: field.clone(),
            cell: Cell::Empty,
            by_ai: Vec::new(),
            mark: None,
        }
    }

    pub(crate) fn of(
        (from, by_ai, mark): (&Field, &[String], Option<&AiMark>),
        (to, options): (&Field, &[(OptionId, OptionId)]),
        cell: Cell,
    ) -> Self {
        let chosen = |choice: &Choice| match choice {
            Choice::Option(_) => {
                let landed = carried((from, &choice.cell(), ""), (to, options)).taken?;
                let option = values::ids(&landed).first().copied()?;
                Some(Choice::Option(OptionId::stored(option)))
            }
            Choice::Checked(_) => (to.kind == FieldKind::Checkbox).then(|| choice.clone()),
        };
        let from_option = from.kind == FieldKind::Select && to.kind == FieldKind::Select;
        let landed: Vec<String> = match from_option {
            true => by_ai
                .iter()
                .filter_map(
                    |option| match chosen(&Choice::Option(OptionId::stored(option)))? {
                        Choice::Option(landed) => Some(landed.to_string()),
                        Choice::Checked(_) => None,
                    },
                )
                .collect(),
            false if by_ai.is_empty() => Vec::new(),
            false => choices(&cell).into_iter().map(str::to_owned).collect(),
        };
        let mark = mark.filter(|mark| !mark.open() && !to.several && to.kind != FieldKind::Text);
        let mark = mark.and_then(|mark| {
            let MarkState::Filled(filled) = &mark.state else {
                return None;
            };
            let mut chances: Vec<Chance> = Vec::new();
            for chance in &mark.chances {
                let Some(choice) = chosen(&chance.choice) else {
                    continue;
                };
                let percent = chance.percent;
                match chances.iter_mut().find(|known| known.choice == choice) {
                    Some(known) => known.percent = known.percent.saturating_add(percent).min(100),
                    None => chances.push(Chance { choice, percent }),
                }
            }
            Some(AiMark {
                state: MarkState::Filled(chosen(filled)?),
                chances,
                ..mark.clone()
            })
        });
        Self {
            field: to.id.clone(),
            cell,
            by_ai: landed,
            mark,
        }
    }
}

fn composed(first: Matching, then: &[(FieldId, FieldMove)]) -> Matching {
    let mut matching = first;
    for (_, how) in &mut matching {
        let FieldMove::Into { field, options } = how else {
            continue;
        };
        let next = then.iter().find(|(known, _)| known == field);
        *how = match next.map(|(_, how)| how) {
            Some(FieldMove::Into {
                field,
                options: next,
            }) => {
                let on = |to: &OptionId| next.iter().find(|(from, _)| from == to);
                let through = options
                    .iter()
                    .filter_map(|(from, to)| Some((from.clone(), on(to)?.1.clone())));
                FieldMove::Into {
                    field: field.clone(),
                    options: through.collect(),
                }
            }
            Some(how) => how.clone(),
            None => FieldMove::Page,
        };
    }
    matching
}

pub(crate) fn fits(from: &Field, to: &Field) -> bool {
    if from.kind.from_history() || to.kind.from_history() {
        return false;
    }
    match to.kind {
        FieldKind::Text => !matches!(from.kind, FieldKind::Button | FieldKind::File),
        FieldKind::Link => {
            from.kind == FieldKind::Link && to.link.is_some() && from.link == to.link
        }
        FieldKind::Id | FieldKind::Formula | FieldKind::Button => false,
        kind => from.kind == kind,
    }
}

pub(crate) fn linking(field: &Field, places: &[RowAt]) -> Option<Match> {
    let within = places
        .iter()
        .filter(|(table, _)| field.link.as_ref() == Some(table));
    let mut rows: Vec<RowId> = within.map(|(_, row)| row.clone()).collect();
    rows.truncate(values::MAX_VALUES);
    match rows.len() {
        0 => None,
        1 => Some(Match::Is(Cell::Links(rows))),
        _ => Some(Match::AnyOf(Cell::Links(rows))),
    }
}

pub(crate) fn leaves_nothing(kind: FieldKind) -> bool {
    kind.from_history() || matches!(kind, FieldKind::Id | FieldKind::Formula | FieldKind::Button)
}

pub(crate) fn check_matching(
    source: &Database,
    target: &Database,
    fields: &[(FieldId, FieldMove)],
) -> Result<(), Error> {
    let (mut known, mut taken) = (HashSet::new(), HashSet::new());
    let first = |database: &Database, field: &FieldId| {
        database.title().is_some_and(|title| title.id == *field)
    };
    for (from, how) in fields {
        let field = source.field(from)?;
        if first(source, from) || leaves_nothing(field.kind) || !known.insert(from) {
            return Err(Error::WrongKind);
        }
        if let FieldMove::Into { field: into, .. } = how
            && (first(target, into) || !fits(field, target.field(into)?) || !taken.insert(into))
        {
            return Err(Error::WrongKind);
        }
    }
    Ok(())
}

struct Over<'a> {
    source: &'a Database,
    target: &'a Database,
    to: &'a BlockId,
    fields: &'a [(FieldId, FieldMove)],
    apart: bool,
}

impl<S: Store> Workspace<S> {
    pub(crate) fn living(&mut self, table: &BlockId, row: &RowId) -> Result<RowAt, Error> {
        let doc = match self.doc(&Document::Table(table.clone())) {
            Ok(doc) => doc,
            Err(Error::NotFound) => return Ok((table.clone(), row.clone())),
            Err(error) => return Err(error),
        };
        Ok(moved(doc, table, row).map_or_else(|| (table.clone(), row.clone()), |moved| moved.to))
    }

    fn copied_destination(&mut self, mut at: RowAt) -> Result<RowAt, Error> {
        let mut seen = HashSet::new();
        while let Some(doc) = self.held(&Document::Table(at.0.clone()))? {
            if let Some(link) = moved(doc, &at.0, &at.1) {
                return Ok(link.to);
            }
            if !database::any_row(doc, &at.0, &at.1).is_some_and(|row| model::is_undone(doc, &row))
            {
                break;
            }
            let Some(from) = kept(doc, &at.0, &at.1).and_then(|mut kept| kept.from.pop()) else {
                break;
            };
            if !seen.insert(at) {
                return Err(Error::Conflict);
            }
            at = from;
        }
        Ok(at)
    }

    pub(crate) fn refresh_copied_links(
        &mut self,
        copy: &BlockId,
        affected: impl Fn(&BlockId) -> bool,
    ) -> Result<Vec<RowId>, Error> {
        let document = Document::Table(copy.clone());
        let Some(doc) = self.held(&document)? else {
            return Ok(Vec::new());
        };
        let mut changed = Vec::new();
        for (id, at) in copied_links(doc, copy)
            .into_iter()
            .filter(|(_, (table, _))| affected(table))
        {
            let now = self.copied_destination(at.clone())?;
            if now != at {
                point(self.doc(&document)?, copy, &id, &Moved::link(now))?;
                changed.push(id);
            }
        }
        Ok(changed)
    }

    pub(crate) fn moved_on(&mut self, table: &BlockId) -> Result<MovedOn, Error> {
        if self.table_name(table)?.is_none() {
            return Ok(MovedOn::new());
        }
        let moved = all_moved(self.table_doc(table)?, table);
        moved
            .into_iter()
            .map(|(row, (there, now))| Ok((row.to_string(), self.places_of(&there, &now)?)))
            .collect()
    }

    pub(crate) fn places_of(&mut self, table: &BlockId, row: &RowId) -> Result<Vec<RowAt>, Error> {
        let mut places = vec![(table.clone(), row.clone())];
        if let Some(doc) = self.held(&Document::Table(table.clone()))?
            && let Some(kept) = kept(doc, table, row)
        {
            for place in kept.from.into_iter().rev() {
                if self.closed(&place)?.is_some() {
                    break;
                }
                places.push(place);
            }
        }
        Ok(places)
    }

    pub(crate) fn name_as_linked(
        &mut self,
        target: &BlockId,
        rows: &mut [RowId],
    ) -> Result<(), Error> {
        let (_, index) = match self.database_index(target) {
            Ok(found) => found,
            Err(Error::NotFound) => return Ok(()),
            Err(error) => return Err(error),
        };
        for row in rows {
            if index.at(row).is_none() && !index.moved.contains_key(row) {
                let mut moved = index.moved.iter();
                if let Some((known, _)) = moved.find(|(_, (_, now))| now == row) {
                    *row = known.clone();
                }
            }
        }
        Ok(())
    }

    pub(crate) fn every_place(&mut self, page: &PageId) -> Result<Vec<RowAt>, Error> {
        let Some((table, row)) = self.row_of(page)? else {
            return Ok(Vec::new());
        };
        let doc = self.held(&Document::Table(table.clone()))?;
        let from = doc.and_then(|doc| Some(kept(doc, &table, &row)?.from));
        let mut places = vec![(table, row)];
        places.extend(from.into_iter().flatten().rev());
        Ok(places)
    }

    pub(crate) fn closed(&mut self, (table, row): &RowAt) -> Result<Option<PageId>, Error> {
        let doc = self.held(&Document::Table(table.clone()))?;
        Ok(doc.and_then(|doc| moved(doc, table, row)?.closed))
    }

    pub(crate) fn closing(
        &mut self,
        page: &PageId,
        (table, row): &RowAt,
    ) -> Result<Option<RowAt>, Error> {
        let doc = self.held(&Document::Table(table.clone()))?;
        let from = doc.and_then(|doc| Some(kept(doc, table, row)?.from));
        for place in from.into_iter().flatten() {
            if self.closed(&place)?.as_ref() == Some(page) {
                return Ok(Some(place));
            }
        }
        Ok(None)
    }

    pub(crate) fn row_lives(&mut self, (table, row): &RowAt) -> Result<bool, Error> {
        if self.table_name(table)?.is_none() {
            return Ok(false);
        }
        Ok(self.table_index(table)?.1.at(row).is_some())
    }

    pub fn earlier_page(&mut self, page: &PageId) -> Result<Option<RowPlace>, Error> {
        let Some((table, row)) = self.row_of(page)? else {
            return Ok(None);
        };
        let doc = self.held(&Document::Table(table.clone()))?;
        let from = doc.and_then(|doc| Some(kept(doc, &table, &row)?.from));
        for place in from.into_iter().flatten().rev() {
            if let Some(closed) = self.closed(&place)?
                && closed != *page
            {
                return self.row_place(&closed);
            }
        }
        Ok(None)
    }

    pub(crate) fn stay_in_template(&mut self, from: &BlockId, to: &BlockId) -> Result<(), Error> {
        let owner = self.table_template(to)?;
        self.stays_in_template(from, owner.as_ref())?;
        let owner = self.table_template(from)?;
        self.stays_in_template(to, owner.as_ref())
    }

    fn add_like(&mut self, table: &BlockId, field: &Field) -> Result<Field, Error> {
        let doc = self.table_doc(table)?;
        let added = database::add_field(doc, table, Place::Last, &field.name, field.kind)?;
        if field.kind == FieldKind::Number || field.format.address().is_some() {
            database::set_format(doc, table, &added, &field.format)?;
        }
        if values::holds_values(field.kind) {
            database::hold_several(doc, table, &added, field.several)?;
        }
        if field.link.is_some() {
            database::set_link(doc, table, &added, field.link.as_ref())?;
        }
        for option in &field.options {
            database::add_option(doc, table, &added, &option.name, option.color)?;
        }
        let database = database::live(doc, table)?;
        database.field(&added).cloned()
    }

    fn matched(
        &mut self,
        to: &BlockId,
        source: &Database,
        fields: &[(FieldId, FieldMove)],
    ) -> Result<Matching, Error> {
        let mut matched = Vec::new();
        for (from, how) in fields {
            let how = match how {
                FieldMove::Add => {
                    let field = source.field(from)?;
                    let added = self.add_like(to, field)?;
                    let known = field.options.iter().map(|option| option.id.clone());
                    let made = added.options.iter().map(|option| option.id.clone());
                    FieldMove::Into {
                        field: added.id.clone(),
                        options: known.zip(made).collect(),
                    }
                }
                how => how.clone(),
            };
            matched.push((from.clone(), how));
        }
        Ok(matched)
    }

    fn write_left(
        &mut self,
        page: &PageId,
        left: &[(&Field, Cell, Shown)],
        written: &mut Written,
    ) -> Result<(), Error> {
        let mut lines = Vec::new();
        let mut files = Vec::new();
        for (field, cell, shown) in left {
            if let Cell::Files(found) = cell {
                files.extend(found);
                continue;
            }
            let mut runs = vec![(format!("{}: ", field.name), Vec::new())];
            for (at, (text, to)) in shown.iter().enumerate() {
                if at > 0 {
                    runs.push((", ".to_owned(), Vec::new()));
                }
                let marks = to
                    .iter()
                    .map(|page| TextMark::Link(format!("{PAGE_LINK}{page}")));
                runs.push((text.clone(), marks.collect()));
            }
            lines.push(Line {
                style: TextStyle::Bullet,
                indent: 0,
                callout: None,
                runs,
            });
        }
        let mut after: Option<ViewId> = None;
        self.write_lines(page, &mut after, &mut lines, written)?;
        written.touched.push(Document::Page(page.clone()));
        written.changed.push(Changed::Views(page.clone()));
        for file in files {
            let made = self.write_add_media_block(
                page,
                after.as_ref(),
                &file.name,
                &file.media_type,
                &file.attachment,
                None,
            )?;
            if let Some(Created::Block { view, .. }) = &made.created {
                after = Some(view.clone());
            }
            written.absorb(made);
        }
        Ok(())
    }

    pub(crate) fn shown_parts(
        &mut self,
        field: &Field,
        row: &crate::Row,
        cell: &Cell,
    ) -> Result<Shown, Error> {
        let Cell::Links(_) = cell else {
            return Ok(vec![(cell.text(field), None)]);
        };
        let Some(table) = field.link.clone() else {
            return Ok(Vec::new());
        };
        let linked = row.links.iter().find(|(id, _)| *id == field.id);
        let mut parts = Vec::new();
        for linked in linked.map_or(&[][..], |(_, linked)| linked) {
            let (table, row) = self.living(&table, &linked.id)?;
            let page = self.row_page(&table, &row)?;
            parts.push((linked.name.clone(), Some(page)));
        }
        Ok(parts)
    }

    pub(crate) fn check_move(
        &mut self,
        (from, rows): (&BlockId, &[RowId]),
        to: &BlockId,
    ) -> Result<(), Error> {
        if rows.is_empty() || from == to {
            return Err(Error::NoChange);
        }
        if rows.len() > MAX_MOVED_ROWS {
            return Err(Error::TooMany);
        }
        let mut seen = HashSet::new();
        if !rows.iter().all(|row| seen.insert(row)) {
            return Err(Error::NotFound);
        }
        let taken = self.tables_taken(&crate::Mutation::RemoveRows {
            block: from.clone(),
            rows: rows.to_vec(),
        })?;
        if taken.contains(to) {
            return Err(Error::Nested);
        }
        self.stay_in_template(from, to)
    }

    pub(crate) fn goes_apart(
        &mut self,
        from: &BlockId,
        to: &BlockId,
        apart: bool,
    ) -> Result<bool, Error> {
        Ok(apart && self.live_table_area(from)? != self.live_table_area(to)?)
    }

    fn taken_along(
        &mut self,
        table: &BlockId,
        row: &RowId,
        database: &Database,
    ) -> Result<Vec<FieldId>, Error> {
        let went = moved(self.table_doc(table)?, table, row);
        let fields = went.into_iter().flat_map(|moved| moved.fields);
        let taken = fields.filter(|(_, how)| matches!(how, FieldMove::Into { .. }));
        let title = database.title().map(|title| title.id.clone());
        let mut taken: Vec<FieldId> = title
            .into_iter()
            .chain(taken.map(|(field, _)| field))
            .collect();
        taken.retain(|field| {
            let field = database.field(field);
            field.is_ok_and(|field| !leaves_nothing(field.kind))
        });
        Ok(taken)
    }

    pub(crate) fn write_move_rows(
        &mut self,
        (from, rows): (&BlockId, &[RowId]),
        to: &BlockId,
        fields: &[(FieldId, FieldMove)],
        apart: bool,
    ) -> Result<Written, Error> {
        self.check_move((from, rows), to)?;
        let source = self.database(from)?.ok_or(Error::NotFound)?;
        let target = self.database(to)?.ok_or(Error::NotFound)?;
        let apart = self.goes_apart(from, to, apart)?;
        self.refuse_starting(&Permission::Owner, from, rows, apart)?;
        check_matching(&source, &target, fields)?;
        let fields = self.matched(to, &source, fields)?;
        let target = self.database(to)?.ok_or(Error::NotFound)?;
        let mut written = table_changed(from, None);
        written.absorb(table_changed(to, None));
        let over = Over {
            source: &source,
            target: &target,
            to,
            fields: &fields,
            apart,
        };
        let mut made = Vec::new();
        let mut pointed = BTreeMap::new();
        for row in rows {
            made.push(self.move_row_over((from, row), &over, &mut pointed, &mut written)?);
        }
        for copy in crate::link_index::linkers(self.doc(&Document::Workspace)?, from) {
            let changed = self.refresh_copied_links(&copy, |table| table == from)?;
            if !changed.is_empty() {
                self.relink_table(&copy)?;
                pointed.entry(copy).or_default().extend(changed);
            }
        }
        for (table, rows) in pointed {
            let (doc, index) = self.database_index(&table)?;
            index.reread(doc, &table, &rows)?;
            written.touched.push(Document::Table(table.clone()));
            written.changed.push(Changed::Table(table));
        }
        for row in &made {
            let page = self.row_page(to, row)?;
            written.index.extend(self.comment_writes(&page, None)?);
            if self
                .table_index(to)?
                .1
                .at(row)
                .is_some_and(|row| row.written)
            {
                written.index.extend(self.page_text(&page)?);
                written.changed.extend(self.reckoned(&page)?);
            }
        }
        self.relink_table(to)?;
        written.touched.push(Document::Workspace);
        written.created = Some(Created::Rows(made));
        Ok(written)
    }

    fn leave_page_closed(
        &mut self,
        page: &PageId,
        had_text: bool,
        (table, row): (&BlockId, &RowId),
        written: &mut Written,
    ) -> Result<PageId, Error> {
        let now = self.row_page(table, row)?;
        if had_text {
            let parts = self.read_page(page, &now)?;
            let within = Spot::Within {
                page: &now,
                after: None,
            };
            written.absorb(self.write_definition(parts, within)?);
            written.index.extend(self.unindexed_page(page)?);
        }
        written.index.extend(self.uncommented(page)?);
        written.changed.extend(self.reckoned(page)?);
        Ok(now)
    }

    fn move_row_over(
        &mut self,
        (from, row): (&BlockId, &RowId),
        over: &Over,
        pointed: &mut BTreeMap<BlockId, Vec<RowId>>,
        written: &mut Written,
    ) -> Result<RowId, Error> {
        let Over {
            source,
            target,
            to,
            fields,
            apart,
        } = *over;
        let page = self.row_page(from, row)?;
        let (_, index) = self.table_index(from)?;
        let indexed = index.at(row).ok_or(Error::NotFound)?;
        let credits = indexed.credits.clone();
        let had_text = indexed.written;
        let kept = indexed.kept.clone();
        let shown_id = indexed.shown_id(source);
        let mut shown = indexed.stored_row();
        let fields_by_ai = source.fields.iter().map(|field| indexed.by_ai(&field.id));
        let by_ai: Vec<Vec<String>> = fields_by_ai.collect();
        self.finish_rows(&Permission::Owner, from, std::slice::from_mut(&mut shown))?;

        let mut cells = Vec::new();
        let mut left = Vec::new();
        let mut dates = Vec::new();
        let mut origin = self.origin_of(from, row)?;
        for (field, by_ai) in source.fields.iter().zip(&by_ai) {
            if leaves_nothing(field.kind) {
                continue;
            }
            let title = source.title().is_some_and(|title| title.id == field.id);
            let how = fields.iter().find(|(known, _)| *known == field.id);
            let (into, keeps) = match how.map(|(_, how)| how) {
                _ if title => {
                    let into = target.title().filter(|into| fits(field, into));
                    (into.map(|into| (into.clone(), &[][..])), true)
                }
                Some(FieldMove::Into { field, options }) => {
                    (Some((target.field(field)?.clone(), &options[..])), true)
                }
                Some(FieldMove::LeaveOut) => (None, false),
                Some(FieldMove::Page | FieldMove::Add) | None => (None, true),
            };
            let Some(cell) = shown.cell(&field.id).cloned() else {
                if let Some((to, _)) = &into {
                    cells.push(Landing::empty(&to.id));
                }
                continue;
            };
            let parts = self.shown_parts(field, &shown, &cell)?;
            let text: Vec<&str> = parts.iter().map(|(text, _)| text.as_str()).collect();
            let text = text.join(", ");
            let Some((to, options)) = &into else {
                if keeps {
                    left.push((field, cell, parts));
                }
                continue;
            };
            if origin.is_none()
                && field.kind == FieldKind::Link
                && to.kind == FieldKind::Text
                && self.link_shows_outside(&shown, &field.id)?
            {
                origin = Some(crate::Outside::shown());
            }
            if matches!(cell, Cell::Date(_))
                && crate::due::direct(
                    self.doc(&Document::Table(from.clone()))?,
                    from,
                    row,
                    &field.id,
                )
                .is_some()
            {
                dates.push(to.id.clone());
            }
            let carried = carried((field, &cell, &text), (to, options));
            let mark = shown.marks.iter().find(|(known, _)| *known == field.id);
            let made = (field, &by_ai[..], mark.map(|(_, mark)| mark));
            cells.push(match carried.taken {
                Some(taken) => Landing::of(made, (to, options), taken),
                None => Landing::empty(&to.id),
            });
            if let Some(cell) = carried.left {
                let parts = self.shown_parts(field, &shown, &cell)?;
                left.push((field, cell, parts));
            }
        }

        let mut trail = kept
            .as_ref()
            .map_or_else(Vec::new, |kept| kept.from.clone());
        trail.push((from.clone(), row.clone()));
        let mut known = None;
        for (at, place) in trail.iter().enumerate().filter(|_| !apart) {
            if place.0 == *to && self.closed(place)?.is_none() {
                known = Some(at);
            }
        }
        let known = known.map(|at| trail.remove(at).1);
        let own = known
            .as_ref()
            .map(|known| crate::row_page::id_of(to, known));
        let emptied = match &known {
            Some(known) => self.taken_along(to, known, target)?,
            None => Vec::new(),
        };
        let id = match shown_id {
            Some(id) if !self.numbers_itself(to, known.as_ref(), &id)? => Some(id),
            _ => None,
        };
        if let Some(id) = &id {
            let workspace = self.doc(&Document::Workspace)?;
            numbering::carry(workspace, to, &id.prefix)?;
        }
        let keeping = Kept {
            page: (!apart && own.as_ref() != Some(&page)).then(|| page.clone()),
            id,
            from: trail.clone(),
        };
        let (doc, index) = self.table_index(to)?;
        let made = take_in(
            doc,
            index,
            to,
            known.as_ref(),
            &keeping,
            &credits,
            had_text && !apart,
        )?;
        let entry = database::any_row(doc, to, &made).ok_or(Error::NotFound)?;
        for date in dates {
            crate::due::carry(doc, &entry, &date, true)?;
        }
        database::clear_open_marks(doc, index, to, &made)?;
        if let Some(origin) = origin {
            self.mark_origin((to, &made), &origin)?;
        }
        for (table, row) in &trail {
            let at = (to.clone(), made.clone());
            let (doc, _) = match self.database_index(table) {
                Ok(found) => found,
                Err(Error::NotFound) => continue,
                Err(error) => return Err(error),
            };
            let moved = match moved(doc, table, row) {
                Some(earlier) => Moved {
                    to: at,
                    fields: composed(earlier.fields, fields),
                    closed: earlier.closed,
                },
                None => Moved {
                    to: at,
                    fields: fields.to_vec(),
                    closed: apart.then(|| page.clone()),
                },
            };
            point(doc, table, row, &moved)?;
            pointed.entry(table.clone()).or_default().push(row.clone());
        }
        for field in emptied {
            if !cells.iter().any(|landing| landing.field == field) {
                cells.push(Landing::empty(&field));
            }
        }
        for landing in cells {
            let (doc, index) = self.table_index(to)?;
            let made_by = (&landing.by_ai[..], landing.mark.as_ref());
            database::carry_cell(
                doc,
                index,
                to,
                &made,
                &landing.field,
                &landing.cell,
                made_by,
            )?;
        }
        let now = match apart {
            true => self.leave_page_closed(&page, had_text, (to, &made), written)?,
            false => page,
        };
        if !left.is_empty() {
            self.write_left(&now, &left, written)?;
        }
        Ok(made)
    }
}
