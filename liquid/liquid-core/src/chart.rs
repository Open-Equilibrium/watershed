use std::collections::HashMap;

use automerge::ReadDoc;
use automerge::transaction::Transactable;
use automerge::{AutoCommit, ROOT};
use serde::{Deserialize, Serialize};

use crate::calculation;
use crate::chart_axis::{self, ChartAxis, ChartEdge};
use crate::chart_past::{self, DrawnAt};
use crate::chart_problem::{ChartProblem, Order};
use crate::database::date_shape;
use crate::database_query::{self, asks_for_links, check_filter};
use crate::model::{self, BLOCKS, KIND};
use crate::store::Store;
use crate::workspace::Written;
use crate::{
    BlockId, BlockKind, Cell, Changed, Document, Error, Failure, FieldId, FieldKind, Filter,
    Formula, GroupUnit, LineStyle, MeantDays, PageId, Permission, RowQuery, SourceId, SourceTable,
    Used, Value, Workspace, moving_date,
};

pub(crate) const SETUP: &str = "chart";

pub const MAX_CHART_POINTS: usize = 100;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChartKind {
    #[default]
    Bar,
    Line,
    Pie,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChartSource {
    Table(BlockId),
    Calculation { page: PageId, block: BlockId },
    Source(SourceId),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChartValue {
    #[default]
    Count,
    Sum(FieldId),
    Average(FieldId),
}

impl ChartValue {
    pub(crate) fn field(&self) -> Option<&FieldId> {
        match self {
            Self::Count => None,
            Self::Sum(field) | Self::Average(field) => Some(field),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChartSetup {
    pub kind: ChartKind,
    pub source: Option<ChartSource>,
    pub group: Option<FieldId>,
    pub value: ChartValue,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub filters: Vec<Filter>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub unit: GroupUnit,
    #[serde(default, skip_serializing_if = "ChartEdge::is_open")]
    pub from: ChartEdge,
    #[serde(default, skip_serializing_if = "ChartEdge::is_open")]
    pub to: ChartEdge,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub over_time: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub even: bool,
}

impl ChartSetup {
    fn fields(&self) -> impl Iterator<Item = &FieldId> {
        self.value.field().into_iter().chain(&self.group)
    }
}

fn is_default(unit: &GroupUnit) -> bool {
    *unit == GroupUnit::default()
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChartPoint {
    pub label: String,
    pub value: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Chart {
    pub setup: ChartSetup,
    pub source_name: Option<String>,
    pub points: Vec<ChartPoint>,
    pub axis: Option<ChartAxis>,
    pub drawn_at: Option<DrawnAt>,
    pub uses: Vec<Used>,
    pub used_by: Vec<Used>,
    pub columns: Vec<crate::Column>,
    pub problem: Option<ChartProblem>,
    pub dates: Vec<MeantDays>,
    pub(crate) broken: bool,
}

impl Chart {
    pub(crate) fn unseen(setup: ChartSetup) -> Self {
        Self {
            problem: setup.source.as_ref().map(ChartProblem::of),
            setup,
            source_name: None,
            points: Vec::new(),
            axis: None,
            drawn_at: None,
            uses: Vec::new(),
            used_by: Vec::new(),
            columns: Vec::new(),
            dates: Vec::new(),
            broken: true,
        }
    }

    pub fn even_line(&self) -> Vec<ChartPoint> {
        let Some((axis, first)) = self.axis.as_ref().zip(self.points.first()) else {
            return Vec::new();
        };
        let steps = axis.steps.iter().skip_while(|step| **step != first.label);
        let count = steps.clone().count() as f64;
        axis.even.map_or_else(Vec::new, |start| {
            steps
                .enumerate()
                .map(|(at, step)| ChartPoint {
                    label: step.clone(),
                    value: start * (1.0 - (at as f64 + 1.0) / count),
                })
                .collect()
        })
    }
}

pub(crate) fn create(doc: &mut AutoCommit, block: &BlockId) -> Result<(), Error> {
    let setup = encode(&ChartSetup::default())?;
    model::insert(
        doc,
        BLOCKS,
        block.as_str(),
        &[(KIND, "chart"), (SETUP, &setup)],
    )?;
    Ok(())
}

fn encode(setup: &ChartSetup) -> Result<String, Error> {
    serde_json::to_string(setup).map_err(|_| Error::WrongKind)
}

pub(crate) fn store(
    doc: &mut AutoCommit,
    block: &BlockId,
    setup: &ChartSetup,
) -> Result<(), Error> {
    let entry = model::of_kind(doc, block.as_str(), BlockKind::Chart).ok_or(Error::NotFound)?;
    Ok(doc.put(&entry, SETUP, encode(setup)?)?)
}

pub(crate) fn stored(doc: &AutoCommit, block: &BlockId) -> Option<ChartSetup> {
    let entry = model::of_kind(doc, block.as_str(), BlockKind::Chart)?;
    Some(
        model::string(doc, &entry, SETUP)
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default(),
    )
}

pub(crate) fn is_over_time(doc: &AutoCommit, block: &BlockId) -> bool {
    stored(doc, block).is_some_and(|setup| setup.over_time)
}

pub(crate) fn set<S: Store>(
    workspace: &mut Workspace<S>,
    page: &PageId,
    block: &BlockId,
    setup: &ChartSetup,
) -> Result<Vec<Written>, Error> {
    let mut setup = setup.clone();
    let mut linked = Vec::new();
    let doc = workspace.doc(&Document::Page(page.clone()))?;
    let before = stored(doc, block).ok_or(Error::NotFound)?;
    chart_axis::check(workspace, page, &setup, &before)?;
    let moved = setup.source != before.source;
    if moved {
        let database = match &setup.source {
            Some(ChartSource::Table(table)) => workspace.database(table)?,
            _ => None,
        };
        setup.filters.retain(|filter| {
            let fits = |database| check_filter(database, filter).is_ok();
            !before.filters.contains(filter) || database.as_ref().is_some_and(fits)
        });
    }
    if setup.even && !setup.over_time {
        return Err(Error::WrongKind);
    }
    if (setup.over_time || !setup.filters.is_empty())
        && !matches!(setup.source, Some(ChartSource::Table(_)))
    {
        return Err(Error::WrongKind);
    }
    match &setup.source {
        Some(ChartSource::Table(table)) => {
            let database = workspace.database(table)?.ok_or(Error::NotFound)?;
            if let Some(group) = &setup.group
                && !matches!(
                    database.field(group)?.kind,
                    FieldKind::Select | FieldKind::Checkbox | FieldKind::Text | FieldKind::Date
                )
            {
                return Err(Error::WrongKind);
            }
            if let Some(field) = setup.value.field()
                && !matches!(
                    database.field(field)?.kind,
                    FieldKind::Number | FieldKind::Formula
                )
            {
                return Err(Error::WrongKind);
            }
            if setup.over_time {
                chart_past::check(&database, &setup)?;
            }
            if moved || setup.filters != before.filters {
                database_query::numbered(&database, &mut setup.filters)?;
                database_query::check_new(&database, &setup.filters, &before.filters)?;
            }
        }
        Some(ChartSource::Calculation { page, block }) => {
            let doc = workspace.doc(&Document::Page(page.clone()))?;
            model::of_kind(doc, block.as_str(), BlockKind::Calculation).ok_or(Error::NotFound)?;
        }
        Some(ChartSource::Source(source)) => {
            let (_, table) = workspace.source_table(source)?;
            let column = |id: &FieldId| {
                table
                    .columns
                    .iter()
                    .find(|column| column.id == *id)
                    .ok_or(Error::NotFound)
            };
            if let Some(group) = &setup.group {
                column(group)?;
            }
            if let Some(field) = setup.value.field()
                && !column(field)?.number
            {
                return Err(Error::WrongKind);
            }
        }
        None => {}
    }
    let doc = workspace.doc(&Document::Page(page.clone()))?;
    store(doc, block, &setup)?;
    if let Some(ChartSource::Source(source)) = before.source
        && setup.source != Some(ChartSource::Source(source.clone()))
        && let Ok(written) = workspace.use_source(&source, page, block, false)
    {
        linked.push(written);
    }
    if let Some(ChartSource::Source(source)) = &setup.source {
        linked.push(workspace.use_source(source, page, block, true)?);
    }
    Ok(linked)
}

pub(crate) fn read<S: Store>(
    workspace: &mut Workspace<S>,
    page: &PageId,
    block: &BlockId,
) -> Result<Option<Chart>, Error> {
    let Some(mut setup) = stored(workspace.doc(&Document::Page(page.clone()))?, block) else {
        return Ok(None);
    };
    let mut uses = Vec::new();
    let mut columns = Vec::new();
    let mut broken = false;
    let mut comma = false;
    let mut problem = None;
    let source = setup.source.clone();
    let lost = |workspace: &mut Workspace<S>| {
        let source = source.as_ref()?;
        Some(ChartProblem::left(workspace, source))
    };
    let mut axis = None;
    let mut dates = Vec::new();
    let (source_name, mut points) = match &setup.source {
        None => (None, Vec::new()),
        Some(ChartSource::Table(table)) => match workspace.database(table)? {
            None => {
                problem = lost(workspace);
                uses.push(Used::Table(table.clone()));
                (None, Vec::new())
            }
            Some(database) => {
                setup.filters = answerable(&database, &setup.filters);
                dates = moving_date::meant(&database, &setup.filters, workspace.today());
                if setup.over_time || !dates.is_empty() {
                    uses.push(Used::Today);
                }
                let linking = setup.filters.iter();
                for filter in linking.filter(|filter| asks_for_links(&database, filter)) {
                    let Some(link) = database.field(&filter.field)?.link.clone() else {
                        continue;
                    };
                    let moved = workspace.moved_on(&link)?.into_values().flatten();
                    uses.extend(moved.map(|(there, _)| Used::Table(there)));
                    uses.push(Used::Table(link));
                }
                let group = setup
                    .group
                    .as_ref()
                    .map(|id| database.field(id))
                    .transpose();
                let dated = setup.over_time
                    || matches!(group, Ok(Some(field)) if field.kind == FieldKind::Date);
                let points = if group.is_err()
                    || setup
                        .value
                        .field()
                        .is_some_and(|id| database.field(id).is_err())
                    || dated && !chart_axis::available(workspace, page, &setup, &mut uses)?
                {
                    problem = Some(ChartProblem::FIELD);
                    Vec::new()
                } else if setup.over_time {
                    broken = true;
                    Vec::new()
                } else {
                    let drawn = table_points(workspace, page, table, &database, &setup, &mut uses)?;
                    axis = drawn.1;
                    drawn.0
                };
                uses.push(Used::Table(table.clone()));
                (Some(database.name), points)
            }
        },
        Some(ChartSource::Source(source)) => {
            uses.push(Used::Source(source.clone()));
            match workspace.source_table(source) {
                Ok((name, table)) => {
                    comma = table.comma;
                    let points = if setup
                        .fields()
                        .all(|id| table.columns.iter().any(|c| c.id == *id))
                    {
                        source_points(&name, &table, &setup)
                    } else {
                        problem = Some(ChartProblem::FIELD);
                        Vec::new()
                    };
                    columns = table.columns.clone();
                    (Some(name), points)
                }
                Err(_) if workspace.area_of_source(source) == Err(Error::NotFound) => {
                    problem = lost(workspace);
                    (None, Vec::new())
                }
                Err(_) => {
                    problem = Some(ChartProblem::UNREAD);
                    (workspace.any_source_name(source), Vec::new())
                }
            }
        }
        Some(ChartSource::Calculation { page: on, block }) => {
            let name = workspace
                .views(on, 0, usize::MAX)
                .ok()
                .and_then(|views| views.into_iter().find(|view| view.block == *block))
                .map(|view| view.title);
            uses.push(Used::Block(on.clone(), block.clone()));
            let left = workspace.is_gone_from(on, Some(page));
            let calculation = match left {
                true => None,
                false => workspace.calculation(on, block)?,
            };
            match calculation {
                None => {
                    problem = match left {
                        true => lost(workspace),
                        false => Some(ChartProblem::CALCULATION),
                    };
                    (None, Vec::new())
                }
                Some(calculation) => (
                    {
                        broken = calculation.lines.iter().any(|line| {
                            line.style == LineStyle::Plain
                                && line.value == Value::Error(Failure::Ref)
                        });
                        uses.extend(calculation.uses);
                        name
                    },
                    calculation
                        .lines
                        .into_iter()
                        .filter(|line| line.style == LineStyle::Plain)
                        .filter_map(|line| match line.value {
                            Value::Number(value) => Some(ChartPoint {
                                label: line.label,
                                value,
                            }),
                            _ => None,
                        })
                        .collect(),
                ),
            }
        }
    };
    if let Some(source) = &source {
        if let Some(axis) = &axis {
            problem = axis.overflow(source);
        } else if points.len() > MAX_CHART_POINTS {
            let total = points.len();
            let order = limit_points(&mut points, comma);
            points.shrink_to_fit();
            problem = Some(ChartProblem::overflow(source, order, points.len(), total));
        }
    }
    uses.sort();
    uses.dedup();
    Ok(Some(Chart {
        setup,
        source_name,
        points,
        axis,
        drawn_at: None,
        uses,
        used_by: Vec::new(),
        columns,
        problem,
        dates,
        broken: broken || problem.is_some(),
    }))
}

pub(crate) const READERS: &str = "readers:";

fn reader_key(reader: &Used) -> String {
    format!("{READERS}{}", calculation::used_key(reader))
}

pub(crate) fn reader_of(key: &str) -> Option<Used> {
    calculation::used_of(key.strip_prefix(READERS)?)
}

fn reads(formula: &str, page: &PageId, chart: &BlockId) -> bool {
    Formula::parse(formula).is_ok_and(|parsed| {
        parsed
            .references()
            .any(|reference| reference.ids() == [page.as_str(), chart.as_str()])
    })
}

pub(crate) fn chart_references(formula: &str) -> Vec<(PageId, BlockId)> {
    let Ok(parsed) = Formula::parse(formula) else {
        return Vec::new();
    };
    parsed
        .references()
        .filter_map(|reference| {
            let [page, chart] = reference.ids() else {
                return None;
            };
            Some((PageId::parse(page)?, BlockId::parse(chart)?))
        })
        .collect()
}

pub(crate) fn readers<S: Store>(
    workspace: &mut Workspace<S>,
    reader: &Used,
    formulas: &[String],
) -> Result<(Vec<Document>, Vec<Changed>), Error> {
    let mut touched = Vec::new();
    let mut changed = Vec::new();
    for (page, chart) in formulas
        .iter()
        .flat_map(|formula| chart_references(formula))
    {
        if let Some(written) = link_reader(workspace, reader, &page, &chart, true)? {
            touched.extend(written.then(|| Document::Page(page.clone())));
            changed.push(Changed::Block(page, chart));
        }
    }
    Ok((touched, changed))
}

pub(crate) fn read_by<S: Store>(
    workspace: &mut Workspace<S>,
    reader: &Used,
    formula: &String,
    mut written: Written,
) -> Result<Written, Error> {
    let (touched, changed) = readers(workspace, reader, std::slice::from_ref(formula))?;
    written.changed.extend(changed);
    Ok(written.also(touched))
}

pub(crate) fn link_reader<S: Store>(
    workspace: &mut Workspace<S>,
    reader: &Used,
    page: &PageId,
    chart: &BlockId,
    on: bool,
) -> Result<Option<bool>, Error> {
    let key = reader_key(reader);
    let doc = match workspace.doc(&Document::Page(page.clone())) {
        Err(Error::NotFound) => return Ok(None),
        doc => doc?,
    };
    let entry = model::child(doc, &ROOT, BLOCKS)
        .and_then(|blocks| model::child(doc, &blocks, chart.as_str()))
        .filter(|entry| model::string(doc, entry, KIND).as_deref() == Some("chart"));
    let Some(entry) = entry else {
        return Ok(None);
    };
    let holds = doc.get(&entry, key.as_str())?.is_some();
    if holds == on {
        return Ok(Some(false));
    }
    match on {
        true => doc.put(&entry, key.as_str(), "")?,
        false => doc.delete(&entry, key.as_str())?,
    }
    Ok(Some(true))
}

pub(crate) fn users<S: Store>(
    workspace: &mut Workspace<S>,
    page: &PageId,
    block: &BlockId,
) -> Result<Vec<Used>, Error> {
    let doc = workspace.doc(&Document::Page(page.clone()))?;
    let Some(entry) = model::of_kind(doc, block.as_str(), BlockKind::Chart) else {
        return Ok(Vec::new());
    };
    let indexed: Vec<Used> = doc
        .map_range(&entry, ..)
        .filter_map(|item| reader_of(&item.key))
        .collect();
    let mut users = Vec::new();
    for reader in indexed {
        let hit = match &reader {
            Used::Block(owner, reader_block) => workspace
                .doc(&Document::Page(owner.clone()))
                .is_ok_and(|doc| {
                    crate::calculation::formulas(doc, reader_block)
                        .iter()
                        .any(|formula| reads(formula, page, block))
                }),
            Used::Table(table) => workspace.database(table).is_ok_and(|database| {
                database.is_some_and(|database| {
                    database.fields.iter().any(|field| {
                        field.kind == FieldKind::Formula && reads(&field.formula, page, block)
                    })
                })
            }),
            Used::Source(_) | Used::Today | Used::Minute => false,
        };
        if hit {
            users.push(reader);
        }
    }
    users.sort();
    Ok(users)
}

fn answerable(database: &crate::Database, filters: &[Filter]) -> Vec<Filter> {
    filters
        .iter()
        .filter_map(|filter| database_query::in_force(database, filter))
        .filter(|filter| check_filter(database, filter).is_ok())
        .collect()
}

pub(crate) fn every_row(setup: &ChartSetup) -> RowQuery {
    RowQuery {
        filters: setup.filters.clone(),
        ..RowQuery::with_limit(usize::MAX)
    }
}

fn table_points<S: Store>(
    workspace: &mut Workspace<S>,
    page: &PageId,
    table: &BlockId,
    database: &crate::Database,
    setup: &ChartSetup,
    uses: &mut Vec<Used>,
) -> Result<(Vec<ChartPoint>, Option<ChartAxis>), Error> {
    let shown = workspace.on_page(Some(page), table, every_row(setup))?;
    let value_field = setup.value.field();
    let read: Vec<_> = setup.fields().cloned().collect();
    let (rows, used) =
        workspace.matching_columns(&Permission::Owner, table, database, &shown, &read)?;
    uses.extend(used);
    let group = setup
        .group
        .as_ref()
        .and_then(|group| database.field(group).ok());
    if let Some(field) = group.filter(|field| field.kind == FieldKind::Date) {
        let edges = chart_axis::edges(workspace, page, setup, uses)?;
        let stride = workspace.stride(setup.unit);
        let (points, axis) = chart_axis::by_date(&rows, &field.id, setup, edges, stride);
        return Ok((points, Some(axis)));
    }
    let mut buckets = Buckets::new(&setup.value);
    if let Some(field) = group {
        if field.kind == FieldKind::Checkbox {
            buckets.slot(Key::Checked(false), "No");
            buckets.slot(Key::Checked(true), "Yes");
        } else {
            for option in &field.options {
                buckets.slot(Key::Option(option.id.as_str()), &option.name);
            }
        }
    }
    for row in &rows {
        let value = value_field.map_or(Some(1.0), |field| row.number(field));
        if let Some(Cell::Options(held)) = group.and_then(|field| row.cell(&field.id)) {
            for option in held {
                buckets.add(Key::Option(option.as_str()), "", value);
            }
            continue;
        }
        let (key, label) = match group {
            None => (Key::Blank, database.name.as_str()),
            Some(field) => match row.cell(&field.id) {
                Some(Cell::Checkbox(true)) => (Key::Checked(true), "Yes"),
                _ if field.kind == FieldKind::Checkbox => (Key::Checked(false), "No"),
                Some(Cell::Select(option)) => (Key::Option(option.as_str()), ""),
                Some(Cell::Text(text)) => (Key::Text(text), text.as_str()),
                _ => (Key::Blank, ""),
            },
        };
        buckets.add(key, label, value);
    }
    Ok((buckets.points().collect(), None))
}

#[derive(Hash, PartialEq, Eq)]
enum Key<'a> {
    Blank,
    Checked(bool),
    Option(&'a str),
    Text(&'a str),
}

#[derive(Default)]
struct Bucket<'a> {
    label: &'a str,
    used: bool,
    value: f64,
    count: usize,
}

struct Buckets<'a> {
    positions: HashMap<Key<'a>, usize>,
    slots: Vec<Bucket<'a>>,
    average: bool,
}

impl<'a> Buckets<'a> {
    fn new(value: &ChartValue) -> Self {
        Self {
            positions: HashMap::new(),
            slots: vec![],
            average: matches!(value, ChartValue::Average(_)),
        }
    }

    fn slot(&mut self, key: Key<'a>, label: &'a str) -> &mut Bucket<'a> {
        let at = self.positions.entry(key).or_insert_with(|| {
            self.slots.push(Bucket {
                label,
                ..Default::default()
            });
            self.slots.len() - 1
        });
        &mut self.slots[*at]
    }

    fn add(&mut self, key: Key<'a>, label: &'a str, number: Option<f64>) {
        let average = self.average;
        if average && number.is_none() {
            return;
        }
        let slot = self.slot(key, label);
        slot.used = true;
        if let Some(number) = number {
            slot.count += 1;
            let n = slot.count as f64;
            slot.value += if average {
                number / n - slot.value / n
            } else {
                number
            };
        }
    }

    fn points(self) -> impl Iterator<Item = ChartPoint> {
        self.slots
            .into_iter()
            .filter(|slot| slot.used && slot.value.is_finite())
            .map(|slot| ChartPoint {
                label: if slot.label.is_empty() {
                    "Empty"
                } else {
                    slot.label
                }
                .into(),
                value: slot.value,
            })
    }
}

fn source_points(name: &str, table: &SourceTable, setup: &ChartSetup) -> Vec<ChartPoint> {
    let at = |id: &FieldId| table.columns.iter().position(|column| column.id == *id);
    let group = setup.group.as_ref().and_then(at);
    let value = setup.value.field().and_then(at);
    let mut buckets = Buckets::new(&setup.value);
    for row in &table.rows {
        let label = group.map_or(name, |at| row[at].trim());
        let number = match value {
            None => Some(1.0),
            Some(at) => crate::source_file::number(&row[at], table.comma),
        };
        buckets.add(Key::Text(label), label, number);
    }
    let mut points: Vec<_> = buckets.points().collect();
    if points.len() <= MAX_CHART_POINTS && points.iter().all(|point| date_shape(&point.label)) {
        points.sort_by(|a, b| a.label.cmp(&b.label));
    }
    points
}

fn limit_points(points: &mut Vec<ChartPoint>, comma: bool) -> Order {
    let date = |point: &ChartPoint| {
        let label = &point.label;
        date_shape(label) || (label.len() == 7 && date_shape(&format!("{label}-01")))
    };
    let number = |point: &ChartPoint| crate::source_file::number(&point.label, comma);
    let dates = points.iter().all(date);
    if !dates && !points.iter().all(|point| number(point).is_some()) {
        points.truncate(MAX_CHART_POINTS);
        return Order::First;
    }
    let order = |a: &ChartPoint, b: &ChartPoint| {
        if dates {
            a.label.cmp(&b.label)
        } else {
            number(a)
                .unwrap_or_default()
                .total_cmp(&number(b).unwrap_or_default())
                .then_with(|| a.label.cmp(&b.label))
        }
    };
    let cut = points.len() - MAX_CHART_POINTS;
    points.select_nth_unstable_by(cut, order);
    points.drain(..cut);
    points.sort_by(order);
    if dates { Order::Latest } else { Order::Highest }
}
