use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::database::{Database, Index, NumberStyle};
use crate::database_query::{self, Gone, QueryRow, fulfils, matches};
use crate::joined::{self, Joined, JoinedTables, Member, Rank, table_column};
use crate::{
    BlockId, Cell, FieldId, FieldKind, Filter, Match, OptionId, Permission, Row, RowId, RowQuery,
    Sort,
};

pub(crate) const HELD: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JoinedRow {
    pub table: BlockId,
    pub row: Row,
    pub hidden: Vec<FieldId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JoinedRows {
    pub count: usize,
    pub rows: Vec<JoinedRow>,
    pub totals: Vec<(FieldId, crate::Value)>,
    pub partial: Vec<FieldId>,
    pub incomplete: bool,
    pub uses: Vec<crate::Used>,
}

#[derive(PartialEq, Eq)]
pub(crate) struct Sources {
    pub(crate) reader: Permission,
    pub(crate) title: String,
    pub(crate) stored: Option<Arc<Joined>>,
    pub(crate) members: Vec<Member>,
    pub(crate) incomplete: bool,
}

pub(crate) struct Plan {
    pub(crate) from: Sources,
    pub(crate) shown: JoinedTables,
    pub(crate) database: Database,
    pub(crate) members: Vec<Source>,
}

pub(crate) struct Source {
    pub(crate) id: BlockId,
    pub(crate) database: Arc<Database>,
    pub(crate) hidden: Vec<FieldId>,
    columns: HashMap<FieldId, FieldId>,
    options: HashMap<OptionId, Cell>,
    table: Cell,
}

#[derive(Clone, PartialEq)]
pub(crate) struct Asked {
    filters: Vec<Filter>,
    sorts: Vec<Sort>,
    search: Option<String>,
    groups: Vec<FieldId>,
    this_row: Option<(BlockId, RowId)>,
}

#[derive(Clone, Debug, PartialEq)]
enum Key {
    Missing,
    Number(f64),
    Date(String),
    Text(String),
    Checkbox(bool),
    Position(usize),
    Id(String, u64),
}

#[derive(Default)]
pub(crate) struct Matched {
    pub(crate) rows: Vec<usize>,
    pub(crate) groups: Vec<Vec<Option<Cell>>>,
    keys: Vec<Key>,
    descending: Vec<bool>,
}

pub(crate) struct Held {
    pub(crate) plan: Arc<Plan>,
    pub(crate) asked: Asked,
    pub(crate) stamps: Vec<Option<(u64, Gone)>>,
    pub(crate) lists: Vec<Arc<Matched>>,
    pub(crate) merged: Vec<(usize, usize)>,
    pub(crate) uses: Vec<crate::Used>,
}

enum Test<'a> {
    Always(bool),
    Cell(FieldId, Match, Option<&'a HashSet<RowId>>),
    Option(FieldId, HashSet<OptionId>, bool),
    Every(FieldId, Vec<HashSet<OptionId>>),
}

impl Plan {
    pub(crate) fn new(from: Sources) -> Self {
        let shown = match (&from.stored, from.members.first()) {
            (Some(stored), _) => joined::resolve(stored, &from.members, from.incomplete),
            (None, Some(only)) => joined::single(only),
            (None, None) => JoinedTables {
                tables: Vec::new(),
                columns: Vec::new(),
                incomplete: from.incomplete,
            },
        };
        let members = from
            .members
            .iter()
            .map(|member| {
                (
                    member.id.clone(),
                    member.database.clone(),
                    member.hidden.clone(),
                )
            })
            .map(|(id, database, hidden)| Source {
                columns: shown
                    .columns
                    .iter()
                    .flat_map(|column| column.members.iter().map(move |member| (column, member)))
                    .filter(|(_, member)| member.table == id)
                    .map(|(column, member)| (column.field.id.clone(), member.field.clone()))
                    .collect(),
                options: shown
                    .columns
                    .iter()
                    .flat_map(|column| &column.values)
                    .filter(|value| value.table == id)
                    .map(|value| (value.option.clone(), Cell::Select(value.value.clone())))
                    .collect(),
                table: Cell::Select(OptionId::stored(id.as_str())),
                id,
                database,
                hidden,
            })
            .collect();
        let fields = shown
            .columns
            .iter()
            .map(|column| column.field.clone())
            .collect();
        let name = from.title.clone();
        Self {
            from,
            shown,
            database: Database { name, fields },
            members,
        }
    }

    pub(crate) fn alike(&self, other: &Self) -> bool {
        self.from.members == other.from.members && self.shown == other.shown
    }

    fn knows(&self, column: &FieldId) -> bool {
        self.database.field(column).is_ok()
    }

    pub(crate) fn asked(
        &self,
        query: &RowQuery,
        groups: &[&FieldId],
        this_row: Option<(BlockId, RowId)>,
    ) -> Asked {
        let query = query.clone();
        Asked {
            filters: query
                .filters
                .into_iter()
                .chain(query.within)
                .filter(|filter| self.knows(&filter.field) || self.shown.incomplete)
                .collect(),
            sorts: query
                .sorts
                .into_iter()
                .filter(|sort| query.limit > 0 && self.knows(&sort.field))
                .collect(),
            search: query
                .search
                .filter(|text| !text.is_empty())
                .map(|text| text.to_lowercase()),
            groups: groups.iter().copied().cloned().collect(),
            this_row,
        }
    }

    pub(crate) fn leaves_out(&self, query: &RowQuery) -> bool {
        query.asked().any(|filter| {
            self.members
                .iter()
                .any(|member| member.withholds(&filter.field))
        })
    }

    pub(crate) fn withholding(&self, column: &FieldId) -> (usize, usize) {
        let members = self.members.iter();
        let held = members.filter(|member| member.native(column).is_some());
        held.fold((0, 0), |(closed, all), member| {
            (closed + usize::from(member.withholds(column)), all + 1)
        })
    }

    pub(crate) fn linked(&self, column: &FieldId) -> Vec<&BlockId> {
        let mut targets: Vec<&BlockId> = Vec::new();
        for member in self.members.iter().filter(|m| !m.withholds(column)) {
            let native = member
                .native(column)
                .map(|native| member.database.field(native));
            if let Some(Ok(field)) = native
                && let Some(target) = &field.link
                && !targets.contains(&target)
            {
                targets.push(target);
            }
        }
        targets
    }

    pub(crate) fn currencies(&self, column: &FieldId) -> usize {
        let mut codes: Vec<&str> = self
            .members
            .iter()
            .filter_map(|member| {
                let native = member.columns.get(column)?;
                match &member.database.field(native).ok()?.format.style {
                    NumberStyle::Currency(code) => Some(code.as_str()),
                    _ => None,
                }
            })
            .collect();
        codes.sort_unstable();
        codes.dedup();
        codes.len()
    }
}

impl Asked {
    pub(crate) fn sorted(&self) -> bool {
        !self.sorts.is_empty()
    }
}

impl Source {
    pub(crate) fn native(&self, column: &FieldId) -> Option<&FieldId> {
        self.columns.get(column)
    }

    pub(crate) fn withholds(&self, column: &FieldId) -> bool {
        self.native(column)
            .is_some_and(|native| self.hidden.contains(native))
    }

    pub(crate) fn computes(&self, column: &FieldId) -> bool {
        self.native(column)
            .is_some_and(|native| database_query::is_formula(&self.database, native))
    }

    pub(crate) fn needs_values(&self, asked: &Asked) -> bool {
        asked
            .filters
            .iter()
            .map(|filter| &filter.field)
            .chain(asked.sorts.iter().map(|sort| &sort.field))
            .chain(&asked.groups)
            .any(|column| self.computes(column) && !self.withholds(column))
    }

    pub(crate) fn own_filters(&self, asked: &Asked) -> Vec<Filter> {
        let own = |filter: &Filter| {
            Some(Filter {
                field: self.native(&filter.field)?.clone(),
                matches: filter.matches.clone(),
            })
        };
        asked.filters.iter().filter_map(own).collect()
    }

    pub(crate) fn cell<'a>(
        &'a self,
        column: &FieldId,
        row: &'a impl QueryRow,
    ) -> Option<Cow<'a, Cell>> {
        if *column == table_column() {
            return Some(Cow::Borrowed(&self.table));
        }
        let cell = row.value(self.native(column)?)?;
        match cell.as_ref() {
            Cell::Select(option) => self.options.get(option).map(Cow::Borrowed),
            Cell::Options(held) => {
                let mut seen = HashSet::new();
                let shown: Vec<OptionId> = held
                    .iter()
                    .filter_map(|option| match self.options.get(option)? {
                        Cell::Select(value) => seen.insert(value).then(|| value.clone()),
                        _ => None,
                    })
                    .collect();
                (!shown.is_empty()).then_some(Cow::Owned(Cell::Options(shown)))
            }
            _ => Some(cell),
        }
    }

    fn test<'a>(
        &self,
        filter: &Filter,
        gone: &'a Gone,
        this_row: Option<&(BlockId, RowId)>,
    ) -> Test<'a> {
        if self.withholds(&filter.field) {
            return Test::Always(false);
        }
        if filter.field == table_column() {
            return Test::Always(matches(Some(&self.table), &filter.matches));
        }
        let Some(native) = self.native(&filter.field).cloned() else {
            return Test::Always(matches(None, &filter.matches));
        };
        let field = self.database.field(&native).ok();
        match &filter.matches {
            Match::ThisRow => match this_row {
                Some((table, row)) if field.is_some_and(|f| f.link.as_ref() == Some(table)) => {
                    Test::Cell(native, Match::Is(Cell::Links(vec![row.clone()])), None)
                }
                _ => Test::Always(false),
            },
            found if field.is_some_and(|field| field.kind == FieldKind::Select) => {
                let within = |value: Option<&OptionId>| -> HashSet<OptionId> {
                    self.options
                        .iter()
                        .filter(|(_, group)| match (value, group) {
                            (Some(value), Cell::Select(group)) => value == group,
                            _ => value.is_none(),
                        })
                        .map(|(option, _)| option.clone())
                        .collect()
                };
                match found {
                    Match::Is(Cell::Select(value)) => {
                        Test::Option(native, within(Some(value)), true)
                    }
                    Match::IsNot(Cell::Select(value)) => {
                        Test::Option(native, within(Some(value)), false)
                    }
                    Match::AnyOf(Cell::Options(values)) | Match::NoneOf(Cell::Options(values)) => {
                        let among = values.iter().flat_map(|value| within(Some(value)));
                        let wanted = matches!(found, Match::AnyOf(_));
                        Test::Option(native, among.collect(), wanted)
                    }
                    Match::AllOf(Cell::Options(values)) => {
                        let each = values.iter().map(|value| within(Some(value)));
                        Test::Every(native, each.collect())
                    }
                    Match::Empty | Match::Is(Cell::Empty) => {
                        Test::Option(native, within(None), false)
                    }
                    Match::NotEmpty | Match::IsNot(Cell::Empty) => {
                        Test::Option(native, within(None), true)
                    }
                    _ => Test::Always(false),
                }
            }
            found if field.is_some_and(|field| field.kind == FieldKind::Id) => {
                let mut own = Filter {
                    field: native.clone(),
                    matches: found.clone(),
                };
                match database_query::numbered(&self.database, std::slice::from_mut(&mut own)) {
                    Ok(()) => {
                        database_query::whole_id(&self.database, &mut own);
                        Test::Cell(native, own.matches, None)
                    }
                    Err(_) => Test::Always(matches!(found, Match::IsNot(_))),
                }
            }
            found => {
                let own = Filter {
                    field: native.clone(),
                    matches: found.clone(),
                };
                Test::Cell(native, found.clone(), gone.of(&self.database, &own))
            }
        }
    }

    pub(crate) fn matched<R: QueryRow>(
        &self,
        plan: &Plan,
        asked: &Asked,
        gone: &Gone,
        rows: impl Iterator<Item = R>,
    ) -> Matched {
        let tests: Vec<Test> = asked
            .filters
            .iter()
            .map(|filter| self.test(filter, gone, asked.this_row.as_ref()))
            .collect();
        let withheld = asked.groups.iter().any(|group| self.withholds(group));
        if withheld || tests.iter().any(|test| matches!(test, Test::Always(false))) {
            return Matched::default();
        }
        let found = asked.search.as_deref().map(|text| self.searching(text));
        let sorts: Vec<(&Sort, HashMap<&str, usize>)> = asked
            .sorts
            .iter()
            .map(|sort| (sort, positions(&plan.database, &sort.field)))
            .collect();
        let mut kept = Matched {
            descending: asked.sorts.iter().map(|sort| sort.descending).collect(),
            groups: vec![Vec::new(); asked.groups.len()],
            ..Matched::default()
        };
        for (at, row) in rows.enumerate() {
            if !tests.iter().all(|test| passes(test, &row))
                || found.as_ref().is_some_and(|found| !found(&row))
            {
                continue;
            }
            for (sort, positions) in &sorts {
                kept.keys.push(if self.withholds(&sort.field) {
                    Key::Missing
                } else {
                    key(self.cell(&sort.field, &row).as_deref(), positions)
                });
            }
            for (group, cells) in asked.groups.iter().zip(&mut kept.groups) {
                cells.push(self.cell(group, &row).map(Cow::into_owned));
            }
            kept.rows.push(at);
        }
        kept.sort();
        kept
    }

    fn searching<'a, R: QueryRow>(&'a self, text: &'a str) -> impl Fn(&R) -> bool + use<'a, R> {
        let options: HashSet<&OptionId> = self
            .database
            .fields
            .iter()
            .flat_map(|field| &field.options)
            .filter(|option| option.name.to_lowercase().contains(text))
            .map(|option| &option.id)
            .collect();
        let numbers = self.database.numbers_of(text);
        let fields: Vec<&FieldId> = self
            .database
            .fields
            .iter()
            .filter(|field| !matches!(field.kind, FieldKind::Formula | FieldKind::Link))
            .map(|field| &field.id)
            .filter(|field| !self.hidden.contains(field))
            .collect();
        move |row| {
            fields
                .iter()
                .any(|field| match row.value(field).as_deref() {
                    Some(Cell::Text(shown)) => shown.to_lowercase().contains(text),
                    Some(Cell::Id(id)) => database_query::names(id, &numbers, text),
                    Some(Cell::Select(option)) => options.contains(option),
                    Some(Cell::Options(held)) => held.iter().any(|held| options.contains(held)),
                    _ => false,
                })
        }
    }

    pub(crate) fn strip(&self, mut row: Row) -> JoinedRow {
        let hidden = &self.hidden;
        if !hidden.is_empty() {
            row.cells.retain(|(field, _)| !hidden.contains(field));
            row.computed.retain(|(field, _)| !hidden.contains(field));
            row.links.retain(|(field, _)| !hidden.contains(field));
        }
        JoinedRow {
            table: self.id.clone(),
            row,
            hidden: hidden.clone(),
        }
    }
}

