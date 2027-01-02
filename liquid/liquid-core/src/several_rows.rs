use std::collections::{HashMap, HashSet};

use automerge::transaction::Transactable;

use crate::chart_axis::Stride;
use crate::mutation::{Cells, Regroup};
use crate::store::Store;
use crate::values::ids;
use crate::workspace::Written;
use crate::workspace_commit::Turn;
use crate::{
    Actor, Applied, BlockId, Cell, Error, FieldId, FieldKind, LinkedRow, MAX_CHANGED_ROWS,
    Mutation, Origin, OutsideState, Permission, Place, Row, RowId, ValueChange, Worker, Workspace,
    database, database_query,
};

const MAX_PARTS: usize = 1_000;

#[derive(Clone, Debug, PartialEq)]
pub struct RowsEdit {
    pub table: BlockId,
    pub rows: Vec<(Vec<RowId>, Vec<Regroup>)>,
    pub place: Option<Place<RowId>>,
    pub carried: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HeldInRows {
    pub rows: Vec<RowId>,
    pub pages: usize,
    pub withheld: usize,
    pub workers: Vec<(RowId, Worker)>,
    pub fields: Vec<HeldInField>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HeldInField {
    pub field: FieldId,
    pub values: usize,
    pub same: Option<Cell>,
    pub parts: Vec<HeldPart>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HeldPart {
    pub id: String,
    pub rows: usize,
    pub linked: Option<LinkedRow>,
}

fn settable(kind: FieldKind) -> bool {
    !matches!(
        kind,
        FieldKind::Formula | FieldKind::Id | FieldKind::Button | FieldKind::File | FieldKind::Agent
    )
}

pub(crate) fn within(rows: usize) -> Result<(), Error> {
    match rows > MAX_CHANGED_ROWS {
        true => Err(Error::TooMany),
        false => Ok(()),
    }
}

fn worker_on(row: &Row) -> Option<(RowId, Worker)> {
    row.cells.iter().find_map(|(_, cell)| match cell {
        Cell::Agent(worker) => Some((row.id.clone(), (**worker).clone())),
        _ => None,
    })
}

fn left_behind(now: &Cell, from: &Cell) -> Cell {
    let held = ids(now);
    let leaves = ids(from).iter().any(|id| held.contains(id));
    match !leaves && held.len() == 1 {
        true => now.clone(),
        false => from.clone(),
    }
}

fn held_in(field: &FieldId, rows: &[Row]) -> HeldInField {
    let mut seen: HashSet<String> = HashSet::new();
    let mut parts: Vec<HeldPart> = Vec::new();
    let mut at: HashMap<&str, usize> = HashMap::new();
    let mut same = None;
    for row in rows {
        let cell = row.cell(field).unwrap_or(&Cell::Empty);
        let mut held = ids(cell);
        for id in &held {
            if let Some(&at) = at.get(id) {
                parts[at].rows += 1;
                continue;
            }
            let mut linked = row.links.iter().filter(|(known, _)| known == field);
            let linked =
                linked.find_map(|(_, rows)| rows.iter().find(|row| row.id.as_str() == *id));
            at.insert(id, parts.len());
            parts.push(HeldPart {
                id: (*id).to_owned(),
                rows: 1,
                linked: linked.cloned(),
            });
        }
        held.sort_unstable();
        let key = match cell {
            Cell::Checkbox(false) => format!("{:?}", Cell::Empty),
            _ if held.is_empty() => format!("{cell:?}"),
            _ => held.join(" "),
        };
        seen.insert(key);
        same.get_or_insert_with(|| cell.clone());
    }
    parts.sort_by_key(|part| std::cmp::Reverse(part.rows));
    parts.truncate(MAX_PARTS);
    HeldInField {
        field: field.clone(),
        values: seen.len(),
        same: same.filter(|_| seen.len() == 1),
        parts,
    }
}

impl<S: Store> Workspace<S> {
    pub fn held_in_rows(&mut self, table: &BlockId, rows: &[RowId]) -> Result<HeldInRows, Error> {
        within(rows.len())?;
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        let known: Vec<&FieldId> = database.fields.iter().map(|field| &field.id).collect();
        let (_, index) = self.table_index(table)?;
        let live = rows.iter().filter_map(|row| index.row(row));
        let mut shown: Vec<Row> = live.map(|row| database_query::shown(&known, row)).collect();
        let written: HashSet<RowId> = index.written_rows().cloned().collect();
        self.finish_rows(&Permission::Owner, table, &mut shown)?;
        let withheld = |row: &&Row| row.outside.is_some_and(OutsideState::withheld);
        let fields = database.fields.iter().filter(|field| settable(field.kind));
        Ok(HeldInRows {
            pages: shown.iter().filter(|row| written.contains(&row.id)).count(),
            withheld: shown.iter().filter(withheld).count(),
            workers: shown.iter().filter_map(worker_on).collect(),
            fields: fields.map(|field| held_in(&field.id, &shown)).collect(),
            rows: shown.into_iter().map(|row| row.id).collect(),
        })
    }

    pub(crate) fn edit_rows(
        &mut self,
        actor: Actor,
        origin: Origin,
        edit: &RowsEdit,
        unit: crate::GroupUnit,
    ) -> Result<Applied, Error> {
        let permission = self.permit(&actor)?;
        let placed = match &edit.place {
            Some(place) => {
                let rows = edit.rows.iter().flat_map(|(rows, _)| rows).cloned();
                let rows: Vec<RowId> = rows.collect();
                let (_, index) = self.table_index(&edit.table)?;
                let place = index.place_left(place, &rows);
                Some((rows, place))
            }
            None => None,
        };
        let places = placed.is_some();
        let turn = Turn {
            actor,
            origin,
            permission,
            approver: None,
            mutation: Mutation::SetRows {
                block: edit.table.clone(),
                sets: Vec::new(),
                placed,
            },
            prelude: Written::default(),
        };
        self.commit_with(turn, None, |w, mutation, events| {
            let written = w.write_rows(edit, unit, events)?;
            if written.is_empty() && !places {
                return Err(Error::NoChange);
            }
            if let Mutation::SetRows { sets, .. } = mutation {
                *sets = written;
            }
            Ok(())
        })
    }

    fn write_rows(
        &mut self,
        edit: &RowsEdit,
        unit: crate::GroupUnit,
        events: &mut crate::workspace_commit::Events,
    ) -> Result<Vec<(Vec<RowId>, Cells)>, Error> {
        let table = &edit.table;
        let carried = edit.carried.then(|| self.stride(unit));
        let mut sets: Vec<(Vec<RowId>, Cells)> = Vec::new();
        for (rows, changes) in &edit.rows {
            for row in rows {
                let mut fields = Vec::new();
                for change in changes {
                    events.watch(self, table, row, &change.field)?;
                    if self.write_one_of_many(table, row, change, carried)? {
                        fields.push(&change.field);
                    }
                }
                if fields.is_empty() {
                    continue;
                }
                let (_, index) = self.table_index(table)?;
                let cells = fields.into_iter();
                let cells: Cells = cells
                    .map(|field| (field.clone(), index.cell(row, field)))
                    .collect();
                match sets.iter_mut().find(|(_, known)| *known == cells) {
                    Some((rows, _)) => rows.push(row.clone()),
                    None => sets.push((vec![row.clone()], cells)),
                }
            }
        }
        Ok(sets)
    }

    fn write_one_of_many(
        &mut self,
        table: &BlockId,
        row: &RowId,
        Regroup { field, value, from }: &Regroup,
        carried: Option<Stride>,
    ) -> Result<bool, Error> {
        let (doc, index) = self.table_index(table)?;
        let (_, several) = database::holds(doc, table, field)?;
        let marked = index
            .marks(row)
            .is_some_and(|marks| marks.contains_key(field.as_str()));
        let mut now = index.cell(row, field);
        let before = doc.pending_ops();
        match from.as_ref().filter(|_| several) {
            None if let Some(stride) = carried
                && let (Cell::Date(day), Cell::Date(held)) = (value, &now)
                && day.len() == 10
                && let Some(time) = held.get(10..) =>
            {
                if stride.start(held) == *day {
                    return Ok(false);
                }
                let moved = Cell::Date(format!("{day}{time}"));
                self.write_set_cell(table, row, field, &moved, true)?;
            }
            None if *value == Cell::Checkbox(false) && now == Cell::Empty && !marked => {}
            None => drop(self.write_set_cell(table, row, field, value, true)?),
            Some(from) if carried.is_some() => {
                self.drop_gone_links(table, field, &mut now, &Cell::Empty)?;
                let left = left_behind(&now, from);
                self.write_drag(table, row, field, Some(&left), (value, true))?;
            }
            Some(from) => {
                let change = ValueChange {
                    field: field.clone(),
                    add: value.clone(),
                    remove: from.clone(),
                };
                return self.write_change_values(table, row, &change, true);
            }
        }
        Ok(self.table_doc(table)?.pending_ops() > before)
    }
}
