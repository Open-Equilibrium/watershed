use std::collections::{BTreeMap, HashMap};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::panic::resume_unwind;
use std::thread;

use crate::chart::{Chart, ChartKind, ChartPoint, ChartSetup, ChartSource, every_row};
use crate::chart_axis::{self, ChartAxis, Edges, Steps, Stride, date_of};
use crate::chart_sum::Found;
use crate::database::{self, CELLS, FIELDS, OPTIONS, ROWS, valid_date};
use crate::database_query::{Match, asks_for_links, matches};
use crate::model::{BLOCKS, DELETED, KIND, NAME};
use crate::past::{Entry, Followed, Follower, Held, Past, Reading, STILL, Wanted};
use crate::row_move::MovedOn;
use crate::store::Store;
use crate::values::{self, Shape};
use crate::workspace::Loaded;
use crate::zone::Moment;
use crate::{
    BlockId, Cell, Database, Document, Error, Field, FieldId, FieldKind, Filter, PageId, Used,
    Workspace,
};

pub const MAX_PAST_BYTES: usize = 128 * 1024 * 1024;

const MAX_WORKERS: usize = 4;

const MIN_SHARE: usize = 2_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrawnAt {
    pub days: i64,
    pub last_change: i64,
}

pub struct OverTime {
    chart: Chart,
    pub(crate) table: BlockId,
    pub(crate) database: Database,
    filters: Vec<Filter>,
    edges: Edges,
    moment: Moment,
    stride: Stride,
    tables: BTreeMap<BlockId, Follower>,
    moved: MovedOn,
}

fn stored(kind: FieldKind) -> bool {
    !matches!(kind, FieldKind::Formula | FieldKind::Id | FieldKind::Button)
}

pub(crate) fn check(database: &Database, setup: &ChartSetup) -> Result<(), Error> {
    let query = every_row(database, setup);
    let read = query.filters.iter().map(|filter| &filter.field);
    let mut read = read.chain(setup.value.field());
    let fits = setup.group.is_none()
        && setup.kind != ChartKind::Pie
        && read.all(|field| database.field(field).is_ok_and(|field| stored(field.kind)));
    fits.then_some(()).ok_or(Error::WrongKind)
}

fn plan<S: Store>(
    workspace: &mut Workspace<S>,
    page: &PageId,
    mut chart: Chart,
) -> Result<ChartRead, Error> {
    let Some(ChartSource::Table(table)) = chart.setup.source.clone() else {
        return Ok(ChartRead::Drawn(Box::new(chart)));
    };
    let Some(database) = workspace.database(&table)? else {
        return Ok(ChartRead::Drawn(Box::new(chart)));
    };
    let filters = every_row(&database, &chart.setup);
    let filters = workspace.on_page(Some(page), &table, filters)?.filters;
    let edges = chart_axis::edges(workspace, page, &chart.setup, &mut chart.uses)?;
    chart.uses.sort();
    chart.uses.dedup();
    let moment = workspace.moment();
    let stride = workspace.stride(chart.setup.unit);
    let mut wanted: BTreeMap<BlockId, Wanted> = BTreeMap::new();
    let mut moved = MovedOn::new();
    let linking = filters.iter();
    for filter in linking.filter(|filter| asks_for_links(&database, filter)) {
        if let Some(link) = &database.field(&filter.field)?.link {
            wanted.entry(link.clone()).or_default();
            moved.extend(workspace.moved_on(link)?);
        }
    }
    for (there, _) in moved.values().flatten() {
        wanted.entry(there.clone()).or_default();
    }
    let value = chart.setup.value.field();
    let read = filters.iter().map(|filter| &filter.field).chain(value);
    let own = wanted.entry(table.clone()).or_default();
    own.extend(read.map(FieldId::to_string));
    let mut tables = BTreeMap::new();
    for (table, fields) in wanted {
        match workspace.table_doc(&table) {
            Ok(_) => {}
            Err(Error::NotFound) => continue,
            Err(error) => return Err(error),
        }
        if let Some(loaded) = workspace.docs.get_mut(&Document::Table(table.clone())) {
            let past = loaded.past.get_or_insert_default();
            tables.insert(table, past.catch_up(&mut loaded.doc, &fields, moment.at));
        }
    }
    Ok(ChartRead::OverTime(Box::new(OverTime {
        chart,
        table,
        database,
        filters,
        edges,
        moment,
        stride,
        tables,
        moved,
    })))
}

