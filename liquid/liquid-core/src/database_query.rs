use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::database::{self, Database, Index, Indexed, Row, valid_date};
use crate::shown_id;
use crate::{Cell, Error, Field, FieldId, FieldKind, RowId, Tab, TabSetup, values};

pub const MAX_FILTER_TEXT: usize = 1_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowQuery {
    pub sorts: Vec<Sort>,
    pub filters: Vec<Filter>,
    pub unit: GroupUnit,
    pub within: Option<Filter>,
    pub start: usize,
    pub limit: usize,
    pub search: Option<String>,
    pub totals: Vec<crate::FieldTotal>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum GroupUnit {
    Day,
    Week,
    #[default]
    Month,
}

impl GroupUnit {
    fn start(self, date: &str) -> String {
        let (year, month, day) = civil(date);
        match self {
            Self::Day => date.to_string(),
            Self::Month => format!("{year:04}-{month:02}-01"),
            Self::Week => {
                let days = days_from_civil(year, month, day);
                let monday = days - (days + 3).rem_euclid(7);
                let (year, month, day) = civil_from_days(monday);
                format!("{year:04}-{month:02}-{day:02}")
            }
        }
    }
}

fn civil(date: &str) -> (i64, i64, i64) {
    let mut parts = date.split('-').map(|part| part.parse::<i64>().unwrap_or(0));
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let of_era_days = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    era * 146_097 + of_era_days - 719_468
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let of_era = days - era * 146_097;
    let of_year_span = (of_era - of_era / 1460 + of_era / 36524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * of_year_span + of_year_span / 4 - of_year_span / 100);
    let shifted = (5 * of_year + 2) / 153;
    let day = of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 {
        shifted + 3
    } else {
        shifted - 9
    };
    let year = of_year_span + era * 400;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sort {
    pub field: FieldId,
    pub descending: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Filter {
    pub field: FieldId,
    pub matches: Match,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Match {
    Empty,
    NotEmpty,
    Is(Cell),
    Contains(String),
    Between(String, String),
    IsNot(Cell),
    Above(Cell),
    Below(Cell),
    ThisRow,
    AnyOf(Cell),
    AllOf(Cell),
    NoneOf(Cell),
}

impl Match {
    pub(crate) fn of(cell: Cell) -> Self {
        match cell {
            Cell::Empty => Self::Empty,
            Cell::Options(ids) if ids.is_empty() => Self::Empty,
            Cell::Links(ids) if ids.is_empty() => Self::Empty,
            Cell::Links(_) if values::count(&cell) > 1 => Self::AnyOf(cell),
            Cell::Options(_) => Self::AnyOf(cell),
            Cell::Links(mut ids) => {
                ids.truncate(1);
                Self::Is(Cell::Links(ids))
            }
            cell => Self::Is(cell),
        }
    }

    pub(crate) fn values(&self) -> Option<&Cell> {
        match self {
            Self::AnyOf(cell) | Self::AllOf(cell) | Self::NoneOf(cell) => Some(cell),
            _ => None,
        }
    }

    pub(crate) fn with_values(&self, change: impl FnOnce(&Cell) -> Cell) -> Self {
        match self {
            Self::AnyOf(cell) => Self::AnyOf(change(cell)),
            Self::AllOf(cell) => Self::AllOf(change(cell)),
            Self::NoneOf(cell) => Self::NoneOf(change(cell)),
            other => other.clone(),
        }
    }
}

pub(crate) fn trimmed(database: &Database, filter: &Filter) -> Filter {
    let options = database.field(&filter.field).map(|field| &field.options);
    let live = |cell: &Cell| match (cell, options) {
        (Cell::Options(chosen), Ok(options)) => Cell::Options(
            chosen
                .iter()
                .filter(|id| options.iter().any(|known| known.id == **id))
                .cloned()
                .collect(),
        ),
        _ => cell.clone(),
    };
    Filter {
        field: filter.field.clone(),
        matches: filter.matches.with_values(live),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub value: Cell,
    pub count: usize,
    pub again: usize,
    pub spread: usize,
    pub rows: Vec<Row>,
    pub totals: Vec<(FieldId, crate::Value)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Groups {
    pub groups: Vec<Group>,
    pub uses: Vec<crate::Used>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rows {
    pub count: usize,
    pub rows: Vec<Row>,
    pub totals: Vec<(FieldId, crate::Value)>,
    pub uses: Vec<crate::Used>,
}

pub(crate) fn rows(index: &Index, database: &Database, query: &RowQuery) -> Result<Rows, Error> {
    let live: Vec<&FieldId> = database.fields.iter().map(|field| &field.id).collect();
    let plain = query.filters.is_empty()
        && query.within.is_none()
        && query.sorts.is_empty()
        && query.search.as_deref().is_none_or(str::is_empty);
    if plain {
        let window = index.rows.iter().skip(query.start).take(query.limit);
        return Ok(Rows {
            count: index.rows.len(),
            rows: window.map(|row| shown(&live, row)).collect(),
            totals: Vec::new(),
            uses: Vec::new(),
        });
    }
    let rows = matching(database, query, index.rows.iter());
    Ok(Rows {
        count: rows.len(),
        rows: rows
            .into_iter()
            .skip(query.start)
            .take(query.limit)
            .map(|row| shown(&live, row))
            .collect(),
        totals: Vec::new(),
        uses: Vec::new(),
    })
}

pub(crate) fn columns(
    index: &Index,
    database: &Database,
    query: &RowQuery,
    read: &[FieldId],
) -> Vec<Row> {
    let read: Vec<&FieldId> = read.iter().collect();
    matching(database, query, index.rows.iter())
        .into_iter()
        .map(|row| shown(&read, row))
        .collect()
}

pub(crate) fn totals(
    index: &Index,
    database: &Database,
    query: &RowQuery,
) -> Vec<(FieldId, crate::Value)> {
    let query = RowQuery {
        limit: usize::MAX,
        ..query.clone()
    };
    let rows = matching(database, &query, index.rows.iter());
    crate::total::compute(&rows, &database.fields, &query.totals)
}

pub(crate) fn indexed_groups(
    index: &Index,
    database: &Database,
    query: &RowQuery,
    field: &FieldId,
) -> Result<Vec<Group>, Error> {
    groups(
        database,
        query,
        field,
        matching(database, query, index.rows.iter()),
    )
}

pub(crate) trait QueryRow {
    const COMPUTED: bool;
    fn stored(&self, field: &FieldId) -> Option<&Cell>;
    fn computed(&self, field: &FieldId) -> Option<&crate::Value>;
    fn value(&self, field: &FieldId) -> Option<Cow<'_, Cell>>;
    fn number(&self, field: &FieldId) -> Option<f64> {
        database::number(self.stored(field), self.computed(field))
    }
    fn into_row(self, live: &[&FieldId]) -> Row;
}

impl QueryRow for &Indexed {
    const COMPUTED: bool = false;

    fn stored(&self, field: &FieldId) -> Option<&Cell> {
        self.cells.get(field.as_str())
    }

    fn computed(&self, _: &FieldId) -> Option<&crate::Value> {
        None
    }

    fn value(&self, field: &FieldId) -> Option<Cow<'_, Cell>> {
        self.stored(field).map(Cow::Borrowed)
    }

    fn into_row(self, live: &[&FieldId]) -> Row {
        shown(live, self)
    }
}

impl QueryRow for Row {
    const COMPUTED: bool = true;

    fn stored(&self, field: &FieldId) -> Option<&Cell> {
        self.cell(field)
    }

    fn computed(&self, field: &FieldId) -> Option<&crate::Value> {
        self.computed(field)
    }

    fn value(&self, field: &FieldId) -> Option<Cow<'_, Cell>> {
        match self.computed(field) {
            Some(value) => value_cell(value).map(Cow::Owned),
            None => self.cell(field).map(Cow::Borrowed),
        }
    }

    fn into_row(self, _: &[&FieldId]) -> Row {
        self
    }
}

fn member(kind: FieldKind, cell: Option<&Cell>, unit: GroupUnit) -> Option<Cell> {
    match (kind, cell) {
        (FieldKind::Text, Some(Cell::Text(text))) if !text.is_empty() => {
            Some(Cell::Text(text.clone()))
        }
        (FieldKind::Number, Some(Cell::Number(number))) => Some(Cell::Number(*number + 0.0)),
        (FieldKind::Date, Some(Cell::Date(date))) => Some(Cell::Date(unit.start(date))),
        (FieldKind::Formula, cell) => cell.cloned(),
        _ => None,
    }
}

pub(crate) struct Bucket<T> {
    pub(crate) value: Cell,
    pub(crate) count: usize,
    pub(crate) again: usize,
    pub(crate) spread: usize,
    pub(crate) rows: Vec<T>,
}

pub(crate) fn buckets<'a, T: Clone>(
    grouped: &Field,
    query: &RowQuery,
    rows: impl Iterator<Item = (Option<Cow<'a, Cell>>, T)>,
) -> Result<Vec<Bucket<T>>, Error> {
    let mut counted: Vec<usize> = Vec::new();
    let new_group = |value| Bucket {
        value,
        count: 0,
        again: 0,
        spread: 0,
        rows: Vec::new(),
    };
    let mut groups = vec![new_group(Cell::Empty)];
    let mut positions = HashMap::new();
    let dynamic = match grouped.kind {
        FieldKind::Select => {
            for option in &grouped.options {
                positions.insert(option.id.to_string(), groups.len());
                groups.push(new_group(Cell::Select(option.id.clone())));
            }
            false
        }
        FieldKind::Checkbox => {
            groups = vec![
                new_group(Cell::Checkbox(false)),
                new_group(Cell::Checkbox(true)),
            ];
            false
        }
        FieldKind::Formula | FieldKind::Text | FieldKind::Number | FieldKind::Date => true,
        _ => return Err(Error::WrongKind),
    };
    for (cell, row) in rows {
        counted.clear();
        let at = match (grouped.kind, cell.as_deref()) {
            (FieldKind::Checkbox, value) => usize::from(value == Some(&Cell::Checkbox(true))),
            (FieldKind::Select, cell) => {
                let held = cell.map_or_else(Vec::new, values::ids);
                counted.extend(held.iter().filter_map(|id| positions.get(*id)));
                counted.pop().unwrap_or(0)
            }
            (kind, cell) => match member(kind, cell, query.unit) {
                None => 0,
                Some(value) => *positions.entry(format!("{value:?}")).or_insert_with(|| {
                    groups.push(new_group(value));
                    groups.len() - 1
                }),
            },
        };
        let mut add = |at: usize, row: T| {
            let group = &mut groups[at];
            if !query.totals.is_empty()
                || (group.count >= query.start && group.rows.len() < query.limit)
            {
                group.rows.push(row);
            }
            group.count += 1;
        };
        for &also in &counted {
            add(also, row.clone());
        }
        add(at, row);
        if let [first, others @ ..] = &counted[..] {
            groups[*first].spread += 1;
            for &other in others.iter().chain([&at]) {
                groups[other].again += 1;
            }
        }
    }
    groups.retain(|group| group.value != Cell::Empty || group.count > 0);
    if dynamic {
        groups.sort_by(|a, b| compare(&a.value, &b.value, &HashMap::new()));
    }
    Ok(groups)
}

pub(crate) fn groups<R: QueryRow + Clone>(
    database: &Database,
    query: &RowQuery,
    field: &FieldId,
    rows: Vec<R>,
) -> Result<Vec<Group>, Error> {
    let grouped = database.field(field)?;
    let live: Vec<_> = database.fields.iter().map(|field| &field.id).collect();
    let found = rows
        .iter()
        .enumerate()
        .map(|(at, row)| (row.value(field), at));
    let found = buckets(grouped, query, found)?;
    let mut left = vec![0_usize; rows.len()];
    for &at in found.iter().flat_map(|bucket| &bucket.rows) {
        left[at] += 1;
    }
    let mut rows: Vec<_> = rows.into_iter().map(Some).collect();
    let mut picked = |at: usize| {
        left[at] -= 1;
        if left[at] == 0 {
            rows[at].take()
        } else {
            rows[at].clone()
        }
    };
    let before = if query.totals.is_empty() {
        0
    } else {
        query.start
    };
    Ok(found
        .into_iter()
        .map(|bucket| {
            let members: Vec<R> = bucket.rows.into_iter().filter_map(&mut picked).collect();
            Group {
                value: bucket.value,
                count: bucket.count,
                again: bucket.again,
                spread: bucket.spread,
                totals: crate::total::compute(&members, &database.fields, &query.totals),
                rows: members
                    .into_iter()
                    .skip(before)
                    .take(query.limit)
                    .map(|row| row.into_row(&live))
                    .collect(),
            }
        })
        .collect())
}

fn id_field<'a>(database: &'a Database, filter: &Filter) -> Option<&'a Field> {
    let mut fields = database.fields.iter();
    fields.find(|field| field.id == filter.field && field.kind == FieldKind::Id)
}

pub(crate) fn numbered(database: &Database, filters: &mut [Filter]) -> Result<(), Error> {
    for filter in filters {
        let Some(field) = id_field(database, filter) else {
            continue;
        };
        if let Match::Is(value) | Match::IsNot(value) | Match::Above(value) | Match::Below(value) =
            &mut filter.matches
            && let Cell::Text(typed) = value
        {
            if field.prefix.is_empty() {
                if shown_id::number(typed.trim()).is_none() && shown_id::readings(typed).is_empty()
                {
                    return Err(Error::Refused(format!("“{}” is no ID.", typed.trim())));
                }
                continue;
            }
            let number = field.typed_number(typed).ok_or_else(|| {
                Error::Refused(format!("“{}” is no ID of this Table.", typed.trim()))
            })?;
            *value = Cell::Number(number as f64);
        }
    }
    Ok(())
}

pub(crate) fn spelled<'a>(database: &Database, tabs: &'a [Tab]) -> Vec<(&'a Tab, TabSetup)> {
    let mut found = Vec::new();
    for tab in tabs {
        let mut setup = tab.setup.clone();
        for filter in &mut setup.filters {
            if let Some(field) = id_field(database, filter)
                && let Match::Is(value)
                | Match::IsNot(value)
                | Match::Above(value)
                | Match::Below(value) = &mut filter.matches
                && let Cell::Number(number) = value
            {
                *value = Cell::Text(shown_id::written(&field.prefix, *number as u64));
            }
        }
        if setup != tab.setup {
            found.push((tab, setup));
        }
    }
    found
}

pub(crate) fn whole_id(database: &Database, filter: &mut Filter) {
    if let Some(field) = id_field(database, filter)
        && let Match::Contains(part) = &mut filter.matches
        && let Some(number) = field.number_of(part)
    {
        *part = shown_id::written(&field.prefix, number);
    }
}

pub(crate) fn checked(database: &Database, query: &RowQuery) -> Result<RowQuery, Error> {
    let mut query = query.clone();
    for sort in &query.sorts {
        check_sort(database, sort)?;
    }
    numbered(database, &mut query.filters)?;
    for filter in &query.filters {
        database.field(&filter.field)?;
        match check_filter(database, filter) {
            Ok(()) | Err(Error::NotFound) => {}
            Err(error) => return Err(error),
        }
    }
    spell(database, &mut query);
    Ok(query)
}

fn spell(database: &Database, query: &mut RowQuery) {
    if let Some(within) = &mut query.within {
        let _ = numbered(database, std::slice::from_mut(within));
    }
    for filter in query.filters.iter_mut().chain(&mut query.within) {
        whole_id(database, filter);
    }
}

pub(crate) fn usable(database: &Database, query: RowQuery) -> RowQuery {
    let mut kept = query;
    for filter in kept
        .filters
        .iter_mut()
        .filter(|filter| filter.matches.values().is_some())
    {
        *filter = trimmed(database, filter);
    }
    kept.sorts
        .retain(|sort| check_sort(database, sort) != Err(Error::WrongKind));
    kept.filters.retain_mut(|filter| {
        numbered(database, std::slice::from_mut(filter)).is_ok()
            && check_filter(database, filter) != Err(Error::WrongKind)
    });
    spell(database, &mut kept);
    kept
}

pub(crate) fn names(id: &shown_id::NumberedId, numbers: &HashSet<u64>, search: &str) -> bool {
    match numbers.is_empty() {
        true => id.to_string().to_lowercase().contains(search),
        false => id.number.is_some_and(|number| numbers.contains(&number)),
    }
}

pub(crate) fn matching<R: QueryRow>(
    database: &Database,
    query: &RowQuery,
    rows: impl Iterator<Item = R>,
) -> Vec<R> {
    let applies = |field: &FieldId| {
        database
            .fields
            .iter()
            .any(|f| f.id == *field && (f.kind == FieldKind::Formula) == R::COMPUTED)
    };
    let filters: Vec<_> = query
        .filters
        .iter()
        .chain(&query.within)
        .filter(|filter| {
            applies(&filter.field) || (R::COMPUTED && asks_for_links(database, filter))
        })
        .collect();
    let sorts: Vec<_> = query
        .sorts
        .iter()
        .filter(|sort| R::COMPUTED || (query.limit > 0 && applies(&sort.field)))
        .collect();
    let mut rows: Vec<_> = rows
        .filter(|row| {
            filters
                .iter()
                .all(|f| matches(row.value(&f.field).as_deref(), &f.matches))
        })
        .collect();
    if !R::COMPUTED
        && let Some(search) = query.search.as_deref().filter(|text| !text.is_empty())
    {
        let named = database.numbers_of(search);
        let search = search.to_lowercase();
        let options: HashMap<_, _> = database
            .fields
            .iter()
            .flat_map(|field| &field.options)
            .map(|option| (option.id.as_str(), option.name.to_lowercase()))
            .collect();
        rows.retain(|row| {
            database
                .fields
                .iter()
                .any(|field| match row.value(&field.id).as_deref() {
                    Some(Cell::Text(text)) => text.to_lowercase().contains(&search),
                    Some(Cell::Id(id)) => names(id, &named, &search),
                    Some(cell) => values::ids(cell)
                        .iter()
                        .any(|id| options.get(id).is_some_and(|name| name.contains(&search))),
                    None => false,
                })
        });
    }
    if !sorts.is_empty() {
        let positions = option_positions(database);
        rows.sort_by(|a, b| {
            sorts
                .iter()
                .map(|sort| {
                    ordered(
                        a.value(&sort.field).as_deref(),
                        b.value(&sort.field).as_deref(),
                        sort.descending,
                        &positions,
                    )
                })
                .find(|&order| order != Ordering::Equal)
                .unwrap_or(Ordering::Equal)
        });
    }
    rows
}

fn option_positions(database: &Database) -> HashMap<&str, usize> {
    database
        .fields
        .iter()
        .flat_map(|field| &field.options)
        .enumerate()
        .map(|(position, option)| (option.id.as_str(), position))
        .collect()
}

fn ordered(
    a: Option<&Cell>,
    b: Option<&Cell>,
    descending: bool,
    positions: &HashMap<&str, usize>,
) -> Ordering {
    match (given(a), given(b)) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(a), Some(b)) if descending => compare(b, a, positions),
        (Some(a), Some(b)) => compare(a, b, positions),
    }
}

