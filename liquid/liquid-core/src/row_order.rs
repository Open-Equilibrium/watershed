use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::Arc;

use crate::database::{Database, Index, Indexed};
use crate::database_query::{Gone, matching};
use crate::{Cell, Field, FieldId, Filter, RowQuery, Sort};

const KEPT: usize = 4;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Key {
    Missing,
    Number(f64),
    Date(String),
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

#[derive(Default)]
pub(crate) struct Orders {
    stamp: u64,
    kept: Vec<(Asked, Arc<[usize]>)>,
}

#[derive(PartialEq)]
struct Asked {
    filters: Vec<Filter>,
    sorts: Vec<Sort>,
    search: Option<String>,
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
            Some(Cell::Date(date)) => Self::Date(date.clone()),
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

    pub(crate) fn every<'a>(&self, index: &'a Index) -> Vec<&'a Indexed> {
        let rows = self.window(0, usize::MAX);
        rows.map(|at| &index.rows[at]).collect()
    }
}

impl Orders {
    pub(crate) fn memory(&self) -> usize {
        let rows: usize = self.kept.iter().map(|(_, rows)| rows.len()).sum();
        rows * size_of::<usize>()
    }
}

impl Index {
    pub(crate) fn order(&mut self, database: &Database, query: &RowQuery, gone: Gone) -> Order {
        let asked = Asked {
            filters: query.asked().cloned().collect(),
            sorts: match query.limit {
                0 => Vec::new(),
                _ => query.sorts.clone(),
            },
            search: query.search.clone().filter(|text| !text.is_empty()),
            fields: database.fields.clone(),
            gone,
        };
        if asked.filters.is_empty() && asked.sorts.is_empty() && asked.search.is_none() {
            return Order::Stored(self.rows.len());
        }
        if self.orders.stamp != self.stamp {
            self.orders.stamp = self.stamp;
            self.orders.kept.clear();
        }
        let kept = &mut self.orders.kept;
        let known = kept.iter().position(|(known, _)| *known == asked);
        let answer = match known {
            Some(at) => kept.remove(at),
            None => {
                let found = matching(database, query, &asked.gone, self.rows.iter());
                (asked, found.into_iter().map(|(at, _)| at).collect())
            }
        };
        let rows = answer.1.clone();
        kept.insert(0, answer);
        kept.truncate(KEPT);
        Order::Found(rows)
    }
}

pub(crate) fn arranged<T>(rows: Vec<T>, order: &[usize]) -> Vec<T> {
    let mut rows: Vec<_> = rows.into_iter().map(Some).collect();
    order.iter().filter_map(|&at| rows[at].take()).collect()
}
