use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::database::{Database, Field, Index, NumberStyle};
use crate::database_query::{self, Gone, QueryRow, fulfils, matches};
use crate::distinct::{Distinct, Values};
use crate::grouping::Split;
use crate::joined::{self, Joined, JoinedTables, Member, Rank, table_column};
use crate::row_move::{self, RowAt};
use crate::row_order::{Key, Keys, positions};
use crate::sort_key::{self, Ordered};
use crate::total::Totalled;
use crate::{
    BlockId, Cell, FieldId, FieldKind, FieldTotal, Filter, Match, OptionId, Permission, Row, RowId,
    RowQuery, Sort,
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
    pub(crate) closed: Vec<BlockId>,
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
    filters: Vec<(Filter, bool)>,
    sorts: Vec<Sort>,
    search: Option<String>,
    groups: Vec<FieldId>,
    this_row: Vec<RowAt>,
}

#[derive(Default)]
pub(crate) struct Matched {
    pub(crate) rows: Vec<usize>,
    pub(crate) groups: Vec<Distinct>,
    keys: Keys,
}

pub(crate) struct Held {
    pub(crate) plan: Arc<Plan>,
    pub(crate) asked: Asked,
    pub(crate) stamps: Vec<Option<(u64, Gone)>>,
    pub(crate) lists: Vec<Arc<Matched>>,
    pub(crate) merged: Vec<(usize, usize)>,
    pub(crate) uses: Vec<crate::Used>,
    pub(crate) totals: Option<(TotalsAsked, Vec<Totalled>)>,
}

type Numbered<const N: usize> = ([usize; N], (usize, usize));

pub(crate) type TotalsAsked = (Vec<FieldTotal>, Vec<u64>, Split);

enum Test<'a> {
    Always(bool),
    Cell(&'a Field, Match, Option<&'a HashSet<RowId>>),
    Option(FieldId, HashSet<OptionId>, bool),
    Every(FieldId, Vec<HashSet<OptionId>>),
}