fn passes(test: &Test<'_>, row: &impl QueryRow) -> bool {
    match test {
        Test::Always(passes) => *passes,
        Test::Cell(field, found, gone) => fulfils(row, field, found, *gone),
        Test::Option(field, among, wanted) => {
            let among = match row.value(field).as_deref() {
                Some(Cell::Select(option)) => among.contains(option),
                Some(Cell::Options(held)) => held.iter().any(|option| among.contains(option)),
                _ => false,
            };
            among == *wanted
        }
        Test::Every(field, each) => {
            let row = row.value(field);
            each.iter().all(|among| match row.as_deref() {
                Some(Cell::Select(option)) => among.contains(option),
                Some(Cell::Options(held)) => held.iter().any(|option| among.contains(option)),
                _ => false,
            })
        }
    }
}

fn positions<'a>(database: &'a Database, column: &FieldId) -> HashMap<&'a str, usize> {
    let options = database.field(column).map(|field| field.options.as_slice());
    options
        .unwrap_or_default()
        .iter()
        .enumerate()
        .map(|(at, option)| (option.id.as_str(), at))
        .collect()
}

fn key(cell: Option<&Cell>, positions: &HashMap<&str, usize>) -> Key {
    match cell {
        Some(Cell::Number(number)) => Key::Number(*number),
        Some(Cell::Date(date)) => Key::Date(date.clone()),
        Some(Cell::Text(text)) => Key::Text(text.to_lowercase()),
        Some(Cell::Checkbox(ticked)) => Key::Checkbox(*ticked),
        Some(Cell::Select(option)) => positions
            .get(option.as_str())
            .map_or(Key::Missing, |at| Key::Position(*at)),
        Some(Cell::Id(id)) => id
            .number
            .map_or(Key::Missing, |number| Key::Id(id.prefix.clone(), number)),
        Some(Cell::Options(held)) => {
            let places = held
                .iter()
                .filter_map(|option| positions.get(option.as_str()));
            places.min().map_or(Key::Missing, |at| Key::Position(*at))
        }
        _ => Key::Missing,
    }
}

