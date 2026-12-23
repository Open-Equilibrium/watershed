use std::collections::HashMap;

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId, ReadDoc};
use serde::{Deserialize, Serialize};

use crate::Capability::{Apply, Read};
use crate::clock;
use crate::database::Database;
use crate::database_query;
use crate::liquid_template::Shipped;
use crate::model;
use crate::role::Scope;
use crate::store::Store;
use crate::values::{ids, without};
use crate::workspace::Written;
use crate::{
    Action, ActionId, Actor, AreaId, AutomationId, BlockId, Cell, Changed, Created, Document,
    Error, FieldId, FieldKind, Filter, Match, Mutation, Operation, OptionId, Origin, PageId,
    Permission, Place, RowId, Value, ValueChange, Workspace, database,
};

pub(crate) const AUTOMATIONS: &str = "automations";
pub(crate) const SETUP: &str = "setup";
pub(crate) const ON: &str = "on";
const ATTENTION: &str = "attention";
const LAST: &str = "last";
pub(crate) const ROLE: &str = "role";
pub(crate) const CAME_WITH: &str = "came_with";
const SWITCHED: &str = "switched";

pub const MAX_AUTOMATIONS: usize = 500;
pub const MAX_CONDITIONS: usize = 20;
pub const MAX_STEPS: usize = 20;
pub const MAX_AUTOMATION_TEXT: usize = 1_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Trigger {
    RowAdded(BlockId),
    FieldChanged(BlockId, FieldId),
    Clicked(BlockId, FieldId),
}