pub enum ChartRead {
    Drawn(Box<Chart>),
    OverTime(Box<OverTime>),
}

impl ChartRead {
    pub fn uses(&self) -> &[Used] {
        match self {
            Self::Drawn(chart) => &chart.uses,
            Self::OverTime(plan) => &plan.chart.uses,
        }
    }
}

impl<S: Store> Workspace<S> {
    pub fn read_chart(
        &mut self,
        page: &PageId,
        block: &BlockId,
    ) -> Result<Option<ChartRead>, Error> {
        self.on_one_day(|w| {
            let Some(mut chart) = crate::chart::read(w, page, block)? else {
                return Ok(None);
            };
            chart.used_by = crate::chart::users(w, page, block)?;
            Ok(Some(
                match chart.setup.over_time && chart.problem.is_none() {
                    true => plan(w, page, chart)?,
                    false => ChartRead::Drawn(Box::new(chart)),
                },
            ))
        })
    }

    pub fn chart(&mut self, page: &PageId, block: &BlockId) -> Result<Option<Chart>, Error> {
        let Some(read) = self.read_chart(page, block)? else {
            return Ok(None);
        };
        self.finish(page, block, read).map(Some)
    }

    pub(crate) fn finish(
        &mut self,
        page: &PageId,
        block: &BlockId,
        mut read: ChartRead,
    ) -> Result<Chart, Error> {
        loop {
            let plan = match read {
                ChartRead::Drawn(chart) => return Ok(*chart),
                ChartRead::OverTime(plan) => plan,
            };
            let chart = plan.draw();
            if self.accepts(&plan) {
                return Ok(chart);
            }
            read = self.read_chart(page, block)?.ok_or(Error::NotFound)?;
        }
    }

    pub fn recheck_chart(
        &mut self,
        actor: &crate::Actor,
        named: &crate::ChartName,
        drawn: &OverTime,
    ) -> Result<(), Error> {
        use crate::role::Scope;

        let by = self.authority(actor)?;
        if !self.reads_scope(&by, &Scope::Page(named.page.clone()))?
            || self.hides_chart(&by, &named.page, drawn.chart.setup.clone())?
        {
            return Err(crate::agent::unreadable());
        }
        for table in drawn.tables.keys() {
            if !self.reads_scope(&by, &Scope::Table(table.clone()))? {
                return Err(crate::agent::unreadable());
            }
        }
        Ok(())
    }

    pub fn accepts(&mut self, drawn: &OverTime) -> bool {
        let same = drawn.tables.iter().all(|(table, follower)| {
            let loaded = self.docs.get(&Document::Table(table.clone()));
            loaded.is_some_and(|loaded| {
                let past = loaded.past.as_ref();
                past.is_some_and(|past| past.leads(follower))
            })
        });
        self.limit_pasts();
        same
    }

    pub fn reads_past(&self, page: &PageId, block: &BlockId) -> bool {
        let page = self.docs.get(&Document::Page(page.clone()));
        page.is_some_and(|page| crate::chart::is_over_time(&page.doc, block))
    }

    fn limit_pasts(&mut self) {
        let mut held: Vec<_> = self
            .docs
            .values_mut()
            .filter(|loaded| loaded.past.is_some())
            .collect();
        held.sort_by_key(|loaded| loaded.past.as_ref().map(Followed::used));
        let bytes = |loaded: &&mut Loaded| loaded.past.as_ref().map_or(0, Followed::bytes);
        let mut total: usize = held.iter().map(bytes).sum();
        for loaded in &mut held {
            if total <= self.past_limit {
                break;
            }
            total -= bytes(loaded);
            loaded.past = None;
        }
    }
}

