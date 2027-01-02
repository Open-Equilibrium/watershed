use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::clipboard_cells::{Clipboard, few_bytes, one_change};
use crate::store::Store;
use crate::typed_text::serial;
use crate::{
    Actor, Applied, BlockId, Cell, Database, Dependent, Error, Field, FieldId, FieldKind, Given,
    Mutation, NumberFormat, Origin, Outside, Permission, Region, Request, Row, RowChange, RowId,
    TableChange, Value, Workspace, database, database_query,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RangeTable {
    pub table: BlockId,
    pub fields: Vec<Option<FieldId>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RangeRow {
    pub table: usize,
    pub row: RowId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellRange {
    pub tables: Vec<RangeTable>,
    pub rows: Vec<RangeRow>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RangeSummary {
    pub cells: usize,
    pub sum: Option<f64>,
    pub average: Option<f64>,
    pub format: Option<NumberFormat>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct OwnCells {
    #[serde(default)]
    pub(crate) named: bool,
    #[serde(default)]
    pub(crate) columns: Vec<OwnColumn>,
    pub(crate) rows: Vec<Vec<OwnCell>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) outside: BTreeMap<usize, Outside>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct OwnColumn {
    pub(crate) name: String,
    pub(crate) kind: FieldKind,
    #[serde(default)]
    pub(crate) several: bool,
    #[serde(default)]
    pub(crate) format: NumberFormat,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) link: Option<BlockId>,
}

impl OwnColumn {
    pub(crate) fn of(field: Option<&Field>, name: Option<&String>) -> Self {
        let own = field.map(|field| &field.name);
        Self {
            name: name.or(own).cloned().unwrap_or_default(),
            kind: field.map_or(FieldKind::Text, |field| field.kind),
            several: field.is_some_and(|field| field.several),
            format: field.map(|field| field.format.clone()).unwrap_or_default(),
            link: field.and_then(|field| field.link.clone()),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct OwnCell {
    pub(crate) text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) cell: Option<Cell>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) currency: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) outside: Option<Outside>,
}

pub(crate) fn writable(kind: FieldKind) -> bool {
    !kind.from_history()
        && !matches!(
            kind,
            FieldKind::Formula | FieldKind::Id | FieldKind::Button | FieldKind::Agent
        )
}

impl CellRange {
    pub(crate) fn distinct(&self) -> Vec<&RangeRow> {
        let mut seen = HashSet::new();
        self.rows.iter().filter(|row| seen.insert(*row)).collect()
    }

    pub(crate) fn check(&self) -> Result<(), Error> {
        one_change(self.rows.len(), self.width())?;
        self.whole()
    }

    pub(crate) fn whole(&self) -> Result<(), Error> {
        let width = self.width();
        let even = self.tables.iter().all(|it| it.fields.len() == width);
        match width > 0 && even && self.names_tables() {
            true => Ok(()),
            false => Err(Error::OutOfRange),
        }
    }

    fn removal(&self) -> Result<Vec<TableChange>, Error> {
        one_change(self.rows.len(), 0)?;
        if !self.names_tables() {
            return Err(Error::OutOfRange);
        }
        let distinct = self.distinct();
        let tables = self.tables.iter().enumerate().map(|(at, it)| {
            let rows = distinct.iter().filter(|row| row.table == at);
            TableChange {
                removed: rows.map(|row| row.row.clone()).collect(),
                ..TableChange::of(it.table.clone())
            }
        });
        Ok(tables.filter(|change| !change.removed.is_empty()).collect())
    }

    fn names_tables(&self) -> bool {
        self.rows.iter().all(|row| row.table < self.tables.len())
    }

    pub(crate) fn width(&self) -> usize {
        self.tables.first().map_or(0, |table| table.fields.len())
    }
}

enum Read<'a> {
    Stored,
    Shown(&'a Permission),
    Copy,
}

pub(crate) struct Shown {
    pub(crate) database: Database,
    pub(crate) rows: HashMap<RowId, Row>,
    origins: crate::calculation::Origins,
    stored: HashMap<RowId, Outside>,
}

impl Shown {
    pub(crate) fn given(&self, field: &Field, row: &RowId, region: &Region) -> Given {
        let mut given = own_given(field, &self.rows[row], region);
        if matches!(field.kind, FieldKind::Formula | FieldKind::Link) {
            given.outside = self.origins.displayed(row, &field.id);
        } else if !given.text.is_empty()
            && !matches!(given.own, Some(Cell::Number(_) | Cell::Checkbox(_)))
        {
            given.outside = self.stored.get(row).cloned();
        }
        given
    }
}

impl<S: Store> Workspace<S> {
    pub(crate) fn range_shown(
        &mut self,
        range: &CellRange,
        reader: Option<&Permission>,
    ) -> Result<Vec<Shown>, Error> {
        self.read_range(range, reader.map_or(Read::Stored, Read::Shown))
    }

    pub(crate) fn copied_range(&mut self, range: &CellRange) -> Result<Vec<Shown>, Error> {
        self.read_range(range, Read::Copy)
    }

    fn read_range(&mut self, range: &CellRange, read: Read<'_>) -> Result<Vec<Shown>, Error> {
        let mut shown = Vec::with_capacity(range.tables.len());
        for (at, RangeTable { table, .. }) in range.tables.iter().enumerate() {
            let database = self.database(table)?.ok_or(Error::NotFound)?;
            let ids: Vec<RowId> = range
                .rows
                .iter()
                .filter(|row| row.table == at)
                .map(|row| row.row.clone())
                .collect();
            let live: Vec<&FieldId> = database.fields.iter().map(|field| &field.id).collect();
            let (_, index) = self.table_index(table)?;
            let mut rows = database_query::search_rows(index, &live, Some(&ids));
            let mut origins = crate::calculation::Origins::default();
            let mut stored = HashMap::new();
            if matches!(read, Read::Copy) {
                let fields: Vec<_> = range.tables[at].fields.iter().flatten().cloned().collect();
                origins = self.shown_origins(&Permission::Owner, table, &mut rows, &fields)?;
                for row in rows.iter().filter(|row| row.outside.is_some()) {
                    if let Some(origin) = self.origin_of(table, &row.id)? {
                        stored.insert(row.id.clone(), origin);
                    }
                }
            } else if let Read::Shown(reader) = read {
                self.fill_rows(reader, table, &mut rows)?;
            }
            let rows: HashMap<RowId, Row> =
                rows.into_iter().map(|row| (row.id.clone(), row)).collect();
            if ids.iter().any(|row| !rows.contains_key(row)) {
                return Err(Error::NotFound);
            }
            shown.push(Shown {
                database,
                rows,
                origins,
                stored,
            });
        }
        Ok(shown)
    }

    fn remaining(&mut self, range: &CellRange) -> Result<CellRange, Error> {
        let mut kept = range.clone();
        for (at, table) in range.tables.iter().enumerate() {
            let (_, index) = self.table_index(&table.table)?;
            kept.rows
                .retain(|row| row.table != at || index.row(&row.row).is_some());
        }
        Ok(kept)
    }

    pub fn clear_cells(
        &mut self,
        actor: Actor,
        origin: Origin,
        range: &CellRange,
    ) -> Result<Applied, Error> {
        range.check()?;
        let range = &self.remaining(range)?;
        let shown = self.range_shown(range, None)?;
        let mut tables: Vec<TableChange> = Vec::new();
        for (at, RangeTable { table, fields }) in range.tables.iter().enumerate() {
            let database = &shown[at].database;
            let known = |id: &FieldId| {
                let field = database.fields.iter().find(|field| field.id == *id);
                field.filter(|field| writable(field.kind))
            };
            let fields: Vec<&Field> = fields.iter().flatten().filter_map(known).collect();
            let rows = range.distinct().into_iter().filter(|row| row.table == at);
            let rows = rows.filter_map(|RangeRow { row, .. }| {
                let shown = &shown[at].rows[row];
                let filled = |field: &&&Field| match shown.cell(&field.id) {
                    None | Some(Cell::Empty) => false,
                    Some(Cell::Checkbox(false)) => field.found || shown.is_marked(&field.id),
                    Some(_) => true,
                };
                let fields = fields.iter().filter(filled);
                let cells: Vec<_> = fields.map(|it| (it.id.clone(), Cell::Empty)).collect();
                (!cells.is_empty()).then(|| RowChange::of(row.clone(), cells))
            });
            let rows: Vec<RowChange> = rows.collect();
            if !rows.is_empty() {
                tables.push(TableChange {
                    rows,
                    ..TableChange::of(table.clone())
                });
            }
        }
        if tables.is_empty() {
            return Err(Error::NoChange);
        }
        self.change_tables(actor, origin, tables)
    }

    pub fn cut_cells(
        &mut self,
        actor: Actor,
        origin: Origin,
        range: &CellRange,
        region: &Region,
        copied: &Clipboard,
    ) -> Result<Applied, Error> {
        if self.copy_cells(range, None, region)?.own != copied.own {
            return Err(Error::Refused(
                "the cells changed after they were copied, so they stay".into(),
            ));
        }
        self.clear_cells(actor, origin, range)
    }

    pub fn remove_rows(
        &mut self,
        actor: Actor,
        origin: Origin,
        range: &CellRange,
        named: &[String],
    ) -> Result<Applied, Error> {
        let mutation = Mutation::ChangeTables {
            tables: self.remaining(range)?.removal()?,
        };
        let request = Request {
            actor,
            origin,
            mutation,
        };
        self.apply_named(request, named)
    }

    pub fn rows_dependents(&mut self, range: &CellRange) -> Result<Vec<Dependent>, Error> {
        let tables = range.removal()?;
        let mut pages = Vec::new();
        for TableChange { table, removed, .. } in &tables {
            let (_, index) = self.table_index(table)?;
            let written: HashSet<RowId> = index.written_rows().cloned().collect();
            for row in removed.iter().filter(|row| written.contains(row)) {
                pages.push(self.row_page(table, row)?);
            }
        }
        self.lost_with(&Mutation::ChangeTables { tables }, &pages)
    }

    pub fn range_summary(&mut self, range: &CellRange) -> Result<RangeSummary, Error> {
        range.check()?;
        let shown = self.range_shown(range, Some(&Permission::Owner))?;
        let rows = range.distinct();
        let mut formats: Vec<&NumberFormat> = Vec::new();
        let mut numbers: Vec<f64> = Vec::new();
        for RangeRow { table, row } in &rows {
            let Shown { database, rows, .. } = &shown[*table];
            for id in range.tables[*table].fields.iter().flatten() {
                let Some(number) = rows[row].number(id) else {
                    continue;
                };
                numbers.push(number);
                let format = &database.field(id)?.format;
                if !formats.contains(&format) {
                    formats.push(format);
                }
            }
        }
        let sum: f64 = numbers.iter().sum();
        let found = !numbers.is_empty() && sum.is_finite();
        Ok(RangeSummary {
            cells: rows.len() * range.width(),
            sum: found.then_some(sum),
            average: found.then(|| sum / numbers.len() as f64),
            format: match formats.as_slice() {
                [format] => Some((*format).clone()),
                _ => None,
            },
        })
    }

    pub fn copy_cells(
        &mut self,
        range: &CellRange,
        names: Option<&[String]>,
        region: &Region,
    ) -> Result<Clipboard, Error> {
        range.check()?;
        let shown = self.copied_range(range)?;
        let source = crate::joined::table_column();
        let columns: Vec<OwnColumn> = (0..range.width())
            .map(|at| {
                let mut fields = range
                    .tables
                    .iter()
                    .zip(&shown)
                    .filter_map(|(table, shown)| {
                        let id = table.fields[at].as_ref()?;
                        shown.database.fields.iter().find(|field| field.id == *id)
                    });
                let field = fields.next();
                OwnColumn::of(field, names.and_then(|names| names.get(at)))
            })
            .collect();
        let mut written = Written::default();
        let mut own = Vec::with_capacity(range.rows.len());
        if names.is_some() {
            let texts = columns.iter().map(|column| OwnCell {
                text: column.name.clone(),
                cell: None,
                currency: None,
                outside: None,
            });
            let row: Vec<OwnCell> = texts.collect();
            written.row(row.iter().map(|cell| (cell.text.as_str(), Exact::Text)));
            own.push(row);
        }
        for RangeRow { table, row } in range.distinct() {
            let Shown { database, rows, .. } = &shown[*table];
            let mut cells = Vec::with_capacity(range.width());
            let mut texts = Vec::with_capacity(range.width());
            for id in &range.tables[*table].fields {
                if id.as_ref() == Some(&source) {
                    cells.push(Given::text(database.name.clone()).into());
                    texts.push((database.name.clone(), Exact::Text));
                    continue;
                }
                let field = id.as_ref().and_then(|id| database.field(id).ok());
                let Some(field) = field else {
                    cells.push(Given::default().into());
                    texts.push((String::new(), Exact::Text));
                    continue;
                };
                cells.push(shown[*table].given(field, row, region).into());
                texts.push(told(field, &rows[row], region));
            }
            let texts = texts.iter();
            written.row(texts.map(|(text, exact)| (text.as_str(), *exact)));
            own.push(cells);
        }
        let own = OwnCells {
            named: names.is_some(),
            columns,
            rows: own,
            outside: BTreeMap::new(),
        };
        let own = serde_json::to_string(&own).map_err(|_| Error::WrongKind)?;
        few_bytes(&own)?;
        Ok(Clipboard {
            text: Some(written.text),
            html: Some(format!("{HTML_HEAD}{}</table></body></html>", written.html)),
            own: Some(own),
        })
    }
}

const HTML_HEAD: &str = "<html xmlns:x=\"urn:schemas-microsoft-com:office:excel\">\
    <head><meta charset=\"utf-8\"></head><body><table>";

impl From<Given> for OwnCell {
    fn from(given: Given) -> Self {
        let said = matches!(&given.own, Some(Cell::Text(text)) if *text == given.text)
            && given.filled().is_some();
        let given = Given {
            own: given.own.filter(|_| !said),
            ..given
        };
        Self {
            text: given.text,
            cell: given.own,
            currency: given.currency,
            outside: given.outside,
        }
    }
}

pub(crate) fn own_given(field: &Field, row: &Row, region: &Region) -> Given {
    let cell = row.cell(&field.id);
    let number = match (cell, row.computed(&field.id)) {
        (Some(Cell::Number(number)), _) | (None, Some(Value::Number(number))) => Some(*number),
        _ => None,
    };
    if let Some(number) = number {
        return Given::number(number, &field.format, region);
    }
    let kept = cell.filter(|cell| !matches!(cell, Cell::Agent(_) | Cell::Id(_)));
    Given {
        own: kept.cloned(),
        ..Given::text(told(field, row, region).0)
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Exact {
    Text,
    Number(f64, f64, &'static str),
}

pub(crate) fn told(field: &Field, row: &Row, region: &Region) -> (String, Exact) {
    let number = |number: f64| {
        let style = match field.format.style {
            crate::NumberStyle::Percent => "0.00%",
            _ => "General",
        };
        (
            region.written(number, &field.format),
            Exact::Number(number, number, style),
        )
    };
    if let Some((_, linked)) = row.links.iter().find(|(id, _)| *id == field.id) {
        let names = linked.iter().map(|row| row.name.as_str());
        return (crate::values::join_names(names), Exact::Text);
    }
    match row.cell(&field.id) {
        Some(Cell::Number(value)) => number(*value),
        Some(Cell::Date(day)) => {
            let plain = crate::zone::plain(day);
            let exact = serial(day).map(|date| {
                let excel = crate::excel::excel_days(date);
                if let Some(time) = plain.get(11..) {
                    let mins = time[..2].parse::<u32>().unwrap_or_default() * 60
                        + time[3..].parse::<u32>().unwrap_or_default();
                    let fraction = f64::from(mins) / 1440.0;
                    Exact::Number(
                        date as f64 + fraction,
                        excel + fraction,
                        "yyyy\\-mm\\-dd hh:mm",
                    )
                } else {
                    Exact::Number(date as f64, excel, "yyyy\\-mm\\-dd")
                }
            });
            (plain, exact.unwrap_or(Exact::Text))
        }
        Some(Cell::Checkbox(false)) if !field.found => (String::new(), Exact::Text),
        Some(Cell::Checkbox(ticked)) => (ticked.to_string(), Exact::Text),
        Some(cell) => (cell.text(field), Exact::Text),
        None => match row.computed(&field.id) {
            Some(Value::Number(value)) => number(*value),
            Some(value) => (value.to_string(), Exact::Text),
            None => (String::new(), Exact::Text),
        },
    }
}

#[derive(Default)]
struct Written {
    text: String,
    html: String,
}

impl Written {
    fn row<'a>(&mut self, cells: impl Iterator<Item = (&'a str, Exact)>) {
        self.html.push_str("<tr>");
        for (at, (text, exact)) in cells.enumerate() {
            if at > 0 {
                self.text.push('\t');
            }
            if text.contains(['\t', '\n', '\r']) || text.starts_with('"') {
                self.text.push('"');
                self.text.push_str(&text.replace('"', "\"\""));
                self.text.push('"');
            } else {
                self.text.push_str(text);
            }
            let open = match exact {
                Exact::Text => "<td style=\"mso-number-format:'\\@'\">".to_owned(),
                Exact::Number(number, excel, style) => format!(
                    "<td x:num=\"{excel}\" data-sheets-value='{{\"1\":3,\"3\":{number}}}' \
                     style=\"mso-number-format:'{style}'\">"
                ),
            };
            self.html.push_str(&open);
            for part in text.chars() {
                match part {
                    '&' => self.html.push_str("&amp;"),
                    '<' => self.html.push_str("&lt;"),
                    '>' => self.html.push_str("&gt;"),
                    '\n' => self.html.push_str("<br>"),
                    other => self.html.push(other),
                }
            }
            self.html.push_str("</td>");
        }
        self.html.push_str("</tr>");
        self.text.push('\n');
    }
}

pub(crate) fn unique_name(database: &[&str], wanted: &str) -> String {
    let taken = |name: &str| database.contains(&name);
    if !taken(wanted) {
        return wanted.to_owned();
    }
    let mut names = (2..).map(|at| format!("{wanted} {at}"));
    names.find(|name| !taken(name)).expect("a free name")
}

pub(crate) fn file_fits(field: &Field, cell: &Cell) -> bool {
    matches!((field.kind, cell), (FieldKind::File, Cell::Files(files)) if files.len() <= database::MAX_FILES)
}
