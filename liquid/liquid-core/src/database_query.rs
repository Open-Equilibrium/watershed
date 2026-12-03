use std::cmp::Ordering;
use std::collections::HashMap;

use automerge::AutoCommit;
use serde::{Deserialize, Serialize};

use crate::database::{Database, Index, Indexed, OPTIONS, Row, field, map, read};
use crate::model;
use crate::{BlockId, Cell, Error, FieldId, FieldKind, RowId};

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
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub value: Cell,
    pub count: usize,
    pub rows: Vec<Row>,
    pub totals: Vec<(FieldId, crate::Value)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rows {
    pub count: usize,
    pub rows: Vec<Row>,
    pub totals: Vec<(FieldId, crate::Value)>,
    pub uses: Vec<crate::Used>,
}

pub(crate) fn valid_date(date: &str) -> bool {
    let number = |text: &str, digits: usize| {
        (text.len() == digits && text.bytes().all(|byte| byte.is_ascii_digit()))
            .then(|| text.parse::<u32>().ok())
            .flatten()
    };
    let mut parts = date.split('-');
    let (Some(year), Some(month), Some(of_month), None) = (
        parts.next().and_then(|part| number(part, 4)),
        parts.next().and_then(|part| number(part, 2)),
        parts.next().and_then(|part| number(part, 2)),
        parts.next(),
    ) else {
        return false;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&of_month)
}