impl OverTime {
    pub fn tables(&self) -> impl Iterator<Item = &BlockId> {
        self.tables.keys()
    }

    pub(crate) fn reading<R>(
        &self,
        read: impl FnOnce(&Past, &HashMap<&BlockId, &Past>) -> R,
    ) -> Option<(R, DrawnAt)> {
        let held: Vec<(&BlockId, Reading<'_>)> = self
            .tables
            .iter()
            .map(|(table, follower)| (table, follower.read()))
            .collect();
        let pasts: HashMap<&BlockId, &Past> = held
            .iter()
            .filter_map(|(table, reading)| Some((*table, reading.past()?)))
            .collect();
        let read = read(pasts.get(&self.table)?, &pasts);
        let drawn_at = DrawnAt {
            days: self.days(pasts[&self.table]),
            last_change: pasts.values().map(|past| past.latest()).max()?,
        };
        Some((read, drawn_at))
    }

    pub fn draw(&self) -> Chart {
        let mut chart = self.chart.clone();
        if let Some(((points, mut axis), drawn_at)) =
            self.reading(|past, pasts| self.along(past, pasts))
        {
            let start = points.first().map(|point| point.value);
            axis.even = start.filter(|_| chart.setup.even);
            chart.problem = chart
                .setup
                .source
                .as_ref()
                .and_then(|source| axis.overflow(source));
            chart.points = points;
            chart.axis = Some(axis);
            chart.drawn_at = Some(drawn_at);
        }
        chart
    }

    pub(crate) fn window(&self, past: &Past) -> (Steps, usize, Vec<i64>) {
        let (stride, zone) = (self.stride, &self.moment.zone);
        let today = self.moment.day();
        let last = self.edges.to.unwrap_or(today);
        let begins = past.begins();
        let first = begins.map_or(today, |begins| zone.day(begins).min(today));
        let first = self.edges.from.unwrap_or(first);
        let steps = Steps::between(stride, first, last);
        let mut ends: Vec<i64> = steps
            .starts
            .iter()
            .take_while(|start| **start <= today)
            .map(|start| match stride.next(*start).min(last + 1) {
                next if next > today => STILL,
                next => zone.midnight(next),
            })
            .collect();
        let known = ends.partition_point(|end| begins.is_none_or(|begins| *end <= begins));
        let known = known.min(ends.partition_point(|end| *end != STILL));
        ends.drain(..known);
        (steps, known, ends)
    }

    fn days(&self, past: &Past) -> i64 {
        let (steps, known, ends) = self.window(past);
        let mut days = DefaultHasher::new();
        (steps.starts, known, ends).hash(&mut days);
        for filter in &self.filters {
            if let Match::Between(from, until) = &filter.matches {
                (from, until).hash(&mut days);
            }
        }
        days.finish() as i64
    }

    fn along(&self, past: &Past, pasts: &HashMap<&BlockId, &Past>) -> (Vec<ChartPoint>, ChartAxis) {
        let (steps, known, ends) = self.window(past);
        let points = match Reader::new(self, past, pasts, &ends) {
            Some(reader) if !ends.is_empty() => reader.points(&steps.starts[known..]),
            _ => Vec::new(),
        };
        (points, steps.axis(self.chart.setup.unit, 0))
    }
}

struct Target<'a> {
    own: Home<'a>,
    others: HashMap<&'a BlockId, Home<'a>>,
    moved: &'a MovedOn,
}

impl<'a> Target<'a> {
    fn homes<'b>(&'b self, row: &'b str) -> impl Iterator<Item = (&'b Home<'a>, &'b str)> {
        let moved = self.moved.get(row).into_iter().flatten();
        let others = moved.filter_map(|(there, now)| Some((self.others.get(there)?, now.as_str())));
        [(&self.own, row)].into_iter().chain(others)
    }

    fn lives(&self, row: &str, end: i64) -> bool {
        self.homes(row).any(|(home, row)| home.lives(row, end))
    }

    fn changes(&self, row: &str, times: &mut Vec<i64>) {
        for (home, row) in self.homes(row) {
            home.changes(row, times);
        }
    }
}