pub(crate) fn check_sort(database: &Database, sort: &Sort) -> Result<(), Error> {
    match database.field(&sort.field)?.kind {
        FieldKind::File | FieldKind::Button | FieldKind::Link | FieldKind::Agent => {
            Err(Error::WrongKind)
        }
        _ => Ok(()),
    }
}

pub(crate) fn check_filter(database: &Database, filter: &Filter) -> Result<(), Error> {
    let field = database.field(&filter.field)?;
    let long = |text: &str| text.chars().count() > MAX_FILTER_TEXT;
    match (field.kind, &filter.matches) {
        (FieldKind::Link, Match::ThisRow | Match::Empty | Match::NotEmpty) => Ok(()),
        (FieldKind::Link, Match::Is(Cell::Links(rows))) if rows.len() == 1 => Ok(()),
        (
            FieldKind::Link,
            Match::AnyOf(Cell::Links(rows))
            | Match::AllOf(Cell::Links(rows))
            | Match::NoneOf(Cell::Links(rows)),
        ) if !rows.is_empty() => {
            if !values::fits(values::distinct(rows.iter().map(RowId::as_str)).len(), 0) {
                Err(Error::TooMany)
            } else {
                Ok(())
            }
        }
        (
            FieldKind::Select,
            Match::AnyOf(Cell::Options(chosen))
            | Match::AllOf(Cell::Options(chosen))
            | Match::NoneOf(Cell::Options(chosen)),
        ) if !chosen.is_empty() => chosen
            .iter()
            .all(|option| field.options.iter().any(|known| known.id == *option))
            .then_some(())
            .ok_or(Error::NotFound),
        (FieldKind::Button | FieldKind::Link, _) => Err(Error::WrongKind),
        (_, Match::Empty | Match::NotEmpty) => Ok(()),
        (FieldKind::File, Match::Is(Cell::Files(files)) | Match::IsNot(Cell::Files(files)))
            if files.is_empty() =>
        {
            Ok(())
        }
        (
            FieldKind::Formula | FieldKind::Number,
            Match::Is(Cell::Number(number))
            | Match::IsNot(Cell::Number(number))
            | Match::Above(Cell::Number(number))
            | Match::Below(Cell::Number(number)),
        ) if number.is_finite() => Ok(()),
        (
            FieldKind::Formula | FieldKind::Text,
            Match::Contains(text) | Match::Is(Cell::Text(text)) | Match::IsNot(Cell::Text(text)),
        ) => {
            if long(text) {
                Err(Error::TooLong)
            } else {
                Ok(())
            }
        }
        (
            FieldKind::Date,
            Match::Is(Cell::Date(date))
            | Match::IsNot(Cell::Date(date))
            | Match::Above(Cell::Date(date))
            | Match::Below(Cell::Date(date)),
        ) if valid_date(date) => Ok(()),
        (
            FieldKind::Id,
            Match::Is(Cell::Number(number))
            | Match::IsNot(Cell::Number(number))
            | Match::Above(Cell::Number(number))
            | Match::Below(Cell::Number(number)),
        ) if number.is_finite() => Ok(()),
        (
            FieldKind::Id,
            Match::Is(Cell::Text(text))
            | Match::IsNot(Cell::Text(text))
            | Match::Above(Cell::Text(text))
            | Match::Below(Cell::Text(text)),
        ) if field.prefix.is_empty() && !long(text) => Ok(()),
        (FieldKind::Id, Match::Contains(text)) if !long(text) => Ok(()),
        (FieldKind::Id, Match::Contains(_)) => Err(Error::TooLong),
        (FieldKind::Date, Match::Between(from, to)) if valid_date(from) && valid_date(to) => Ok(()),
        (FieldKind::Checkbox, Match::Is(Cell::Checkbox(_)) | Match::IsNot(Cell::Checkbox(_))) => {
            Ok(())
        }
        (
            FieldKind::Select,
            Match::Is(Cell::Select(option)) | Match::IsNot(Cell::Select(option)),
        ) => field
            .options
            .iter()
            .any(|known| known.id == *option)
            .then_some(())
            .ok_or(Error::NotFound),
        _ => Err(Error::WrongKind),
    }
}