impl Trigger {
    pub fn table(&self) -> &BlockId {
        match self {
            Self::RowAdded(table) | Self::FieldChanged(table, _) | Self::Clicked(table, _) => table,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CellInput {
    Value(Cell),
    Trigger(FieldId),
    TriggerRow,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Step {
    Set {
        field: FieldId,
        value: Cell,
    },
    Change {
        field: FieldId,
        add: Cell,
        remove: Cell,
    },
    AddRow {
        table: BlockId,
        cells: Vec<(FieldId, CellInput)>,
    },
    CreatePage {
        template: PageId,
        area: AreaId,
        parent: Option<PageId>,
        title: Option<FieldId>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        row: bool,
    },
    Notify {
        message: String,
    },
    Assign(Box<crate::Assign>),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutomationSetup {
    pub name: String,
    pub trigger: Option<Trigger>,
    pub conditions: Vec<Filter>,
    pub steps: Vec<Step>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Attention {
    TableDeleted {
        name: String,
    },
    TemplateDeleted {
        name: String,
    },
    FieldRemoved {
        table: String,
        field: String,
    },
    OptionRemoved {
        table: String,
        field: String,
        option: String,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastRun {
    pub at: i64,
    pub set: usize,
    pub added: usize,
    pub notified: usize,
    #[serde(default)]
    pub pages: usize,
    #[serde(default)]
    pub kept: usize,
    #[serde(default)]
    pub assigned: usize,
}

pub(crate) struct Assigned {
    pub(crate) grant: Option<crate::AgentProfileId>,
    pub(crate) worker: crate::Worker,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Automation {
    pub id: AutomationId,
    pub setup: AutomationSetup,
    pub on: bool,
    pub attention: Option<Attention>,
    pub last: Option<LastRun>,
    pub owner: Option<BlockId>,
    pub role: crate::RoleId,
    pub template: Option<PageId>,
    pub came_with: Option<PageId>,
}

impl Automation {
    fn check_runs(&self) -> Result<(), Error> {
        match self.template {
            Some(_) => Err(Error::Refused(
                "an Automation in a template runs only in the Pages made from it".into(),
            )),
            None => Ok(()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ran {
    pub automation: AutomationId,
    pub name: String,
    pub notices: Vec<String>,
    pub changed: Vec<Changed>,
    pub outcome: Result<Option<ActionId>, Error>,
}

impl AutomationSetup {
    pub(crate) fn tables(&self) -> impl Iterator<Item = &BlockId> {
        self.trigger
            .iter()
            .map(Trigger::table)
            .chain(self.steps.iter().filter_map(|step| match step {
                Step::AddRow { table, .. } => Some(table),
                _ => None,
            }))
    }

    fn owner(&self) -> Option<BlockId> {
        let table = self.trigger.as_ref()?.table();
        self.tables()
            .all(|used| used == table)
            .then(|| table.clone())
    }

    fn remove_dependency(
        &mut self,
        table: &BlockId,
        field: &FieldId,
        option: Option<&OptionId>,
    ) -> bool {
        let own = self.trigger.as_ref().is_some_and(|t| t.table() == table);
        let removing_field = own && option.is_none();
        let mut used = removing_field
            && matches!(
                &self.trigger,
                Some(Trigger::FieldChanged(_, f) | Trigger::Clicked(_, f)) if f == field
            );
        if own {
            let count = self.conditions.len();
            self.conditions.retain_mut(|c| {
                if c.field != *field {
                    return true;
                }
                let (Some(option), Some(asked)) = (option, c.matches.values()) else {
                    return !option.is_none_or(|o| names(&c.matches, o));
                };
                let left = without(asked, option);
                if left != *asked {
                    used = true;
                    c.matches = c.matches.with_values(|_| left.clone());
                }
                left != Cell::Empty
            });
            used |= self.conditions.len() != count;
        }
        let count = self.steps.len();
        self.steps.retain_mut(|step| {
            match step {
                Step::Set { field: set, value } => {
                    if !own || set != field {
                        return true;
                    }
                    return option.is_some_and(|option| strip(value, option, &mut used));
                }
                Step::Change {
                    field: set,
                    add,
                    remove,
                } => {
                    if !own || set != field {
                        return true;
                    }
                    return option.is_some_and(|option| {
                        strip(add, option, &mut used);
                        strip(remove, option, &mut used);
                        *add != Cell::Empty || *remove != Cell::Empty
                    });
                }
                Step::AddRow { table: to, cells } => {
                    let before = cells.len();
                    cells.retain_mut(|(set, input)| {
                        let target = to == table
                            && set == field
                            && option.is_none_or(|o| !given(input, o, &mut used));
                        let source = removing_field
                            && matches!(input, CellInput::Trigger(from) if from == field);
                        !target && !source
                    });
                    used |= cells.len() != before;
                }
                Step::CreatePage {
                    title, row: false, ..
                } => {
                    if removing_field && title.as_ref() == Some(field) {
                        *title = None;
                        used = true;
                    }
                }
                Step::CreatePage { row: true, .. } => {}
                Step::Notify { message } => {
                    used |= removing_field && tokens(message).any(|token| token == field.as_str());
                }
                Step::Assign(assign) => {
                    if removing_field {
                        used |= tokens(&assign.task).any(|token| token == field.as_str());
                        if assign.field.as_ref() == Some(field) {
                            assign.field = None;
                            used = true;
                        }
                    }
                }
            }
            true
        });
        used || self.steps.len() != count
    }

    fn label_removed_field(&mut self, table: &BlockId, field: &FieldId, name: &str) {
        if self.trigger.as_ref().is_some_and(|t| t.table() == table) {
            for step in &mut self.steps {
                let text = match step {
                    Step::Notify { message } => message,
                    Step::Assign(assign) => &mut assign.task,
                    _ => continue,
                };
                *text = text.replace(&format!("{{{field}}}"), &format!("{{{name}}}"));
            }
        }
    }
}

fn chose(value: &Cell, option: &OptionId) -> bool {
    matches!(value, Cell::Select(chosen) if chosen == option)
}

fn strip(value: &mut Cell, option: &OptionId, used: &mut bool) -> bool {
    let left = without(value, option);
    if left == *value {
        return true;
    }
    *used = true;
    *value = left;
    *value != Cell::Empty
}

fn given(input: &mut CellInput, option: &OptionId, used: &mut bool) -> bool {
    match input {
        CellInput::Value(value) => strip(value, option, used),
        CellInput::Trigger(_) | CellInput::TriggerRow => true,
    }
}

fn copyable(kind: FieldKind) -> bool {
    matches!(
        kind,
        FieldKind::Text | FieldKind::Number | FieldKind::Date | FieldKind::Checkbox
    )
}

fn names(matches: &Match, option: &OptionId) -> bool {
    matches!(matches, Match::Is(value) | Match::IsNot(value) if chose(value, option))
}

fn token_at(text: &str, at: usize) -> Option<&str> {
    let id = text.get(at + 1..at + 33)?;
    (text.get(at + 33..at + 34) == Some("}") && FieldId::parse(id).is_some()).then_some(id)
}

pub(crate) fn fill(text: &str, value: impl Fn(&str) -> String) -> String {
    let mut filled = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('{') {
        filled.push_str(&rest[..at]);
        match token_at(rest, at) {
            Some(token) => {
                filled.push_str(&value(token));
                rest = &rest[at + 34..];
            }
            None => {
                filled.push('{');
                rest = &rest[at + 1..];
            }
        }
    }
    filled.push_str(rest);
    filled
}

pub(crate) fn tokens(message: &str) -> impl Iterator<Item = &str> {
    message
        .match_indices('{')
        .filter_map(|(at, _)| token_at(message, at))
}

pub(crate) fn encode<T: Serialize>(value: &T) -> Result<String, Error> {
    serde_json::to_string(value).map_err(|_| Error::WrongKind)
}

fn entry(doc: &AutoCommit, automation: &AutomationId) -> Result<ObjId, Error> {
    model::live(doc, AUTOMATIONS, automation.as_str()).ok_or(Error::NotFound)
}

fn written() -> Written {
    Written::new(Document::Workspace, Changed::Automations)
}

pub(crate) fn read(doc: &AutoCommit) -> Vec<Automation> {
    model::sorted(doc, AUTOMATIONS)
        .into_iter()
        .filter_map(|listed| from_entry(doc, listed))
        .collect()
}

fn from_entry(doc: &AutoCommit, listed: model::Entry) -> Option<Automation> {
    let setup: AutomationSetup = serde_json::from_str(listed.get(SETUP)?).ok()?;
    let template = setup.tables().find_map(|table| {
        let entry = model::entry(doc, model::TABLES, table.as_str())?;
        entry.get(model::TEMPLATE).map(PageId::stored)
    });
    Some(Automation {
        id: AutomationId::stored(&listed.id),
        owner: setup.owner(),
        on: listed.get(ON) == Some("true") && template.is_none(),
        attention: listed
            .get(ATTENTION)
            .and_then(|value| serde_json::from_str(value).ok()),
        last: listed
            .get(LAST)
            .and_then(|value| serde_json::from_str(value).ok()),
        role: listed
            .get(ROLE)
            .map_or_else(|| crate::Template::CanEdit.id(), crate::RoleId::stored),
        came_with: listed.get(CAME_WITH).map(PageId::stored),
        template,
        setup,
    })
}

fn check_size(setup: &AutomationSetup) -> Result<(), Error> {
    let long = |text: &str| text.chars().count() > MAX_AUTOMATION_TEXT;
    let long_message = |step: &Step| matches!(step, Step::Notify { message } if long(message));
    if long(&setup.name) {
        return Err(Error::TooLong);
    }
    if setup.conditions.len() > MAX_CONDITIONS || setup.steps.len() > MAX_STEPS {
        return Err(Error::TooMany);
    }
    if setup.steps.iter().any(long_message) {
        return Err(Error::TooLong);
    }
    Ok(())
}

fn check_condition(database: &Database, condition: &Filter) -> Result<(), Error> {
    if matches!(condition.matches, Match::Between(..) | Match::ThisRow) {
        return Err(Error::WrongKind);
    }
    if database.field(&condition.field)?.kind != FieldKind::Formula {
        return database_query::check_filter(database, condition);
    }
    match condition.matches {
        Match::Is(Cell::Number(number))
        | Match::IsNot(Cell::Number(number))
        | Match::Above(Cell::Number(number))
        | Match::Below(Cell::Number(number))
            if !number.is_finite() =>
        {
            Err(Error::WrongKind)
        }
        _ => Ok(()),
    }
}

impl<S: Store> Workspace<S> {
    pub fn automations(&mut self) -> Result<Vec<Automation>, Error> {
        let mut listed = read(self.doc(&Document::Workspace)?);
        for automation in &mut listed {
            automation.on = automation.on && self.armed(automation)?;
        }
        Ok(listed)
    }

    pub(crate) fn automation(&mut self, automation: &AutomationId) -> Result<Automation, Error> {
        let doc = self.doc(&Document::Workspace)?;
        let mut found = model::entry(doc, AUTOMATIONS, automation.as_str())
            .and_then(|listed| from_entry(doc, listed))
            .ok_or(Error::NotFound)?;
        found.on = found.on && self.armed(&found)?;
        Ok(found)
    }

    fn check(&mut self, setup: &AutomationSetup) -> Result<(), Error> {
        check_size(setup)?;
        let Some(trigger) = &setup.trigger else {
            return match setup.conditions.is_empty() && setup.steps.is_empty() {
                true => Ok(()),
                false => Err(Error::NotFound),
            };
        };
        let table = trigger.table();
        let template = self.table_template(table)?;
        for used in setup.tables() {
            if self.table_template(used)? != template {
                return Err(Error::Refused(
                    "an Automation uses either the Tables of one template or none of them".into(),
                ));
            }
        }
        let kind = |workspace: &mut Self, table: &BlockId, field: &FieldId| {
            database::field_kind(workspace.table_doc(table)?, table, field)
        };
        match trigger {
            Trigger::RowAdded(table) => {
                self.table_doc(table)?;
            }
            Trigger::FieldChanged(table, field) => {
                if matches!(
                    kind(self, table, field)?,
                    FieldKind::Formula | FieldKind::Button | FieldKind::Agent | FieldKind::Id
                ) {
                    return Err(Error::WrongKind);
                }
            }
            Trigger::Clicked(table, field) => {
                if kind(self, table, field)? != FieldKind::Button {
                    return Err(Error::WrongKind);
                }
            }
        }
        let database = database::live(self.table_doc(table)?, table)?;
        for condition in &setup.conditions {
            check_condition(&database, condition)?;
        }
        let assigning = |step: &&Step| matches!(step, Step::Assign(_));
        if setup.steps.iter().filter(assigning).count() > 1 {
            return Err(Error::TooMany);
        }
        for step in &setup.steps {
            match step {
                Step::Set { field, value } => self.check_value(table, field, value)?,
                Step::Change { field, add, remove } => {
                    let (kind, several) = database::holds(self.table_doc(table)?, table, field)?;
                    let chosen = !ids(add).is_empty() || !ids(remove).is_empty();
                    if kind != FieldKind::Select || !several || !chosen {
                        return Err(Error::WrongKind);
                    }
                    self.check_value(table, field, add)?;
                    self.check_value(table, field, remove)?;
                }
                Step::AddRow { table: to, cells } => {
                    self.table_doc(to)?;
                    if cells.len() > crate::MAX_FIELDS {
                        return Err(Error::TooMany);
                    }
                    for (field, input) in cells {
                        match input {
                            CellInput::Value(value) => self.check_value(to, field, value)?,
                            CellInput::Trigger(from) => {
                                let source = kind(self, table, from)?;
                                let target = kind(self, to, field)?;
                                if source != target || !copyable(target) {
                                    return Err(Error::WrongKind);
                                }
                            }
                            CellInput::TriggerRow => self.check_links(to, field, table)?,
                        }
                    }
                }
                Step::CreatePage {
                    template,
                    row: true,
                    ..
                } => {
                    self.area_of(template)?;
                }
                Step::CreatePage {
                    template,
                    area,
                    parent,
                    title,
                    row: false,
                } => {
                    self.template_origin(template)?;
                    if !self.areas()?.iter().any(|known| known.id == *area) {
                        return Err(Error::NotFound);
                    }
                    if let Some(parent) = parent
                        && self.area_of(parent)? != *area
                    {
                        return Err(Error::NotFound);
                    }
                    if let Some(field) = title
                        && kind(self, table, field)? != FieldKind::Text
                    {
                        return Err(Error::WrongKind);
                    }
                }
                Step::Notify { message } => {
                    self.check_tokens(table, message)?;
                }
                Step::Assign(assign) => {
                    assign.check()?;
                    self.check_tokens(table, &assign.task)?;
                    if let Some(access) = assign.access() {
                        self.role(&access.role)?;
                        if let Some(area) = &access.area
                            && !self.areas()?.iter().any(|known| known.id == *area)
                        {
                            return Err(Error::NotFound);
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn check_tokens(&mut self, table: &BlockId, text: &str) -> Result<(), Error> {
        for token in tokens(text) {
            let field = FieldId::stored(token);
            let kind = database::field_kind(self.table_doc(table)?, table, &field)
                .map_err(|_| Error::NotFound)?;
            if kind == FieldKind::Button {
                return Err(Error::NotFound);
            }
        }
        Ok(())
    }

    fn with_agent_field(
        &mut self,
        setup: &AutomationSetup,
        written: &mut Written,
    ) -> Result<AutomationSetup, Error> {
        let mut setup = setup.clone();
        let table = setup
            .trigger
            .as_ref()
            .map(|trigger| trigger.table().clone());
        for step in &mut setup.steps {
            let (Step::Assign(assign), Some(table)) = (step, &table) else {
                continue;
            };
            let database = self.database(table)?.ok_or(Error::NotFound)?;
            assign.field = match crate::assign::agent_field(&database) {
                Some(field) => Some(field),
                None => {
                    let names = database.fields.iter().map(|field| field.name.as_str());
                    let name = crate::assign::agent_name(names);
                    let doc = self.table_doc(table)?;
                    let kind = FieldKind::Agent;
                    written.touched.push(Document::Table(table.clone()));
                    written.changed.push(Changed::Table(table.clone()));
                    Some(database::add_field(doc, table, Place::Last, &name, kind)?)
                }
            };
        }
        Ok(setup)
    }

    fn check_links(&mut self, from: &BlockId, field: &FieldId, to: &BlockId) -> Result<(), Error> {
        match database::link_target(self.table_doc(from)?, from, field)? {
            Some(target) if target == *to => Ok(()),
            _ => Err(Error::WrongKind),
        }
    }

    fn check_value(&mut self, table: &BlockId, field: &FieldId, value: &Cell) -> Result<(), Error> {
        if let Cell::Text(text) | Cell::Date(text) = value
            && text.chars().count() > MAX_AUTOMATION_TEXT
        {
            return Err(Error::TooLong);
        }
        let doc = self.table_doc(table)?;
        let kind = database::check_cell(doc, table, field, value, 0)?;
        match (kind, value) {
            (FieldKind::Formula | FieldKind::Button | FieldKind::Agent, _)
            | (FieldKind::File, Cell::Files(_)) => Err(Error::WrongKind),
            _ => Ok(()),
        }
    }

    fn settled(&mut self, setup: &AutomationSetup) -> Result<AutomationSetup, Error> {
        check_size(setup)?;
        let mut setup = setup.clone();
        if let Some(trigger) = &setup.trigger
            && let Some(database) = self.database(trigger.table())?
        {
            database_query::numbered(&database, &mut setup.conditions)?;
        }
        self.check(&setup)?;
        Ok(setup)
    }

    pub(crate) fn write_create_automation(
        &mut self,
        setup: &AutomationSetup,
    ) -> Result<Written, Error> {
        let setup = self.settled(setup)?;
        let mut written = written();
        let on = setup.assigns().is_none();
        let setup = self.with_agent_field(&setup, &mut written)?;
        let doc = self.doc(&Document::Workspace)?;
        let id = crate::template_automation::insert(doc, &setup, &[], on)?;
        written.created = Some(crate::Created::Automation(id));
        Ok(written)
    }

    pub(crate) fn write_set_automation(
        &mut self,
        automation: &AutomationId,
        setup: &AutomationSetup,
    ) -> Result<Written, Error> {
        let setup = self.settled(setup)?;
        let mut written = written();
        let off = !self.automation(automation)?.on && setup.assigns().is_none();
        let setup = encode(&self.with_agent_field(&setup, &mut written)?)?;
        let doc = self.doc(&Document::Workspace)?;
        let entry = entry(doc, automation)?;
        doc.put(&entry, SETUP, setup)?;
        if off {
            doc.put(&entry, ON, false)?;
        }
        if doc.get(&entry, ATTENTION)?.is_some() {
            doc.delete(&entry, ATTENTION)?;
        }
        Ok(written)
    }

    pub(crate) fn write_automation_on(
        &mut self,
        automation: &AutomationId,
        on: bool,
    ) -> Result<Written, Error> {
        let stored = self.automation(automation)?;
        let mut written = written();
        if on {
            stored.check_runs()?;
            stored.setup.check_complete()?;
        }
        if on && stored.attention.is_some() {
            self.check(&stored.setup).map_err(|_| Error::NotAllowed)?;
        }
        let whole = match on {
            true => self.with_agent_field(&stored.setup, &mut written)?,
            false => stored.setup.clone(),
        };
        let doc = self.doc(&Document::Workspace)?;
        let entry = entry(doc, automation)?;
        if whole != stored.setup {
            doc.put(&entry, SETUP, encode(&whole)?)?;
        }
        if on && stored.attention.is_some() {
            doc.delete(&entry, ATTENTION)?;
        }
        if on && stored.came_with.is_some() {
            doc.delete(&entry, CAME_WITH)?;
        }
        doc.put(&entry, ON, on)?;
        if on && !stored.on && stored.setup.assigns().is_some() {
            doc.put(&entry, SWITCHED, ActionId::new()?.as_str())?;
        }
        Ok(written)
    }

    pub(crate) fn write_automation_role(
        &mut self,
        automation: &AutomationId,
        role: &crate::RoleId,
    ) -> Result<Written, Error> {
        self.role(role)?;
        let doc = self.doc(&Document::Workspace)?;
        let entry = entry(doc, automation)?;
        doc.put(&entry, ROLE, role.as_str())?;
        Ok(written())
    }

    fn require_area(
        &mut self,
        automation: &Automation,
        area: &AreaId,
        capability: crate::Capability,
    ) -> Result<(), Error> {
        if self.allows_area(&automation.role, area)?.allows(capability) {
            Ok(())
        } else {
            Err(Error::Denied {
                capability,
                table: self.scope_name(&Scope::Area(area.clone()))?,
            })
        }
    }

    pub(crate) fn permitted(
        &mut self,
        automation: &Automation,
        table: &BlockId,
    ) -> Result<(), Error> {
        let mut needs = vec![(Read, table.clone())];
        for step in &automation.setup.steps {
            match step {
                Step::Set { .. } | Step::Change { .. } => needs.push((Apply, table.clone())),
                Step::AddRow { table: to, .. } => {
                    needs.push((Apply, to.clone()));
                }
                Step::CreatePage {
                    template,
                    area,
                    row,
                    ..
                } => {
                    if *row {
                        needs.push((Apply, table.clone()));
                    } else {
                        self.require_area(automation, area, Apply)?;
                    }
                    let Shipped::Page(template) = self.template_origin(template)? else {
                        continue;
                    };
                    let from = self.area_of(&template)?;
                    self.require_area(automation, &from, Read)?;
                    for page in self.pages_of_template(&template)? {
                        for shown in self.views(&page, 0, usize::MAX)? {
                            for table in shown.tables() {
                                if self.table_template(table)?.is_none() {
                                    needs.push((Apply, table.clone()));
                                }
                            }
                        }
                    }
                }
                Step::Notify { .. } | Step::Assign(_) => {}
            }
        }
        for (capability, table) in needs {
            if !self.allows(&automation.role, &table)?.allows(capability) {
                return Err(Error::Denied {
                    capability,
                    table: self.table_name(&table)?.unwrap_or_default(),
                });
            }
        }
        Ok(())
    }

    pub(crate) fn write_remove_automation(
        &mut self,
        automation: &AutomationId,
    ) -> Result<Written, Error> {
        let doc = self.doc(&Document::Workspace)?;
        let entry = entry(doc, automation)?;
        model::mark_deleted(doc, &entry)?;
        Ok(written())
    }

    pub(crate) fn option_removed(
        &mut self,
        table: &BlockId,
        field: &FieldId,
        option: &OptionId,
        written: &mut Written,
    ) -> Result<(), Error> {
        self.repair_automations(table, field, Some(option), written)
    }

    pub(crate) fn field_removed(
        &mut self,
        table: &BlockId,
        field: &FieldId,
        written: &mut Written,
    ) -> Result<(), Error> {
        self.repair_automations(table, field, None, written)
    }

    fn repair_automations(
        &mut self,
        table: &BlockId,
        field: &FieldId,
        option: Option<&OptionId>,
        written: &mut Written,
    ) -> Result<(), Error> {
        let mut related = self.automations()?;
        related.retain_mut(|a| a.setup.remove_dependency(table, field, option));
        if related.is_empty() {
            return Ok(());
        }
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        let known = database.fields.iter().find(|f| f.id == *field);
        let name = known.map_or("", |f| f.name.as_str());
        let attention = match option {
            Some(option) => Attention::OptionRemoved {
                table: database.name.clone(),
                field: name.into(),
                option: known
                    .ok_or(Error::NotFound)?
                    .options
                    .iter()
                    .find(|o| o.id == *option)
                    .map(|o| o.name.clone())
                    .unwrap_or_default(),
            },
            None => Attention::FieldRemoved {
                table: database.name.clone(),
                field: name.into(),
            },
        };
        let doc = self.doc(&Document::Workspace)?;
        for mut automation in related {
            if option.is_none() {
                automation.setup.label_removed_field(table, field, name);
            }
            let entry = entry(doc, &automation.id)?;
            doc.put(&entry, SETUP, encode(&automation.setup)?)?;
            turn_off(doc, &entry, &attention)?;
        }
        written.touched.push(Document::Workspace);
        written.changed.push(Changed::Automations);
        Ok(())
    }

    pub(crate) fn table_deleted(
        &mut self,
        table: &BlockId,
        database: &crate::Database,
        written: &mut Written,
    ) -> Result<(), Error> {
        let attention = Attention::TableDeleted {
            name: database.name.clone(),
        };
        let doc = self.doc(&Document::Workspace)?;
        let mut touched = false;
        for automation in read(doc) {
            if !automation.setup.tables().any(|used| used == table) {
                continue;
            }
            let entry = entry(doc, &automation.id)?;
            if automation.owner.as_ref() == Some(table) {
                model::mark_deleted(doc, &entry)?;
            } else {
                let mut setup = automation.setup;
                for field in &database.fields {
                    if setup.remove_dependency(table, &field.id, None) {
                        setup.label_removed_field(table, &field.id, &field.name);
                    }
                }
                setup
                    .steps
                    .retain(|step| !matches!(step, Step::AddRow { table: to, .. } if to == table));
                doc.put(&entry, SETUP, encode(&setup)?)?;
                turn_off(doc, &entry, &attention)?;
            }
            touched = true;
        }
        if touched {
            written.changed.push(Changed::Automations);
        }
        Ok(())
    }

    pub(crate) fn template_deleted(
        &mut self,
        deleted: &[(PageId, String)],
        written: &mut Written,
    ) -> Result<(), Error> {
        let doc = self.doc(&Document::Workspace)?;
        let mut touched = false;
        for automation in read(doc) {
            let gone = automation.setup.steps.iter().find_map(|step| match step {
                Step::CreatePage { template, .. } => deleted
                    .iter()
                    .find(|(page, _)| page == template)
                    .map(|(_, name)| name.clone()),
                _ => None,
            });
            let Some(name) = gone else { continue };
            let entry = entry(doc, &automation.id)?;
            turn_off(doc, &entry, &Attention::TemplateDeleted { name })?;
            touched = true;
        }
        if touched {
            written.touched.push(Document::Workspace);
            written.changed.push(Changed::Automations);
        }
        Ok(())
    }

    fn triggered(&mut self, trigger: &Trigger) -> Vec<Automation> {
        let mut listed = self.automations().unwrap_or_default();
        listed.retain(|automation| {
            automation.on
                && automation.attention.is_none()
                && automation.setup.trigger.as_ref() == Some(trigger)
        });
        listed
    }

    pub(crate) fn stays_quiet(&mut self, actor: &Actor, fired: &[(Trigger, RowId)]) -> bool {
        !starts_automations(actor)
            && fired.iter().any(|(trigger, row)| {
                self.triggered(trigger)
                    .iter()
                    .any(|automation| self.meets(&automation.setup, row) == Ok(true))
            })
    }

    pub(crate) fn run_fired(
        &mut self,
        actor: &Actor,
        fired: &[(Trigger, RowId)],
        cause: &ActionId,
    ) -> Vec<Ran> {
        if !starts_automations(actor) {
            return Vec::new();
        }
        fired
            .iter()
            .flat_map(|(trigger, row)| self.run_triggered(trigger, row, Some(cause)))
            .collect()
    }

    fn run_triggered(
        &mut self,
        trigger: &Trigger,
        row: &RowId,
        cause: Option<&ActionId>,
    ) -> Vec<Ran> {
        let mut ran = Vec::new();
        for automation in self.triggered(trigger) {
            match self.meets(&automation.setup, row) {
                Ok(true) => ran.push(self.run(&automation, row, cause.cloned())),
                Ok(false) => {}
                Err(error) => ran.push(Ran {
                    automation: automation.id,
                    name: automation.setup.name,
                    notices: Vec::new(),
                    changed: Vec::new(),
                    outcome: Err(error),
                }),
            }
        }
        ran
    }

    pub(crate) fn meets(&mut self, setup: &AutomationSetup, row: &RowId) -> Result<bool, Error> {
        let Some(trigger) = &setup.trigger else {
            return Ok(false);
        };
        let (_, index) = self.database_index(trigger.table())?;
        if index.cells(row).is_none() {
            return Ok(false);
        }
        if setup.conditions.is_empty() {
            return Ok(true);
        }
        let database = self.database(trigger.table())?.ok_or(Error::NotFound)?;
        for condition in &setup.conditions {
            database.field(&condition.field)?;
            match check_condition(&database, &database_query::trimmed(&database, condition)) {
                Ok(()) | Err(Error::NotFound) => {}
                Err(error) => return Err(error),
            }
        }
        let shown = self.calculated_row(trigger.table(), row)?;
        Ok(setup
            .conditions
            .iter()
            .all(|condition| match shown.computed(&condition.field) {
                Some(Value::Error(_)) => false,
                Some(value) => database_query::matches(
                    database_query::value_cell(value).as_ref(),
                    &condition.matches,
                ),
                None => database_query::matches(shown.cell(&condition.field), &condition.matches),
            }))
    }

    pub fn press(
        &mut self,
        actor: &Actor,
        table: &BlockId,
        row: &RowId,
        field: &FieldId,
    ) -> Result<Vec<Ran>, Error> {
        self.permit(actor)?;
        if database::field_kind(self.table_doc(table)?, table, field)? != FieldKind::Button {
            return Err(Error::NotFound);
        }
        let (_, index) = self.database_index(table)?;
        index.cells(row).ok_or(Error::NotFound)?;
        let trigger = Trigger::Clicked(table.clone(), field.clone());
        Ok(self.run_triggered(&trigger, row, None))
    }

    pub fn test(&mut self, actor: &Actor, automation: &AutomationId) -> Result<Ran, Error> {
        self.permit(actor)?;
        let automation = self.automation(automation)?;
        automation.check_runs()?;
        automation.setup.check_complete()?;
        let (_, row) = self.test_row(&automation)?;
        if automation.setup.assigns().is_some() {
            return Ok(self.run_start(&automation, &row, None, true));
        }
        Ok(self.run_steps(&automation, &row, None, None))
    }

    pub fn test_without_agent(
        &mut self,
        actor: &Actor,
        automation: &AutomationId,
    ) -> Result<Ran, Error> {
        self.permit(actor)?;
        let automation = self.automation(automation)?;
        let (_, row) = self.test_row(&automation)?;
        Ok(self.run_steps(&automation, &row, None, None))
    }

    pub(crate) fn test_row(&mut self, automation: &Automation) -> Result<(BlockId, RowId), Error> {
        automation.check_runs()?;
        let trigger = automation.setup.trigger.as_ref();
        let table = trigger.ok_or(Error::NotFound)?.table().clone();
        self.table_doc(&table)?;
        let (_, index) = self.database_index(&table)?;
        let row = index.rows.last().ok_or(Error::NotFound)?.id.clone();
        Ok((table, row))
    }

    fn run(&mut self, automation: &Automation, row: &RowId, cause: Option<ActionId>) -> Ran {
        match automation.setup.assigns() {
            Some(_) => self.run_start(automation, row, cause, false),
            None => self.run_steps(automation, row, cause, None),
        }
    }

    fn run_start(
        &mut self,
        automation: &Automation,
        row: &RowId,
        cause: Option<ActionId>,
        test: bool,
    ) -> Ran {
        let trigger = automation.setup.trigger.as_ref();
        let table = trigger.map(|trigger| trigger.table().clone());
        let outcome = table.ok_or(Error::NotFound).and_then(|table| {
            self.permitted(automation, &table)?;
            self.ask_start(automation, &table, row, cause, test)
        });
        Ran {
            automation: automation.id.clone(),
            name: automation.setup.name.clone(),
            notices: Vec::new(),
            changed: match outcome {
                Ok(()) => vec![Changed::Starts],
                Err(_) => Vec::new(),
            },
            outcome: outcome.map(|()| None),
        }
    }

    pub(crate) fn run_steps(
        &mut self,
        automation: &Automation,
        row: &RowId,
        cause: Option<ActionId>,
        assigned: Option<&Assigned>,
    ) -> Ran {
        let mut notices = Vec::new();
        let mut changed = Vec::new();
        let outcome = self.steps(automation, row, cause, assigned, &mut notices, &mut changed);
        if outcome.is_err() {
            self.rollback();
            notices.clear();
            changed.clear();
        }
        Ran {
            automation: automation.id.clone(),
            name: automation.setup.name.clone(),
            notices,
            changed,
            outcome: outcome.map(Some),
        }
    }

    fn steps(
        &mut self,
        automation: &Automation,
        row: &RowId,
        cause: Option<ActionId>,
        assigned: Option<&Assigned>,
        notices: &mut Vec<String>,
        changed: &mut Vec<Changed>,
    ) -> Result<ActionId, Error> {
        let table = automation
            .setup
            .trigger
            .as_ref()
            .ok_or(Error::NotFound)?
            .table()
            .clone();
        self.permitted(automation, &table)?;
        let mut touched = vec![Document::Workspace];
        let mut last = LastRun {
            at: clock::now_ms() / 1000,
            ..LastRun::default()
        };
        let triggering = self
            .database_index(&table)?
            .1
            .cells(row)
            .cloned()
            .unwrap_or_default();
        let mut made: Vec<(Mutation, Written)> = Vec::new();
        let role = Permission::Role(automation.role.clone());
        for step in &automation.setup.steps {
            match step {
                Step::Set { field, value } => {
                    self.write_set_cell(&table, row, field, value)?;
                    last.set += 1;
                    touched.push(Document::Table(table.clone()));
                    changed.push(Changed::Table(table.clone()));
                    let set = Mutation::SetCell {
                        block: table.clone(),
                        row: row.clone(),
                        field: field.clone(),
                        value: value.clone(),
                    };
                    made.push((set, Written::default()));
                }
                Step::Change { field, add, remove } => {
                    let change = ValueChange {
                        field: field.clone(),
                        add: add.clone(),
                        remove: remove.clone(),
                    };
                    self.write_change_values(&table, row, &change)?;
                    last.set += 1;
                    touched.push(Document::Table(table.clone()));
                    changed.push(Changed::Table(table.clone()));
                }
                Step::AddRow { table: to, cells } => {
                    self.table_doc(to)?;
                    let (doc, index) = self.database_index(to)?;
                    let added = database::add_row(doc, index, to, Place::Last)?;
                    let mut filled = Vec::with_capacity(cells.len());
                    for (field, input) in cells {
                        let own;
                        let value = match input {
                            CellInput::Value(value) => value,
                            CellInput::Trigger(from) => {
                                triggering.get(from.as_str()).unwrap_or(&Cell::Empty)
                            }
                            CellInput::TriggerRow => {
                                self.check_links(to, field, &table)?;
                                own = Cell::Links(vec![row.clone()]);
                                &own
                            }
                        };
                        self.write_set_cell(to, &added, field, value)?;
                        filled.push((field.clone(), value.clone()));
                    }
                    last.added += 1;
                    touched.push(Document::Table(to.clone()));
                    changed.push(Changed::Table(to.clone()));
                    let add = Mutation::AddRow {
                        block: to.clone(),
                        place: Place::Last,
                        cells: filled,
                    };
                    let written = Written {
                        created: Some(Created::Row(added)),
                        ..Written::default()
                    };
                    made.push((add, written));
                }
                Step::CreatePage {
                    template,
                    row: true,
                    ..
                } => {
                    let Some((fill, written)) = self.fill_row_page(&table, row, template)? else {
                        last.kept += 1;
                        continue;
                    };
                    last.pages += 1;
                    touched.extend(written.touched.iter().cloned());
                    changed.extend(written.changed.iter().cloned());
                    made.push((fill, written));
                }
                Step::CreatePage {
                    template,
                    area,
                    parent,
                    title,
                    row: false,
                } => {
                    let title =
                        title
                            .as_ref()
                            .and_then(|field| match triggering.get(field.as_str()) {
                                Some(Cell::Text(text)) if !text.is_empty() => Some(text.as_str()),
                                _ => None,
                            });
                    let mut written =
                        self.create_page_from(area, parent.as_ref(), template, title, None)?;
                    self.mark_row_pages(&mut written)?;
                    let create = Mutation::CreatePageFrom {
                        id: None,
                        title: title.map(str::to_owned),
                        area: area.clone(),
                        parent: parent.clone(),
                        template: template.clone(),
                    };
                    last.pages += 1;
                    touched.extend(written.touched.iter().cloned());
                    changed.extend(written.changed.iter().cloned());
                    made.push((create, written));
                }
                Step::Notify { message } => {
                    notices.push(self.render(&role, &table, row, message)?);
                    last.notified += 1;
                }
                Step::Assign(assign) => {
                    let Some(Assigned { grant, worker }) = assigned else {
                        continue;
                    };
                    let database = self.database(&table)?.ok_or(Error::NotFound)?;
                    let field = crate::assign::agent_field(&database).ok_or(Error::NotFound)?;
                    let (doc, index) = self.database_index(&table)?;
                    database::set_worker(doc, index, &table, row, &field, worker)?;
                    touched.push(Document::Table(table.clone()));
                    changed.push(Changed::Table(table.clone()));
                    if let (Some(profile), Some(access)) = (grant, assign.access()) {
                        self.write_allow_agent_grant(
                            &worker.host,
                            &worker.thread,
                            profile,
                            &access.role,
                            access.area.as_ref(),
                            None,
                        )?;
                        changed.push(Changed::Workspace);
                    } else if worker.agent.is_none()
                        && self.granted(&worker.host, &worker.thread)?
                    {
                        self.write_agent_grant_state(
                            &worker.host,
                            &worker.thread,
                            crate::GrantState::Revoked,
                        )?;
                        self.end_unlive_checks();
                        changed.push(Changed::Workspace);
                    }
                    last.assigned += 1;
                }
            }
        }
        let mut writes = Vec::new();
        for (mutation, written) in &made {
            writes.extend(self.index_writes(mutation, written, None)?);
        }
        self.refresh_shown_values(&mut touched, changed, &mut writes)?;
        let doc = self.doc(&Document::Workspace)?;
        let entry = entry(doc, &automation.id)?;
        doc.put(&entry, LAST, encode(&last)?)?;
        changed.push(Changed::Automations);
        changed.dedup();
        self.record_run(&automation.id, role, cause, touched, writes)
    }

    pub(crate) fn record_run(
        &mut self,
        automation: &AutomationId,
        permission: Permission,
        cause: Option<ActionId>,
        mut touched: Vec<Document>,
        writes: Vec<crate::IndexWrite>,
    ) -> Result<ActionId, Error> {
        touched.sort_by_key(Document::key);
        touched.dedup();
        let id = ActionId::new()?;
        self.stamp_new_apps(&id)?;
        let action = Action {
            id: id.clone(),
            actor: Actor::Automation(automation.clone()),
            origin: Origin::Automation,
            permission,
            operation: Operation::Run {
                automation: automation.clone(),
                cause,
            },
            changes: Vec::new(),
            heads: Vec::new(),
            at: 0,
            approver: None,
            quiet: false,
        };
        self.record(action, &touched, Vec::new(), writes)?;
        Ok(id)
    }

    fn render(
        &mut self,
        role: &Permission,
        table: &BlockId,
        row: &RowId,
        message: &str,
    ) -> Result<String, Error> {
        let mut values: HashMap<_, _> = tokens(message).map(|id| (id, String::new())).collect();
        if values.is_empty() {
            return Ok(message.to_string());
        }
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        let hidden = self.hidden_fields(role, table, &database, &[])?;
        let mut shown = self.calculated_row(table, row)?;
        self.link_names(table, std::slice::from_mut(&mut shown))?;
        for field in &database.fields {
            let Some(text) = values.get_mut(field.id.as_str()) else {
                continue;
            };
            *text = match hidden.contains(&field.id) {
                true => "hidden".to_owned(),
                false => field_text(field, &shown),
            };
        }
        Ok(fill(message, |id| {
            values.get(id).cloned().unwrap_or_default()
        }))
    }
}

pub(crate) fn field_text(field: &crate::Field, shown: &crate::Row) -> String {
    match field.kind {
        FieldKind::Link => shown
            .links
            .iter()
            .find(|(id, _)| *id == field.id)
            .map(|(_, linked)| database::joined(linked))
            .unwrap_or_default(),
        FieldKind::Formula => shown
            .computed(&field.id)
            .map(ToString::to_string)
            .unwrap_or_default(),
        _ => crate::calculation::value_of(shown.cell(&field.id), field).to_string(),
    }
}

fn starts_automations(actor: &Actor) -> bool {
    matches!(actor, Actor::Person(_))
}

fn turn_off(doc: &mut AutoCommit, entry: &ObjId, attention: &Attention) -> Result<(), Error> {
    doc.put(entry, ON, false)?;
    doc.put(entry, ATTENTION, encode(attention)?)?;
    Ok(())
}