pub(crate) fn rows(
    doc: &AutoCommit,
    index: &Index,
    block: &BlockId,
    query: &RowQuery,
) -> Result<Rows, Error> {
    let query = &usable(doc, block, query);
    let database = read(doc, block)?.ok_or(Error::NotFound)?;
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
    let rows = matching(&database, &live, index, query, true);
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

pub(crate) fn groups(
    doc: &AutoCommit,
    index: &Index,
    block: &BlockId,
    query: &RowQuery,
    field: &FieldId,
) -> Result<Vec<Group>, Error> {
    let query = &usable(doc, block, query);
    let database = read(doc, block)?.ok_or(Error::NotFound)?;
    let grouped = database
        .fields
        .iter()
        .find(|live| &live.id == field)
        .ok_or(Error::NotFound)?;
    if matches!(
        grouped.kind,
        FieldKind::Text | FieldKind::Number | FieldKind::Date
    ) {
        let live: Vec<&FieldId> = database.fields.iter().map(|field| &field.id).collect();
        return Ok(value_groups(
            &database,
            grouped.kind,
            &live,
            index,
            query,
            field,
        ));
    }
    let values: Vec<Cell> = match grouped.kind {
        FieldKind::Select => std::iter::once(Cell::Empty)
            .chain(grouped.options.iter().map(|o| Cell::Select(o.id.clone())))
            .collect(),
        FieldKind::Checkbox => vec![Cell::Checkbox(false), Cell::Checkbox(true)],
        _ => return Err(Error::WrongKind),
    };
    let positions: HashMap<&str, usize> = grouped
        .options
        .iter()
        .enumerate()
        .map(|(at, option)| (option.id.as_str(), at + 1))
        .collect();
    let live: Vec<&FieldId> = database.fields.iter().map(|field| &field.id).collect();
    let mut counts = vec![0; values.len()];
    let mut rows: Vec<Vec<Row>> = vec![Vec::new(); values.len()];
    for row in matching(&database, &live, index, query, query.limit > 0) {
        let at = match cell(&live, row, field) {
            Some(Cell::Select(option)) => positions.get(option.as_str()).copied(),
            Some(Cell::Checkbox(true)) => Some(1),
            _ => Some(0),
        };
        if let Some(at) = at {
            if counts[at] >= query.start && rows[at].len() < query.limit {
                rows[at].push(shown(&live, row));
            }
            counts[at] += 1;
        }
    }
    Ok(values
        .into_iter()
        .zip(counts)
        .zip(rows)
        .filter(|((value, count), _)| *value != Cell::Empty || *count > 0)
        .map(|((value, count), rows)| Group {
            value,
            count,
            rows,
            totals: Vec::new(),
        })
        .collect())
}

fn usable(doc: &AutoCommit, block: &BlockId, query: &RowQuery) -> RowQuery {
    let kept = |check: Result<(), Error>| check != Err(Error::WrongKind);
    RowQuery {
        sorts: query
            .sorts
            .iter()
            .filter(|sort| kept(check_sort(doc, block, sort)))
            .cloned()
            .collect(),
        filters: query
            .filters
            .iter()
            .filter(|filter| kept(check_filter(doc, block, filter)))
            .cloned()
            .collect(),
        ..query.clone()
    }
}

fn value_groups(
    database: &Database,
    kind: FieldKind,
    live: &[&FieldId],
    index: &Index,
    query: &RowQuery,
    field: &FieldId,
) -> Vec<Group> {
    let mut groups: Vec<(Cell, usize, Vec<Row>)> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    let mut empty = (0, Vec::new());
    for row in matching(database, live, index, query, query.limit > 0) {
        let Some(value) = stored_key(kind, cell(live, row, field), query.unit) else {
            if empty.0 >= query.start && empty.1.len() < query.limit {
                empty.1.push(shown(live, row));
            }
            empty.0 += 1;
            continue;
        };
        let slot = *at.entry(format!("{value:?}")).or_insert_with(|| {
            groups.push((value, 0, Vec::new()));
            groups.len() - 1
        });
        let (_, count, rows) = &mut groups[slot];
        if *count >= query.start && rows.len() < query.limit {
            rows.push(shown(live, row));
        }
        *count += 1;
    }
    groups.sort_by(|a, b| compare(&a.0, &b.0, &HashMap::new()));
    let named = groups.into_iter().map(|(value, count, rows)| Group {
        value,
        count,
        rows,
        totals: Vec::new(),
    });
    let blank = (empty.0 > 0).then(|| Group {
        value: Cell::Empty,
        count: empty.0,
        rows: empty.1,
        totals: Vec::new(),
    });
    blank.into_iter().chain(named).collect()
}

fn matching<'a>(
    database: &Database,
    live: &[&FieldId],
    index: &'a Index,
    query: &RowQuery,
    sorted: bool,
) -> Vec<&'a Indexed> {
    let cell = |row, field| cell(live, row, field);
    let applies = |field: &FieldId| {
        live.contains(&field)
            && database
                .fields
                .iter()
                .any(|known| known.id == *field && known.kind != FieldKind::Formula)
    };
    let filters: Vec<&Filter> = query
        .filters
        .iter()
        .chain(&query.within)
        .filter(|filter| applies(&filter.field))
        .collect();
    let sorts: Vec<&Sort> = query
        .sorts
        .iter()
        .filter(|sort| sorted && applies(&sort.field))
        .collect();
    let search = query
        .search
        .as_deref()
        .map(str::to_lowercase)
        .filter(|search| !search.is_empty());
    let mut rows: Vec<&Indexed> = index
        .rows
        .iter()
        .filter(|row| {
            filters
                .iter()
                .all(|filter| matches(cell(row, &filter.field), &filter.matches))
        })
        .collect();
    if let Some(search) = search {
        let options: HashMap<&str, String> = database
            .fields
            .iter()
            .flat_map(|field| &field.options)
            .map(|option| (option.id.as_str(), option.name.to_lowercase()))
            .collect();
        rows.retain(|row| {
            live.iter()
                .any(|field| match row.cells.get(field.as_str()) {
                    Some(Cell::Text(text)) => text.to_lowercase().contains(&search),
                    Some(Cell::Select(option)) => options
                        .get(option.as_str())
                        .is_some_and(|name| name.contains(&search)),
                    _ => false,
                })
        });
    }
    let positions: HashMap<&str, usize> = database
        .fields
        .iter()
        .flat_map(|field| &field.options)
        .enumerate()
        .map(|(position, option)| (option.id.as_str(), position))
        .collect();
    for sort in sorts.iter().rev() {
        rows.sort_by(|a, b| match (cell(a, &sort.field), cell(b, &sort.field)) {
            (None, None) => Ordering::Equal,
            (None, Some(_)) => Ordering::Greater,
            (Some(_), None) => Ordering::Less,
            (Some(a), Some(b)) => {
                let order = compare(a, b, &positions);
                if sort.descending {
                    order.reverse()
                } else {
                    order
                }
            }
        });
    }
    rows
}

