use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::Arc;

use crate::database::{Database, Index, Indexed};
use crate::database_query::{Gone, QueryRow, matching};
use crate::distinct::Distinct;
use crate::grouping::Split;
use crate::total::{self, Totalled};
use crate::{Cell, Field, FieldId, FieldTotal, Filter, RowQuery, Sort};

const KEPT: usize = 4;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Key {
    Missing,
    Number(f64),
    Date([u8; 16]),
    Text(String),
    Checkbox(bool),
    Position(usize),
    Id(String, u64),
}

#[derive(Default)]
pub(crate) struct Keys {
    keys: Vec<Key>,
    descending: Vec<bool>,
}

#[derive(Clone)]
pub(crate) enum Order {
    Stored(usize),
    Found(Arc<[usize]>),
}

pub(crate) struct Remembered<T>(Vec<(Asked, u64, T)>);

#[derive(PartialEq)]
pub(crate) struct Asked {
    filters: Vec<Filter>,
    sorts: Vec<Sort>,
    search: Option<String>,
    totals: Vec<FieldTotal>,
    grouped: Option<FieldId>,
    split: Split,
    fields: Vec<Field>,
    gone: Gone,
}

#[cfg(test)]
thread_local! {
    pub(crate) static KEYED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub(crate) fn positions<'a>(database: &'a Database, column: &FieldId) -> HashMap<&'a str, usize> {
    let options = database.field(column).map(|field| field.options.as_slice());
    options
        .unwrap_or_default()
        .iter()
        .enumerate()
        .map(|(at, option)| (option.id.as_str(), at))
        .collect()
}

impl Key {
    pub(crate) fn of(cell: Option<&Cell>, positions: &HashMap<&str, usize>) -> Self {
        match cell {
            Some(Cell::Number(number)) => Self::Number(*number),
            Some(Cell::Date(date)) => {
                let mut written = [0; 16];
                let end = date.len().min(written.len());
                written[..end].copy_from_slice(&date.as_bytes()[..end]);
                Self::Date(written)
            }
            Some(Cell::Text(text)) => Self::Text(text.to_lowercase()),
            Some(Cell::Checkbox(ticked)) => Self::Checkbox(*ticked),
            Some(Cell::Select(option)) => positions
                .get(option.as_str())
                .map_or(Self::Missing, |at| Self::Position(*at)),
            Some(Cell::Id(id)) => id
                .number
                .map_or(Self::Missing, |number| Self::Id(id.prefix.clone(), number)),
            Some(Cell::Options(held)) => {
                let places = held
                    .iter()
                    .filter_map(|option| positions.get(option.as_str()));
                places.min().map_or(Self::Missing, |at| Self::Position(*at))
            }
            _ => Self::Missing,
        }
    }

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

    pub(crate) fn compare(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Number(a), Self::Number(b)) => a.total_cmp(b),
            (Self::Date(a), Self::Date(b)) => a.cmp(b),
            (Self::Text(a), Self::Text(b)) => a.cmp(b),
            (Self::Checkbox(a), Self::Checkbox(b)) => a.cmp(b),
            (Self::Position(a), Self::Position(b)) => a.cmp(b),
            (Self::Id(a, m), Self::Id(b, n)) => (a, m).cmp(&(b, n)),
            _ => self.rank().cmp(&other.rank()),
        }
    }
}

fn compare(a: &[Key], b: &[Key], descending: &[bool]) -> Ordering {
    for (i, reverse) in descending.iter().enumerate() {
        let order = match (&a[i], &b[i]) {
            (Key::Missing, _) | (_, Key::Missing) => a[i].compare(&b[i]),
            (left, right) if *reverse => right.compare(left),
            (left, right) => left.compare(right),
        };
        if order != Ordering::Equal {
            return order;
        }
    }
    Ordering::Equal
}

