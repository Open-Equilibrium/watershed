use std::collections::{HashMap, HashSet};

use crate::automation::{Course, Given, Halt, Run, Triggered};
use crate::mutation::{Cells, Regroup};
use crate::start::StartState;
use crate::store::Store;
use crate::values::{self, ids};
use crate::workspace_commit::trigger;
use crate::{
    Actor, Applied, Assign, AutomationId, BlockId, Cell, Error, FieldId, FieldKind, LinkedRow,
    MAX_CHANGED_ROWS, Mutation, Origin, OutsideState, Permission, Place, Ran, Request, Row, RowId,
    Trigger, Worker, Workspace, database, database_query,
};

const MAX_TITLES: usize = 3;
const MAX_PARTS: usize = 200;

#[derive(Clone, Debug, PartialEq)]
pub struct RowsEdit {
    pub table: BlockId,
    pub rows: Vec<(Vec<RowId>, Vec<Regroup>)>,
    pub place: Option<Place<RowId>>,
    pub carried: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RowsDeed {
    Edit(RowsEdit),
    Press {
        table: BlockId,
        rows: Vec<RowId>,
        field: FieldId,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct AgentsAsked {
    pub automation: AutomationId,
    pub name: String,
    pub to: Assign,
    pub rows: Vec<RowId>,
    pub titles: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentsAgreed {
    pub automation: AutomationId,
    pub rows: Vec<RowId>,
    pub confirmed: usize,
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

fn within(rows: usize) -> Result<(), Error> {
    match rows > MAX_CHANGED_ROWS {
        true => Err(Error::TooMany),
        false => Ok(()),
    }
}

fn same(one: &Cell, other: &Cell) -> bool {
    let held = |cell| ids(cell).into_iter().collect::<HashSet<_>>();
    match (one, other) {
        (Cell::Empty, Cell::Checkbox(false)) | (Cell::Checkbox(false), Cell::Empty) => true,
        (Cell::Options(_) | Cell::Links(_), _) => held(one) == held(other),
        _ => one == other,
    }
}

fn worker_on(row: &Row) -> Option<(RowId, Worker)> {
    row.cells.iter().find_map(|(_, cell)| match cell {
        Cell::Agent(worker) => Some((row.id.clone(), (**worker).clone())),
        _ => None,
    })
}

fn left_behind(now: Option<&Cell>, onto: &Cell, from: &Cell) -> Cell {
    let held = now.map_or_else(Vec::new, ids);
    let leaves = ids(from).iter().any(|id| held.contains(id));
    match now {
        Some(only) if !leaves && held.len() == 1 && *onto != Cell::Empty => only.clone(),
        _ => from.clone(),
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

impl RowsEdit {
    fn count(&self) -> usize {
        self.rows.iter().map(|(rows, _)| rows.len()).sum()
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

    fn rows_set(&mut self, edit: &RowsEdit) -> Result<Mutation, Error> {
        within(edit.count())?;
        let table = &edit.table;
        let mut sets: Vec<(Vec<RowId>, Cells)> = Vec::new();
        let mut holds = HashMap::new();
        for change in edit.rows.iter().flat_map(|(_, changes)| changes) {
            let held = database::holds(self.table_doc(table)?, table, &change.field)?;
            holds.insert(&change.field, held);
        }
        let (_, index) = self.table_index(table)?;
        for (rows, changes) in &edit.rows {
            for row in rows {
                let mut cells = Vec::new();
                for Regroup { field, value, from } in changes {
                    let holds = holds[field];
                    let now = index.cells(row).ok_or(Error::NotFound)?.get(field.as_str());
                    let next = match from.as_ref().filter(|_| holds.1) {
                        Some(from) => {
                            let left = match edit.carried {
                                true => left_behind(now, value, from),
                                false => from.clone(),
                            };
                            values::changed(holds, now, value, &left)
                        }
                        None => value.clone(),
                    };
                    if edit.carried
                        && *value == Cell::Empty
                        && from.is_some()
                        && next != Cell::Empty
                    {
                        return Err(Error::Refused("The row has other values.".into()));
                    }
                    if !same(now.unwrap_or(&Cell::Empty), &next) {
                        cells.push((field.clone(), next));
                    }
                }
                if cells.is_empty() {
                    continue;
                }
                match sets.iter_mut().find(|(_, known)| *known == cells) {
                    Some((rows, _)) => rows.push(row.clone()),
                    None => sets.push((vec![row.clone()], cells)),
                }
            }
        }
        let placed = edit.place.as_ref().map(|place| {
            let rows = edit.rows.iter().flat_map(|(rows, _)| rows);
            (rows.cloned().collect(), place.clone())
        });
        match sets.is_empty() && placed.is_none() {
            true => Err(Error::NoChange),
            false => Ok(Mutation::SetRows {
                block: table.clone(),
                sets,
                placed,
            }),
        }
    }

    pub fn edit_rows(
        &mut self,
        actor: Actor,
        origin: Origin,
        edit: &RowsEdit,
        agreed: &[AgentsAgreed],
    ) -> Result<Applied, Error> {
        let mutation = self.rows_set(edit)?;
        let applied = self.apply(Request {
            actor,
            origin,
            mutation,
        })?;
        self.settle_agreed(&edit.table, agreed)?;
        Ok(applied)
    }

    pub fn press_rows(
        &mut self,
        actor: &Actor,
        table: &BlockId,
        rows: &[RowId],
        field: &FieldId,
        agreed: &[AgentsAgreed],
    ) -> Result<Vec<Ran>, Error> {
        within(rows.len())?;
        self.permit(actor)?;
        if database::field_kind(self.table_doc(table)?, table, field)? != FieldKind::Button {
            return Err(Error::NotFound);
        }
        for row in rows {
            let (_, index) = self.database_index(table)?;
            index.cells(row).ok_or(Error::NotFound)?;
            self.refuse_withheld(table, row)?;
        }
        let pressed = Trigger::Clicked(table.clone(), field.clone());
        let ran = self.run_pressed(&pressed, rows);
        self.settle_agreed(table, agreed)?;
        Ok(ran)
    }

    fn settle_agreed(&mut self, table: &BlockId, agreed: &[AgentsAgreed]) -> Result<(), Error> {
        let (mut confirmed, mut declined) = (Vec::new(), Vec::new());
        for start in self.starts()? {
            let crate::StartFor::Row {
                automation,
                table: of,
                row,
                ..
            } = &start.what
            else {
                continue;
            };
            let known = agreed.iter().find(|kept| kept.automation == *automation);
            let known = known.filter(|_| start.state == StartState::Asked && of == table);
            let at = known.and_then(|kept| kept.rows.iter().position(|known| known == row));
            match (known, at) {
                (Some(kept), Some(at)) if at < kept.confirmed => confirmed.push(start.id),
                (Some(_), Some(_)) => declined.push(start.id),
                _ => {}
            }
        }
        match confirmed.is_empty() && declined.is_empty() {
            true => Ok(()),
            false => self.confirm_starts(&confirmed, &declined),
        }
    }

    pub fn agents_started(&mut self, deed: &RowsDeed) -> Result<Vec<AgentsAsked>, Error> {
        let (table, mutation, fired) = match deed {
            RowsDeed::Edit(edit) => {
                let mutation = match self.rows_set(edit) {
                    Err(Error::NoChange) => return Ok(Vec::new()),
                    mutation => mutation?,
                };
                let fired = trigger(&mutation, None);
                (&edit.table, Some(mutation), fired)
            }
            RowsDeed::Press { table, rows, field } => {
                within(rows.len())?;
                let pressed = Trigger::Clicked(table.clone(), field.clone());
                let fired = rows.iter().map(|row| (pressed.clone(), row.clone()));
                (table, None, fired.collect())
            }
        };
        let mut known = Triggered::default();
        let assigns = fired.iter().any(|(trigger, _)| {
            let automations = known.by(self, trigger);
            automations.iter().any(|one| one.setup.assigns().is_some())
        });
        if !assigns {
            return Ok(Vec::new());
        }
        let found = match &mutation {
            Some(mutation) => self.write(mutation, true).map(drop),
            None => Ok(()),
        };
        let found = found.and_then(|()| self.agents_after(table, &fired, &mut known));
        self.rollback();
        let mut found = found?;
        for asked in &mut found {
            for row in asked.rows.iter().take(MAX_TITLES) {
                asked.titles.push(self.row_title(table, row)?);
            }
        }
        Ok(found)
    }

    fn agents_after(
        &mut self,
        table: &BlockId,
        fired: &[(Trigger, RowId)],
        known: &mut Triggered,
    ) -> Result<Vec<AgentsAsked>, Error> {
        let mut found: Vec<AgentsAsked> = Vec::new();
        let mut looked: HashMap<AutomationId, Option<HashSet<RowId>>> = HashMap::new();
        for (trigger, row) in fired {
            for automation in known.by(self, trigger).iter() {
                let Some(assign) = automation.setup.assigns() else {
                    continue;
                };
                if !looked.contains_key(&automation.id) {
                    let runs = self.broken(automation)?.is_none();
                    let busy = self.starts_of(&automation.id, table, None)?.into_iter();
                    let busy = busy.filter(|(_, refused)| !refused).map(|(row, _)| row);
                    looked.insert(automation.id.clone(), runs.then(|| busy.collect()));
                }
                let busy = looked.get(&automation.id).and_then(Option::as_ref);
                if busy.is_none_or(|busy| busy.contains(row))
                    || !self.meets(&automation.setup, row)?
                    || self.outside_state(table, row)?.is_some() && !automation.setup.outside
                {
                    continue;
                }
                let course = Course::default();
                let mut run = Run::new(automation, table.clone(), row, Given::Nothing, &course);
                let steps = 0..automation.setup.steps.len();
                if !matches!(self.take_steps(&mut run, steps), Ok(Some(Halt::Start(_)))) {
                    continue;
                }
                match found
                    .iter_mut()
                    .find(|kept| kept.automation == automation.id)
                {
                    Some(kept) => kept.rows.push(row.clone()),
                    None => found.push(AgentsAsked {
                        automation: automation.id.clone(),
                        name: automation.setup.name.clone(),
                        to: assign.clone(),
                        rows: vec![row.clone()],
                        titles: Vec::new(),
                    }),
                }
            }
        }
        Ok(found)
    }
}
