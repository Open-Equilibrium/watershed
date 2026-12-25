use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::assign::{MAX_NAME, on_one_line};
use crate::automation::{MAX_CONDITIONS, copyable, given, spend};
use crate::broken_reference::{Broken, Part, Problem};
use crate::role::Scope;
use crate::store::Store;
use crate::values::{self, changed, ids};
use crate::{
    Automation, AutomationSetup, BlockId, Cell, CellInput, Error, Field, FieldId, FieldKind,
    Filter, GroupUnit, Match, MovedCell, OptionId, Permission, RowId, RowQuery, Step, ValueChange,
    Workspace, database, database_query, row_move,
};

pub const MAX_CHANGED_ROWS: usize = 1_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeRows {
    pub table: BlockId,
    pub filters: Vec<Filter>,
    pub cells: Vec<(FieldId, CellChange)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CellChange {
    Set(CellInput),
    Add(CellInput),
    Remove(CellInput),
}

const MAX_PLANNED_ROWS: usize = 3;

pub(crate) type ChangedCells = (RowId, Vec<MovedCell>);

#[derive(Clone, Debug, PartialEq)]
pub struct PlannedRow {
    pub title: String,
    pub changes: Vec<MovedCell>,
    pub hidden: Vec<FieldId>,
}

impl CellChange {
    pub fn input(&self) -> &CellInput {
        match self {
            Self::Set(input) | Self::Add(input) | Self::Remove(input) => input,
        }
    }

    fn input_mut(&mut self) -> &mut CellInput {
        match self {
            Self::Set(input) | Self::Add(input) | Self::Remove(input) => input,
        }
    }

    fn of(&self, holds: (FieldKind, bool), now: &Cell, value: &Cell) -> Cell {
        let now = Some(now);
        match self {
            Self::Set(_) => value.clone(),
            Self::Add(_) => changed(holds, now, value, &Cell::Empty),
            Self::Remove(_) => changed(holds, now, &Cell::Empty, value),
        }
    }
}

fn same(now: &Cell, value: &Cell) -> bool {
    let held = |cell| ids(cell).into_iter().collect::<HashSet<_>>();
    match (now, value) {
        (Cell::Empty, Cell::Checkbox(false)) | (Cell::Checkbox(false), Cell::Empty) => true,
        (Cell::Select(_) | Cell::Options(_) | Cell::Links(_), _) => held(now) == held(value),
        _ => now == value,
    }
}

struct Wanted<'a> {
    field: &'a FieldId,
    holds: (FieldKind, bool),
    parts: Vec<(&'a CellChange, Cell)>,
    also_known: HashMap<String, String>,
}

impl Wanted<'_> {
    fn whole(&self) -> bool {
        matches!(self.parts.as_slice(), [(CellChange::Set(_), _)])
    }

    fn copies(&self) -> bool {
        let mut parts = self.parts.iter();
        parts.any(|(how, _)| matches!(how.input(), CellInput::Trigger(_)))
    }

    fn known<'a>(&'a self, id: &'a str) -> &'a str {
        self.also_known.get(id).map_or(id, String::as_str)
    }

    fn after(&self, now: &Cell) -> Option<Cell> {
        let (kind, several) = self.holds;
        let held = values::distinct(ids(now).into_iter().map(|id| self.known(id)));
        let before = match values::holds_values(kind) {
            true => values::holding(kind, several, &held),
            false => now.clone(),
        };
        let end = self
            .parts
            .iter()
            .fold(before.clone(), |held, (how, value)| {
                how.of(self.holds, &held, value)
            });
        if same(&before, &end) {
            return None;
        }
        if self.whole() {
            return Some(end);
        }
        let ends = ids(&end);
        let mut left = ids(now);
        left.retain(|id| ends.contains(&self.known(id)));
        left.extend(ends.into_iter().filter(|id| !held.contains(id)));
        Some(values::holding(kind, several, &left))
    }
}

fn asks_for(matches: &Match, option: &OptionId) -> bool {
    match matches {
        Match::Is(value) | Match::IsNot(value) => ids(value).contains(&option.as_str()),
        other => other
            .values()
            .is_some_and(|values| ids(values).contains(&option.as_str())),
    }
}

impl ChangeRows {
    pub(crate) fn reads(&self) -> impl Iterator<Item = &FieldId> {
        self.cells
            .iter()
            .filter_map(|(_, change)| match change.input() {
                CellInput::Trigger(from) => Some(from),
                CellInput::Value(_) | CellInput::TriggerRow => None,
            })
    }

