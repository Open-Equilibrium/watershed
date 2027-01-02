use std::collections::{BTreeMap, HashMap};

use automerge::transaction::Transactable;
use automerge::{ActorId, AutoCommit};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::model::{self, TITLE, VIEWS};
use crate::order::Order;
use crate::root_map;
use crate::template::{AutomationPart, Definition, PagePart, TablePart};
use crate::{
    AreaId, AutomationSetup, BlockId, BlockKind, Cell, ChartSetup, ChartSource, Error, FieldId,
    FieldKind, Layout, NumberFormat, OptionId, PageId, Place, RowId, TabSetup, Template, chart,
    database, tab, workspace_page,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TemplateFile {
    pub(crate) title: String,
    pub(crate) about: String,
    #[serde(default)]
    pub(crate) icon: String,
    tables: Vec<FileTable>,
    views: Vec<FileView>,
    #[serde(default)]
    automations: Vec<Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileTable {
    id: String,
    name: String,
    #[serde(default)]
    icon: String,
    fields: Vec<FileField>,
    #[serde(default)]
    rows: Vec<BTreeMap<String, Value>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileField {
    id: String,
    name: String,
    kind: FieldKind,
    #[serde(default)]
    options: Vec<FileOption>,
    table: Option<String>,
    formula: Option<String>,
    format: Option<Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileOption {
    id: String,
    name: String,
    color: u8,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileView {
    #[serde(default)]
    title: String,
    table: Option<String>,
    #[serde(default)]
    tabs: Vec<Map<String, Value>>,
    chart: Option<Value>,
}

fn refused(reason: impl std::fmt::Display) -> Error {
    Error::Refused(format!("the template file is wrong: {reason}"))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Named {
    Table,
    Field,
    Option,
}

#[derive(Default)]
struct Given(HashMap<String, (Named, String)>);

impl Given {
    fn set(&mut self, name: String, kind: Named, id: &str) -> Result<(), Error> {
        match self.0.insert(name.clone(), (kind, id.to_owned())) {
            None => Ok(()),
            Some(_) => Err(refused(format!("“{name}” is there twice"))),
        }
    }

    fn known(&self, name: &str) -> Result<(Named, &str), Error> {
        let known = self.0.get(name).map(|(kind, id)| (*kind, id.as_str()));
        known.ok_or_else(|| refused(format!("nothing is called “{name}”")))
    }

    fn id(&self, name: &str) -> Result<&str, Error> {
        self.known(name).map(|(_, id)| id)
    }

    fn table(&self, name: &str, place: &str) -> Result<BlockId, Error> {
        match self.known(name)? {
            (Named::Table, id) => Ok(BlockId::stored(id)),
            _ => Err(refused(format!(
                "{place} names “{name}”, which is no Table"
            ))),
        }
    }

    fn text(&self, text: &str) -> Result<String, Error> {
        if let Some(name) = text.strip_prefix('@') {
            return self.id(name).map(str::to_owned);
        }
        let mut parts = text.split("{@");
        let mut out = parts.next().unwrap_or_default().to_owned();
        for part in parts {
            let (name, rest) = part
                .split_once('}')
                .ok_or_else(|| refused(format!("“{text}” has an open brace")))?;
            out.push_str(&format!("{{{}}}{rest}", self.id(name)?));
        }
        Ok(out)
    }

    fn value(&self, value: &Value) -> Result<Value, Error> {
        Ok(match value {
            Value::String(text) => Value::String(self.text(text)?),
            Value::Array(items) => Value::Array(
                items
                    .iter()
                    .map(|item| self.value(item))
                    .collect::<Result<_, _>>()?,
            ),
            Value::Object(entries) => Value::Object(
                entries
                    .iter()
                    .map(|(key, value)| Ok((key.clone(), self.value(value)?)))
                    .collect::<Result<_, Error>>()?,
            ),
            other => other.clone(),
        })
    }

    fn typed<T: DeserializeOwned + Serialize>(&self, value: &Value) -> Result<T, Error> {
        let value = self.value(value)?;
        let typed: T = serde_json::from_value(value.clone()).map_err(refused)?;
        let known = serde_json::to_value(&typed).map_err(refused)?;
        match unknown_key(&value, &known) {
            Some(key) => Err(refused(format!("“{key}” means nothing here"))),
            None => Ok(typed),
        }
    }
}

pub(crate) fn unknown_key(given: &Value, known: &Value) -> Option<String> {
    match (given, known) {
        (Value::Object(given), Value::Object(known)) => {
            let unset = |value: &Value| {
                value.is_null() || *value == false || value.as_array().is_some_and(Vec::is_empty)
            };
            given.iter().find_map(|(key, value)| match known.get(key) {
                Some(known) => unknown_key(value, known),
                None => (!unset(value)).then(|| key.clone()),
            })
        }
        (Value::Array(given), Value::Array(known)) => given
            .iter()
            .zip(known)
            .find_map(|(given, known)| unknown_key(given, known)),
        _ => None,
    }
}

impl TemplateFile {
    pub(crate) fn parse(text: &str) -> Result<Self, Error> {
        serde_json::from_str(text).map_err(refused)
    }

    pub(crate) fn brings_automations(&self) -> bool {
        !self.automations.is_empty()
    }

    pub(crate) fn names(&self) -> (Vec<String>, Vec<String>) {
        let tables = self.tables.iter().map(|table| table.name.clone());
        let automations = self.automations.iter();
        let automations = automations.filter_map(|setup| Some(setup["name"].as_str()?.to_owned()));
        (tables.collect(), automations.collect())
    }

    pub(crate) fn definition(&self, device: &ActorId, id: PageId) -> Result<Definition, Error> {
        let mut given = Given::default();
        let mut tables = Vec::new();
        for table in &self.tables {
            tables.push(table.start(device, &mut given)?);
        }
        for (table, part) in self.tables.iter().zip(&mut tables) {
            table.finish(part, &given)?;
        }
        let page = PagePart {
            id,
            parent: None,
            title: self.title.clone(),
            icon: self.icon.clone(),
            spelling: None,
            template: false,
            doc: self.page(device, &given, &tables)?,
        };
        let mut automations = Vec::new();
        for setup in &self.automations {
            let setup = automation(setup, &given)?;
            let place = format!("the Automation “{}”", setup.name);
            for table in setup.tables() {
                is_table(&tables, table, &place)?;
            }
            automations.push(AutomationPart {
                area: AreaId::stored(""),
                setup,
                role: Template::CanEdit.id(),
            });
        }
        Ok(Definition {
            pages: vec![page],
            tables,
            automations,
            ..Definition::default()
        })
    }

    fn page(
        &self,
        device: &ActorId,
        given: &Given,
        tables: &[TablePart],
    ) -> Result<AutoCommit, Error> {
        let mut doc = root_map::document(root_map::PAGE, device);
        let mut order = Order::read(&doc);
        let mut last = None;
        for view in &self.views {
            let place = format!("the View “{}”", view.title);
            let (block, kind) = match (&view.table, &view.chart) {
                (Some(table), None) => (given.table(table, &place)?, BlockKind::Database),
                (None, Some(setup)) => {
                    let block = BlockId::new()?;
                    let setup = given.typed::<ChartSetup>(setup)?;
                    if let Some(ChartSource::Table(table)) = &setup.source {
                        is_table(tables, table, &place)?;
                    }
                    chart::create(&mut doc, &block)?;
                    chart::store(&mut doc, &block, &setup)?;
                    (block, BlockKind::Chart)
                }
                _ => return Err(refused("a View shows one Table or one chart")),
            };
            let sort = order.key_after(last.as_ref())?;
            let id = workspace_page::add_view(&mut doc, &mut order, sort, &block, kind, None)?;
            let entry = model::live(&doc, VIEWS, id.as_str()).ok_or(Error::NotFound)?;
            if !view.title.is_empty() {
                doc.put(&entry, TITLE, view.title.as_str())?;
            }
            if view.table.is_some() {
                tab::begin(&mut doc, &entry)?;
            }
            for setup in &view.tabs {
                let table = tables.iter().find(|part| part.id == block);
                let table = table.ok_or_else(|| refused("only a Table has tabs"))?;
                let setup = tab_setup(setup, given)?;
                tab::check(&database::live(&table.doc, &table.id)?, None, &setup)?;
                tab::add(&mut doc, &entry, Place::Last, &setup)?;
            }
            last = Some(id);
        }
        Ok(doc)
    }
}

fn is_table(tables: &[TablePart], table: &BlockId, place: &str) -> Result<(), Error> {
    match tables.iter().any(|part| part.id == *table) {
        true => Ok(()),
        false => Err(refused(format!("{place} names something that is no Table"))),
    }
}

fn tab_setup(given: &Map<String, Value>, names: &Given) -> Result<TabSetup, Error> {
    let layout = given.get("layout").cloned().unwrap_or(json!("Table"));
    let layout: Layout = serde_json::from_value(layout).map_err(refused)?;
    let mut whole = serde_json::to_value(TabSetup::of(layout)).map_err(refused)?;
    for (key, value) in given {
        whole[key] = value.clone();
    }
    names.typed(&whole)
}

fn automation(setup: &Value, given: &Given) -> Result<AutomationSetup, Error> {
    let mut setup = setup.clone();
    let steps = setup.get_mut("steps").and_then(Value::as_array_mut);
    for step in steps.into_iter().flatten() {
        if let Some(assign) = step.get_mut("Assign") {
            let task = assign.as_str().ok_or_else(|| {
                refused("an agent step names only its task, never a host, project or access")
            })?;
            *assign = serde_json::to_value(crate::Assign::open(task)).map_err(refused)?;
        }
    }
    given.typed(&setup)
}

impl FileTable {
    fn start(&self, device: &ActorId, given: &mut Given) -> Result<TablePart, Error> {
        let id = BlockId::new()?;
        given.set(self.id.clone(), Named::Table, id.as_str())?;
        let mut doc = root_map::document(root_map::TABLE, device);
        database::create(&mut doc, &id)?;
        for (at, field) in self.fields.iter().enumerate() {
            let made = match at {
                0 if field.kind != FieldKind::Text => {
                    return Err(refused(format!("“{}” does not start with a text", self.id)));
                }
                0 => {
                    let known = database::read(&doc, &id)?.ok_or(Error::NotFound)?;
                    let first = known.fields.first().ok_or(Error::NotFound)?.id.clone();
                    database::rename_field(&mut doc, &id, &first, &field.name)?;
                    first
                }
                _ => database::add_field(&mut doc, &id, Place::Last, &field.name, field.kind)?,
            };
            let name = format!("{}.{}", self.id, field.id);
            for option in &field.options {
                let color = option.color;
                let made = database::add_option(&mut doc, &id, &made, &option.name, color)?;
                let name = format!("{name}.{}", option.id);
                given.set(name, Named::Option, made.as_str())?;
            }
            given.set(name, Named::Field, made.as_str())?;
        }
        Ok(TablePart {
            parent: None,
            id,
            name: self.name.clone(),
            icon: self.icon.clone(),
            app: None,
            template: None,
            doc,
            pages: Vec::new(),
        })
    }

    fn finish(&self, part: &mut TablePart, given: &Given) -> Result<(), Error> {
        let (doc, table) = (&mut part.doc, &part.id);
        for field in &self.fields {
            let id = self.field(&field.id, given)?;
            if let Some(to) = &field.table {
                let place = format!("the field “{}.{}”", self.id, field.id);
                database::set_link(doc, table, &id, Some(&given.table(to, &place)?))?;
            }
            if let Some(formula) = &field.formula {
                database::set_formula(doc, table, &id, &given.text(formula)?)?;
            }
            if let Some(format) = &field.format {
                let format: NumberFormat = given.typed(format)?;
                database::set_format(doc, table, &id, &format)?;
            }
        }
        let mut index = database::Index::read(doc, table)?;
        for cells in &self.rows {
            let row: RowId = database::add_row(doc, &mut index, table, Place::Last)?;
            for (name, value) in cells {
                let field = self.field(name, given)?;
                let known = self.fields.iter().find(|field| field.id == *name);
                let kind = known.ok_or(Error::NotFound)?.kind;
                let cell = match (kind, value) {
                    (FieldKind::Text, Value::String(text)) => Cell::Text(text.clone()),
                    (FieldKind::Date, Value::String(date)) => Cell::Date(date.clone()),
                    (FieldKind::Checkbox, Value::Bool(on)) => Cell::Checkbox(*on),
                    (FieldKind::Number, Value::Number(number)) => {
                        Cell::Number(number.as_f64().ok_or(Error::WrongKind)?)
                    }
                    (FieldKind::Select, Value::String(option)) => {
                        let option = format!("{}.{name}.{option}", self.id);
                        Cell::Select(OptionId::stored(given.id(&option)?))
                    }
                    _ => return Err(refused(format!("“{name}” does not take {value}"))),
                };
                database::set_cell(doc, &mut index, table, &row, &field, &cell, (false, &[]))?;
            }
        }
        Ok(())
    }

    fn field(&self, name: &str, given: &Given) -> Result<FieldId, Error> {
        given
            .id(&format!("{}.{name}", self.id))
            .map(FieldId::stored)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_template_cannot_install_a_capability_set() {
        let mut file = serde_json::json!({"title":"Hiring","about":"","tables":[],"views":[]});
        assert!(TemplateFile::parse(&file.to_string()).is_ok());
        file["sets"] = serde_json::json!([{"servers":["mail"]}]);
        assert!(TemplateFile::parse(&file.to_string()).is_err());
    }
}