pub(crate) fn check_sort(doc: &AutoCommit, block: &BlockId, sort: &Sort) -> Result<(), Error> {
    match field(doc, block, &sort.field)? {
        (_, FieldKind::File | FieldKind::Button | FieldKind::Link) => Err(Error::WrongKind),
        _ => Ok(()),
    }
}

pub(crate) fn check_filter(
    doc: &AutoCommit,
    block: &BlockId,
    filter: &Filter,
) -> Result<(), Error> {
    let (entry, kind) = field(doc, block, &filter.field)?;
    let long = |text: &str| text.chars().count() > MAX_FILTER_TEXT;
    match (kind, &filter.matches) {
        (FieldKind::Button | FieldKind::Link, _) => Err(Error::WrongKind),
        (_, Match::Empty | Match::NotEmpty) => Ok(()),
        (FieldKind::File, Match::Is(Cell::Files(files))) if files.is_empty() => Ok(()),
        (_, Match::IsNot(value)) => check_filter(
            doc,
            block,
            &Filter {
                field: filter.field.clone(),
                matches: Match::Is(value.clone()),
            },
        ),
        (
            FieldKind::Formula,
            Match::Is(Cell::Number(number))
            | Match::Above(Cell::Number(number))
            | Match::Below(Cell::Number(number)),
        ) if number.is_finite() => Ok(()),
        (FieldKind::Formula, Match::Contains(text) | Match::Is(Cell::Text(text))) if long(text) => {
            Err(Error::TooLong)
        }
        (FieldKind::Formula, Match::Contains(_) | Match::Is(Cell::Text(_))) => Ok(()),
        (
            FieldKind::Number,
            Match::Above(Cell::Number(number)) | Match::Below(Cell::Number(number)),
        ) if number.is_finite() => Ok(()),
        (FieldKind::Date, Match::Above(Cell::Date(date)) | Match::Below(Cell::Date(date)))
            if valid_date(date) =>
        {
            Ok(())
        }
        (FieldKind::Text, Match::Contains(text) | Match::Is(Cell::Text(text))) if long(text) => {
            Err(Error::TooLong)
        }
        (FieldKind::Text, Match::Contains(_) | Match::Is(Cell::Text(_))) => Ok(()),
        (FieldKind::Number, Match::Is(Cell::Number(number))) if number.is_finite() => Ok(()),
        (FieldKind::Date, Match::Is(Cell::Date(date))) if valid_date(date) => Ok(()),
        (FieldKind::Date, Match::Between(from, to)) if valid_date(from) && valid_date(to) => Ok(()),
        (FieldKind::Checkbox, Match::Is(Cell::Checkbox(_))) => Ok(()),
        (FieldKind::Select, Match::Is(Cell::Select(option))) => {
            let options = map(doc, &entry, OPTIONS)?;
            model::live_in(doc, &options, option.as_str()).ok_or(Error::NotFound)?;
            Ok(())
        }
        _ => Err(Error::WrongKind),
    }
}

pub(crate) fn search_rows(index: &Index, live: &[&FieldId], only: Option<&[RowId]>) -> Vec<Row> {
    index
        .rows
        .iter()
        .filter(|row| only.is_none_or(|only| only.contains(&row.id)))
        .map(|row| shown(live, row))
        .collect()
}

fn shown(live: &[&FieldId], row: &Indexed) -> Row {
    let mut cells: Vec<(FieldId, Cell)> = live
        .iter()
        .filter_map(|field| Some(((*field).clone(), row.cells.get(field.as_str())?.clone())))
        .collect();
    cells.sort_by(|(a, _), (b, _)| a.cmp(b));
    Row {
        id: row.id.clone(),
        cells,
        computed: Vec::new(),
        links: Vec::new(),
    }
}

fn cell<'a>(live: &[&FieldId], row: &'a Indexed, field: &FieldId) -> Option<&'a Cell> {
    live.contains(&field)
        .then(|| row.cells.get(field.as_str()))
        .flatten()
}