    pub(crate) fn drop_used(
        &mut self,
        (table, field): (&BlockId, &FieldId),
        option: Option<&OptionId>,
        own: bool,
        used: &mut bool,
    ) -> bool {
        let here = self.table == *table;
        *used |= here
            && self.filters.iter().any(|filter| {
                filter.field == *field && option.is_none_or(|o| asks_for(&filter.matches, o))
            });
        let count = self.cells.len();
        self.cells.retain_mut(|(set, change)| {
            let target = here && set == field;
            let input = change.input_mut();
            let kept = !target || option.is_some_and(|option| given(input, option, used));
            let from = matches!(input, CellInput::Trigger(from) if from == field);
            kept && !(own && option.is_none() && from)
        });
        *used |= self.cells.len() != count;
        count == 0 || !self.cells.is_empty()
    }
}

pub(crate) struct Lost {
    step: usize,
    at: usize,
    filter: Filter,
}

pub(crate) fn put_back(setup: &mut AutomationSetup, lost: Vec<Lost>) {
    for Lost { step, at, filter } in lost {
        if let Step::ChangeRows(change) = &mut setup.steps[step].act {
            change.filters.insert(at, filter);
        }
    }
}

impl<S: Store> Workspace<S> {
    pub(crate) fn take_lost(
        &mut self,
        setup: &mut AutomationSetup,
        stored: &AutomationSetup,
    ) -> Result<Vec<Lost>, Error> {
        let mut lost = Vec::new();
        for (step, changing) in setup.steps.iter_mut().enumerate() {
            let Step::ChangeRows(change) = &mut changing.act else {
                continue;
            };
            let Some(database) = self.database(&change.table)? else {
                continue;
            };
            let known = |filter: &Filter| {
                stored.steps.iter().any(|kept| match &kept.act {
                    Step::ChangeRows(kept) => {
                        kept.table == change.table && kept.filters.contains(filter)
                    }
                    _ => false,
                })
            };
            let gone = |filter: &Filter| {
                database_query::check_filter(&database, filter) == Err(Error::NotFound)
                    && known(filter)
            };
            let (left, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut change.filters)
                .into_iter()
                .enumerate()
                .partition(|(_, filter)| gone(filter));
            change.filters = kept.into_iter().map(|(_, filter)| filter).collect();
            let left = left.into_iter();
            lost.extend(left.map(|(at, filter)| Lost { step, at, filter }));
        }
        Ok(lost)
    }

    pub(crate) fn check_change(
        &mut self,
        table: &BlockId,
        change: &ChangeRows,
    ) -> Result<(), Error> {
        let to = &change.table;
        let database = self.tab_database(to)?;
        if change.filters.len() > MAX_CONDITIONS || change.cells.len() > crate::MAX_FIELDS {
            return Err(Error::TooMany);
        }
        for filter in &change.filters {
            database_query::check_filter(&database, filter)?;
            if filter.matches == Match::ThisRow {
                self.check_links(to, &filter.field, table)?;
            }
        }
        let mut seen = HashSet::new();
        for (field, given) in &change.cells {
            let holds = database::holds(self.table_doc(to)?, to, field)?;
            let whole = matches!(given, CellChange::Set(_));
            let part = match given {
                CellChange::Set(_) => 0,
                CellChange::Add(_) => 1,
                CellChange::Remove(_) => 2,
            };
            let alone = match whole {
                true => !(0..3).any(|part| seen.contains(&(field, part))),
                false => ![0, part].iter().any(|part| seen.contains(&(field, *part))),
            };
            if !alone {
                return Err(Error::Refused("the step changes a field twice".into()));
            }
            seen.insert((field, part));
            let choosing = matches!(holds.0, FieldKind::Select | FieldKind::Link);
            if !whole && !(choosing && holds.1) {
                return Err(Error::WrongKind);
            }
            match given.input() {
                CellInput::Value(value) => {
                    if !whole && ids(value).is_empty() {
                        return Err(Error::WrongKind);
                    }
                    self.check_value(to, field, value)?;
                }
                input => self.check_input((table, input), (to, field))?,
            }
        }
        Ok(())
    }

    pub(crate) fn check_input(
        &mut self,
        (table, input): (&BlockId, &CellInput),
        (to, field): (&BlockId, &FieldId),
    ) -> Result<(), Error> {
        match input {
            CellInput::Value(value) => self.check_value(to, field, value),
            CellInput::TriggerRow => self.check_links(to, field, table),
            CellInput::Trigger(from) => {
                let (source, many) = database::holds(self.table_doc(table)?, table, from)?;
                let (target, several) = database::holds(self.table_doc(to)?, to, field)?;
                if source == FieldKind::Link && target == source && (several || !many) {
                    let linked = database::link_target(self.table_doc(table)?, table, from)?;
                    let linked = linked.ok_or(Error::WrongKind)?;
                    return self.check_links(to, field, &linked);
                }
                match source == target && copyable(target) {
                    true => Ok(()),
                    false => Err(Error::WrongKind),
                }
            }
        }
    }