impl Key {
    fn rank(&self) -> u8 {
        match self {
            Self::Number(_) => 1,
            Self::Date(_) => 2,
            Self::Text(_) => 3,
            Self::Checkbox(_) => 4,
            Self::Position(_) => 5,
            Self::Id(..) => 6,
            Self::Missing => 7,
        }
    }

    fn compare(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Number(a), Self::Number(b)) => a.total_cmp(b),
            (Self::Date(a), Self::Date(b)) | (Self::Text(a), Self::Text(b)) => a.cmp(b),
            (Self::Checkbox(a), Self::Checkbox(b)) => a.cmp(b),
            (Self::Position(a), Self::Position(b)) => a.cmp(b),
            (Self::Id(a, m), Self::Id(b, n)) => (a, m).cmp(&(b, n)),
            _ => self.rank().cmp(&other.rank()),
        }
    }
}

fn compare(a: &[Key], b: &[Key], descending: &[bool]) -> Ordering {
    a.iter()
        .zip(b)
        .zip(descending)
        .map(|((a, b), descending)| match (a, b) {
            (Key::Missing, _) | (_, Key::Missing) => a.compare(b),
            _ if *descending => b.compare(a),
            _ => a.compare(b),
        })
        .find(|order| *order != Ordering::Equal)
        .unwrap_or(Ordering::Equal)
}