impl Plan {
    pub(crate) fn new(from: Sources) -> Self {
        let shown = match (&from.stored, from.members.first()) {
            (Some(stored), _) => joined::resolve(stored, &from.members, !from.closed.is_empty()),
            (None, Some(only)) => joined::single(only),
            (None, None) => JoinedTables {
                tables: Vec::new(),
                columns: Vec::new(),
                incomplete: !from.closed.is_empty(),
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
            database: Database {
                name,
                fields,
                page_template: None,
            },
            members,
        }
    }

    pub(crate) fn usable(&self, query: RowQuery, today: crate::moving_date::Today) -> RowQuery {
        let mut database = Cow::Borrowed(&self.database);
        if !self.from.closed.is_empty()
            && query.filters.iter().any(|it| it.field == table_column())
            && let Some(field) = database
                .to_mut()
                .fields
                .iter_mut()
                .find(|it| it.id == table_column())
        {
            field
                .options
                .extend(self.from.closed.iter().map(|id| crate::SelectOption {
                    id: OptionId::stored(id.as_str()),
                    name: String::new(),
                    color: 0,
                }));
        }
        database_query::usable(&database, query, today)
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
        this_row: Vec<RowAt>,
    ) -> Asked {
        Asked {
            filters: query
                .conditions()
                .filter(|(filter, _)| self.knows(&filter.field) || self.shown.incomplete)
                .map(|(filter, within)| (filter.clone(), within))
                .collect(),
            sorts: query
                .sorts
                .iter()
                .filter(|sort| query.limit > 0 && self.knows(&sort.field))
                .cloned()
                .collect(),
            search: query
                .search
                .as_ref()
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

    pub(crate) fn linking(&self, column: &FieldId) -> Vec<(&BlockId, &Field)> {
        let shown = self.members.iter().filter(|m| !m.withholds(column));
        let linking = shown.filter_map(|member| {
            let field = member.database.field(member.native(column)?).ok()?;
            field.link.is_some().then_some((&member.id, field))
        });
        linking.collect()
    }

    pub(crate) fn summary(
        &self,
        group: &[(usize, usize)],
        FieldTotal { field, total }: &FieldTotal,
        indexes: &[&Index],
        valued: &HashMap<usize, Vec<Row>>,
    ) -> crate::Value {
        if total.numeric() && self.currencies(field) > 1 {
            return crate::Value::Blank;
        }
        let numbers = group.iter().filter_map(|&(table, row)| {
            let member = &self.members[table];
            if member.withholds(field) {
                return None;
            }
            let cell = match valued.get(&table) {
                Some(rows) => member.cell(field, &rows[row]),
                None => member.cell(field, &indexes[table].rows[row]),
            };
            crate::database::number(cell.as_deref(), None)
        });
        crate::total::summary(total, group.len(), numbers, |matches| {
            let filter = Filter {
                field: field.clone(),
                matches,
            };
            let gone = Gone::default();
            let tests: Vec<_> = self
                .members
                .iter()
                .map(|member| member.test(&filter, &gone, &[]))
                .collect();
            group
                .iter()
                .filter(|&&(table, row)| match valued.get(&table) {
                    Some(rows) => passes(&tests[table], &rows[row], false),
                    None => passes(&tests[table], &indexes[table].rows[row], false),
                })
                .count()
        })
    }

    fn currencies(&self, column: &FieldId) -> usize {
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

    pub(crate) fn is_grouped(&self) -> bool {
        !self.groups.is_empty()
    }
}

impl Source {
    pub(crate) fn native(&self, column: &FieldId) -> Option<&FieldId> {
        self.columns.get(column)
    }

    fn absent(&self, column: &FieldId) -> Option<&'static Cell> {
        self.database.field(self.native(column)?).ok()?.absent()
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
            .map(|(filter, _)| &filter.field)
            .chain(asked.sorts.iter().map(|sort| &sort.field))
            .chain(&asked.groups)
            .any(|column| self.computes(column) && !self.withholds(column))
    }

    pub(crate) fn version(&self, asked: &Asked, index: &Index) -> u64 {
        let filters = asked.filters.iter().map(|(filter, _)| &filter.field);
        let sorts = asked.sorts.iter().map(|sort| &sort.field);
        let read = filters.chain(sorts).chain(&asked.groups);
        match asked.search {
            Some(_) => index.stamp,
            None => index.version(read.filter_map(|column| self.native(column))),
        }
    }

    pub(crate) fn own_filters(&self, asked: &Asked) -> Vec<Filter> {
        let own = |(filter, _): &(Filter, bool)| {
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

    fn test<'a>(&'a self, filter: &Filter, gone: &'a Gone, this_row: &[RowAt]) -> Test<'a> {
        if self.withholds(&filter.field) {
            return Test::Always(false);
        }
        if filter.field == table_column() {
            return Test::Always(matches(Some(&self.table), &filter.matches));
        }
        let Some(native) = self.native(&filter.field).cloned() else {
            return Test::Always(matches(None, &filter.matches));
        };
        let Ok(field) = self.database.field(&native) else {
            return Test::Always(false);
        };
        match &filter.matches {
            Match::ThisRow => match row_move::linking(field, this_row) {
                Some(linking) => Test::Cell(field, linking, None),
                None => Test::Always(false),
            },
            found if field.kind == FieldKind::Select => {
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
            found if field.kind == FieldKind::Id => {
                let mut own = Filter {
                    field: native.clone(),
                    matches: found.clone(),
                };
                match database_query::numbered(&self.database, std::slice::from_mut(&mut own)) {
                    Ok(()) => {
                        database_query::whole_id(&self.database, &mut own);
                        Test::Cell(field, own.matches, None)
                    }
                    Err(_) => Test::Always(matches!(found, Match::IsNot(_))),
                }
            }
            found => {
                let own = Filter {
                    field: native.clone(),
                    matches: found.clone(),
                };
                Test::Cell(field, found.clone(), gone.of(&self.database, &own))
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
        let tests: Vec<_> = asked
            .filters
            .iter()
            .map(|(filter, within)| (self.test(filter, gone, &asked.this_row), *within))
            .collect();
        let withheld = asked.groups.iter().any(|group| self.withholds(group));
        if withheld
            || tests
                .iter()
                .any(|(test, _)| matches!(test, Test::Always(false)))
        {
            return Matched::default();
        }
        let found = asked.search.as_deref().map(|text| self.searching(text));
        let sorts: Vec<_> = asked
            .sorts
            .iter()
            .map(|sort| {
                (
                    sort,
                    self.absent(&sort.field),
                    positions(&plan.database, &sort.field),
                )
            })
            .collect();
        let groups: Vec<_> = asked
            .groups
            .iter()
            .map(|id| (id, self.absent(id)))
            .collect();
        let mut kept = Matched {
            keys: Keys::new(asked.sorts.iter()),
            groups: vec![Distinct::default(); asked.groups.len()],
            ..Matched::default()
        };
        for (at, row) in rows.enumerate() {
            if !tests
                .iter()
                .all(|(test, within)| passes(test, &row, *within))
                || found.as_ref().is_some_and(|found| !found(&row))
            {
                continue;
            }
            for (sort, absent, positions) in &sorts {
                kept.keys.push(if self.withholds(&sort.field) {
                    Key::Missing
                } else {
                    Key::of(
                        self.cell(&sort.field, &row).as_deref().or(*absent),
                        positions,
                    )
                });
            }
            for ((group, absent), cells) in groups.iter().zip(&mut kept.groups) {
                cells.push(self.cell(group, &row).as_deref().or(*absent));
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

fn passes(test: &Test<'_>, row: &impl QueryRow, within: bool) -> bool {
    match test {
        Test::Always(passes) => *passes,
        Test::Cell(field, found, gone) => fulfils(row, field, found, *gone, within),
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

impl Matched {
    fn sort(&mut self) {
        let Some(order) = self.keys.sort() else {
            return;
        };
        self.rows = order.iter().map(|at| self.rows[*at]).collect();
        for cells in &mut self.groups {
            cells.arrange(&order);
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
        all.sort_by(|a, b| lists[a.0].keys.compare(a.1, &lists[b.0].keys, b.1));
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
    let mut lifted: Vec<(usize, usize, &Rank, String, usize)> = Vec::new();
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
                    sort_key::compare(index[row].spot(), rank.anchor()).is_le()
                })
        } else {
            starts[near]
        };
        let id = joined::ranked_as(&order[places[table]], &indexes[table].rows[row].id);
        lifted.push((after, place, rank, id, starts[table] + at));
    }
    lifted.sort_unstable_by(|a, b| {
        (a.0, a.1)
            .cmp(&(b.0, b.1))
            .then_with(|| sort_key::compare(a.2.anchor(), b.2.anchor()))
            .then_with(|| sort_key::compare((Some(&a.2.key), &a.3), (Some(&b.2.key), &b.3)))
    });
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
    ) -> ([Values<'_>; N], impl Iterator<Item = Numbered<N>>) {
        let mut values = std::array::from_fn(|_| Vec::new());
        let mut before = Vec::new();
        for list in &self.lists {
            before.push(values.each_ref().map(Vec::len));
            for (values, cells) in values.iter_mut().zip(&list.groups) {
                values.extend(cells.values());
            }
        }
        let rows = self.merged.iter().map(move |&(table, at)| {
            let list = &self.lists[table];
            let cells = std::array::from_fn(|nth| before[table][nth] + list.groups[nth].at(at));
            (cells, (table, list.rows[at]))
        });
        (values, rows)
    }
}
