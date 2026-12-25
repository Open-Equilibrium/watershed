use std::collections::HashSet;

use automerge::AutoCommit;

use crate::database::{self, Index, Indexed};
use crate::{BlockId, Cell, Database, Error, Field, FieldId, FieldKind, RowId};

pub const SHOWN_ROWS: usize = 6;
pub const FIRST_ROWS: usize = 3;
const NAMED_FIELDS: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowChanged {
    Changed,
    Added,
    Removed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VersionValue {
    pub cell: Cell,
    pub names: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VersionCell {
    pub field: Field,
    pub before: VersionValue,
    pub after: VersionValue,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VersionRow {
    pub id: RowId,
    pub change: RowChanged,
    pub name: String,
    pub cells: Vec<VersionCell>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VersionTable {
    pub rows: Vec<VersionRow>,
    pub more: usize,
}

pub(crate) struct RowDiffers {
    id: RowId,
    change: RowChanged,
    fields: Vec<FieldId>,
}

struct Side {
    read: Database,
    index: Index,
}

pub(crate) struct ComparedTable {
    old: Side,
    new: Side,
    gone: HashSet<BlockId>,
    rows: Vec<RowDiffers>,
    pub(crate) notes: Vec<String>,
}

impl Side {
    fn read(doc: &AutoCommit, table: &BlockId) -> Result<Self, Error> {
        Ok(Self {
            read: database::live(doc, table)?,
            index: Index::read(doc, table)?,
        })
    }

    fn field(&self, id: &FieldId) -> Option<&Field> {
        self.read.fields.iter().find(|field| field.id == *id)
    }

    fn title_of(&self, row: &RowId) -> String {
        let title = self.read.title();
        let shown = title.map(|title| self.index.cell(row, &title.id).text(title));
        shown.unwrap_or_default()
    }
}

pub(crate) fn seen<'a>(row: &'a Indexed, field: &Field, gone: &HashSet<BlockId>) -> &'a Cell {
    match row.cells.get(field.id.as_str()) {
        Some(Cell::Links(_)) if field.link.as_ref().is_none_or(|at| gone.contains(at)) => {
            &Cell::Empty
        }
        Some(Cell::Checkbox(false)) | None => &Cell::Empty,
        Some(cell) => cell,
    }
}

pub(crate) fn is_kept(field: &Field) -> bool {
    !matches!(field.kind, FieldKind::Formula | FieldKind::Id)
}

pub(crate) fn counted(count: usize, one: &str) -> String {
    match count {
        1 => format!("1 {one}"),
        _ => format!("{count} {one}s"),
    }
}

pub(crate) fn counts(changes: &[RowChanged], one: &str) -> Option<String> {
    let mut said = Vec::new();
    for (change, how) in [
        (RowChanged::Changed, "changed"),
        (RowChanged::Added, "added"),
        (RowChanged::Removed, "removed"),
    ] {
        let count = changes.iter().filter(|known| **known == change).count();
        match (count, said.is_empty()) {
            (0, _) => {}
            (_, true) => said.push(format!("{} {how}", counted(count, one))),
            (_, false) => said.push(format!("{count} {how}")),
        }
    }
    (!said.is_empty()).then(|| said.join(", "))
}

fn fields_note(old: &Side, new: &Side) -> Vec<String> {
    let mut notes = Vec::new();
    for field in &new.read.fields {
        let name = &field.name;
        match old.field(&field.id) {
            None => notes.push(format!("field “{name}” added")),
            Some(was) if was.name != *name => {
                notes.push(format!("field “{}” renamed to “{name}”", was.name));
            }
            Some(was) if was != field => notes.push(format!("field “{name}” changed")),
            Some(_) => {}
        }
    }
    for field in &old.read.fields {
        if new.field(&field.id).is_none() {
            notes.push(format!("field “{}” removed", field.name));
        }
    }
    let more = notes.len().saturating_sub(NAMED_FIELDS);
    if more > 0 {
        notes.truncate(NAMED_FIELDS);
        notes.push(format!("{} more", counted(more, "field")));
    }
    let places = |of: &Side, among: &Side| -> Vec<FieldId> {
        let kept = of
            .read
            .fields
            .iter()
            .filter(|field| among.field(&field.id).is_some());
        kept.map(|field| field.id.clone()).collect()
    };
    if places(old, new) != places(new, old) {
        notes.push("fields reordered".to_owned());
    }
    notes
}

fn is_reordered(old: &Index, new: &Index) -> bool {
    let places = new.rows.iter().filter_map(|row| old.positions.get(&row.id));
    let places: Vec<usize> = places.copied().collect();
    places.windows(2).any(|pair| pair[0] > pair[1])
}

pub(crate) fn compare(
    table: &BlockId,
    (old, new): (&AutoCommit, &AutoCommit),
    gone: HashSet<BlockId>,
) -> Result<ComparedTable, Error> {
    let (old, new) = (Side::read(old, table)?, Side::read(new, table)?);
    let kept = new.read.fields.iter().filter(|field| is_kept(field));
    let kept: Vec<_> = kept.map(|field| (old.field(&field.id), field)).collect();
    let (mut rows, mut added) = (Vec::new(), Vec::new());
    for row in &new.index.rows {
        let id = row.id.clone();
        let Some(was) = old.index.at(&id) else {
            added.push(RowDiffers {
                id,
                change: RowChanged::Added,
                fields: Vec::new(),
            });
            continue;
        };
        let differs = kept.iter().filter(|(before, after)| {
            let before = before.map_or(&Cell::Empty, |before| seen(was, before, &gone));
            before != seen(row, after, &gone)
        });
        let fields: Vec<FieldId> = differs.map(|(_, field)| field.id.clone()).collect();
        if !fields.is_empty() {
            rows.push(RowDiffers {
                id,
                change: RowChanged::Changed,
                fields,
            });
        }
    }
    rows.append(&mut added);
    let removed = old.index.rows.iter();
    let removed = removed.filter(|row| new.index.at(&row.id).is_none());
    rows.extend(removed.map(|row| RowDiffers {
        id: row.id.clone(),
        change: RowChanged::Removed,
        fields: Vec::new(),
    }));
    let changes: Vec<RowChanged> = rows.iter().map(|row| row.change).collect();
    let mut notes: Vec<String> = counts(&changes, "row").into_iter().collect();
    notes.extend(fields_note(&old, &new));
    if is_reordered(&old.index, &new.index) {
        notes.push("rows reordered".to_owned());
    }
    Ok(ComparedTable {
        old,
        new,
        gone,
        rows,
        notes,
    })
}

impl ComparedTable {
    pub(crate) fn len(&self) -> usize {
        self.rows.len()
    }

    pub(crate) fn window(
        &self,
        start: usize,
        limit: usize,
        name: &mut dyn FnMut(&BlockId, &RowId) -> Result<String, Error>,
    ) -> Result<Vec<VersionRow>, Error> {
        let shown = self.rows.iter().skip(start).take(limit);
        shown.map(|row| self.row(row, name)).collect()
    }

    fn row(
        &self,
        differs: &RowDiffers,
        name: &mut dyn FnMut(&BlockId, &RowId) -> Result<String, Error>,
    ) -> Result<VersionRow, Error> {
        let (old, new) = (
            self.old.index.at(&differs.id),
            self.new.index.at(&differs.id),
        );
        let side = match differs.change {
            RowChanged::Removed => &self.old,
            _ => &self.new,
        };
        let title = side.read.title().map(|title| &title.id);
        let mut cells = Vec::new();
        for field in side.read.fields.iter().filter(|field| is_kept(field)) {
            let shown = match differs.change {
                RowChanged::Changed => differs.fields.contains(&field.id),
                _ => Some(&field.id) != title,
            };
            if !shown {
                continue;
            }
            let was = self.old.field(&field.id);
            let before = value(old, was, &self.gone, name)?;
            let after = value(new, self.new.field(&field.id), &self.gone, name)?;
            if before != after {
                cells.push(VersionCell {
                    field: field.clone(),
                    before,
                    after,
                });
            }
        }
        Ok(VersionRow {
            name: side.title_of(&differs.id),
            id: differs.id.clone(),
            change: differs.change,
            cells,
        })
    }
}

pub(crate) fn value(
    row: Option<&Indexed>,
    field: Option<&Field>,
    gone: &HashSet<BlockId>,
    name: &mut dyn FnMut(&BlockId, &RowId) -> Result<String, Error>,
) -> Result<VersionValue, Error> {
    let (Some(row), Some(field)) = (row, field) else {
        return Ok(VersionValue {
            cell: Cell::Empty,
            names: Vec::new(),
        });
    };
    let cell = seen(row, field, gone).clone();
    let names = match (&cell, &field.link) {
        (Cell::Select(option), _) => {
            let options = std::slice::from_ref(option);
            field.names_of(options).map(str::to_owned).collect()
        }
        (Cell::Options(options), _) => field.names_of(options).map(str::to_owned).collect(),
        (Cell::Links(rows), Some(table)) => {
            let names = rows.iter().map(|row| name(table, row));
            names.collect::<Result<_, _>>()?
        }
        _ => Vec::new(),
    };
    Ok(VersionValue { cell, names })
}
