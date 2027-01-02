use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId, ObjType};
use serde::{Deserialize, Serialize};

use crate::model::{self, BLOCKS, KIND, SORT, STYLE, Siblings};
use crate::store::Store;
use crate::{
    BlockId, BlockKind, Cell, Document, Error, Field, FieldId, FieldKind, Formula, LineId, Operand,
    PageId, Place, Reference, Resolve, RowId, SourceId, SourceTable, Value, Workspace,
};

pub(crate) const LINES: &str = "lines";
const LABEL: &str = "label";
const FORMULA: &str = "formula";

pub const MAX_LINES: usize = 500;
pub const MAX_LABEL: usize = 1_000;

stored_words::stored_words! {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
    pub enum LineStyle {
        #[default]
        Plain = "plain",
        Heading = "heading",
        Subtotal = "subtotal",
        Total = "total",
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineSetup {
    pub label: String,
    pub formula: String,
    pub style: LineStyle,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub id: LineId,
    pub label: String,
    pub formula: String,
    pub style: LineStyle,
    pub value: Value,
    pub references: Vec<Option<String>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Calculation {
    pub lines: Vec<Line>,
    pub uses: Vec<Used>,
}

#[derive(Clone)]
struct Stored {
    id: String,
    setup: LineSetup,
}

pub(crate) fn create(doc: &mut AutoCommit, block: &BlockId) -> Result<(), Error> {
    let entry = model::insert(doc, BLOCKS, block.as_str(), &[(KIND, "calculation")])?;
    let lines = doc.put_object(&entry, LINES, ObjType::Map)?;
    let empty = LineSetup::default();
    let sort = crate::sort_key::between(None, None)?;
    write(doc, &lines, &LineId::new()?, &sort, &empty)
}

fn lines_of(doc: &AutoCommit, block: &BlockId) -> Option<ObjId> {
    let entry = model::of_kind(doc, block.as_str(), BlockKind::Calculation)?;
    model::child(doc, &entry, LINES)
}

fn stored(doc: &AutoCommit, block: &BlockId) -> Option<Vec<Stored>> {
    let lines = lines_of(doc, block)?;
    Some(
        model::sorted_in(doc, &lines)
            .into_iter()
            .map(|entry| Stored {
                setup: LineSetup {
                    label: entry.get(LABEL).unwrap_or_default().to_string(),
                    formula: entry.get(FORMULA).unwrap_or_default().to_string(),
                    style: entry.get(STYLE).and_then(LineStyle::of).unwrap_or_default(),
                },
                id: entry.id,
            })
            .collect(),
    )
}

pub(crate) fn line_setup(doc: &AutoCommit, block: &BlockId, id: &LineId) -> Option<LineSetup> {
    stored(doc, block)?
        .into_iter()
        .find(|line| line.id == id.as_str())
        .map(|line| line.setup)
}

fn check(setup: &LineSetup) -> Result<(), Error> {
    if setup.label.chars().count() > MAX_LABEL {
        return Err(Error::TooLong);
    }
    check_formula(&setup.formula)
}

pub(crate) fn check_formula(formula: &str) -> Result<(), Error> {
    if formula.chars().count() > crate::MAX_FORMULA {
        return Err(Error::TooLong);
    }
    if !formula.trim().is_empty() {
        Formula::parse(formula).map_err(|syntax| Error::Formula { at: syntax.at })?;
    }
    Ok(())
}

fn write(
    doc: &mut AutoCommit,
    lines: &ObjId,
    id: &LineId,
    sort: &str,
    setup: &LineSetup,
) -> Result<(), Error> {
    let entry = model::insert_in(doc, lines, id.as_str(), &[(SORT, sort)])?;
    put(doc, &entry, setup)
}

fn put(doc: &mut AutoCommit, entry: &ObjId, setup: &LineSetup) -> Result<(), Error> {
    doc.put(entry, LABEL, setup.label.as_str())?;
    doc.put(entry, FORMULA, setup.formula.as_str())?;
    doc.put(entry, STYLE, setup.style.word())?;
    Ok(())
}

pub(crate) fn add_line(
    doc: &mut AutoCommit,
    block: &BlockId,
    after: Option<&LineId>,
    setup: &LineSetup,
) -> Result<LineId, Error> {
    check(setup)?;
    let lines = lines_of(doc, block).ok_or(Error::NotFound)?;
    let siblings = Siblings::read(doc, &lines, |_| true);
    if siblings.living.len() >= MAX_LINES {
        return Err(Error::TooMany);
    }
    let place = match after {
        Some(after) => Place::After(after.as_str()),
        None => Place::First,
    };
    let sort = siblings.key(place)?;
    let id = LineId::new()?;
    write(doc, &lines, &id, &sort, setup)?;
    Ok(id)
}

pub(crate) fn keep_other_parts(
    doc: &AutoCommit,
    block: &BlockId,
    line: &LineId,
    setup: &mut LineSetup,
    part: &str,
) -> Result<(), Error> {
    let lines = lines_of(doc, block).ok_or(Error::NotFound)?;
    let entry = model::stored_in(doc, &lines, line.as_str()).ok_or(Error::NotFound)?;
    if part != LABEL {
        setup.label = entry.get(LABEL).unwrap_or_default().into();
    }
    if part != FORMULA {
        setup.formula = entry.get(FORMULA).unwrap_or_default().into();
    }
    if part != STYLE {
        setup.style = entry.get(STYLE).and_then(LineStyle::of).unwrap_or_default();
    }
    Ok(())
}

pub(crate) fn set_line(
    doc: &mut AutoCommit,
    block: &BlockId,
    line: &LineId,
    setup: &LineSetup,
) -> Result<(), Error> {
    check(setup)?;
    let lines = lines_of(doc, block).ok_or(Error::NotFound)?;
    let entry = model::live_in(doc, &lines, line.as_str()).ok_or(Error::NotFound)?;
    put(doc, &entry, setup)
}

pub(crate) fn remove_line(
    doc: &mut AutoCommit,
    block: &BlockId,
    line: &LineId,
) -> Result<(), Error> {
    let lines = lines_of(doc, block).ok_or(Error::NotFound)?;
    let entry = model::live_in(doc, &lines, line.as_str()).ok_or(Error::NotFound)?;
    model::mark_deleted(doc, &entry)
}

pub(crate) fn formulas(doc: &AutoCommit, block: &BlockId) -> Vec<String> {
    stored(doc, block)
        .unwrap_or_default()
        .into_iter()
        .map(|line| line.setup.formula)
        .collect()
}

pub(crate) fn read<S: Store>(
    workspace: &mut Workspace<S>,
    page: &PageId,
    block: &BlockId,
) -> Result<Option<Calculation>, Error> {
    workspace.doc(&Document::Page(page.clone()))?;
    let mut values = Values::new(workspace);
    values.home = Some(page.clone());
    let Some(lines) = values.lines(page, block) else {
        return Ok(None);
    };
    let lines = (0..lines.len())
        .map(|at| Line {
            id: LineId::stored(&lines[at].id),
            value: values.line_at(page, block, &lines, at),
            references: values.names(&lines[at].setup.formula),
            label: lines[at].setup.label.clone(),
            formula: lines[at].setup.formula.clone(),
            style: lines[at].setup.style,
        })
        .collect();
    let itself = Used::Block(page.clone(), block.clone());
    Ok(Some(Calculation {
        lines,
        uses: values
            .uses
            .into_iter()
            .filter(|used| *used != itself)
            .collect(),
    }))
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Used {
    Table(BlockId),
    Block(PageId, BlockId),
    Source(SourceId),
    Today,
    Minute,
}

type Key = (String, String, String);

struct Values<'w, S: Store> {
    workspace: &'w mut Workspace<S>,
    cache: Cache,
    context: Option<Context>,
    home: Option<PageId>,
    uses: BTreeSet<Used>,
    outside: bool,
}

#[derive(Default)]
struct Cache {
    memo: HashMap<Key, Value>,
    visiting: HashSet<Key>,
    fields: HashMap<BlockId, Vec<Rc<Field>>>,
    titles: HashMap<BlockId, Option<Field>>,
    parsed: HashMap<String, Option<Rc<Formula>>>,
    lines: HashMap<(PageId, BlockId), Option<Rc<[Stored]>>>,
    columns: HashSet<(BlockId, FieldId)>,
    read_columns: HashMap<[String; 2], Operand>,
    results: HashMap<String, Result<Value, crate::Failure>>,
    sources: HashMap<SourceId, Option<(String, Arc<SourceTable>)>>,
    cut_series: HashMap<(PageId, BlockId), (usize, Operand)>,
    depth: usize,
    cuts: usize,
    cut: HashMap<Key, (usize, Value)>,
    cyclic: HashSet<Key>,
    path: Vec<Key>,
    outside: HashSet<Key>,
    outside_columns: HashSet<[String; 2]>,
}

pub const MAX_DEPTH: usize = 128;

#[derive(Clone)]
enum Context {
    Line(PageId, BlockId, Rc<[Stored]>, usize),
    Row(BlockId, RowId),
}

const MISSING: Value = Value::Error(crate::Failure::Ref);

impl<'w, S: Store> Values<'w, S> {
    fn new(workspace: &'w mut Workspace<S>) -> Self {
        let cache = Cache {
            depth: workspace.reading_depth,
            ..Cache::default()
        };
        Self {
            workspace,
            cache,
            context: None,
            home: None,
            uses: BTreeSet::new(),
            outside: false,
        }
    }

    fn is_gone(&mut self, page: &PageId) -> bool {
        self.workspace.is_gone_from(page, self.home.as_ref())
    }

    fn index(&mut self, table: &BlockId) -> Option<&crate::database::Index> {
        let (_, index) = self.workspace.database_index(table).ok()?;
        Some(index)
    }

    fn source(&mut self, id: &str) -> Option<(String, Arc<SourceTable>)> {
        let source = SourceId::parse(id)?;
        if !self.cache.sources.contains_key(&source) {
            let read = self.workspace.source_table(&source).ok();
            let document = crate::Document::Source(source.clone());
            if read.is_some() || !matches!(self.workspace.held(&document), Ok(None)) {
                self.uses.insert(Used::Source(source.clone()));
            }
            self.cache.sources.insert(source.clone(), read);
        }
        self.cache.sources[&source].clone()
    }

    fn series(&mut self, page: &PageId, chart: &BlockId) -> Operand {
        let key = (page.clone(), chart.clone());
        if let Some((depth, read)) = self.cache.cut_series.get(&key)
            && self.cache.depth >= *depth
        {
            self.cache.cuts += 1;
            self.uses.insert(Used::Block(page.clone(), chart.clone()));
            return read.clone();
        }
        if self.workspace.reading_charts.contains(&key) {
            self.cache.cuts += 1;
            return Operand::Value(MISSING);
        }
        let depth = std::mem::replace(&mut self.workspace.reading_depth, self.cache.depth);
        let cut = std::mem::take(&mut self.workspace.reading_cut);
        self.workspace.reading_charts.push(key.clone());
        let drawn = crate::chart::read(self.workspace, page, chart);
        self.workspace.reading_charts.pop();
        self.workspace.reading_depth = depth;
        let is_cut = std::mem::replace(&mut self.workspace.reading_cut, cut);
        let read = match drawn {
            Ok(Some(drawn)) => {
                self.uses.extend(drawn.uses);
                self.uses.insert(Used::Block(page.clone(), chart.clone()));
                if drawn.broken {
                    Operand::Value(MISSING)
                } else {
                    Operand::Range(
                        drawn
                            .points
                            .iter()
                            .map(|point| Value::Number(point.value))
                            .collect(),
                    )
                }
            }
            _ => {
                self.uses.insert(Used::Block(page.clone(), chart.clone()));
                Operand::Value(MISSING)
            }
        };
        if is_cut {
            self.workspace.reading_cut = true;
            self.cache.cuts += 1;
            self.cache
                .cut_series
                .insert(key, (self.cache.depth, read.clone()));
        } else {
            let reading = [page.as_str().to_string(), chart.as_str().to_string()];
            self.cache.read_columns.insert(reading, read.clone());
        }
        read
    }

    fn deeper(&mut self, formula: &Formula, context: Option<Context>) -> Value {
        if !self.enter() {
            return MISSING;
        }
        let outer = std::mem::replace(&mut self.context, context);
        let value = formula.evaluate(self);
        self.context = outer;
        self.leave();
        value
    }

    fn lines(&mut self, page: &PageId, block: &BlockId) -> Option<Rc<[Stored]>> {
        let key = (page.clone(), block.clone());
        if !self.cache.lines.contains_key(&key) {
            let read = match self.is_gone(page) {
                true => None,
                false => match self.workspace.doc(&Document::Page(page.clone())) {
                    Ok(doc) => stored(doc, block).map(Rc::from),
                    Err(_) => None,
                },
            };
            self.cache.lines.insert(key.clone(), read);
        }
        self.uses.insert(Used::Block(page.clone(), block.clone()));
        self.cache.lines[&key].clone()
    }

    fn line_at(
        &mut self,
        page: &PageId,
        block: &BlockId,
        lines: &Rc<[Stored]>,
        at: usize,
    ) -> Value {
        let key = (
            page.as_str().to_string(),
            block.as_str().to_string(),
            lines[at].id.clone(),
        );
        let source = lines[at].setup.formula.trim();
        self.evaluated(key, source, || {
            Context::Line(page.clone(), block.clone(), Rc::clone(lines), at)
        })
    }

    fn evaluated(&mut self, key: Key, source: &str, context: impl FnOnce() -> Context) -> Value {
        if let Some(value) = self.cache.memo.get(&key) {
            self.outside |= self.cache.outside.contains(&key);
            return value.clone();
        }
        if let Some((depth, value)) = self.cache.cut.get(&key)
            && self.cache.depth >= *depth
        {
            self.cache.cuts += 1;
            self.outside |= self.cache.outside.contains(&key);
            return value.clone();
        }
        if !self.cache.visiting.insert(key.clone()) {
            self.cache.cuts += 1;
            let from = self
                .cache
                .path
                .iter()
                .rposition(|on| *on == key)
                .unwrap_or(0);
            self.cache
                .cyclic
                .extend(self.cache.path[from..].iter().cloned());
            return MISSING;
        }
        self.cache.path.push(key.clone());
        let before = std::mem::take(&mut self.outside);
        let cuts = self.cache.cuts;
        let value = if source.trim().is_empty() {
            Value::Blank
        } else {
            if !self.cache.parsed.contains_key(source) {
                self.cache
                    .parsed
                    .insert(source.to_owned(), Formula::parse(source).ok().map(Rc::new));
            }
            match self.cache.parsed[source].clone() {
                Some(formula) => self.deeper(&formula, Some(context())),
                None => Value::Error(crate::Failure::Name),
            }
        };
        self.cache.visiting.remove(&key);
        self.cache.path.pop();
        if self.outside {
            self.cache.outside.insert(key.clone());
        }
        self.outside |= before;
        let value = if self.cache.cyclic.contains(&key) {
            MISSING
        } else {
            value
        };
        if self.cache.cuts == cuts {
            self.cache.memo.insert(key, value.clone());
        } else {
            let cut = (self.cache.depth, value.clone());
            self.cache.cut.insert(key, cut);
        }
        value
    }

    fn table_with(&self, field: &str) -> Option<BlockId> {
        let mut tables = self.cache.fields.iter();
        let held = |fields: &[Rc<Field>]| fields.iter().any(|one| one.id.as_str() == field);
        tables.find_map(|(table, fields)| held(fields).then(|| table.clone()))
    }

    fn use_link(&mut self, link: &Reference, field: &Reference) {
        let (table, link) = match link.ids() {
            [link] => (self.table_with(link), link),
            [table, link] => (BlockId::parse(table), link),
            _ => return,
        };
        let link = table.and_then(|table| self.field(&table, link));
        let target = link.and_then(|link| link.link.clone());
        if let (Some(target), [field]) = (target, field.ids()) {
            self.column(target.as_str(), field);
        }
    }

    fn use_unevaluated(&mut self, formula: &Formula) {
        let of_file = |used: &Used| matches!(used, Used::Source(_));
        if !self.uses.iter().any(of_file) {
            return;
        }
        let unread = self.workspace.unread_source;
        let mut formulas = vec![formula.clone()];
        let mut followed = HashSet::new();
        while !formulas.is_empty() {
            for formula in formulas.drain(..) {
                let references: Vec<&Reference> = formula.references().collect();
                for (link, field) in formula.links() {
                    self.use_link(references[*link], references[*field]);
                }
                for reference in references {
                    match reference.ids() {
                        [field] => {
                            if let Some(table) = self.table_with(field) {
                                self.column(table.as_str(), field);
                            }
                        }
                        _ => drop(self.resolve(reference)),
                    }
                }
            }
            for (source, formula) in &self.cache.parsed {
                if followed.insert(source.clone()) {
                    formulas.extend(formula.as_deref().cloned());
                }
            }
        }
        self.workspace.unread_source = unread;
    }

    fn line(&mut self, page: &str, block: &str, line: &str) -> Value {
        let key = (page.to_string(), block.to_string(), line.to_string());
        if let Some(value) = self.cache.memo.get(&key) {
            self.outside |= self.cache.outside.contains(&key);
            return value.clone();
        }
        let (Some(page), Some(block)) = (PageId::parse(page), BlockId::parse(block)) else {
            return MISSING;
        };
        let Some(lines) = self.lines(&page, &block) else {
            return MISSING;
        };
        match lines.iter().position(|stored| stored.id == line) {
            Some(at) => self.line_at(&page, &block, &lines, at),
            None => MISSING,
        }
    }

    fn names(&mut self, source: &str) -> Vec<Option<String>> {
        let Ok(formula) = Formula::parse(source) else {
            return Vec::new();
        };
        let references: Vec<&Reference> = formula.references().collect();
        let linked: HashMap<usize, usize> = formula
            .links()
            .iter()
            .map(|(link, field)| (*field, *link))
            .collect();
        (0..references.len())
            .map(|at| match linked.get(&at) {
                Some(link) => self.linked_name(references[*link], references[at]),
                None => self.reference_name(references[at]),
            })
            .collect()
    }

    fn linked_name(&mut self, link: &Reference, field: &Reference) -> Option<String> {
        let [table, link] = link.ids() else {
            return None;
        };
        let [field] = field.ids() else {
            return None;
        };
        let table = BlockId::parse(table)?;
        self.uses.insert(Used::Table(table.clone()));
        let link = self.field(&table, link)?;
        let target = link.link.as_ref()?;
        let target_field = self.field(target, field)?;
        let database = self.workspace.database(target).ok()??;
        Some(format!("{}.{}", database.name, target_field.name))
    }

    fn reference_name(&mut self, reference: &Reference) -> Option<String> {
        if let [page, chart] = reference.ids()
            && let (Some(page), Some(chart)) = (PageId::parse(page), BlockId::parse(chart))
            && let Some(name) = self.chart_name(&page, &chart)
        {
            return Some(name);
        }
        match reference.ids() {
            [table, field] => {
                if let Some(read) = self.source(table) {
                    let column = read
                        .1
                        .columns
                        .iter()
                        .find(|known| known.id.as_str() == field)?;
                    return Some(format!("{}.{}", read.0, column.name));
                }
                let table = BlockId::parse(table)?;
                self.uses.insert(Used::Table(table.clone()));
                let database = self.workspace.database(&table).ok()??;
                let field = database.fields.iter().find(|f| f.id.as_str() == field)?;
                Some(format!("{}.{}", database.name, field.name))
            }
            [page, block, line] => {
                let lines = self.lines(&PageId::parse(page)?, &BlockId::parse(block)?)?;
                let found = lines.iter().find(|stored| stored.id == *line)?;
                Some(found.setup.label.clone())
            }
            _ => None,
        }
    }

    fn linked_values(&mut self, link: &Reference, field: &Reference) -> Option<Rc<[Value]>> {
        let [field] = field.ids() else {
            return None;
        };
        let (table, link, row) = match (link.ids(), &self.context) {
            ([link], Some(Context::Row(table, row))) => (table.clone(), link, Some(row.clone())),
            ([table, link], _) => (BlockId::parse(table)?, link, None),
            _ => return None,
        };
        let link_field = self.field(&table, link)?;
        if link_field.kind != FieldKind::Link {
            return None;
        }
        let Some(target) = link_field.link.as_ref() else {
            return Some(Rc::default());
        };
        let target_field = self.field(target, field)?;
        let rows = match row {
            Some(row) => vec![row],
            None => self.index(&table)?.row_ids(),
        };
        let mut values = Vec::new();
        for row in &rows {
            let Some(Cell::Links(linked)) = self
                .index(&table)
                .and_then(|index| index.cells(row)?.get(link_field.id.as_str()))
            else {
                continue;
            };
            for linked_row in linked.clone() {
                let held = self
                    .index(target)
                    .is_some_and(|index| index.cells(&linked_row).is_some());
                if held {
                    values.push(self.field_value(target, &linked_row, &target_field));
                }
            }
        }
        Some(Rc::from(values))
    }

    fn chart_name(&mut self, page: &PageId, chart: &BlockId) -> Option<String> {
        let view = self
            .workspace
            .views(page, 0, usize::MAX)
            .ok()?
            .into_iter()
            .find(|view| view.block == *chart)?;
        if view.kind != BlockKind::Chart || self.is_gone(page) {
            return None;
        }
        Some(if view.title.is_empty() {
            "Chart".into()
        } else {
            view.title
        })
    }

    fn field(&mut self, table: &BlockId, field: &str) -> Option<Rc<Field>> {
        self.uses.insert(Used::Table(table.clone()));
        if !self.cache.fields.contains_key(table) {
            let database = self.workspace.database(table).ok()??;
            self.cache.fields.insert(
                table.clone(),
                database.fields.into_iter().map(Rc::new).collect(),
            );
        }
        self.cache.fields[table]
            .iter()
            .find(|known| known.id.as_str() == field)
            .cloned()
    }

    fn link_value(&mut self, field: &Field, rows: &[RowId]) -> Value {
        let Some(target) = &field.link else {
            return Value::Blank;
        };
        self.uses.insert(Used::Table(target.clone()));
        let title = self
            .cache
            .titles
            .entry(target.clone())
            .or_insert_with(|| self.workspace.database(target).ok()??.title().cloned());
        let (Some(title), Ok((_, index))) = (title, self.workspace.database_index(target)) else {
            return Value::Blank;
        };
        let names: Vec<_> = rows
            .iter()
            .filter_map(|id| {
                let row = index.row(id)?;
                let name = row
                    .cells
                    .get(title.id.as_str())
                    .map(|cell| cell.text(title))
                    .unwrap_or_default();
                self.outside |= row.outside.is_some() && !name.is_empty();
                Some(name)
            })
            .collect();
        link_text(field, names.iter().map(String::as_str))
    }

    fn field_value(&mut self, table: &BlockId, row: &RowId, field: &Field) -> Value {
        if field.kind != FieldKind::Formula {
            let Some(index) = self.index(table) else {
                return MISSING;
            };
            let held = index.row(row);
            let cell = held.and_then(|row| row.cells.get(field.id.as_str()));
            let marked = held.is_some_and(|row| row.outside.is_some());
            let value = match cell {
                Some(Cell::Links(rows)) => {
                    let rows = rows.clone();
                    self.link_value(field, &rows)
                }
                _ => value_of(cell, field),
            };
            self.outside |= marked && has_text(&value);
            return value;
        }
        let key = (
            table.as_str().to_string(),
            row.as_str().to_string(),
            field.id.as_str().to_string(),
        );
        self.evaluated(key, &field.formula, || {
            Context::Row(table.clone(), row.clone())
        })
    }

    fn column(&mut self, table: &str, field: &str) -> Operand {
        let read_as = [table.to_string(), field.to_string()];
        if let Some(read) = self.cache.read_columns.get(&read_as) {
            self.outside |= self.cache.outside_columns.contains(&read_as);
            return read.clone();
        }
        if let Some(read) = self.source(table) {
            let read = source_column(&read.1, field);
            if matches!(&read, Operand::Range(values) if values.iter().any(has_text)) {
                self.outside = true;
                self.cache.outside_columns.insert(read_as.clone());
            }
            self.cache.read_columns.insert(read_as, read.clone());
            return read;
        }
        let chart = PageId::parse(table).zip(BlockId::parse(field));
        if let Some((page, chart)) = &chart
            && self.chart_name(page, chart).is_some()
        {
            return self.series(page, chart);
        }
        let Some(table) = BlockId::parse(table) else {
            return Operand::Value(MISSING);
        };
        let Some(field) = self.field(&table, field) else {
            let gone = chart.map(|(page, chart)| Used::Block(page, chart));
            self.uses.extend(gone);
            let missing = Operand::Value(MISSING);
            self.cache.read_columns.insert(read_as, missing.clone());
            return missing;
        };
        let reading = (table.clone(), field.id.clone());
        let Some(index) = self.index(&table) else {
            return Operand::Value(MISSING);
        };
        let ids = index.row_ids();
        if !self.cache.columns.insert(reading.clone()) {
            self.cache.cuts += 1;
            return Operand::Value(MISSING);
        }
        let cuts = self.cache.cuts;
        let before = std::mem::take(&mut self.outside);
        let values: Rc<[Value]> = ids
            .iter()
            .map(|row| self.field_value(&table, row, &field))
            .collect();
        if self.outside {
            self.cache.outside_columns.insert(read_as.clone());
        }
        self.outside |= before;
        self.cache.columns.remove(&reading);
        if self.cache.cuts == cuts {
            let read = Operand::Range(Rc::clone(&values));
            self.cache.read_columns.insert(read_as, read);
        }
        Operand::Range(values)
    }

    fn own(&mut self, field: &str) -> Value {
        let Some(Context::Row(table, row)) = self.context.clone() else {
            return MISSING;
        };
        match self.field(&table, field) {
            Some(field) => self.field_value(&table, &row, &field),
            None => MISSING,
        }
    }
}

pub(crate) fn evaluate_uses<S: Store>(
    workspace: &mut Workspace<S>,
    source: &str,
    home: Option<&PageId>,
) -> (Value, BTreeSet<Used>) {
    match Formula::parse(source) {
        Ok(formula) => {
            let mut values = Values::new(workspace);
            values.home = home.cloned();
            let value = values.deeper(&formula, None);
            values.use_unevaluated(&formula);
            if values.uses.remove(&Used::Minute) {
                values.uses.insert(Used::Today);
            }
            (value, values.uses)
        }
        Err(_) => (Value::Error(crate::Failure::Name), BTreeSet::new()),
    }
}

const TODAY: &str = "today";

pub(crate) fn used_key(used: &Used) -> String {
    match used {
        Used::Table(table) => format!("table:{table}"),
        Used::Block(page, block) => format!("block:{page}:{block}"),
        Used::Source(source) => format!("source:{source}"),
        Used::Today | Used::Minute => TODAY.to_owned(),
    }
}

pub(crate) fn used_of(text: &str) -> Option<Used> {
    if text == TODAY {
        return Some(Used::Today);
    }
    if let Some(table) = text.strip_prefix("table:") {
        return Some(Used::Table(BlockId::parse(table)?));
    }
    if let Some(source) = text.strip_prefix("source:") {
        return Some(Used::Source(SourceId::parse(source)?));
    }
    let (page, block) = text.strip_prefix("block:")?.split_once(':')?;
    Some(Used::Block(PageId::parse(page)?, BlockId::parse(block)?))
}

impl<S: Store> Workspace<S> {
    pub(crate) fn calculated_row(
        &mut self,
        table: &BlockId,
        row: &RowId,
    ) -> Result<crate::Row, Error> {
        Ok(self.calculated_row_with_uses(table, row)?.0)
    }

    pub(crate) fn calculated_row_with_uses(
        &mut self,
        table: &BlockId,
        row: &RowId,
    ) -> Result<(crate::Row, Vec<Used>), Error> {
        let mut shown = self.stored_row(table, row)?;
        let uses = fill(self, table, std::slice::from_mut(&mut shown), None)?;
        Ok((shown, uses))
    }

    pub(crate) fn stored_row(&mut self, table: &BlockId, row: &RowId) -> Result<crate::Row, Error> {
        let (_, index) = self.database_index(table)?;
        let cells = index.cells(row).ok_or(Error::NotFound)?;
        let page = index.row(row).is_some_and(|row| row.written);
        let outside = index.outside(row);
        Ok(crate::Row {
            outside,
            id: row.clone(),
            cells: cells
                .iter()
                .map(|(field, cell)| (FieldId::stored(field), cell.clone()))
                .collect(),
            computed: Vec::new(),
            links: Vec::new(),
            marks: Vec::new(),
            page,
            authors: [None; 2],
            kept_page: None,
            comments: 0,
        })
    }
}

#[derive(Default)]
pub(crate) struct Origins {
    pub(crate) shown: HashMap<RowId, Vec<FieldId>>,
    pub(crate) unread: Option<FieldId>,
}

pub(crate) fn fill<S: Store>(
    workspace: &mut Workspace<S>,
    table: &BlockId,
    rows: &mut [crate::Row],
    only: Option<&[FieldId]>,
) -> Result<Vec<Used>, Error> {
    fill_with_origins(workspace, table, rows, only, None)
}

pub(crate) fn fill_with_origins<S: Store>(
    workspace: &mut Workspace<S>,
    table: &BlockId,
    rows: &mut [crate::Row],
    only: Option<&[FieldId]>,
    mut origins: Option<&mut Origins>,
) -> Result<Vec<Used>, Error> {
    if !workspace.table_setup(table)?.is_some_and(|db| {
        db.fields
            .iter()
            .any(|field| field.kind == FieldKind::Formula)
    }) {
        return Ok(Vec::new());
    }
    let Some(database) = workspace.database(table)? else {
        return Ok(Vec::new());
    };
    let fields: Vec<_> = database.fields.into_iter().map(Rc::new).collect();
    let formulas: Vec<_> = fields
        .iter()
        .filter(|field| field.kind == FieldKind::Formula)
        .filter(|field| only.is_none_or(|only| only.contains(&field.id)))
        .cloned()
        .collect();
    if formulas.is_empty() {
        return Ok(Vec::new());
    }
    let mut values = Values::new(workspace);
    values.cache.fields.insert(table.clone(), fields);
    for row in rows {
        row.computed = formulas
            .iter()
            .map(|field| {
                let Some(origins) = origins.as_deref_mut() else {
                    return (field.id.clone(), values.field_value(table, &row.id, field));
                };
                let unread = std::mem::take(&mut values.workspace.unread_source);
                values.outside = false;
                let value = values.field_value(table, &row.id, field);
                if values.workspace.unread_source {
                    origins.unread.get_or_insert_with(|| field.id.clone());
                }
                values.workspace.unread_source |= unread;
                if values.outside && has_text(&value) {
                    origins
                        .shown
                        .entry(row.id.clone())
                        .or_default()
                        .push(field.id.clone());
                }
                (field.id.clone(), value)
            })
            .collect();
    }
    let itself = Used::Table(table.clone());
    Ok(values
        .uses
        .into_iter()
        .filter(|used| *used != itself)
        .collect())
}

fn has_text(value: &Value) -> bool {
    matches!(value, Value::Text(text) if !text.is_empty())
}

fn source_column(table: &SourceTable, column: &str) -> Operand {
    let Some(at) = table
        .columns
        .iter()
        .position(|known| known.id.as_str() == column)
    else {
        return Operand::Value(MISSING);
    };
    let number = table.columns[at].number;
    Operand::Range(
        table
            .rows
            .iter()
            .map(|row| source_value(&row[at], number, table.comma))
            .collect(),
    )
}

fn source_value(cell: &str, number: bool, comma: bool) -> Value {
    if cell.trim().is_empty() {
        return Value::Blank;
    }
    match number
        .then(|| crate::source_file::number(cell, comma))
        .flatten()
    {
        Some(parsed) => Value::Number(parsed),
        None => Value::Text(cell.to_string()),
    }
}

pub(crate) fn link_text<'a>(field: &Field, names: impl ExactSizeIterator<Item = &'a str>) -> Value {
    if names.len() == 0 {
        Value::Blank
    } else {
        Value::Text(crate::values::link_names(field.several, names))
    }
}

pub(crate) fn value_of(cell: Option<&Cell>, field: &Field) -> Value {
    match cell {
        None | Some(Cell::Empty) if field.kind == FieldKind::Checkbox => Value::Bool(false),
        None | Some(Cell::Empty) => Value::Blank,
        Some(Cell::Text(text)) => Value::Text(text.clone()),
        Some(Cell::Date(day)) => Value::Text(crate::zone::plain(day)),
        Some(Cell::Number(number)) => Value::Number(*number),
        Some(Cell::Checkbox(ticked)) => Value::Bool(*ticked),
        Some(Cell::Select(option)) => field
            .options
            .iter()
            .find(|known| known.id == *option)
            .map_or(Value::Blank, |known| Value::Text(known.name.clone())),
        Some(Cell::Options(options)) => {
            Value::Text(crate::values::join_names(field.names_of(options)))
        }
        Some(Cell::Links(_)) => Value::Blank,
        Some(Cell::Agent(worker)) => Value::Text(worker.label().to_owned()),
        Some(Cell::Id(id)) => id
            .number
            .map_or(Value::Blank, |_| Value::Text(id.to_string())),
        Some(Cell::Files(files)) => Value::Text(
            files
                .iter()
                .map(|file| file.name.as_str())
                .collect::<Vec<_>>()
                .join(", "),
        ),
    }
}

impl<S: Store> Resolve for Values<'_, S> {
    fn now(&mut self, minute: bool) -> String {
        self.uses
            .insert(if minute { Used::Minute } else { Used::Today });
        self.workspace.moment().local_time()
    }

    fn resolve(&mut self, reference: &Reference) -> Operand {
        match reference.ids() {
            [field] => Operand::Value(self.own(field)),
            [table, field] => self.column(table, field),
            [page, block, line] => Operand::Value(self.line(page, block, line)),
            _ => Operand::Value(MISSING),
        }
    }

    fn linked(&mut self, link: &Reference, field: &Reference) -> Operand {
        self.linked_values(link, field)
            .map_or(Operand::Value(MISSING), Operand::Range)
    }

    fn settled(&self, column: &[String; 2]) -> bool {
        self.cache.read_columns.contains_key(column)
    }

    fn results(&mut self) -> Option<&mut HashMap<String, Result<Value, crate::Failure>>> {
        Some(&mut self.cache.results)
    }

    fn outside(&mut self) -> Option<&mut bool> {
        Some(&mut self.outside)
    }

    fn enter(&mut self) -> bool {
        if self.cache.depth >= MAX_DEPTH {
            self.cache.cuts += 1;
            self.workspace.reading_cut = true;
            return false;
        }
        self.cache.depth += 1;
        true
    }

    fn leave(&mut self) {
        self.cache.depth -= 1;
    }

    fn above(&mut self) -> Operand {
        let Some(Context::Line(page, block, lines, at)) = self.context.clone() else {
            return Operand::Value(MISSING);
        };
        let start = lines[..at]
            .iter()
            .rposition(|line| line.setup.style == LineStyle::Heading)
            .map_or(0, |heading| heading + 1);
        Operand::Range(
            (start..at)
                .filter(|before| lines[*before].setup.style == LineStyle::Plain)
                .map(|before| self.line_at(&page, &block, &lines, before))
                .collect(),
        )
    }
}