pub(crate) fn is_formula(database: &Database, field: &FieldId) -> bool {
    database
        .fields
        .iter()
        .any(|known| known.id == *field && known.kind == FieldKind::Formula)
}

pub(crate) fn by_formula(database: &Database, query: &RowQuery) -> bool {
    query
        .sorts
        .iter()
        .map(|sort| &sort.field)
        .chain(query.filters.iter().map(|filter| &filter.field))
        .chain(query.within.iter().map(|filter| &filter.field))
        .any(|field| is_formula(database, field))
}

fn value_cell(value: &crate::Value) -> Option<Cell> {
    match value {
        crate::Value::Number(number) => Some(Cell::Number(*number)),
        crate::Value::Text(text) if !text.is_empty() => Some(Cell::Text(text.clone())),
        crate::Value::Bool(checked) => Some(Cell::Checkbox(*checked)),
        crate::Value::Blank | crate::Value::Text(_) | crate::Value::Error(_) => None,
    }
}

fn cell_of(row: &Row, field: &FieldId, formula: bool) -> Option<Cell> {
    if formula {
        row.computed
            .iter()
            .find(|(id, _)| id == field)
            .and_then(|(_, value)| value_cell(value))
    } else {
        row.cell(field).cloned()
    }
}

pub(crate) fn formula_matches(database: &Database, row: &Row, query: &RowQuery) -> bool {
    query
        .filters
        .iter()
        .chain(&query.within)
        .filter(|filter| is_formula(database, &filter.field))
        .all(|filter| matches(cell_of(row, &filter.field, true).as_ref(), &filter.matches))
}

pub(crate) fn sort_rows(database: &Database, rows: &mut [Row], sorts: &[Sort]) {
    let positions: HashMap<&str, usize> = database
        .fields
        .iter()
        .flat_map(|field| &field.options)
        .enumerate()
        .map(|(position, option)| (option.id.as_str(), position))
        .collect();
    rows.sort_by(|a, b| {
        for sort in sorts {
            let formula = is_formula(database, &sort.field);
            let order = match (
                cell_of(a, &sort.field, formula),
                cell_of(b, &sort.field, formula),
            ) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => return Ordering::Greater,
                (Some(_), None) => return Ordering::Less,
                (Some(a), Some(b)) => {
                    let order = compare(&a, &b, &positions);
                    if sort.descending {
                        order.reverse()
                    } else {
                        order
                    }
                }
            };
            if order != Ordering::Equal {
                return order;
            }
        }
        Ordering::Equal
    });
}

fn group_key(row: &Row, field: &FieldId, kind: FieldKind, unit: GroupUnit) -> Option<Cell> {
    match kind {
        FieldKind::Formula => cell_of(row, field, true),
        kind => stored_key(kind, row.cell(field), unit),
    }
}

fn stored_key(kind: FieldKind, cell: Option<&Cell>, unit: GroupUnit) -> Option<Cell> {
    match (kind, cell) {
        (FieldKind::Text, Some(Cell::Text(text))) if !text.is_empty() => {
            Some(Cell::Text(text.clone()))
        }
        (FieldKind::Number, Some(Cell::Number(number))) => Some(Cell::Number(*number + 0.0)),
        (FieldKind::Date, Some(Cell::Date(date))) => Some(Cell::Date(unit.start(date))),
        (FieldKind::Text | FieldKind::Number | FieldKind::Date, _) => None,
        (_, cell) => cell.cloned(),
    }
}