struct Home<'a> {
    past: &'a Past,
    rows: u32,
    deleted: Option<u32>,
}

impl<'a> Home<'a> {
    fn of(pasts: &HashMap<&BlockId, &'a Past>, table: &BlockId) -> Option<Self> {
        let past = *pasts.get(table)?;
        Some(Self {
            past,
            rows: past.within(&[BLOCKS, table.as_str(), ROWS])?,
            deleted: past.key_of(DELETED),
        })
    }

    fn lives(&self, row: &str, end: i64) -> bool {
        let known = self.past.begins().map_or(end, |begins| begins + 1);
        let end = end.max(known);
        let entries = self.past.entries(self.rows, self.past.key_of(row));
        self.past
            .object(entries, end)
            .is_some_and(|row| !is_deleted(self.past.entries(row, self.deleted), end))
    }

    fn changes(&self, row: &str, times: &mut Vec<i64>) {
        let entries = self.past.entries(self.rows, self.past.key_of(row));
        moments(entries, times);
        for row in objects(entries) {
            moments(self.past.entries(row, self.deleted), times);
        }
    }
}

fn is_deleted(entries: &[Entry], end: i64) -> bool {
    Past::shown(entries, end).is_some_and(|entry| entry.held == Held::Bool(true))
}

fn moments(entries: &[Entry], times: &mut Vec<i64>) {
    for entry in entries {
        times.extend([entry.from, entry.until]);
    }
}

fn objects(entries: &[Entry]) -> impl Iterator<Item = u32> {
    entries.iter().filter_map(|entry| match entry.held {
        Held::Object(object) => Some(object),
        _ => None,
    })
}

struct Column<'a> {
    field: &'a Field,
    shape: Shape,
    kinds: Vec<FieldKind>,
    options: Option<u32>,
    links: Links<'a>,
}

enum Links<'a> {
    Any,
    Gone,
    To(Target<'a>),
}

pub(crate) struct Part<'a> {
    column: usize,
    id: Option<&'a str>,
    entries: &'a [Entry],
}

struct Spans(Vec<Found>);

impl Spans {
    fn over(steps: usize) -> Self {
        Self(vec![Found::default(); 2 * steps])
    }

    fn add(&mut self, from: usize, until: usize, number: f64) {
        let steps = self.0.len() / 2;
        let (mut from, mut until) = (from + steps, until + steps);
        while from < until {
            if from % 2 == 1 {
                self.0[from].add(number);
                from += 1;
            }
            if until % 2 == 1 {
                until -= 1;
                self.0[until].add(number);
            }
            (from, until) = (from / 2, until / 2);
        }
    }

    fn take(&mut self, other: &Self) {
        for (found, other) in self.0.iter_mut().zip(&other.0) {
            found.take(other);
        }
    }