    pub(crate) fn broken_change(
        &mut self,
        automation: &Automation,
        (table, step): (&BlockId, usize),
        change: &ChangeRows,
    ) -> Result<Option<Broken>, Error> {
        let broken = |table: &BlockId, field: &FieldId| Broken {
            table: table.clone(),
            part: Part::Step(step),
            problem: Problem::Hidden(field.clone()),
        };
        let asked = |field: &FieldId| change.filters.iter().any(|filter| filter.field == *field);
        let role = Permission::Role(automation.role.clone());
        let to = Scope::Table(change.table.clone());
        if self.table_name(&change.table)?.is_none() || !self.reads_scope(&role, &to)? {
            return Ok(None);
        }
        let hidden = self.hidden_among(automation, &change.table, asked)?;
        if let Some(field) = hidden.first() {
            return Ok(Some(broken(&change.table, field)));
        }
        let read = |field: &FieldId| change.reads().any(|read| read == field);
        let hidden = self.hidden_among(automation, table, read)?;
        Ok(hidden.first().map(|field| broken(table, field)))
    }

    fn rows_to_change(
        &mut self,
        role: &Permission,
        (table, row): (&BlockId, &RowId),
        change: &ChangeRows,
    ) -> Result<Vec<RowId>, Error> {
        let to = &change.table;
        let page = self.row_page(table, row)?;
        let places = self.every_place(&page)?;
        let database = self.database(to)?.ok_or(Error::NotFound)?;
        let mut filters = change.filters.clone();
        for filter in &mut filters {
            database_query::check_filter(&database, filter)?;
            if filter.matches == Match::ThisRow {
                let linking = row_move::linking(database.field(&filter.field)?, &places);
                filter.matches = linking.ok_or(Error::WrongKind)?;
            }
        }
        let query = RowQuery {
            filters,
            sorts: Vec::new(),
            unit: GroupUnit::default(),
            within: Vec::new(),
            start: 0,
            limit: usize::MAX,
            search: None,
            totals: Vec::new(),
            empty_groups: None,
        };
        let mut found = self.row_ids_for(role, to, &query)?;
        let (_, index) = self.table_index(to)?;
        found.retain(|row| {
            !index
                .outside(row)
                .is_some_and(crate::OutsideState::withheld)
        });
        if found.len() > MAX_CHANGED_ROWS {
            return Err(Error::Refused(
                "it would change more than 1,000 rows at once".into(),
            ));
        }
        Ok(found)
    }

    pub(crate) fn given_value(
        &mut self,
        (table, row): (&BlockId, &RowId),
        triggering: &HashMap<String, Cell>,
        (to, field): (&BlockId, &FieldId),
        input: &CellInput,
    ) -> Result<Cell, Error> {
        self.check_input((table, input), (to, field))?;
        let from = match input {
            CellInput::Value(value) => return Ok(value.clone()),
            CellInput::TriggerRow => return Ok(Cell::Links(vec![row.clone()])),
            CellInput::Trigger(from) => from,
        };
        let Some(Cell::Links(rows)) = triggering.get(from.as_str()) else {
            return Ok(triggering
                .get(from.as_str())
                .cloned()
                .unwrap_or(Cell::Empty));
        };
        let linked = database::link_target(self.table_doc(table)?, table, from)?;
        let linked = linked.ok_or(Error::WrongKind)?;
        let mut rows = rows.clone();
        self.name_as_linked(&linked, &mut rows)?;
        let doc = self.table_doc(&linked)?;
        rows.retain(|row| database::linkable(doc, &linked, row).is_ok());
        Ok(match rows.is_empty() {
            true => Cell::Empty,
            false => Cell::Links(rows),
        })
    }

    fn known_as(&mut self, target: &BlockId, row: &RowId) -> Result<Vec<RowId>, Error> {
        let (table, now) = self.living(target, row)?;
        let page = match self.row_page(&table, &now) {
            Err(Error::NotFound) => return Ok(Vec::new()),
            page => page?,
        };
        let mut places = self.every_place(&page)?;
        places.retain(|(table, _)| table == target);
        Ok(places.into_iter().map(|(_, row)| row).collect())
    }