pub(crate) fn search_rows(index: &Index, live: &[&FieldId], only: Option<&[RowId]>) -> Vec<Row> {
    match only {
        Some(only) => index
            .named(only)
            .into_iter()
            .map(|row| shown(live, row))
            .collect(),
        None => index.rows.iter().map(|row| shown(live, row)).collect(),
    }
}

#[cfg(test)]
thread_local! {
    pub(crate) static COPIED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub(crate) fn shown(live: &[&FieldId], row: &Indexed) -> Row {
    let mut cells: Vec<(FieldId, Cell)> = live
        .iter()
        .filter_map(|field| Some(((*field).clone(), row.cells.get(field.as_str())?.clone())))
        .collect();
    cells.sort_by(|(a, _), (b, _)| a.cmp(b));
    #[cfg(test)]
    COPIED.set(COPIED.get() + cells.len());
    Row {
        id: row.id.clone(),
        cells,
        computed: Vec::new(),
        links: Vec::new(),
        outside: row.outside,
        marks: live
            .iter()
            .filter_map(|field| Some(((*field).clone(), row.marks.get(field.as_str())?.clone())))
            .collect(),
        page: row.written,
    }
}

pub(crate) fn is_formula(database: &Database, field: &FieldId) -> bool {
    database
        .fields
        .iter()
        .any(|known| known.id == *field && known.kind == FieldKind::Formula)
}

pub(crate) fn asks_for_links(database: &Database, filter: &Filter) -> bool {
    matches!(filter.matches, Match::Empty | Match::NotEmpty)
        && database
            .field(&filter.field)
            .is_ok_and(|field| field.kind == FieldKind::Link)
}

pub(crate) fn asked_links<'a>(
    database: &'a Database,
    filters: &'a [Filter],
) -> impl Iterator<Item = &'a Field> {
    filters
        .iter()
        .filter(|filter| asks_for_links(database, filter))
        .filter_map(|filter| database.field(&filter.field).ok())
}

