use std::collections::HashMap;

use crate::chart_axis::Stride;
use crate::database::Row;
use crate::distinct::Values;
use crate::row_order::{Key, arranged};
use crate::{Cell, Error, Field, FieldId, FieldKind, LinkedRow, RowId, RowQuery, values};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group<R = Row> {
    pub value: Cell,
    pub linked: Option<LinkedRow>,
    pub count: usize,
    pub again: usize,
    pub spread: usize,
    pub rows: Vec<R>,
    pub totals: Vec<(FieldId, crate::Value)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Groups<R = Row> {
    pub groups: Vec<Group<R>>,
    pub uses: Vec<crate::Used>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubGrouping {
    pub field: FieldId,
    pub folded: Vec<Cell>,
    pub hidden: Vec<Cell>,
    pub most: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubGroups<R = Row> {
    pub groups: Vec<Group<R>>,
    pub subs: Vec<SubGroup<R>>,
    pub left: usize,
    pub uses: Vec<crate::Used>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubGroup<R = Row> {
    pub group: Group<R>,
    pub cells: Vec<SubCell<R>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubCell<R = Row> {
    pub at: usize,
    pub count: usize,
    pub rows: Vec<R>,
}

impl<R> Group<R> {
    fn new(value: Cell) -> Self {
        Self {
            value,
            linked: None,
            count: 0,
            again: 0,
            spread: 0,
            rows: Vec::new(),
            totals: Vec::new(),
        }
    }
}

pub(crate) type Positions<'a> = &'a HashMap<RowId, usize>;

pub(crate) struct Places<'a> {
    kind: FieldKind,
    absent: Option<&'static Cell>,
    stride: Stride,
    linked: Vec<Positions<'a>>,
    values: Vec<Cell>,
    known: HashMap<String, usize>,
    empty: bool,
}

pub(crate) fn groupable(field: &Field) -> Result<(), Error> {
    match field.kind.value_kind() {
        FieldKind::Checkbox
        | FieldKind::Select
        | FieldKind::Formula
        | FieldKind::Text
        | FieldKind::Number
        | FieldKind::Date
        | FieldKind::Link => Ok(()),
        _ => Err(Error::WrongKind),
    }
}

impl<'a> Places<'a> {
    pub(crate) fn new(
        field: &Field,
        stride: Stride,
        linked: Vec<Positions<'a>>,
        empty: Option<bool>,
        absent: Option<&'static Cell>,
    ) -> Result<Self, Error> {
        let values = match field.kind.value_kind() {
            FieldKind::Checkbox => vec![Cell::Empty, Cell::Checkbox(false), Cell::Checkbox(true)],
            FieldKind::Select => {
                let options = field.options.iter();
                let options = options.map(|option| Cell::Select(option.id.clone()));
                std::iter::once(Cell::Empty).chain(options).collect()
            }
            _ => {
                groupable(field)?;
                vec![Cell::Empty]
            }
        };
        let options = field.options.iter().map(|option| option.id.to_string());
        Ok(Self {
            kind: field.kind.value_kind(),
            absent,
            stride,
            values,
            known: options.zip(1..).collect(),
            empty: empty.unwrap_or(field.kind != FieldKind::Link),
            linked,
        })
    }

    fn place_empty(&mut self) {
        if self.empty && self.kind == FieldKind::Link {
            for row in self.linked.clone().into_iter().flat_map(HashMap::keys) {
                self.place(row.as_str(), || Cell::Links(vec![row.clone()]));
            }
        }
    }

    fn hold(&mut self, cell: Option<&Cell>) -> Vec<usize> {
        let mut held = Vec::new();
        match self.kind {
            FieldKind::Checkbox => {
                if let Some(Cell::Checkbox(checked)) = cell.or(self.absent) {
                    held.push(1 + usize::from(*checked));
                }
            }
            FieldKind::Select => {
                let ids = cell.map_or_else(Vec::new, values::ids);
                held.extend(ids.iter().filter_map(|id| self.known.get(*id)));
            }
            FieldKind::Link => {
                let Some(Cell::Links(rows)) = cell else {
                    return vec![0];
                };
                for row in rows {
                    if self.linked.iter().any(|rows| rows.contains_key(row)) {
                        let value = || Cell::Links(vec![row.clone()]);
                        held.push(self.place(row.as_str(), value));
                    }
                }
            }
            kind => {
                if let Some(value) = member(kind, cell, self.stride) {
                    held.push(self.place(&format!("{value:?}"), || value));
                }
            }
        }
        if held.is_empty() {
            held.push(0);
        }
        held
    }

    fn place(&mut self, key: &str, value: impl FnOnce() -> Cell) -> usize {
        if let Some(&at) = self.known.get(key) {
            return at;
        }
        self.values.push(value());
        self.known.insert(key.into(), self.values.len() - 1);
        self.values.len() - 1
    }

    fn order(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.values.len()).collect();
        match self.kind {
            FieldKind::Checkbox | FieldKind::Select => {}
            FieldKind::Link => order.sort_by_key(|&at| self.position(at)),
            _ => {
                let key = |value: &Cell| Key::of(Some(value), &HashMap::new());
                let keys = self.values.iter();
                let keys: Vec<_> = keys
                    .map(|value| (*value != Cell::Empty).then(|| key(value)))
                    .collect();
                order.sort_by(|&a, &b| match (&keys[a], &keys[b]) {
                    (Some(a), Some(b)) => a.compare(b),
                    (a, b) => a.is_some().cmp(&b.is_some()),
                });
            }
        }
        order
    }

    fn position(&self, at: usize) -> Option<(usize, usize)> {
        let Cell::Links(rows) = &self.values[at] else {
            return None;
        };
        let mut tables = self.linked.iter().enumerate();
        tables.find_map(|(table, known)| Some((table, *known.get(rows.first()?)?)))
    }
}

fn member(kind: FieldKind, cell: Option<&Cell>, stride: Stride) -> Option<Cell> {
    match (kind, cell) {
        (FieldKind::Text, Some(Cell::Text(text))) if !text.is_empty() => {
            Some(Cell::Text(text.clone()))
        }
        (FieldKind::Number, Some(Cell::Number(number))) => Some(Cell::Number(*number + 0.0)),
        (FieldKind::Date, Some(Cell::Date(date))) => Some(Cell::Date(stride.start(date))),
        (FieldKind::Formula, cell) => cell.cloned(),
        _ => None,
    }
}

#[derive(Clone, Default, PartialEq)]
pub(crate) struct Split {
    held: Vec<Vec<usize>>,
    order: Vec<usize>,
}

impl Split {
    pub(crate) fn whole() -> Self {
        Self {
            held: vec![vec![0]],
            order: vec![0],
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.order.len()
    }

    pub(crate) fn memory(&self) -> usize {
        let held = self.held.iter().map(|held| held.len() + 3).sum::<usize>();
        (held + self.order.len()) * size_of::<usize>()
    }

    pub(crate) fn members<T: Copy>(&self, rows: impl Iterator<Item = (usize, T)>) -> Vec<Vec<T>> {
        let groups = self.order.iter().max().map_or(0, |last| last + 1);
        let mut found = vec![Vec::new(); groups];
        for (value, row) in rows {
            for &at in &self.held[value] {
                found[at].push(row);
            }
        }
        arranged(found, &self.order)
    }
}

pub(crate) fn filled<T, R>(groups: Vec<Group<T>>, rows: Vec<R>) -> Vec<Group<R>> {
    let mut rows = rows.into_iter();
    let groups = groups.into_iter().map(|group| Group {
        rows: rows.by_ref().take(group.rows.len()).collect(),
        ..emptied(group)
    });
    groups.collect()
}

pub(crate) fn picks<T: Copy>(groups: &[Group<T>]) -> Vec<T> {
    let rows = groups.iter().flat_map(|group| &group.rows);
    rows.copied().collect()
}

struct Tallies<'a, 'c, T> {
    places: Places<'a>,
    values: Values<'c>,
    held: Vec<Vec<usize>>,
    groups: Vec<Group<T>>,
}

impl<'a, 'c, T> Tallies<'a, 'c, T> {
    fn new(places: Places<'a>, values: Values<'c>) -> Self {
        Self {
            groups: places.values.iter().cloned().map(Group::new).collect(),
            held: vec![Vec::new(); values.len()],
            values,
            places,
        }
    }

    fn add(&mut self, value: usize) {
        if self.held[value].is_empty() {
            self.held[value] = self.places.hold(self.values[value]);
            self.begin_groups();
        }
        let held = &self.held[value];
        for (nth, &at) in held.iter().enumerate() {
            let group = &mut self.groups[at];
            group.count += 1;
            group.spread += usize::from(nth == 0 && held.len() > 1);
            group.again += usize::from(nth > 0);
        }
    }

    fn begin_groups(&mut self) {
        let new = self.places.values.iter().skip(self.groups.len());
        self.groups.extend(new.cloned().map(Group::new));
    }

    fn finish(&mut self) -> Vec<usize> {
        self.places.place_empty();
        self.begin_groups();
        let mut order = self.places.order();
        order.retain(|&at| {
            let group = &self.groups[at];
            group.count > 0 || self.places.empty && group.value != Cell::Empty
        });
        order
    }
}

pub(crate) fn groups<T: Copy>(
    places: Places,
    query: &RowQuery,
    values: Values,
    rows: impl Iterator<Item = (usize, T)>,
) -> (Vec<Group<T>>, Split) {
    let mut tallies = Tallies::new(places, values);
    for (value, row) in rows {
        tallies.add(value);
        for &at in &tallies.held[value] {
            let group = &mut tallies.groups[at];
            if group.count > query.start && group.rows.len() < query.limit {
                group.rows.push(row);
            }
        }
    }
    let order = tallies.finish();
    let groups = arranged(tallies.groups, &order);
    let held = tallies.held;
    (groups, Split { held, order })
}

pub(crate) fn sub_groups<T: Copy>(
    (groups, subs): (Places, Places),
    limit: usize,
    asked: &SubGrouping,
    [values, sub_values]: [Values; 2],
    rows: impl Iterator<Item = ([usize; 2], T)>,
) -> SubGroups<T> {
    let mut groups = Tallies::<T>::new(groups, values);
    let mut subs = Tallies::<T>::new(subs, sub_values);
    let mut cells: Vec<Vec<(usize, Vec<T>)>> = Vec::new();
    for ([group, sub], row) in rows {
        groups.add(group);
        subs.add(sub);
        cells.resize_with(subs.groups.len(), Vec::new);
        for &sub in &subs.held[sub] {
            for &group in &groups.held[group] {
                let cells = &mut cells[sub];
                if cells.len() <= group {
                    cells.resize_with(group + 1, || (0, Vec::new()));
                }
                let (count, rows) = &mut cells[group];
                *count += 1;
                if rows.len() < limit {
                    rows.push(row);
                }
            }
        }
    }
    let across = groups.finish();
    let mut down = subs.finish();
    cells.resize_with(subs.groups.len(), Vec::new);
    if down
        .first()
        .is_some_and(|&at| subs.groups[at].value == Cell::Empty)
    {
        down.rotate_left(1);
    }
    let left = down.len().saturating_sub(asked.most);
    down.truncate(asked.most);
    let groups = arranged(groups.groups, &across);
    let hidden = groups
        .iter()
        .map(|group| asked.hidden.contains(&group.value));
    let hidden: Vec<bool> = hidden.collect();
    let mut cells = arranged(cells, &down).into_iter();
    let subs = arranged(subs.groups, &down).into_iter();
    let subs = subs.map(|sub| {
        let folded = asked.folded.contains(&sub.value);
        let mut held = cells.next().unwrap_or_default();
        let cells = across.iter().enumerate().filter_map(|(at, &from)| {
            let (count, mut rows) = std::mem::take(held.get_mut(from)?);
            if folded || hidden[at] {
                rows.clear();
            }
            (count > 0).then_some(SubCell { at, count, rows })
        });
        SubGroup {
            cells: cells.collect(),
            group: sub,
        }
    });
    let subs = subs.collect();
    SubGroups {
        groups,
        subs,
        left,
        uses: Vec::new(),
    }
}

fn emptied<T, R>(group: Group<T>) -> Group<R> {
    Group {
        value: group.value,
        linked: group.linked,
        count: group.count,
        again: group.again,
        spread: group.spread,
        rows: Vec::new(),
        totals: group.totals,
    }
}

impl<T: Copy> SubGroups<T> {
    pub(crate) fn picks(&self) -> Vec<T> {
        let cells = self.subs.iter().flat_map(|sub| &sub.cells);
        cells.flat_map(|cell| &cell.rows).copied().collect()
    }

    pub(crate) fn filled<R>(self, rows: Vec<R>, uses: Vec<crate::Used>) -> SubGroups<R> {
        let mut rows = rows.into_iter();
        let mut cell = |cell: SubCell<T>| SubCell {
            at: cell.at,
            count: cell.count,
            rows: rows.by_ref().take(cell.rows.len()).collect(),
        };
        let subs = self.subs.into_iter().map(|sub| SubGroup {
            group: emptied(sub.group),
            cells: sub.cells.into_iter().map(&mut cell).collect(),
        });
        SubGroups {
            subs: subs.collect(),
            groups: self.groups.into_iter().map(emptied).collect(),
            left: self.left,
            uses,
        }
    }
}

impl<R> SubGroups<R> {
    pub(crate) fn named(&mut self) -> impl Iterator<Item = &mut Group<R>> {
        let subs = self.subs.iter_mut().map(|sub| &mut sub.group);
        self.groups.iter_mut().chain(subs)
    }
}