impl Keys {
    pub(crate) fn new<'a>(sorts: impl Iterator<Item = &'a Sort>) -> Self {
        Self {
            keys: Vec::new(),
            descending: sorts.map(|sort| sort.descending).collect(),
        }
    }

    pub(crate) fn push(&mut self, key: Key) {
        #[cfg(test)]
        KEYED.set(KEYED.get() + 1);
        self.keys.push(key);
    }

    fn of(&self, row: usize) -> &[Key] {
        let width = self.descending.len();
        &self.keys[row * width..(row + 1) * width]
    }

    pub(crate) fn compare(&self, row: usize, others: &Self, other: usize) -> Ordering {
        compare(self.of(row), others.of(other), &self.descending)
    }

    pub(crate) fn order(&self) -> Option<Vec<usize>> {
        let rows = self.keys.len().checked_div(self.descending.len())?;
        let mut order: Vec<usize> = (0..rows).collect();
        order.sort_by(|a, b| self.compare(*a, self, *b));
        Some(order)
    }

    pub(crate) fn sort(&mut self) -> Option<Vec<usize>> {
        let order = self.order()?;
        let width = self.descending.len();
        let mut keys = std::mem::take(&mut self.keys);
        for at in &order {
            let row = &mut keys[at * width..(at + 1) * width];
            let row = row.iter_mut();
            self.keys
                .extend(row.map(|key| std::mem::replace(key, Key::Missing)));
        }
        Some(order)
    }
}

impl Order {
    pub(crate) fn len(&self) -> usize {
        match self {
            Self::Stored(count) => *count,
            Self::Found(rows) => rows.len(),
        }
    }

    pub(crate) fn window(&self, start: usize, limit: usize) -> impl Iterator<Item = usize> {
        let end = self.len().min(start.saturating_add(limit));
        (start.min(end)..end).map(|at| match self {
            Self::Stored(_) => at,
            Self::Found(rows) => rows[at],
        })
    }
}

impl<T> Default for Remembered<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<T: Clone> Remembered<T> {
    fn recall(&mut self, asked: Asked, version: u64, read: impl FnOnce(&Asked) -> T) -> T {
        let known = self.0.iter().position(|(known, ..)| *known == asked);
        let known = known.map(|at| self.0.remove(at));
        let found = match known.filter(|(_, read, _)| *read == version) {
            Some((.., found)) => found,
            None => read(&asked),
        };
        self.0.insert(0, (asked, version, found.clone()));
        self.0.truncate(KEPT);
        found
    }
}

impl Remembered<Vec<Totalled>> {
    pub(crate) fn memory(&self) -> usize {
        let held = |(asked, _, totals): &(Asked, u64, Vec<Totalled>)| {
            let totals = totals.iter().flatten();
            asked.split.memory() + totals.map(total::memory).sum::<usize>()
        };
        self.0.iter().map(held).sum()
    }
}

impl Remembered<Arc<[usize]>> {
    pub(crate) fn memory(&self) -> usize {
        let rows: usize = self.0.iter().map(|(.., rows)| rows.len()).sum();
        rows * size_of::<usize>()
    }
}

impl Asked {
    fn new(database: &Database, query: &RowQuery, gone: Gone) -> Self {
        let mut asked = Self {
            filters: query.asked().cloned().collect(),
            sorts: match query.limit {
                0 => Vec::new(),
                _ => query.sorts.clone(),
            },
            search: query.search.clone().filter(|text| !text.is_empty()),
            totals: Vec::new(),
            grouped: None,
            split: Split::default(),
            fields: Vec::new(),
            gone,
        };
        asked.fields = asked.read(database, &[]);
        asked
    }

    fn read(&self, database: &Database, more: &[FieldId]) -> Vec<Field> {
        let filters = self.filters.iter().map(|filter| &filter.field);
        let sorts = self.sorts.iter().map(|sort| &sort.field);
        let read: Vec<&FieldId> = filters.chain(sorts).chain(more).collect();
        let fields = database.fields.iter();
        let read = fields.filter(|field| self.search.is_some() || read.contains(&&field.id));
        read.cloned().collect()
    }
}