impl Matched {
    fn keys(&self, at: usize) -> &[Key] {
        let width = self.descending.len();
        &self.keys[at * width..(at + 1) * width]
    }

    fn sort(&mut self) {
        let width = self.descending.len();
        if width == 0 {
            return;
        }
        let mut order: Vec<usize> = (0..self.rows.len()).collect();
        order.sort_by(|a, b| compare(self.keys(*a), self.keys(*b), &self.descending));
        self.rows = order.iter().map(|at| self.rows[*at]).collect();
        for cells in &mut self.groups {
            *cells = order.iter().map(|at| cells[*at].take()).collect();
        }
        let mut keys = std::mem::take(&mut self.keys);
        for at in order {
            for key in &mut keys[at * width..(at + 1) * width] {
                self.keys.push(std::mem::replace(key, Key::Missing));
            }
        }
    }
}

pub(crate) fn merged(lists: &[Arc<Matched>], sorted: bool) -> Vec<(usize, usize)> {
    let mut all: Vec<(usize, usize)> = lists
        .iter()
        .enumerate()
        .flat_map(|(table, list)| (0..list.rows.len()).map(move |at| (table, at)))
        .collect();
    if sorted && lists.len() > 1 {
        all.sort_by(|a, b| {
            let (left, right) = (&lists[a.0], &lists[b.0]);
            compare(left.keys(a.1), right.keys(b.1), &left.descending)
        });
    }
    all
}

