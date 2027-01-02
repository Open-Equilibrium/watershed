use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::database::{self, Database, Index, Indexed, Row, valid_date};
use crate::moving_date::{self, MovingDate, Today};
use crate::row_order::{Key, Keys, Order, arranged, positions};
use crate::shown_id;
use crate::{Cell, Error, Field, FieldId, FieldKind, RowId, Tab, TabSetup, values};

pub const MAX_FILTER_TEXT: usize = 1_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowQuery {
    pub sorts: Vec<Sort>,
    pub filters: Vec<Filter>,
    pub unit: GroupUnit,
    pub within: Vec<Filter>,
    pub start: usize,
    pub limit: usize,
    pub search: Option<String>,
    pub totals: Vec<crate::FieldTotal>,
    pub empty_groups: Option<bool>,
}

impl RowQuery {
    pub(crate) fn with_limit(limit: usize) -> Self {
        Self {
            sorts: Vec::new(),
            filters: Vec::new(),
            unit: GroupUnit::default(),
            within: Vec::new(),
            start: 0,
            limit,
            search: None,
            totals: Vec::new(),
            empty_groups: None,
        }
    }

    pub(crate) fn conditions(&self) -> impl Iterator<Item = (&Filter, bool)> {
        self.filters
            .iter()
            .map(|filter| (filter, false))
            .chain(self.within.iter().map(|filter| (filter, true)))
    }