pub(crate) fn on_this_row(query: &RowQuery) -> bool {
    query
        .filters
        .iter()
        .chain(&query.within)
        .any(|filter| filter.matches == Match::ThisRow)
}

pub(crate) fn compared(query: &RowQuery) -> impl Iterator<Item = &FieldId> {
    query
        .sorts
        .iter()
        .map(|sort| &sort.field)
        .chain(query.filters.iter().map(|filter| &filter.field))
        .chain(query.within.iter().map(|filter| &filter.field))
}

pub(crate) fn by_formula(database: &Database, query: &RowQuery) -> bool {
    compared(query).any(|field| is_formula(database, field))
}

pub(crate) fn value_cell(value: &crate::Value) -> Option<Cell> {
    match value {
        crate::Value::Number(number) => Some(Cell::Number(*number)),
        crate::Value::Text(text) if !text.is_empty() => Some(Cell::Text(text.clone())),
        crate::Value::Bool(checked) => Some(Cell::Checkbox(*checked)),
        crate::Value::Blank | crate::Value::Text(_) | crate::Value::Error(_) => None,
    }
}

fn given(cell: Option<&Cell>) -> Option<&Cell> {
    cell.filter(|cell| !matches!(cell, Cell::Id(id) if id.number.is_none()))
}

pub(crate) fn matches(cell: Option<&Cell>, matches: &Match) -> bool {
    if let Some(Cell::Id(id)) = given(cell) {
        let value = match (matches, id.number) {
            (Match::Contains(_), _) => Some(Cell::Text(id.to_string())),
            (_, number) => number.map(|number| Cell::Number(number as f64)),
        };
        return self::matches(value.as_ref(), matches);
    }
    match (matches, given(cell)) {
        (Match::ThisRow, _) => false,
        (Match::Is(Cell::Links(wanted)), Some(Cell::Links(linked))) => {
            wanted.iter().all(|row| linked.contains(row))
        }
        (Match::AnyOf(wanted), cell) => holds_any(cell, wanted),
        (Match::NoneOf(wanted), cell) => !holds_any(cell, wanted),
        (Match::AllOf(wanted), cell) => {
            let held = cell.map_or_else(Vec::new, values::ids);
            values::ids(wanted).iter().all(|id| held.contains(id))
        }
        (Match::Is(value) | Match::IsNot(value), cell) => {
            let equal = match (value, cell) {
                (Cell::Select(option), Some(Cell::Options(held))) => held.contains(option),
                (Cell::Empty, _) => cell.is_none(),
                (Cell::Files(files), _) if files.is_empty() => cell.is_none(),
                (Cell::Checkbox(false), None) => true,
                (Cell::Number(a), Some(Cell::Number(b))) => a == b,
                _ => cell == Some(value),
            };
            equal == matches!(matches, Match::Is(_))
        }
        (Match::Above(Cell::Number(value)), Some(Cell::Number(stored))) => stored > value,
        (Match::Below(Cell::Number(value)), Some(Cell::Number(stored))) => stored < value,
        (Match::Above(Cell::Date(value)), Some(Cell::Date(stored))) => stored > value,
        (Match::Below(Cell::Date(value)), Some(Cell::Date(stored))) => stored < value,
        (Match::Above(_) | Match::Below(_), _) => false,
        (Match::Empty, cell) => cell.is_none(),
        (Match::NotEmpty, cell) => cell.is_some(),
        (Match::Contains(part), Some(Cell::Text(text))) => {
            text.to_lowercase().contains(&part.to_lowercase())
        }
        (Match::Contains(_), _) => false,
        (Match::Between(from, to), Some(Cell::Date(date))) => from <= date && date <= to,
        (Match::Between(..), _) => false,
    }
}