    fn wanted<'a>(
        &mut self,
        (table, row): (&BlockId, &RowId),
        triggering: &HashMap<String, Cell>,
        change: &'a ChangeRows,
    ) -> Result<Vec<Wanted<'a>>, Error> {
        let to = &change.table;
        let mut wanted: Vec<Wanted> = Vec::with_capacity(change.cells.len());
        for (field, how) in &change.cells {
            let value = self.given_value((table, row), triggering, (to, field), how.input())?;
            let mut also_known = HashMap::new();
            if let Cell::Links(rows) = &value
                && let Some(target) = database::link_target(self.table_doc(to)?, to, field)?
            {
                for row in rows {
                    let known = self.known_as(&target, row)?.into_iter();
                    also_known.extend(known.map(|known| (known.to_string(), row.to_string())));
                }
            }
            match wanted.iter_mut().find(|wanted| wanted.field == field) {
                Some(wanted) => {
                    wanted.parts.push((how, value));
                    wanted.also_known.extend(also_known);
                }
                None => wanted.push(Wanted {
                    field,
                    holds: database::holds(self.table_doc(to)?, to, field)?,
                    parts: vec![(how, value)],
                    also_known,
                }),
            }
        }
        Ok(wanted)
    }

    fn write_wanted(
        &mut self,
        (to, row): (&BlockId, &RowId),
        wanted: &Wanted,
        (before, after): (&Cell, &Cell),
    ) -> Result<(), Error> {
        let field = wanted.field;
        if wanted.whole() {
            self.write_set_cell(to, row, field, after, false)?;
            return Ok(());
        }
        let change = ValueChange {
            field: field.clone(),
            add: changed(wanted.holds, Some(after), &Cell::Empty, before),
            remove: changed(wanted.holds, Some(before), &Cell::Empty, after),
        };
        self.write_change_values(to, row, &change, false)?;
        Ok(())
    }

    pub(crate) fn change_rows(
        &mut self,
        role: &Permission,
        (table, row): (&BlockId, &RowId),
        triggering: &HashMap<String, Cell>,
        change: &ChangeRows,
        room: &mut usize,
    ) -> Result<Vec<ChangedCells>, Error> {
        let to = &change.table;
        let found = self.rows_to_change(role, (table, row), change)?;
        let wanted = self.wanted((table, row), triggering, change)?;
        let mut made = Vec::new();
        for changing in found {
            let mut cells = Vec::new();
            let mut copied = false;
            for wanted in &wanted {
                let (_, index) = self.table_index(to)?;
                let now = index.cells(&changing).ok_or(Error::NotFound)?;
                let now = now.get(wanted.field.as_str()).unwrap_or(&Cell::Empty);
                let Some(after) = wanted.after(now) else {
                    continue;
                };
                if let Cell::Text(text) = &after {
                    spend(room, text)?;
                }
                let before = now.clone();
                self.write_wanted((to, &changing), wanted, (&before, &after))?;
                copied |= wanted.copies();
                cells.push(MovedCell {
                    field: wanted.field.clone(),
                    before,
                    after,
                    links: Vec::new(),
                });
            }
            if copied {
                self.keep_origin((table, row), (to, &changing))?;
            }
            if !cells.is_empty() {
                made.push((changing, cells));
            }
        }
        Ok(made)
    }

    pub(crate) fn rows_as_planned(
        &mut self,
        automation: &Automation,
        change: &ChangeRows,
        rows: &[ChangedCells],
    ) -> Result<(Vec<Field>, Vec<PlannedRow>), Error> {
        let to = &change.table;
        let database = self.database(to)?.ok_or(Error::NotFound)?;
        let title = database.title().map(|field| field.id.clone());
        let role = Permission::Role(automation.role.clone());
        let kept_back = self.hidden_among(automation, to, |_| true)?;
        let mut planned = Vec::new();
        for (row, cells) in rows.iter().take(MAX_PLANNED_ROWS) {
            let (hidden, shown): (Vec<_>, Vec<_>) =
                (cells.iter().cloned()).partition(|cell| kept_back.contains(&cell.field));
            let mut changes = Vec::with_capacity(shown.len());
            for mut cell in shown {
                if let Some(link) = &database.field(&cell.field)?.link {
                    let linked = ids(&cell.before).into_iter().chain(ids(&cell.after));
                    let linked: Vec<_> = linked.map(RowId::stored).collect();
                    let names = self.row_names(&role, link, Some(&linked))?;
                    cell.links = names.into_values().collect();
                }
                changes.push(cell);
            }
            let named = changes
                .iter()
                .find(|cell| Some(&cell.field) == title.as_ref());
            let title = match named {
                Some(cell) => {
                    on_one_line(&cell.before.text(database.field(&cell.field)?), MAX_NAME)
                }
                None => self.title_for(&automation.role, to, row)?,
            };
            for cell in &mut changes {
                for held in [&mut cell.before, &mut cell.after] {
                    if let Cell::Text(text) = held {
                        *text = on_one_line(text, MAX_NAME);
                    }
                }
            }
            planned.push(PlannedRow {
                title,
                changes,
                hidden: hidden.into_iter().map(|cell| cell.field).collect(),
            });
        }
        let mut fields = database.fields;
        fields.retain(|field| change.cells.iter().any(|(set, _)| *set == field.id));
        Ok((fields, planned))
    }
}