pub(crate) fn group_values(
    database: &Database,
    field: &FieldId,
    rows: &[Row],
    unit: GroupUnit,
) -> Result<Vec<Cell>, Error> {
    let grouped = database
        .fields
        .iter()
        .find(|known| known.id == *field)
        .ok_or(Error::NotFound)?;
    Ok(match grouped.kind {
        FieldKind::Select => std::iter::once(Cell::Empty)
            .chain(
                grouped
                    .options
                    .iter()
                    .map(|option| Cell::Select(option.id.clone())),
            )
            .collect(),
        FieldKind::Checkbox => vec![Cell::Checkbox(false), Cell::Checkbox(true)],
        kind @ (FieldKind::Formula | FieldKind::Text | FieldKind::Number | FieldKind::Date) => {
            let mut found: Vec<Cell> = rows
                .iter()
                .filter_map(|row| group_key(row, field, kind, unit))
                .collect();
            found.sort_by(|a, b| compare(a, b, &HashMap::new()));
            let mut seen = std::collections::HashSet::new();
            found.retain(|value| seen.insert(format!("{value:?}")));
            std::iter::once(Cell::Empty).chain(found).collect()
        }
        _ => return Err(Error::WrongKind),
    })
}

pub(crate) fn member(
    row: &Row,
    field: &FieldId,
    kind: FieldKind,
    unit: GroupUnit,
    group: &Cell,
) -> bool {
    match kind {
        FieldKind::Select | FieldKind::Checkbox => in_group(row.cell(field), group),
        _ => match group {
            Cell::Empty => group_key(row, field, kind, unit).is_none(),
            group => group_key(row, field, kind, unit).as_ref() == Some(group),
        },
    }
}

pub(crate) fn in_group(cell: Option<&Cell>, group: &Cell) -> bool {
    match group {
        Cell::Checkbox(true) => cell == Some(&Cell::Checkbox(true)),
        Cell::Checkbox(false) => cell != Some(&Cell::Checkbox(true)),
        Cell::Empty => !matches!(cell, Some(Cell::Select(_))),
        group => cell == Some(group),
    }
}

pub(crate) fn matches(cell: Option<&Cell>, matches: &Match) -> bool {
    match (matches, cell) {
        (Match::IsNot(value), cell) => !self::matches(cell, &Match::Is(value.clone())),
        (Match::Above(Cell::Number(value)), Some(Cell::Number(stored))) => stored > value,
        (Match::Below(Cell::Number(value)), Some(Cell::Number(stored))) => stored < value,
        (Match::Above(Cell::Date(value)), Some(Cell::Date(stored))) => stored > value,
        (Match::Below(Cell::Date(value)), Some(Cell::Date(stored))) => stored < value,
        (Match::Above(_) | Match::Below(_), _) => false,
        (Match::Empty | Match::Is(Cell::Empty), cell) => cell.is_none(),
        (Match::Is(Cell::Files(files)), cell) if files.is_empty() => cell.is_none(),
        (Match::NotEmpty, cell) => cell.is_some(),
        (Match::Is(Cell::Checkbox(false)), None) => true,
        (Match::Is(Cell::Number(value)), Some(Cell::Number(stored))) => value == stored,
        (Match::Is(value), cell) => cell == Some(value),
        (Match::Contains(part), Some(Cell::Text(text))) => {
            text.to_lowercase().contains(&part.to_lowercase())
        }
        (Match::Contains(_), _) => false,
        (Match::Between(from, to), Some(Cell::Date(date))) => from <= date && date <= to,
        (Match::Between(..), _) => false,
    }
}

fn kind_rank(cell: &Cell) -> u8 {
    match cell {
        Cell::Empty => 0,
        Cell::Number(_) => 1,
        Cell::Date(_) => 2,
        Cell::Text(_) => 3,
        Cell::Checkbox(_) => 4,
        Cell::Select(_) => 5,
        Cell::Files(_) => 6,
        Cell::Links(_) => 7,
    }
}

fn compare(a: &Cell, b: &Cell, positions: &HashMap<&str, usize>) -> Ordering {
    match (a, b) {
        (Cell::Text(a), Cell::Text(b)) => a.to_lowercase().cmp(&b.to_lowercase()),
        (Cell::Number(a), Cell::Number(b)) => a.total_cmp(b),
        (Cell::Date(a), Cell::Date(b)) => a.cmp(b),
        (Cell::Checkbox(a), Cell::Checkbox(b)) => a.cmp(b),
        (Cell::Select(a), Cell::Select(b)) => {
            positions.get(a.as_str()).cmp(&positions.get(b.as_str()))
        }
        _ => kind_rank(a).cmp(&kind_rank(b)),
    }
}