fn holds_any(cell: Option<&Cell>, wanted: &Cell) -> bool {
    let wanted = values::ids(wanted);
    cell.is_some_and(|cell| values::ids(cell).iter().any(|id| wanted.contains(id)))
}

fn kind_rank(cell: &Cell) -> u8 {
    match cell {
        Cell::Empty => 0,
        Cell::Number(_) => 1,
        Cell::Date(_) => 2,
        Cell::Text(_) => 3,
        Cell::Checkbox(_) => 4,
        Cell::Select(_) | Cell::Options(_) => 5,
        Cell::Files(_) => 6,
        Cell::Links(_) => 7,
        Cell::Agent(_) => 8,
        Cell::Id(_) => 9,
    }
}

fn compare(a: &Cell, b: &Cell, positions: &HashMap<&str, usize>) -> Ordering {
    match (a, b) {
        (Cell::Text(a), Cell::Text(b)) => a.to_lowercase().cmp(&b.to_lowercase()),
        (Cell::Number(a), Cell::Number(b)) => a.total_cmp(b),
        (Cell::Date(a), Cell::Date(b)) => a.cmp(b),
        (Cell::Id(a), Cell::Id(b)) => (&a.prefix, a.number).cmp(&(&b.prefix, b.number)),
        (Cell::Checkbox(a), Cell::Checkbox(b)) => a.cmp(b),
        (Cell::Select(_) | Cell::Options(_), Cell::Select(_) | Cell::Options(_)) => {
            let place = |cell| values::ids(cell).first().and_then(|id| positions.get(id));
            place(a).cmp(&place(b))
        }
        _ => kind_rank(a).cmp(&kind_rank(b)),
    }
}