    pub(crate) fn asked(&self) -> impl Iterator<Item = &Filter> {
        self.filters.iter().chain(&self.within)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum GroupUnit {
    Day,
    Week,
    #[default]
    Month,
}

pub(crate) fn civil(date: &str) -> (i64, i64, i64) {
    let mut parts = crate::zone::written(date)
        .split('-')
        .map(|part| part.parse::<i64>().unwrap_or(0));
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}

pub(crate) fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let of_era_days = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    era * 146_097 + of_era_days - 719_468
}

pub(crate) fn civil_from_days(days: i64) -> (i64, i64, i64) {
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
    Moving(MovingDate),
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

    pub(crate) fn named(&self) -> Option<&Cell> {
        match self {
            Self::Is(cell) | Self::IsNot(cell) => Some(cell),
            other => other.values(),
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
pub struct Rows {
    pub count: usize,
    pub rows: Vec<Row>,
    pub totals: Vec<(FieldId, crate::Value)>,
    pub uses: Vec<crate::Used>,
}

impl Index {
    pub(crate) fn shown(&self, database: &Database, rows: &[usize]) -> Vec<Row> {
        let live: Vec<&FieldId> = database.fields.iter().map(|field| &field.id).collect();
        let rows = rows.iter().map(|&at| shown(&live, &self.rows[at]));
        rows.collect()
    }
}

pub(crate) fn rows(index: &Index, database: &Database, query: &RowQuery, order: &Order) -> Rows {
    let window: Vec<usize> = order.window(query.start, query.limit).collect();
    Rows {
        count: order.len(),
        rows: index.shown(database, &window),
        totals: Vec::new(),
        uses: Vec::new(),
    }
}

pub(crate) fn columns(
    index: &Index,
    database: &Database,
    query: &RowQuery,
    gone: &Gone,
    read: &[FieldId],
) -> Vec<Row> {
    let read: Vec<&FieldId> = read.iter().collect();
    matching(database, query, gone, index.rows.iter())
        .into_iter()
        .map(|(_, row)| shown(&read, row))
        .collect()
}

#[derive(Clone, Default, PartialEq)]
pub(crate) struct Gone(Vec<(FieldId, Arc<HashSet<RowId>>)>);

impl Gone {
    pub(crate) fn none(&self) -> bool {
        self.0.iter().all(|(_, gone)| gone.is_empty())
    }

    pub(crate) fn knows(&self, field: &FieldId) -> bool {
        self.0.iter().any(|(known, _)| known == field)
    }

    pub(crate) fn add(&mut self, field: FieldId, gone: Arc<HashSet<RowId>>) {
        self.0.push((field, gone));
    }

    pub(crate) fn of(&self, database: &Database, filter: &Filter) -> Option<&HashSet<RowId>> {
        let (_, gone) = self.0.iter().find(|(field, _)| *field == filter.field)?;
        (asks_for_links(database, filter) && !gone.is_empty()).then_some(gone)
    }
}

pub(crate) fn fulfils(
    row: &impl QueryRow,
    field: &Field,
    wanted: &Match,
    gone: Option<&HashSet<RowId>>,
    within: bool,
) -> bool {
    if let Some(value) = row.computed(&field.id) {
        if within {
            match wanted {
                Match::Empty | Match::Is(Cell::Empty) => return value_cell(value).is_none(),
                Match::Is(cell) => return value_cell(value).as_ref() == Some(cell),
                _ => {}
            }
        }
        if matches!(value, crate::Value::Error(_)) {
            return false;
        }
    }
    let cell = row.value(&field.id);
    if let (Some(gone), Some(Cell::Links(linked))) = (gone, cell.as_deref())
        && linked.iter().any(|row| gone.contains(row))
    {
        let live = linked.iter().filter(|row| !gone.contains(*row));
        let live = Cell::Links(live.cloned().collect());
        return matches(Some(&live).filter(|live| values::count(live) > 0), wanted);
    }
    matches(cell.as_deref().or(field.absent()), wanted)
}

impl Field {
    pub(crate) fn absent(&self) -> Option<&'static Cell> {
        (self.kind == FieldKind::Checkbox).then_some(&Cell::Checkbox(false))
    }
}

pub(crate) trait QueryRow {
    const COMPUTED: bool;
    fn stored(&self, field: &FieldId) -> Option<&Cell>;
    fn computed(&self, field: &FieldId) -> Option<&crate::Value>;

    fn linked(&self, _: &FieldId) -> &[crate::LinkedRow] {
        &[]
    }

    fn value(&self, field: &FieldId) -> Option<Cow<'_, Cell>> {
        match self.computed(field) {
            Some(value) => value_cell(value).map(Cow::Owned),
            None => self.stored(field).map(Cow::Borrowed),
        }
    }

    fn number(&self, field: &FieldId) -> Option<f64> {
        database::number(self.stored(field), self.computed(field))
    }
}

impl<R: QueryRow> QueryRow for &R {
    const COMPUTED: bool = R::COMPUTED;

    fn linked(&self, field: &FieldId) -> &[crate::LinkedRow] {
        (**self).linked(field)
    }

    fn stored(&self, field: &FieldId) -> Option<&Cell> {
        (**self).stored(field)
    }

    fn computed(&self, field: &FieldId) -> Option<&crate::Value> {
        (**self).computed(field)
    }
}

impl QueryRow for Indexed {
    const COMPUTED: bool = false;

    fn stored(&self, field: &FieldId) -> Option<&Cell> {
        self.cells.get(field.as_str())
    }

    fn computed(&self, _: &FieldId) -> Option<&crate::Value> {
        None
    }
}

impl QueryRow for Row {
    const COMPUTED: bool = true;

    fn linked(&self, field: &FieldId) -> &[crate::LinkedRow] {
        self.links
            .iter()
            .find(|(id, _)| id == field)
            .map_or(&[], |(_, linked)| linked)
    }

    fn stored(&self, field: &FieldId) -> Option<&Cell> {
        self.cell(field)
    }

    fn computed(&self, field: &FieldId) -> Option<&crate::Value> {
        self.computed(field)
    }
}

pub(crate) fn taken(rows: Vec<Row>, picks: &[usize]) -> Vec<Row> {
    let mut left = vec![0_usize; rows.len()];
    for &at in picks {
        left[at] += 1;
    }
    let mut rows: Vec<_> = rows.into_iter().map(Some).collect();
    let picks = picks.iter().filter_map(|&at| {
        left[at] -= 1;
        match left[at] {
            0 => rows[at].take(),
            _ => rows[at].clone(),
        }
    });
    picks.collect()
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
            if let Some(brought) = field.brought_id(typed) {
                *value = Cell::Text(brought);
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

pub(crate) fn checked(
    database: &Database,
    query: &RowQuery,
    today: Today,
) -> Result<RowQuery, Error> {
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
    spell(database, &mut query, today);
    Ok(query)
}

fn spell(database: &Database, query: &mut RowQuery, today: Today) {
    for within in &mut query.within {
        let _ = numbered(database, std::slice::from_mut(within));
    }
    for filter in query.filters.iter_mut().chain(&mut query.within) {
        whole_id(database, filter);
    }
    moving_date::settle(query.filters.iter_mut().chain(&mut query.within), today);
}

pub(crate) fn in_force(database: &Database, filter: &Filter) -> Option<Filter> {
    let mut filter = trimmed(database, filter);
    numbered(database, std::slice::from_mut(&mut filter)).ok()?;
    whole_id(database, &mut filter);
    let gone = matches!(
        check_filter(database, &filter),
        Err(Error::WrongKind | Error::NotFound)
    );
    (!gone).then_some(filter)
}

pub(crate) fn check_new(
    database: &Database,
    filters: &[Filter],
    known: &[Filter],
) -> Result<(), Error> {
    if filters.len() > crate::MAX_FIELDS {
        return Err(Error::TooMany);
    }
    let mut new = filters.iter().filter(|filter| !known.contains(filter));
    new.try_for_each(|filter| check_filter(database, filter))
}

pub(crate) fn usable(database: &Database, query: RowQuery, today: Today) -> RowQuery {
    let mut kept = query;
    kept.sorts
        .retain(|sort| check_sort(database, sort) != Err(Error::WrongKind));
    let filters = kept.filters.iter();
    kept.filters = filters
        .filter_map(|filter| in_force(database, filter))
        .collect();
    spell(database, &mut kept, today);
    kept
}

pub(crate) fn names(id: &shown_id::NumberedId, numbers: &HashSet<u64>, search: &str) -> bool {
    match numbers.is_empty() || id.brought {
        true => id.to_string().to_lowercase().contains(search),
        false => id.number.is_some_and(|number| numbers.contains(&number)),
    }
}

pub(crate) fn matching<R: QueryRow>(
    database: &Database,
    query: &RowQuery,
    gone: &Gone,
    rows: impl Iterator<Item = R>,
) -> Vec<(usize, R)> {
    let applies = |id: &FieldId| {
        database
            .field(id)
            .ok()
            .filter(|field| (field.kind == FieldKind::Formula) == R::COMPUTED)
    };
    let filters: Vec<_> = query
        .conditions()
        .filter_map(|(filter, within)| {
            Some((
                applies(&filter.field)?,
                &filter.matches,
                gone.of(database, filter),
                within,
            ))
        })
        .collect();
    let sorts: Vec<_> = query
        .sorts
        .iter()
        .filter(|sort| R::COMPUTED || (query.limit > 0 && applies(&sort.field).is_some()))
        .collect();
    let mut rows: Vec<_> = rows
        .enumerate()
        .filter(|(_, row)| {
            filters
                .iter()
                .all(|(field, wanted, gone, within)| fulfils(row, field, wanted, *gone, *within))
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
        rows.retain(|(_, row)| {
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
    let places: Vec<_> = sorts
        .iter()
        .map(|sort| {
            (
                &sort.field,
                database.field(&sort.field).ok().and_then(Field::absent),
                positions(database, &sort.field),
            )
        })
        .collect();
    let mut keys = Keys::new(sorts.iter().copied());
    for (_, row) in &rows {
        for (field, absent, positions) in &places {
            keys.push(Key::of(row.value(field).as_deref().or(*absent), positions));
        }
    }
    match keys.order() {
        Some(order) => arranged(rows, &order),
        None => rows,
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
    match (field.kind.value_kind(), &filter.matches) {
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
            FieldKind::Formula | FieldKind::Number | FieldKind::Id,
            Match::Is(Cell::Number(number))
            | Match::IsNot(Cell::Number(number))
            | Match::Above(Cell::Number(number))
            | Match::Below(Cell::Number(number)),
        ) if number.is_finite() => Ok(()),
        (
            FieldKind::Formula | FieldKind::Text,
            Match::Contains(text) | Match::Is(Cell::Text(text)) | Match::IsNot(Cell::Text(text)),
        )
        | (FieldKind::Id, Match::Contains(text)) => {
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
        (FieldKind::Id, Match::Is(Cell::Text(text)) | Match::IsNot(Cell::Text(text)))
            if field.brought_id(text).is_some() =>
        {
            Ok(())
        }
        (
            FieldKind::Id,
            Match::Is(Cell::Text(text))
            | Match::IsNot(Cell::Text(text))
            | Match::Above(Cell::Text(text))
            | Match::Below(Cell::Text(text)),
        ) if field.prefix.is_empty() && !long(text) => Ok(()),
        (FieldKind::Date, Match::Moving(_)) => Ok(()),
        (FieldKind::Date, Match::Between(from, to)) if valid_date(from) && valid_date(to) => Ok(()),
        (
            FieldKind::Checkbox | FieldKind::Formula,
            Match::Is(Cell::Checkbox(_)) | Match::IsNot(Cell::Checkbox(_)),
        ) => Ok(()),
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

pub(crate) fn shown(live: &[&FieldId], row: &Indexed) -> Row {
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
        outside: row.outside,
        marks: live
            .iter()
            .filter_map(|field| Some(((*field).clone(), row.marks.get(field.as_str())?.clone())))
            .collect(),
        page: row.written,
        authors: [None; 2],
        kept_page: row.kept.as_ref().and_then(|kept| kept.page.clone()),
        comments: 0,
    }
}

pub(crate) fn is_formula(database: &Database, field: &FieldId) -> bool {
    database
        .fields
        .iter()
        .any(|known| known.id == *field && known.kind == FieldKind::Formula)
}

pub(crate) fn computes(database: &Database, query: &RowQuery, grouped: &[&Field]) -> bool {
    let mut grouped = grouped.iter();
    grouped.any(|field| field.kind == FieldKind::Formula) || by_formula(database, query)
}

pub(crate) fn asks_for_links(database: &Database, filter: &Filter) -> bool {
    filter.matches != Match::ThisRow
        && database
            .field(&filter.field)
            .is_ok_and(|field| field.kind == FieldKind::Link)
}

pub(crate) fn asked_links<'a>(
    database: &'a Database,
    filters: impl IntoIterator<Item = &'a Filter>,
) -> impl Iterator<Item = &'a Field> {
    filters
        .into_iter()
        .filter(|filter| asks_for_links(database, filter))
        .filter_map(|filter| database.field(&filter.field).ok())
}

pub(crate) fn on_this_row(query: &RowQuery) -> bool {
    query.asked().any(|filter| filter.matches == Match::ThisRow)
}

pub(crate) fn compared(query: &RowQuery) -> impl Iterator<Item = &FieldId> {
    query
        .sorts
        .iter()
        .map(|sort| &sort.field)
        .chain(query.asked().map(|filter| &filter.field))
}

pub(crate) fn by_formula(database: &Database, query: &RowQuery) -> bool {
    compared(query).any(|field| is_formula(database, field))
}

pub(crate) fn value_cell(value: &crate::Value) -> Option<Cell> {
    match value {
        crate::Value::Number(number) => Some(Cell::Number(crate::formula::round15(*number))),
        crate::Value::Text(text) if !text.is_empty() => Some(Cell::Text(text.clone())),
        crate::Value::Bool(checked) => Some(Cell::Checkbox(*checked)),
        crate::Value::Blank | crate::Value::Text(_) | crate::Value::Error(_) => None,
    }
}

fn given(cell: Option<&Cell>) -> Option<&Cell> {
    cell.filter(|cell| !matches!(cell, Cell::Id(id) if id.number.is_none()))
}

pub(crate) fn matches(cell: Option<&Cell>, matches: &Match) -> bool {
    use crate::zone::written;
    if let Some(Cell::Id(id)) = given(cell) {
        let value = match (matches, id.number) {
            (_, Some(_)) if id.brought => Some(Cell::Text(id.to_string())),
            (Match::Contains(_), _) => Some(Cell::Text(id.to_string())),
            (_, number) => number.map(|number| Cell::Number(number as f64)),
        };
        return self::matches(value.as_ref(), matches);
    }
    match (matches, given(cell)) {
        (Match::ThisRow | Match::Moving(_), _) => false,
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
                (Cell::Number(a), Some(Cell::Number(b))) => a == b,
                (Cell::Date(a), Some(Cell::Date(b))) => written(a) == written(b),
                _ => cell == Some(value),
            };
            equal == matches!(matches, Match::Is(_))
        }
        (Match::Above(Cell::Number(value)), Some(Cell::Number(stored))) => stored > value,
        (Match::Below(Cell::Number(value)), Some(Cell::Number(stored))) => stored < value,
        (Match::Above(Cell::Date(value)), Some(Cell::Date(stored))) => {
            written(stored) > written(value)
        }
        (Match::Below(Cell::Date(value)), Some(Cell::Date(stored))) => {
            written(stored) < written(value)
        }
        (Match::Above(_) | Match::Below(_), _) => false,
        (Match::Empty, cell) => cell.is_none(),
        (Match::NotEmpty, cell) => cell.is_some(),
        (Match::Contains(part), Some(Cell::Text(text))) => {
            text.to_lowercase().contains(&part.to_lowercase())
        }
        (Match::Contains(_), _) => false,
        (Match::Between(from, to), Some(Cell::Date(date))) => {
            written(from.min(to)) <= written(date) && written(date) <= written(from.max(to))
        }
        (Match::Between(..), _) => false,
    }
}

fn holds_any(cell: Option<&Cell>, wanted: &Cell) -> bool {
    let wanted = values::ids(wanted);
    cell.is_some_and(|cell| values::ids(cell).iter().any(|id| wanted.contains(id)))
}
