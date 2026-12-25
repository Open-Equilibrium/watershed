use std::borrow::Cow;
use std::collections::HashMap;

use crate::database::Row;
use crate::database_query::GroupUnit;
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
    unit: GroupUnit,
    linked: Vec<Positions<'a>>,
    values: Vec<Cell>,
    known: HashMap<String, usize>,
    empty: bool,
}

impl<'a> Places<'a> {
    pub(crate) fn new(
        field: &Field,
        unit: GroupUnit,
        linked: Vec<Positions<'a>>,
        empty: Option<bool>,
    ) -> Result<Self, Error> {
        let values = match field.kind {
            FieldKind::Checkbox => vec![Cell::Checkbox(false), Cell::Checkbox(true)],
            FieldKind::Select => {
                let options = field.options.iter();
                let options = options.map(|option| Cell::Select(option.id.clone()));
                std::iter::once(Cell::Empty).chain(options).collect()
            }
            FieldKind::Formula
            | FieldKind::Text
            | FieldKind::Number
            | FieldKind::Date
            | FieldKind::Link => vec![Cell::Empty],
            _ => return Err(Error::WrongKind),
        };
        let options = field.options.iter().map(|option| option.id.to_string());
        Ok(Self {
            kind: field.kind,
            unit,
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

    fn hold(&mut self, cell: Option<&Cell>, held: &mut Vec<usize>) {
        held.clear();
        match self.kind {
            FieldKind::Checkbox => held.push(usize::from(cell == Some(&Cell::Checkbox(true)))),
            FieldKind::Select => {
                let ids = cell.map_or_else(Vec::new, values::ids);
                held.extend(ids.iter().filter_map(|id| self.known.get(*id)));
            }
            FieldKind::Link => {
                let Some(Cell::Links(rows)) = cell else {
                    return held.push(0);
                };
                for row in rows {
                    if self.linked.iter().any(|rows| rows.contains_key(row)) {
                        let value = || Cell::Links(vec![row.clone()]);
                        held.push(self.place(row.as_str(), value));
                    }
                }
            }
            kind => {
                if let Some(value) = member(kind, cell, self.unit) {
                    held.push(self.place(&format!("{value:?}"), || value));
                }
            }
        }
        if held.is_empty() {
            held.push(0);
        }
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

struct Tallies<'a, T> {
    places: Places<'a>,
    held: Vec<usize>,
    groups: Vec<Group<T>>,
}

impl<'a, T> Tallies<'a, T> {
    fn new(places: Places<'a>) -> Self {
        Self {
            groups: places.values.iter().cloned().map(Group::new).collect(),
            held: Vec::new(),
            places,
        }
    }

    fn add(&mut self, cell: Option<&Cell>) {
        self.places.hold(cell, &mut self.held);
        self.begin_groups();
        for (nth, &at) in self.held.iter().enumerate() {
            let group = &mut self.groups[at];
            group.count += 1;
            group.spread += usize::from(nth == 0 && self.held.len() > 1);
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

pub(crate) fn groups<'c, T: Copy>(
    places: Places,
    query: &RowQuery,
    rows: impl Iterator<Item = (Option<Cow<'c, Cell>>, T)>,
) -> Vec<Group<T>> {
    let mut tallies = Tallies::new(places);
    for (cell, row) in rows {
        tallies.add(cell.as_deref());
        for &at in &tallies.held {
            let group = &mut tallies.groups[at];
            if !query.totals.is_empty()
                || (group.count > query.start && group.rows.len() < query.limit)
            {
                group.rows.push(row);
            }
        }
    }
    let order = tallies.finish();
    arranged(tallies.groups, &order)
}

pub(crate) fn sub_groups<'c, T: Copy>(
    (groups, subs): (Places, Places),
    limit: usize,
    asked: &SubGrouping,
    rows: impl Iterator<Item = ([Option<Cow<'c, Cell>>; 2], T)>,
) -> SubGroups<T> {
    let mut groups = Tallies::<T>::new(groups);
    let mut subs = Tallies::<T>::new(subs);
    let mut cells: Vec<Vec<(usize, Vec<T>)>> = Vec::new();
    for ([group, sub], row) in rows {
        groups.add(group.as_deref());
        subs.add(sub.as_deref());
        cells.resize_with(subs.groups.len(), Vec::new);
        for &sub in &subs.held {
            for &group in &groups.held {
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

impl<T> Group<T> {
    pub(crate) fn filled<R>(self, rows: Vec<R>) -> Group<R> {
        Group {
            rows,
            ..emptied(self)
        }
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
