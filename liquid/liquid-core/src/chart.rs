use std::collections::HashMap;

use automerge::ReadDoc;
use automerge::transaction::Transactable;
use automerge::{AutoCommit, ROOT};
use serde::{Deserialize, Serialize};

use crate::MAX_OPTIONS;
use crate::calculation;
use crate::model::{self, BLOCKS, KIND};
use crate::store::Store;
use crate::workspace::Written;
use crate::{
    BlockId, BlockKind, Cell, Changed, Document, Error, Failure, FieldId, FieldKind, Formula,
    LineStyle, PageId, SourceId, SourceTable, Used, Value, Workspace,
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

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChartSetup {
    pub kind: ChartKind,
    pub source: Option<ChartSource>,
    pub group: Option<FieldId>,
    pub value: ChartValue,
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
    pub uses: Vec<Used>,
    pub used_by: Vec<Used>,
    pub columns: Vec<crate::Column>,
    pub(crate) broken: bool,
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

pub(crate) fn set<S: Store>(
    workspace: &mut Workspace<S>,
    page: &PageId,
    block: &BlockId,
    setup: &ChartSetup,
) -> Result<Vec<Written>, Error> {
    let mut linked = Vec::new();
    match &setup.source {
        Some(ChartSource::Table(table)) => {
            let database = workspace.database(table)?.ok_or(Error::NotFound)?;
            let kind = |field: &FieldId| {
                database
                    .fields
                    .iter()
                    .find(|known| known.id == *field)
                    .map(|known| known.kind)
                    .ok_or(Error::NotFound)
            };
            if let Some(group) = &setup.group
                && !matches!(
                    kind(group)?,
                    FieldKind::Select | FieldKind::Checkbox | FieldKind::Text
                )
            {
                return Err(Error::WrongKind);
            }
            if let ChartValue::Sum(field) | ChartValue::Average(field) = &setup.value
                && !matches!(kind(field)?, FieldKind::Number | FieldKind::Formula)
            {
                return Err(Error::WrongKind);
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
            if let ChartValue::Sum(field) | ChartValue::Average(field) = &setup.value
                && !column(field)?.number
            {
                return Err(Error::WrongKind);
            }
        }
        None => {}
    }
    let doc = workspace.doc(&Document::Page(page.clone()))?;
    let before = stored(doc, block).ok_or(Error::NotFound)?.source;
    store(doc, block, setup)?;
    if let Some(ChartSource::Source(source)) = before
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
    let Some(setup) = stored(workspace.doc(&Document::Page(page.clone()))?, block) else {
        return Ok(None);
    };
    let mut uses = Vec::new();
    let mut columns = Vec::new();
    let mut broken = false;
    let (source_name, mut points) = match &setup.source {
        None => (None, Vec::new()),
        Some(ChartSource::Table(table)) => match workspace.database(table)? {
            None => (None, Vec::new()),
            Some(database) => {
                let points = table_points(workspace, table, &database, &setup, &mut uses)?;
                uses.push(Used::Table(table.clone()));
                (Some(database.name), points)
            }
        },
        Some(ChartSource::Source(source)) => match workspace.source_table(source) {
            Ok((name, table)) => {
                let points = source_points(&name, &table, &setup);
                columns = table.columns;
                (Some(name), points)
            }
            Err(_) => (workspace.source_name(source).ok(), Vec::new()),
        },
        Some(ChartSource::Calculation { page, block }) => {
            let name = workspace
                .views(page, 0, usize::MAX)
                .ok()
                .and_then(|views| views.into_iter().find(|view| view.block == *block))
                .map(|view| view.title);
            match workspace.calculation(page, block)? {
                None => (None, Vec::new()),
                Some(calculation) => (
                    {
                        broken = calculation.lines.iter().any(|line| {
                            line.style == LineStyle::Plain
                                && line.value == Value::Error(Failure::Ref)
                        });
                        uses.extend(calculation.uses);
                        uses.push(Used::Block(page.clone(), block.clone()));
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
    points.truncate(MAX_CHART_POINTS);
    uses.sort();
    uses.dedup();
    Ok(Some(Chart {
        setup,
        source_name,
        points,
        uses,
        used_by: Vec::new(),
        columns,
        broken,
    }))
}

pub(crate) const READERS: &str = "readers:";

fn reader_key(reader: &Used) -> String {
    format!("{READERS}{}", calculation::used_key(reader))
}

fn reader_of(key: &str) -> Option<Used> {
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
    if doc.get(&entry, key.as_str())?.is_some() == on {
        return Ok(Some(false));
    }
    if on {
        doc.put(&entry, key.as_str(), "")?;
    } else {
        doc.delete(&entry, key.as_str())?;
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
        };
        if hit {
            users.push(reader);
        }
    }
    users.sort();
    Ok(users)
}

fn table_points<S: Store>(
    workspace: &mut Workspace<S>,
    table: &BlockId,
    database: &crate::Database,
    setup: &ChartSetup,
    uses: &mut Vec<Used>,
) -> Result<Vec<ChartPoint>, Error> {
    let read: Vec<FieldId> = match &setup.value {
        ChartValue::Count => None,
        ChartValue::Sum(field) | ChartValue::Average(field) => Some(field),
    }
    .into_iter()
    .chain(&setup.group)
    .cloned()
    .collect();
    let (rows, used) = workspace.columns(table, &read)?;
    uses.extend(used);
    let group = setup
        .group
        .as_ref()
        .and_then(|group| database.fields.iter().find(|field| field.id == *group));
    let mut buckets = Buckets::new(MAX_CHART_POINTS + MAX_OPTIONS, &setup.value);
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
        let value = match &setup.value {
            ChartValue::Count => Some(1.0),
            ChartValue::Sum(field) | ChartValue::Average(field) => row.number(field),
        };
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
    Ok(buckets
        .points()
        .filter(|point| point.value.is_finite())
        .collect())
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
    limit: usize,
    average: bool,
}

impl<'a> Buckets<'a> {
    fn new(limit: usize, value: &ChartValue) -> Self {
        Self {
            positions: HashMap::new(),
            slots: vec![],
            limit,
            average: matches!(value, ChartValue::Average(_)),
        }
    }

    fn slot(&mut self, key: Key<'a>, label: &'a str) -> Option<&mut Bucket<'a>> {
        let next = self.slots.len();
        let at = if next == self.limit {
            *self.positions.get(&key)?
        } else {
            *self.positions.entry(key).or_insert_with(|| {
                self.slots.push(Bucket {
                    label,
                    ..Default::default()
                });
                next
            })
        };
        self.slots.get_mut(at)
    }

    fn add(&mut self, key: Key<'a>, label: &'a str, number: Option<f64>) {
        let average = self.average;
        let Some(slot) = self.slot(key, label) else {
            return;
        };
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
            .filter(|slot| slot.used)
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
    let value = match &setup.value {
        ChartValue::Count => None,
        ChartValue::Sum(field) | ChartValue::Average(field) => match at(field) {
            Some(at) => Some(at),
            None => return Vec::new(),
        },
    };
    let mut buckets = Buckets::new(MAX_CHART_POINTS, &setup.value);
    for row in &table.rows {
        let label = group.map_or(name, |at| row[at].trim());
        let number = match value {
            None => Some(1.0),
            Some(at) => crate::source_file::number(&row[at], table.comma),
        };
        buckets.add(Key::Text(label), label, number);
    }
    let mut points: Vec<_> = buckets.points().collect();
    let dated = |label: &str| {
        let bytes = label.as_bytes();
        bytes.len() == 10
            && bytes[4] == b'-'
            && bytes[7] == b'-'
            && bytes
                .iter()
                .enumerate()
                .all(|(at, byte)| at == 4 || at == 7 || byte.is_ascii_digit())
    };
    if points.iter().all(|point| dated(&point.label)) {
        points.sort_by(|a, b| a.label.cmp(&b.label));
    }
    points
}