pub(crate) struct Moved<'a> {
    pub(crate) table: usize,
    pub(crate) row: usize,
    pub(crate) rank: &'a Rank,
}

pub(crate) fn ranked(
    all: Vec<(usize, usize)>,
    lists: &[Arc<Matched>],
    indexes: &[&Index],
    places: &[usize],
    order: &[BlockId],
    moved: &[Moved],
) -> Vec<(usize, usize)> {
    let mut starts = vec![0];
    for list in lists {
        starts.push(starts[starts.len() - 1] + list.rows.len());
    }
    let mut lifted: Vec<(usize, usize, &str, &RowId, &str, usize)> = Vec::new();
    for &Moved { table, row, rank } in moved {
        let Some(place) = order.iter().position(|known| *known == rank.table) else {
            continue;
        };
        let Ok(at) = lists[table].rows.binary_search(&row) else {
            continue;
        };
        let near = places.partition_point(|known| *known < place);
        let after = if places.get(near) == Some(&place) {
            let index = &indexes[near].rows;
            starts[near]
                + lists[near].rows.partition_point(|&row| {
                    (index[row].sort.as_str(), &index[row].id) <= (rank.sort.as_str(), &rank.row)
                })
        } else {
            starts[near]
        };
        lifted.push((
            after,
            place,
            rank.sort.as_str(),
            &rank.row,
            rank.key.as_str(),
            starts[table] + at,
        ));
    }
    lifted.sort_unstable();
    let gone: HashSet<usize> = lifted.iter().map(|(.., at)| *at).collect();
    let mut placed = Vec::with_capacity(all.len());
    let mut next = lifted.iter().peekable();
    for at in 0..=all.len() {
        while let Some((.., moved)) = next.next_if(|(after, ..)| *after <= at) {
            placed.push(all[*moved]);
        }
        if at < all.len() && !gone.contains(&at) {
            placed.push(all[at]);
        }
    }
    placed
}

impl Held {
    pub(crate) fn picks(&self) -> impl Iterator<Item = (usize, usize)> {
        let merged = self.merged.iter();
        merged.map(|&(table, at)| (table, self.lists[table].rows[at]))
    }

    pub(crate) fn grouped<const N: usize>(
        &self,
    ) -> impl Iterator<Item = ([Option<Cow<'_, Cell>>; N], (usize, usize))> {
        self.merged.iter().map(|&(table, at)| {
            let list = &self.lists[table];
            let cells = std::array::from_fn(|nth| list.groups[nth][at].as_ref().map(Cow::Borrowed));
            (cells, (table, list.rows[at]))
        })
    }
}