    fn at(&self, step: usize) -> Found {
        let mut found = Found::default();
        let mut node = step + self.0.len() / 2;
        while node > 0 {
            found.take(&self.0[node]);
            node /= 2;
        }
        found
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Turn {
    Missing,
    Deleted,
    There,
}

pub(crate) struct Reader<'a> {
    pub(crate) past: &'a Past,
    pub(crate) setup: &'a ChartSetup,
    ends: &'a [i64],
    pub(crate) rows: u32,
    deleted: Option<u32>,
    cells: Option<u32>,
    columns: Vec<Column<'a>>,
    places: Vec<Option<(usize, Option<&'a str>)>>,
    filters: Vec<(usize, &'a Match)>,
    value: Option<usize>,
    turns: Vec<usize>,
}

impl<'a> Reader<'a> {
    pub(crate) fn new(
        plan: &'a OverTime,
        past: &'a Past,
        pasts: &HashMap<&BlockId, &'a Past>,
        ends: &'a [i64],
    ) -> Option<Self> {
        let table = plan.table.as_str();
        let rows = past.within(&[BLOCKS, table, ROWS])?;
        let mut reader = Self {
            past,
            setup: &plan.chart.setup,
            ends,
            rows,
            deleted: past.key_of(DELETED),
            cells: past.key_of(CELLS),
            columns: Vec::new(),
            places: Vec::new(),
            filters: Vec::new(),
            value: None,
            turns: Vec::new(),
        };
        let mut times = Vec::new();
        for filter in &plan.filters {
            let field = plan.database.field(&filter.field).ok()?;
            let column = reader.column(table, field, &mut times);
            if asks_for_links(&plan.database, filter) {
                let target = field.link.as_ref().and_then(|link| {
                    let others = plan.moved.values().flatten().map(|(there, _)| there);
                    Some(Target {
                        own: Home::of(pasts, link)?,
                        others: others
                            .filter_map(|on| Some((on, Home::of(pasts, on)?)))
                            .collect(),
                        moved: &plan.moved,
                    })
                });
                reader.columns[column].links = target.map_or(Links::Gone, Links::To);
            }
            reader.filters.push((column, &filter.matches));
        }
        if let Some(field) = plan.chart.setup.value.field() {
            let field = plan.database.field(field).ok()?;
            reader.value = Some(reader.column(table, field, &mut times));
        }
        reader.turns = reader.steps_of(&times).collect();
        let named: HashMap<&str, usize> = reader
            .columns
            .iter()
            .enumerate()
            .map(|(at, column)| (column.field.id.as_str(), at))
            .collect();
        reader.places = vec![None; past.keys()];
        for (at, key) in past.cells() {
            let id = key.split_once('/').map(|(_, id)| id);
            let column = named.get(values::field_of(key));
            reader.places[at as usize] = column.map(|column| (*column, id));
        }
        Some(reader)
    }

    fn column(&mut self, table: &str, field: &'a Field, times: &mut Vec<i64>) -> usize {
        let mut known = self.columns.iter();
        if let Some(at) = known.position(|column| column.field.id == field.id) {
            return at;
        }
        let past = self.past;
        let entry = past.within(&[BLOCKS, table, FIELDS, field.id.as_str()]);
        let kinds = entry.map_or(&[][..], |entry| past.entries(entry, past.key_of(KIND)));
        let options =
            entry.and_then(|entry| past.object(past.entries(entry, past.key_of(OPTIONS)), STILL));
        let kind_at = |end: &i64| match Past::shown(kinds, *end).map(|entry| entry.held) {
            Some(Held::Text(kind)) => FieldKind::of(past.text(kind)).unwrap_or(field.kind),
            _ => field.kind,
        };
        let kinds_at: Vec<FieldKind> = self.ends.iter().map(kind_at).collect();
        if kinds_at.iter().any(|kind| *kind != field.kind) {
            moments(kinds, times);
            for (_, option) in options.into_iter().flat_map(|options| past.all(options)) {
                for option in objects(option) {
                    moments(past.entries(option, past.key_of(NAME)), times);
                }
            }
        }
        self.columns.push(Column {
            field,
            shape: Shape::of(field),
            kinds: kinds_at,
            options,
            links: Links::Any,
        });
        self.columns.len() - 1
    }

    fn steps_of<'b>(&'b self, times: &'b [i64]) -> impl Iterator<Item = usize> + 'b {
        times
            .iter()
            .map(|time| self.ends.partition_point(|end| end <= time))
            .filter(|step| *step < self.ends.len())
    }

    fn points(&self, starts: &[i64]) -> Vec<ChartPoint> {
        let rows = self.past.all(self.rows).map(|(_, row)| row);
        let rows: Vec<&'a [Entry]> = rows.collect();
        let workers = thread::available_parallelism().map_or(1, usize::from);
        let share = rows.len().div_ceil(workers.min(MAX_WORKERS));
        let (first, others) = rows.split_at(rows.len().min(share.max(MIN_SHARE)));
        let spans = thread::scope(|scope| {
            let others = others.chunks(share.max(MIN_SHARE));
            let others: Vec<_> = others
                .map(|rows| scope.spawn(move || self.spans(rows)))
                .collect();
            let mut spans = self.spans(first);
            for other in others {
                match other.join() {
                    Ok(other) => spans.take(&other),
                    Err(panic) => resume_unwind(panic),
                }
            }
            spans
        });
        let found = (0..self.ends.len()).map(|step| spans.at(step));
        found
            .zip(starts)
            .filter_map(|(found, start)| {
                Some(ChartPoint {
                    label: date_of(*start),
                    value: found.value(&self.setup.value)?,
                })
            })
            .collect()
    }

    fn spans(&self, rows: &[&'a [Entry]]) -> Spans {
        let mut spans = Spans::over(self.ends.len());
        let (mut parts, mut times) = (Vec::new(), Vec::new());
        let mut turns = Vec::new();
        for row in rows {
            times.clear();
            turns.clear();
            moments(row, &mut times);
            for row in objects(row) {
                moments(self.past.entries(row, self.deleted), &mut times);
                let held = self.past.entries(row, self.cells);
                moments(held, &mut times);
                for cells in objects(held) {
                    self.changes(cells, &mut times);
                }
            }
            turns.push(0);
            turns.extend_from_slice(&self.turns);
            turns.extend(self.steps_of(&times));
            turns.sort_unstable();
            turns.dedup();
            for (at, step) in turns.iter().enumerate() {
                if self.stand(row, *step, &mut parts) != Turn::There {
                    continue;
                }
                if let Some(number) = self.number(&parts, *step) {
                    let until = turns.get(at + 1).copied().unwrap_or(self.ends.len());
                    spans.add(*step, until, number);
                }
            }
        }
        spans
    }

    pub(crate) fn stand(&self, row: &'a [Entry], step: usize, parts: &mut Vec<Part<'a>>) -> Turn {
        let end = self.ends[step];
        parts.clear();
        let Some(row) = self.past.object(row, end) else {
            return Turn::Missing;
        };
        if is_deleted(self.past.entries(row, self.deleted), end) {
            return Turn::Deleted;
        }
        if let Some(cells) = self.past.object(self.past.entries(row, self.cells), end) {
            self.parts(cells, parts);
        }
        Turn::There
    }

    pub(crate) fn fields(&self) -> impl Iterator<Item = &'a Field> {
        self.columns.iter().map(|column| column.field)
    }

    fn parts(&self, cells: u32, parts: &mut Vec<Part<'a>>) {
        for (key, entries) in self.past.all(cells) {
            if let Some((column, id)) = self.places[key as usize] {
                parts.push(Part {
                    column,
                    id,
                    entries,
                });
            }
        }
    }

    fn changes(&self, cells: u32, times: &mut Vec<i64>) {
        for (key, entries) in self.past.all(cells) {
            let Some((column, id)) = self.places[key as usize] else {
                continue;
            };
            moments(entries, times);
            for list in objects(entries) {
                for (_, item) in self.past.all(list) {
                    moments(item, times);
                }
            }
            if let Links::To(target) = &self.columns[column].links {
                let held = entries.iter().filter_map(|entry| match entry.held {
                    Held::Text(text) => Some(self.past.text(text)),
                    _ => None,
                });
                for row in id.into_iter().chain(held) {
                    target.changes(row, times);
                }
            }
        }
    }

    pub(crate) fn number(&self, parts: &[Part<'a>], step: usize) -> Option<f64> {
        let fits = self.filters.iter().all(|(column, wanted)| {
            let cell = self.cell(*column, parts, step);
            matches(
                Some(&cell)
                    .filter(|cell| **cell != Cell::Empty)
                    .or(self.columns[*column].field.absent()),
                wanted,
            )
        });
        if !fits {
            return None;
        }
        match self.value {
            None => Some(1.0),
            Some(column) => match self.cell(column, parts, step) {
                Cell::Number(number) => Some(number),
                _ => None,
            },
        }
    }

    pub(crate) fn cell(&self, at: usize, parts: &[Part<'a>], step: usize) -> Cell {
        let column = &self.columns[at];
        let (kind, end) = (column.kinds[step], self.ends[step]);
        let parts = parts.iter().filter(|part| part.column == at);
        let (cell, text) = if values::holds_values(kind) {
            let ids = self.ids(column, parts, end);
            if kind == column.field.kind {
                return column.shape.cell(ids);
            }
            let names = ids.iter().filter_map(|id| self.name(column, id, end));
            let text = values::join_names(names);
            (Cell::Text(text.clone()), text)
        } else {
            let mut parts = parts.filter(|part| part.id.is_none());
            let cell = parts
                .next()
                .map(|part| self.scalar(kind, part.entries, end));
            let cell = cell.unwrap_or(Cell::Empty);
            if kind == column.field.kind {
                return cell;
            }
            let text = database::display(&cell, &HashMap::new());
            (cell, text)
        };
        let options = column.field.options.iter();
        let by_name: HashMap<String, String> = options
            .map(|option| (option.name.clone(), option.id.to_string()))
            .collect();
        if column.field.several {
            let names = values::split_names(&text).into_iter();
            let ids = names.filter_map(|name| by_name.get(&name).cloned());
            return column.shape.cell(ids.collect());
        }
        database::converted(&cell, &text, column.field.kind, &by_name)
    }

    fn name(&self, column: &Column<'a>, id: &str, end: i64) -> Option<&'a str> {
        let past = self.past;
        let option = past.entries(column.options?, past.key_of(id));
        let option = past.object(option, end)?;
        match Past::shown(past.entries(option, past.key_of(NAME)), end)?.held {
            Held::Text(name) => Some(past.text(name)),
            _ => None,
        }
    }

    fn scalar(&self, kind: FieldKind, entries: &'a [Entry], end: i64) -> Cell {
        let past = self.past;
        let Some(entry) = Past::shown(entries, end) else {
            return Cell::Empty;
        };
        match (kind, entry.held) {
            (FieldKind::Text, Held::Text(text)) => Cell::Text(past.text(text).into()),
            (FieldKind::Number, Held::Number(number)) => Cell::Number(number),
            (FieldKind::Checkbox, Held::Bool(ticked)) => Cell::Checkbox(ticked),
            (FieldKind::Date, Held::Text(date)) if valid_date(past.text(date)) => {
                Cell::Date(past.text(date).into())
            }
            (
                FieldKind::Number | FieldKind::Date | FieldKind::Checkbox | FieldKind::Agent,
                Held::Text(text),
            ) => Cell::Text(past.text(text).into()),
            (FieldKind::File, Held::Object(list)) => {
                let mut files = past.all(list);
                match files.any(|(_, file)| Past::shown(file, end).is_some()) {
                    true => Cell::Text(CELLS.into()),
                    false => Cell::Empty,
                }
            }
            _ => Cell::Empty,
        }
    }

    fn ids<'b>(
        &self,
        column: &Column<'a>,
        parts: impl Iterator<Item = &'b Part<'a>>,
        end: i64,
    ) -> Vec<String>
    where
        'a: 'b,
    {
        let past = self.past;
        let mut ids: Vec<(i64, &str)> = Vec::new();
        for part in parts {
            let Some(id) = part.id else {
                for entry in part.entries.iter().filter(|entry| entry.stands(end)) {
                    match entry.held {
                        Held::Text(text) => ids.push((0, past.text(text))),
                        Held::Object(list) => {
                            let items = past.all(list).flat_map(|(_, item)| item);
                            let items = items.filter(|item| item.stands(end)).enumerate();
                            ids.extend(items.filter_map(|(at, item)| match item.held {
                                Held::Text(text) => Some((at as i64, past.text(text))),
                                _ => None,
                            }));
                        }
                        _ => {}
                    }
                }
                continue;
            };
            match Past::shown(part.entries, end).map(|entry| entry.held) {
                None | Some(Held::Object(_)) => {}
                Some(Held::Int(rank)) => ids.push((rank, id)),
                Some(_) => ids.push((0, id)),
            }
        }
        ids.sort_unstable();
        ids.into_iter()
            .map(|(_, id)| id)
            .filter(|id| match &column.links {
                Links::Any => true,
                Links::Gone => false,
                Links::To(target) => target.lives(id, end),
            })
            .map(str::to_owned)
            .collect()
    }
}