impl Index {
    pub(crate) fn version<'a>(&self, read: impl Iterator<Item = &'a FieldId>) -> u64 {
        let changed = read.filter_map(|field| self.changed.get(field.as_str()));
        changed.copied().fold(self.placed, u64::max)
    }

    fn version_for(&self, asked: &Asked) -> u64 {
        match asked.search {
            Some(_) => self.stamp,
            None => self.version(asked.fields.iter().map(|field| &field.id)),
        }
    }

    pub(crate) fn drop_outdated(&mut self) {
        let mut totals = std::mem::take(&mut self.totals);
        totals
            .0
            .retain(|(asked, read, _)| self.version_for(asked) == *read);
        self.totals = totals;
    }

    pub(crate) fn order(&mut self, database: &Database, query: &RowQuery, gone: Gone) -> Order {
        let asked = Asked::new(database, query, gone);
        if asked.filters.is_empty() && asked.sorts.is_empty() && asked.search.is_none() {
            return Order::Stored(self.rows.len());
        }
        let version = self.version_for(&asked);
        Order::Found(self.orders.recall(asked, version, |asked| {
            let found = matching(database, query, &asked.gone, self.rows.iter());
            found.into_iter().map(|(at, _)| at).collect()
        }))
    }

    pub(crate) fn distinct(&mut self, field: &FieldId, order: &Order) -> Arc<Distinct> {
        let mut known = self.distinct.iter();
        let known = known.position(|(known, _)| known == field.as_str());
        if let Some((_, Some(known))) = known.map(|at| &self.distinct[at]) {
            return known.clone();
        }
        let all = Order::Stored(self.rows.len());
        let few = order.len() * 2 < all.len();
        let read = if few || known.is_some() { order } else { &all };
        let mut made = Distinct::blank(all.len());
        for at in read.window(0, usize::MAX) {
            made.set(at, self.rows[at].value(field).as_deref());
        }
        let made = Arc::new(made);
        let totals = &mut self.totals.0;
        totals.retain(|(asked, ..)| asked.grouped.as_ref() != Some(field));
        if read.len() == all.len() {
            known.map(|at| self.distinct.remove(at));
            let kept = made.lasts().then(|| made.clone());
            self.distinct.insert(0, (field.to_string(), kept));
            self.distinct.truncate(KEPT);
        }
        made
    }

    pub(crate) fn totals(
        &mut self,
        database: &Database,
        query: &RowQuery,
        gone: Gone,
        (grouped, split): (Option<(&FieldId, &Distinct)>, Split),
    ) -> Vec<Totalled> {
        if query.totals.is_empty() {
            return Vec::new();
        }
        let order = self.order(database, query, gone.clone());
        let mut asked = Asked::new(database, query, gone);
        let mut read = total::fields(&query.totals);
        read.extend(grouped.map(|(field, _)| field.clone()));
        asked.fields = asked.read(database, &read);
        asked.totals.clone_from(&query.totals);
        asked.grouped = grouped.map(|(field, _)| field.clone());
        asked.split = split;
        let version = self.version_for(&asked);
        let read = |asked: &Asked| {
            let rows = order.window(0, usize::MAX);
            let rows = rows.map(|at| (grouped.map_or(0, |(_, cells)| cells.at(at)), at));
            let members = asked.split.members(rows).into_iter().map(|rows| {
                let rows: Vec<&Indexed> = rows.into_iter().map(|at| &self.rows[at]).collect();
                total::compute(&rows, &database.fields, &query.totals)
            });
            members.collect()
        };
        match grouped.is_none_or(|(_, cells)| cells.lasts()) {
            true => self.totals.recall(asked, version, read),
            false => read(&asked),
        }
    }
}

pub(crate) fn arranged<T>(rows: Vec<T>, order: &[usize]) -> Vec<T> {
    let mut rows: Vec<_> = rows.into_iter().map(Some).collect();
    order.iter().filter_map(|&at| rows[at].take()).collect()
}
