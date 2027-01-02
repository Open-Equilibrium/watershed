use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;
use std::slice;

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId, ReadDoc};
use serde::{Deserialize, Serialize};

use liquid_channel::MAX_CHANGE_BYTES;

use crate::Capability::{Apply, Read};
use crate::agent_grant::{HostLink, Through};
use crate::change_rows::{self, PlannedRow};
use crate::clock;
use crate::database_query;
use crate::fill::{Asked, Fill, Filled};
use crate::local_model::Answer;
use crate::model;
use crate::role::Scope;
use crate::store::Store;
use crate::template_automation::Copying;
use crate::values::{ids, without};
use crate::waiting_run::WaitingRun;
use crate::workspace::Written;
use crate::{
    Action, ActionId, Actor, AreaId, AutomationId, AutomationStep, BlockId, Broken, Cell,
    ChangeRows, Changed, ChosenPairing, Created, Document, Error, FieldId, FieldKind, Filter,
    Limit, Match, Mutation, Operation, OptionId, Origin, OutsideState, PageId, Permission, Place,
    RowId, Skipped, StepKind, ValueChange, Workspace, database,
};

pub(crate) const AUTOMATIONS: &str = "automations";
pub(crate) const SETUP: &str = "setup";
pub(crate) const ON: &str = "on";
pub(crate) const ATTENTION: &str = "attention";
pub(crate) const LAST: &str = "last";
pub(crate) const ROLE: &str = "role";
pub(crate) const CAME_WITH: &str = "came_with";
const SWITCHED: &str = "switched";

pub const MAX_AUTOMATIONS: usize = 500;
pub const MAX_CONDITIONS: usize = 20;
pub const MAX_STEPS: usize = 20;
pub const MAX_AUTOMATION_TEXT: usize = 1_000;

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Repeat {
    Daily,
    Weekdays,
    Weekly(u8),
    Monthly(u8),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Trigger {
    DateComes(BlockId, FieldId, u16),
    TimeComes(BlockId, u16, Repeat),
    RowAdded(BlockId),
    FieldChanged(BlockId, FieldId),
    Clicked(BlockId, FieldId),
}

impl Trigger {
    pub fn table(&self) -> &BlockId {
        match self {
            Self::DateComes(table, ..)
            | Self::TimeComes(table, ..)
            | Self::RowAdded(table)
            | Self::FieldChanged(table, _)
            | Self::Clicked(table, _) => table,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CellInput {
    Value(Cell),
    Trigger(FieldId),
    TriggerRow,
}

impl CellInput {
    pub(crate) fn copies_text(&self, value: &Cell) -> bool {
        matches!(self, Self::Trigger(_))
            && matches!(value, Cell::Text(text) | Cell::Date(text) if !text.is_empty())
    }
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
    ChangeRows(Box<ChangeRows>),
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
    Fill(Box<Fill>),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutomationSetup {
    pub name: String,
    pub trigger: Option<Trigger>,
    pub conditions: Vec<Filter>,
    pub steps: Vec<AutomationStep>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub outside: bool,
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
    FieldChanged {
        table: String,
        field: String,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastRun {
    pub at: i64,
    pub set: usize,
    pub added: usize,
    #[serde(default, skip_serializing_if = "is_none")]
    pub changed: usize,
    pub notified: usize,
    pub pages: usize,
    pub kept: usize,
    pub assigned: usize,
    #[serde(default, skip_serializing_if = "is_none")]
    pub threads: usize,
    pub skipped: usize,
    pub filled: usize,
    pub unsure: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<ActionId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stopped: Option<Broken>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<crate::RunFailure>,
}

fn is_none(count: &usize) -> bool {
    *count == 0
}

pub(crate) struct Changing {
    pub(crate) step: usize,
    pub(crate) count: usize,
    pub(crate) fields: Vec<crate::Field>,
    pub(crate) rows: Vec<PlannedRow>,
}

#[derive(Default)]
pub(crate) struct Told {
    pub(crate) manual: bool,
    pub(crate) id: Option<ActionId>,
    pub(crate) cause: Option<ActionId>,
    pub(crate) skipped: Vec<Skipped>,
    pub(crate) stopped: Option<Broken>,
    pub(crate) run: Option<ActionId>,
    pub(crate) filled: Option<Filled>,
}

pub(crate) struct Assigned {
    pub(crate) id: ActionId,
    pub(crate) grant: Option<crate::AgentProfileId>,
    pub(crate) over: Option<HostLink>,
    pub(crate) pairing: Option<String>,
    pub(crate) worker: crate::Worker,
}

#[derive(Clone, Copy, Default)]
pub(crate) enum Given<'a> {
    #[default]
    Nothing,
    Plan,
    Worker(&'a Assigned),
    Answers(&'a Asked, &'a [Answer]),
}

pub(crate) enum Halt {
    Start(usize),
    Ask(usize, Vec<FieldId>),
    Open(usize, Vec<FieldId>),
}

#[derive(Clone, Default)]
pub(crate) struct Course {
    pub(crate) id: Option<String>,
    pub(crate) run: Option<ActionId>,
    pub(crate) scheduled: Option<ActionId>,
    pub(crate) from: usize,
    pub(crate) until: Option<usize>,
    pub(crate) cause: Option<ActionId>,
    pub(crate) press: Option<ActionId>,
    pub(crate) test: bool,
    pub(crate) alone: bool,
    pub(crate) question: u64,
    pub(crate) open: Vec<FieldId>,
    pub(crate) filled: Vec<FieldId>,
    pub(crate) waited: Option<Box<WaitingRun>>,
    pub(crate) groups: Option<Rc<crate::shared_start::Groups>>,
}

impl Course {
    fn first(&self) -> Option<&ActionId> {
        self.run.as_ref().or(self.scheduled.as_ref())
    }
}

pub(crate) struct Run<'a> {
    automation: &'a Automation,
    table: BlockId,
    row: &'a RowId,
    given: Given<'a>,
    manual: bool,
    alone: bool,
    notices: Vec<String>,
    changed: Vec<Changed>,
    touched: Vec<Document>,
    made: Vec<(Mutation, Written)>,
    pub(crate) last: LastRun,
    filled: Option<Filled>,
    open: Vec<FieldId>,
    pub(crate) skipped: Vec<Skipped>,
    pub(crate) waiting: Vec<(usize, Vec<FieldId>)>,
    pub(crate) changing: Vec<Changing>,
    room: usize,
}

impl<'a> Run<'a> {
    pub(crate) fn new(
        automation: &'a Automation,
        table: BlockId,
        row: &'a RowId,
        given: Given<'a>,
        course: &Course,
    ) -> Self {
        let earlier = automation.last.clone().filter(|last| last.run.is_some());
        let earlier = earlier.filter(|last| last.run.as_ref() == course.first());
        Self {
            automation,
            table,
            row,
            given,
            manual: course.test || matches!(automation.setup.trigger, Some(Trigger::Clicked(..))),
            alone: course.alone,
            notices: Vec::new(),
            changed: Vec::new(),
            touched: vec![Document::Workspace],
            made: Vec::new(),
            last: LastRun {
                at: clock::now_ms() / 1000,
                ..earlier.unwrap_or_default()
            },
            filled: None,
            open: course.open.clone(),
            skipped: Vec::new(),
            waiting: Vec::new(),
            changing: Vec::new(),
            room: MAX_CHANGE_BYTES,
        }
    }

    fn carry(&self, course: &mut Course) {
        course.open.clone_from(&self.open);
        for filled in self.filled.iter().flat_map(|filled| &filled.fields) {
            if !course.filled.contains(filled) {
                course.filled.push(filled.clone());
            }
        }
    }

    fn idle(&self) -> bool {
        self.touched.len() == 1 && self.notices.is_empty() && self.skipped.is_empty()
    }

    pub(crate) fn go_to(&mut self, row: &'a RowId, given: Given<'a>, open: &[FieldId]) {
        (self.row, self.given) = (row, given);
        self.open = open.to_vec();
    }

    pub(crate) fn settle_changed(&mut self) {
        let mut known = Vec::with_capacity(self.changed.len());
        for changed in std::mem::take(&mut self.changed) {
            if !known.contains(&changed) {
                known.push(changed);
            }
        }
        self.changed = known;
    }

    pub(crate) fn touch(&mut self, table: &BlockId) {
        self.touched.push(Document::Table(table.clone()));
        self.changed.push(Changed::Table(table.clone()));
    }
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
    pub(crate) switched: Option<String>,
    pub pairing: ChosenPairing,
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
            .chain(self.steps.iter().filter_map(|step| match &step.act {
                Step::AddRow { table, .. } => Some(table),
                Step::ChangeRows(change) => Some(&change.table),
                _ => None,
            }))
    }

    pub(crate) fn drops_conditions(&self, before: &Self) -> bool {
        self.trigger.as_ref().map(Trigger::table) != before.trigger.as_ref().map(Trigger::table)
            && self.filters().count() < before.filters().count()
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
                Some(Trigger::DateComes(_,f,_) | Trigger::FieldChanged(_, f) | Trigger::Clicked(_, f)) if f == field
            );
        if own {
            used |= drop_asked(&mut self.conditions, field, option);
        }
        let count = self.steps.len();
        self.steps.retain_mut(|step| {
            if own {
                used |= drop_asked(&mut step.only_if, field, option);
            }
            match &mut step.act {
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
                Step::ChangeRows(change) => {
                    return change.drop_used((table, field), option, own, &mut used);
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
                Step::Fill(fill) => {
                    if removing_field && fill.drop_field(field) {
                        used = true;
                        return !fill.read.is_empty() && !fill.fill.is_empty();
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
                let text = match &mut step.act {
                    Step::Notify { message } => message,
                    Step::Assign(assign) => &mut assign.task,
                    Step::Fill(fill) => &mut fill.instruction,
                    _ => continue,
                };
                *text = text.replace(&format!("{{{field}}}"), &format!("{{{name}}}"));
            }
        }
    }
}

fn drop_asked(conditions: &mut Vec<Filter>, field: &FieldId, option: Option<&OptionId>) -> bool {
    let count = conditions.len();
    let mut used = false;
    conditions.retain_mut(|c| {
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
    used || conditions.len() != count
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

pub(crate) fn given(input: &mut CellInput, option: &OptionId, used: &mut bool) -> bool {
    match input {
        CellInput::Value(value) => strip(value, option, used),
        CellInput::Trigger(_) | CellInput::TriggerRow => true,
    }
}

pub(crate) fn copyable(kind: FieldKind) -> bool {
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

pub(crate) fn fill(text: &str, mut value: impl FnMut(&str) -> String) -> String {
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

pub(crate) fn template_of(doc: &AutoCommit, setup: &AutomationSetup) -> Option<PageId> {
    setup.tables().find_map(|table| {
        let entry = model::entry(doc, model::TABLES, table.as_str())?;
        entry.get(model::TEMPLATE).map(PageId::stored)
    })
}

fn from_entry(doc: &AutoCommit, listed: model::Entry) -> Option<Automation> {
    let mut setup: AutomationSetup = serde_json::from_str(listed.get(SETUP)?).ok()?;
    setup.outside = setup.passes_outside();
    let template = template_of(doc, &setup);
    Some(Automation {
        id: AutomationId::stored(&listed.id),
        owner: setup.owner(),
        on: listed.get(ON) == Some("true") && template.is_none() && setup.missing().is_empty(),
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
        switched: listed.get(SWITCHED).map(str::to_owned),
        pairing: ChosenPairing::Same,
        template,
        setup,
    })
}

fn check_size(setup: &AutomationSetup) -> Result<(), Error> {
    let long = |text: &str| text.chars().count() > MAX_AUTOMATION_TEXT;
    let long_message =
        |step: &AutomationStep| matches!(&step.act, Step::Notify { message } if long(message));
    if long(&setup.name) {
        return Err(Error::TooLong);
    }
    let crowded = |step: &AutomationStep| step.only_if.len() > MAX_CONDITIONS;
    if setup.conditions.len() > MAX_CONDITIONS
        || setup.steps.len() > MAX_STEPS
        || setup.steps.iter().any(crowded)
    {
        return Err(Error::TooMany);
    }
    if setup.steps.iter().any(long_message) {
        return Err(Error::TooLong);
    }
    Ok(())
}

#[derive(Default)]
pub(crate) struct Triggered(HashMap<Trigger, Rc<[Automation]>>);

impl Triggered {
    pub(crate) fn by<S: Store>(
        &mut self,
        workspace: &mut Workspace<S>,
        trigger: &Trigger,
    ) -> Rc<[Automation]> {
        if let Some(known) = self.0.get(trigger) {
            return known.clone();
        }
        let automations: Rc<[Automation]> = workspace.triggered(trigger).into();
        self.0.insert(trigger.clone(), automations.clone());
        automations
    }
}

impl<S: Store> Workspace<S> {
    pub fn reverted_runs(&mut self, rules: &[Automation]) -> Result<HashSet<ActionId>, Error> {
        let runs: Vec<_> = rules
            .iter()
            .filter_map(|item| item.last.as_ref()?.run.clone())
            .collect();
        if runs.is_empty() {
            return Ok(HashSet::new());
        }
        let targeting = self.store.targeting(&runs)?;
        let undone = crate::revision::undone(&targeting);
        let mut reverted: HashSet<_> = runs.into_iter().filter(|id| undone.contains(id)).collect();
        for part in &targeting {
            if !undone.contains(&part.id)
                && let Some(run) = crate::run_history::run_of(part)
            {
                reverted.remove(run);
            }
        }
        Ok(reverted)
    }

    pub fn automations(&mut self) -> Result<Vec<Automation>, Error> {
        let mut listed = read(self.doc(&Document::Workspace)?);
        for automation in &mut listed {
            self.on_this_device(automation)?;
        }
        Ok(listed)
    }

    pub(crate) fn automation(&mut self, automation: &AutomationId) -> Result<Automation, Error> {
        let mut found = self.stored_automation(automation)?.ok_or(Error::NotFound)?;
        self.on_this_device(&mut found)?;
        Ok(found)
    }

    pub(crate) fn stored_automation(
        &mut self,
        automation: &AutomationId,
    ) -> Result<Option<Automation>, Error> {
        let doc = self.doc(&Document::Workspace)?;
        Ok(model::entry(doc, AUTOMATIONS, automation.as_str())
            .and_then(|listed| from_entry(doc, listed)))
    }

    fn on_this_device(&mut self, automation: &mut Automation) -> Result<(), Error> {
        automation.on = automation.on && self.armed(automation)?;
        automation.pairing = self.chosen_pairing(automation)?;
        Ok(())
    }

    fn check(
        &mut self,
        role: &Permission,
        setup: &AutomationSetup,
        lost: &[Filter],
    ) -> Result<(), Error> {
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
        match trigger {
            Trigger::DateComes(table, field, minute) => {
                if *minute >= 1440 || self.kind_of(table, field)? != FieldKind::Date {
                    return Err(Error::WrongKind);
                }
            }
            Trigger::TimeComes(table, minute, repeat) => {
                self.table_doc(table)?;
                if *minute >= 1440
                    || !matches!(
                        repeat,
                        Repeat::Daily
                            | Repeat::Weekdays
                            | Repeat::Weekly(1..=7)
                            | Repeat::Monthly(1..=31)
                    )
                {
                    return Err(Error::OutOfRange);
                }
                if !setup.conditions.is_empty()
                    || setup.steps.iter().any(|step| {
                        !step.only_if.is_empty()
                            || match &step.act {
                                Step::AddRow { cells, .. } => {
                                    cells.iter().any(|(_, v)| !matches!(v, CellInput::Value(_)))
                                }
                                Step::Notify { message } => tokens(message).next().is_some(),
                                Step::CreatePage {
                                    row: false,
                                    title: None,
                                    ..
                                } => false,
                                _ => true,
                            }
                    })
                {
                    return Err(Error::Refused(
                        "A repeating time has no row to read or change.".into(),
                    ));
                }
            }
            Trigger::RowAdded(table) => {
                self.table_doc(table)?;
            }
            Trigger::FieldChanged(table, field) => {
                let kind = self.kind_of(table, field)?;
                if kind.from_history()
                    || matches!(
                        kind,
                        FieldKind::Formula | FieldKind::Button | FieldKind::Agent | FieldKind::Id
                    )
                {
                    return Err(Error::WrongKind);
                }
            }
            Trigger::Clicked(table, field) => {
                if self.kind_of(table, field)? != FieldKind::Button {
                    return Err(Error::WrongKind);
                }
            }
        }
        let database = self.tab_database(table)?;
        for condition in setup.filters().filter(|filter| !lost.contains(filter)) {
            if condition.matches == Match::ThisRow {
                return Err(Error::WrongKind);
            }
            self.check_condition(role, &database, condition)?;
        }
        let assigning = |step: &&AutomationStep| matches!(step.act, Step::Assign(_));
        if setup.steps.iter().filter(assigning).count() > 1 {
            return Err(Error::TooMany);
        }
        for step in &setup.steps {
            self.check_act(role, table, &step.act)?;
        }
        Ok(())
    }

    pub(crate) fn check_act(
        &mut self,
        role: &Permission,
        table: &BlockId,
        act: &Step,
    ) -> Result<(), Error> {
        match act {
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
                    self.check_input((table, input), (to, field))?;
                }
            }
            Step::ChangeRows(change) => self.check_change(role, table, change)?,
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
                    && self.kind_of(table, field)? != FieldKind::Text
                {
                    return Err(Error::WrongKind);
                }
            }
            Step::Notify { message } => self.check_tokens(table, message)?,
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
            Step::Fill(fill) => self.check_fill(table, fill)?,
        }
        Ok(())
    }

    fn kind_of(&mut self, table: &BlockId, field: &FieldId) -> Result<FieldKind, Error> {
        database::field_kind(self.table_doc(table)?, table, field)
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
        setup.outside = setup.passes_outside();
        let table = setup
            .trigger
            .as_ref()
            .map(|trigger| trigger.table().clone());
        for step in &mut setup.steps {
            let (Step::Assign(assign), Some(table)) = (&mut step.act, &table) else {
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

    pub(crate) fn check_links(
        &mut self,
        from: &BlockId,
        field: &FieldId,
        to: &BlockId,
    ) -> Result<(), Error> {
        match database::link_target(self.table_doc(from)?, from, field)? {
            Some(target) if target == *to => Ok(()),
            _ => Err(Error::WrongKind),
        }
    }

    pub(crate) fn check_value(
        &mut self,
        table: &BlockId,
        field: &FieldId,
        value: &Cell,
    ) -> Result<(), Error> {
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

    pub(crate) fn settled(
        &mut self,
        role: &Permission,
        setup: &AutomationSetup,
        lost: &[Filter],
    ) -> Result<AutomationSetup, Error> {
        check_size(setup)?;
        let mut setup = setup.clone();
        if let Some(trigger) = &setup.trigger
            && let Some(database) = self.database(trigger.table())?
        {
            database_query::numbered(&database, &mut setup.conditions)?;
            for step in &mut setup.steps {
                database_query::numbered(&database, &mut step.only_if)?;
            }
        }
        for step in &mut setup.steps {
            if let Step::ChangeRows(change) = &mut step.act {
                let database = self.database(&change.table)?.ok_or(Error::NotFound)?;
                database_query::numbered(&database, &mut change.filters)?;
            }
        }
        self.check(role, &setup, lost)?;
        Ok(setup)
    }

    pub(crate) fn write_create_automation(
        &mut self,
        setup: &AutomationSetup,
    ) -> Result<Written, Error> {
        let role = Permission::Role(crate::Template::CanEdit.id());
        let setup = self.settled(&role, setup, &[])?;
        let mut written = written();
        let on = setup.starts_on_its_own();
        let setup = self.with_agent_field(&setup, &mut written)?;
        let doc = self.doc(&Document::Workspace)?;
        let id = crate::template_automation::insert(doc, &setup, &[], on)?;
        written.created = Some(crate::Created::Automation(id));
        Ok(written)
    }

    pub(crate) fn redirect_automation(
        &mut self,
        automation: &AutomationId,
        setup: &AutomationSetup,
        by_person: bool,
    ) -> Result<Written, Error> {
        if by_person && setup.asks_first() {
            self.keep_switch(automation, setup)?;
        }
        let doc = self.doc(&Document::Workspace)?;
        let entry = entry(doc, automation)?;
        doc.put(&entry, SETUP, encode(setup)?)?;
        if !by_person && setup.asks_first() {
            doc.put(&entry, ON, false)?;
        }
        Ok(written())
    }

    pub(crate) fn write_set_automation(
        &mut self,
        automation: &AutomationId,
        setup: &AutomationSetup,
        by_person: bool,
    ) -> Result<Written, Error> {
        let stored = self.automation(automation)?;
        let mut setup = setup.clone();
        let role = Permission::Role(stored.role.clone());
        let lost = self.take_lost(&role, &mut setup, &stored.setup)?;
        let mut changed = self.first_lost(&setup, &lost)?;
        let asked = stored.setup.trigger.as_ref().map(Trigger::table);
        let database = asked
            .map(|table| self.database(table))
            .transpose()?
            .flatten();
        let mut broken = Vec::new();
        for filter in stored.setup.filters() {
            let sound = match &database {
                Some(database) => self.gone_in(&role, database, filter)?.is_none(),
                None => false,
            };
            if !sound {
                broken.push(filter.clone());
            }
        }
        let mut setup = self.settled(&role, &setup, &broken)?;
        if let (Some(trigger), Some(left)) = (
            &setup.trigger,
            setup.filters().find(|filter| broken.contains(filter)),
        ) {
            changed = Some(self.field_changed(trigger.table(), &left.field)?);
        }
        change_rows::put_back(&mut setup, lost);
        check_size(&setup)?;
        let mut written = written();
        if stored.on && (by_person || !setup.asks_first()) {
            setup.check_complete()?;
        }
        let off = setup.drops_conditions(&stored.setup) || !stored.on && !setup.asks_first();
        let setup = encode(&self.with_agent_field(&setup, &mut written)?)?;
        let doc = self.doc(&Document::Workspace)?;
        let entry = entry(doc, automation)?;
        doc.put(&entry, SETUP, setup)?;
        if off {
            doc.put(&entry, ON, false)?;
        }
        match changed {
            Some(changed) if stored.attention.is_none() => turn_off(doc, &entry, &changed)?,
            None if doc.get(&entry, ATTENTION)?.is_some() => doc.delete(&entry, ATTENTION)?,
            _ => {}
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
        let role = Permission::Role(stored.role.clone());
        if on && self.check(&role, &stored.setup, &[]).is_err() {
            if stored.attention.is_none()
                && let Some(broken) = self.broken(&stored)?
            {
                return Err(Error::Refused(self.broken_text(&broken)?));
            }
            return Err(Error::NotAllowed);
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
        if on && !stored.on && stored.setup.asks_first() {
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

    pub fn check_automation_role(&mut self, id: &AutomationId) -> Result<(), Error> {
        let automation = self.automation(id)?;
        let trigger = automation.setup.trigger.as_ref().ok_or(Error::NotFound)?;
        self.permitted(&automation, trigger.table())
    }

    pub(crate) fn permitted(
        &mut self,
        automation: &Automation,
        table: &BlockId,
    ) -> Result<(), Error> {
        let mut needs = vec![(Read, Scope::Table(table.clone()))];
        for step in &automation.setup.steps {
            match &step.act {
                Step::Set { .. } | Step::Change { .. } | Step::Fill(_) | Step::Assign(_) => {
                    needs.push((Apply, Scope::Table(table.clone())));
                }
                Step::AddRow { table: to, .. } => {
                    needs.push((Apply, Scope::Table(to.clone())));
                }
                Step::ChangeRows(change) => {
                    let to = Scope::Table(change.table.clone());
                    needs.extend([(Read, to.clone()), (Apply, to)]);
                }
                Step::CreatePage {
                    template,
                    area,
                    parent,
                    row,
                    ..
                } => {
                    let within = if *row {
                        needs.push((Apply, Scope::Table(table.clone())));
                        self.table_template(table)?
                    } else {
                        self.require_area(automation, area, Apply)?;
                        self.template_above(parent.as_ref())?
                    };
                    let copying = self.copies_of(template, within, *row)?;
                    let Copying::Page(from, with, becomes) = copying else {
                        continue;
                    };
                    let uses = self.uses(&from, &with, &becomes)?;
                    for page in uses.pages {
                        let area = self.area_of(&page)?;
                        self.require_area(automation, &area, Read)?;
                        needs.push((Read, Scope::Page(page)));
                    }
                    let own = uses.tables.into_iter().map(Scope::Table);
                    needs.extend(own.map(|table| (Read, table)));
                    let shared = uses.shares.into_iter().map(Scope::Table);
                    needs.extend(shared.map(|table| (Apply, table)));
                }
                Step::Notify { .. } => {}
            }
        }
        for (capability, scope) in needs {
            if !self
                .scope_allows(&automation.role, &scope)?
                .allows(capability)
            {
                return Err(Error::Denied {
                    capability,
                    table: self.scope_name(&scope)?,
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

    pub(crate) fn repair_automations(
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

    pub(crate) fn field_changed(
        &mut self,
        table: &BlockId,
        field: &FieldId,
    ) -> Result<Attention, Error> {
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        let known = database.fields.into_iter().find(|known| known.id == *field);
        Ok(Attention::FieldChanged {
            table: database.name,
            field: known.map_or_else(String::new, |known| known.name),
        })
    }

    pub(crate) fn turn_off_changed(
        &mut self,
        automations: &[AutomationId],
        attention: &Attention,
        written: &mut Written,
    ) -> Result<(), Error> {
        let doc = self.doc(&Document::Workspace)?;
        for automation in automations {
            let entry = entry(doc, automation)?;
            turn_off(doc, &entry, attention)?;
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
                setup.steps.retain(|step| match &step.act {
                    Step::AddRow { table: to, .. } => to != table,
                    Step::ChangeRows(change) => change.table != *table,
                    _ => true,
                });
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
            let gone = automation
                .setup
                .steps
                .iter()
                .find_map(|step| match &step.act {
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

    pub(crate) fn stays_quiet(&mut self, starts: bool, fired: &[(Trigger, RowId)]) -> bool {
        !starts && {
            let mut known = Triggered::default();
            fired.iter().any(|(trigger, row)| {
                known.by(self, trigger).iter().any(|automation| {
                    self.broken_condition(automation) == Ok(None)
                        && self.meets(automation, row) == Ok(true)
                })
            })
        }
    }

    pub(crate) fn run_fired(
        &mut self,
        starts: bool,
        fired: &[(Trigger, RowId)],
        cause: &ActionId,
        changed: &mut Vec<Changed>,
    ) -> Vec<Ran> {
        let mut ran = Vec::new();
        if !starts {
            return ran;
        }
        if self.go_on(fired, &mut ran).is_err() {
            changed.push(Changed::Asks);
        }
        let mut known = Triggered::default();
        let mut stopped = HashSet::new();
        let course = Course {
            cause: Some(cause.clone()),
            groups: Some(Rc::default()),
            ..Course::default()
        };
        for (trigger, row) in fired {
            let automations = known.by(self, trigger);
            let here = self.run_triggered(&automations, row, &course, &mut stopped);
            if here
                .iter()
                .any(|run| run.changed.contains(&Changed::Automations))
            {
                known = Triggered::default();
            }
            ran.extend(here);
        }
        ran
    }

    pub(crate) fn run_triggered(
        &mut self,
        automations: &[Automation],
        row: &RowId,
        course: &Course,
        stopped: &mut HashSet<AutomationId>,
    ) -> Vec<Ran> {
        let mut ran = Vec::new();
        for automation in automations {
            if stopped.contains(&automation.id) {
                continue;
            }
            let reader = crate::Permission::Role(automation.role.clone());
            self.reading_as(&reader, |w| {
                let mut broken = w.broken_condition(automation);
                if matches!(broken, Ok(None)) {
                    match w.meets(automation, row) {
                        Ok(true) => broken = w.broken_step(automation),
                        Ok(false) => return,
                        Err(error) => {
                            ran.push(failed(automation, error));
                            return;
                        }
                    }
                }
                if matches!(broken, Ok(Some(_))) {
                    stopped.insert(automation.id.clone());
                }
                if let Some(stop) = w.stopped(automation, course.cause.as_ref(), broken) {
                    ran.push(stop);
                    return;
                }
                ran.extend(w.begin_run(automation, row, course));
            });
        }
        ran
    }

    pub(crate) fn stopped(
        &mut self,
        automation: &Automation,
        cause: Option<&ActionId>,
        broken: Result<Option<Broken>, Error>,
    ) -> Option<Ran> {
        match broken {
            Ok(None) => None,
            Ok(Some(broken)) => Some(self.stop(automation, cause, &broken)),
            Err(error) => {
                self.rollback();
                Some(failed(automation, error))
            }
        }
    }

    pub(crate) fn stop(
        &mut self,
        automation: &Automation,
        cause: Option<&ActionId>,
        broken: &Broken,
    ) -> Ran {
        let mut changed = vec![Changed::Automations];
        match self.record_stop(automation, cause, broken, &mut changed) {
            Ok(reason) => Ran {
                changed,
                ..failed(automation, Error::Refused(reason))
            },
            Err(error) => {
                self.rollback();
                failed(automation, error)
            }
        }
    }

    fn record_stop(
        &mut self,
        automation: &Automation,
        cause: Option<&ActionId>,
        broken: &Broken,
        changed: &mut Vec<Changed>,
    ) -> Result<String, Error> {
        let told = Told {
            cause: cause.cloned(),
            ..self.note_stop(automation, broken)?
        };
        let role = Permission::Role(automation.role.clone());
        let touched = vec![Document::Workspace];
        self.record_run(&automation.id, role, touched, Vec::new(), told, changed)?;
        self.broken_text(broken)
    }

    pub(crate) fn write_last(
        &mut self,
        automation: &Automation,
        last: &LastRun,
    ) -> Result<(), Error> {
        let doc = self.doc(&Document::Workspace)?;
        let entry = entry(doc, &automation.id)?;
        Ok(doc.put(&entry, LAST, encode(last)?)?)
    }

    pub(crate) fn note_stop(
        &mut self,
        automation: &Automation,
        broken: &Broken,
    ) -> Result<Told, Error> {
        let last = LastRun {
            at: clock::now_ms() / 1000,
            stopped: Some(broken.clone()),
            ..LastRun::default()
        };
        self.write_last(automation, &last)?;
        Ok(Told {
            stopped: Some(broken.clone()),
            ..Told::default()
        })
    }

    pub(crate) fn meets(&mut self, automation: &Automation, row: &RowId) -> Result<bool, Error> {
        let setup = &automation.setup;
        let Some(trigger) = &setup.trigger else {
            return Ok(false);
        };
        if matches!(trigger, Trigger::TimeComes(..)) {
            return Ok(setup.conditions.is_empty());
        }
        if !setup.conditions.is_empty() {
            self.tab_database(trigger.table())?;
        }
        let (_, index) = self.database_index(trigger.table())?;
        if index.cells(row).is_none() || index.outside(row).is_some_and(OutsideState::withheld) {
            return Ok(false);
        }
        let unmet = self.unmet(&automation.role, trigger.table(), row, &setup.conditions)?;
        Ok(unmet.is_none())
    }

    pub fn press(
        &mut self,
        actor: &Actor,
        table: &BlockId,
        row: &RowId,
        field: &FieldId,
    ) -> Result<Vec<Ran>, Error> {
        self.permit(actor)?;
        Ok(self.press_rows(table, slice::from_ref(row), field)?.0)
    }

    pub(crate) fn run_pressed(
        &mut self,
        pressed: &Trigger,
        rows: &[RowId],
    ) -> (Vec<Ran>, HashMap<RowId, bool>) {
        let mut ran = Vec::new();
        let mut reached = HashMap::new();
        for mut automation in self.triggered(pressed) {
            let top = self.broken_condition(&automation);
            if let Some(stopped) = self.stopped(&automation, None, top) {
                ran.push(stopped);
                continue;
            }
            let mut course = Course::default();
            if let Some(assign) = automation.setup.assigns()
                && (rows.len() > 1 || assign.shares())
            {
                match ActionId::new() {
                    Ok(press) => {
                        course.press = Some(press);
                        course.groups = Some(Rc::default());
                    }
                    Err(error) => {
                        ran.push(failed(&automation, error));
                        continue;
                    }
                }
            }
            let mut looked = false;
            for row in rows {
                match self.meets(&automation, row) {
                    Ok(true) => {}
                    Ok(false) => continue,
                    Err(error) => {
                        ran.push(failed(&automation, error));
                        continue;
                    }
                }
                if !std::mem::replace(&mut looked, true) {
                    let steps = self.broken_step(&automation);
                    if let Some(stopped) = self.stopped(&automation, None, steps) {
                        ran.push(stopped);
                        break;
                    }
                }
                let here = self.begin_run(&automation, row, &course);
                for id in here
                    .iter()
                    .filter_map(|ran| ran.outcome.as_ref().ok()?.as_ref())
                {
                    course.run.get_or_insert_with(|| id.clone());
                }
                for wrote in here.iter().filter_map(|ran| ran.outcome.as_ref().ok()) {
                    *reached.entry(row.clone()).or_default() |= wrote.is_some();
                }
                ran.extend(here);
                if let Ok(current) = self.automation(&automation.id) {
                    automation = current;
                }
            }
        }
        (ran, reached)
    }

    pub fn test(&mut self, actor: &Actor, automation: &AutomationId) -> Result<Ran, Error> {
        self.permit(actor)?;
        let mut automation = self.automation(automation)?;
        automation.check_runs()?;
        automation.setup.check_complete()?;
        if automation.pairing == ChosenPairing::Missing {
            self.choose_pairing(&automation.id)?;
            automation.pairing = ChosenPairing::Same;
        }
        self.test_run(&automation, false)
    }

    pub fn test_without_agent(
        &mut self,
        actor: &Actor,
        automation: &AutomationId,
    ) -> Result<Ran, Error> {
        self.permit(actor)?;
        let automation = self.automation(automation)?;
        automation.check_runs()?;
        automation.setup.check_complete()?;
        self.test_run(&automation, true)
    }

    fn test_run(&mut self, automation: &Automation, alone: bool) -> Result<Ran, Error> {
        let (_, row) = self.test_row(automation)?;
        let broken = self.broken(automation);
        if let Some(stopped) = self.stopped(automation, None, broken) {
            return Ok(stopped);
        }
        let course = Course {
            test: true,
            alone,
            ..Course::default()
        };
        Ok(joined(self.begin_run(automation, &row, &course)))
    }

    pub(crate) fn test_row(&mut self, automation: &Automation) -> Result<(BlockId, RowId), Error> {
        automation.check_runs()?;
        let trigger = automation.setup.trigger.as_ref().ok_or(Error::NotFound)?;
        let table = trigger.table().clone();
        self.table_doc(&table)?;
        if matches!(trigger, Trigger::TimeComes(..)) {
            return Ok((table, RowId::new()?));
        }
        let (_, index) = self.database_index(&table)?;
        let open = |row: &&database::Indexed| !row.outside.is_some_and(OutsideState::withheld);
        let row = index.rows.iter().rev().find(open);
        let row = row.ok_or(Error::NotFound)?.id.clone();
        Ok((table, row))
    }

    pub(crate) fn run_steps(
        &mut self,
        automation: &Automation,
        row: &RowId,
        course: &Course,
        given: Given,
    ) -> Ran {
        self.run_part(automation, row, course, given)
            .unwrap_or_else(|error| {
                self.rollback();
                failed(automation, error)
            })
    }

    fn run_part(
        &mut self,
        automation: &Automation,
        row: &RowId,
        course: &Course,
        given: Given,
    ) -> Result<Ran, Error> {
        let trigger = automation.setup.trigger.as_ref();
        let table = trigger.ok_or(Error::NotFound)?.table().clone();
        self.refuse_withheld(&table, row)?;
        self.permitted(automation, &table)?;
        let mut run = Run::new(automation, table.clone(), row, given, course);
        let until = course.until.unwrap_or(automation.setup.steps.len());
        let halt = self.take_steps(&mut run, course.from..until)?;
        let id = match given {
            Given::Worker(assigned) => assigned.id.clone(),
            _ => ActionId::new()?,
        };
        let first = course.first().unwrap_or(&id).clone();
        let mut refused = None;
        let mut idle = false;
        let mut course = course.clone();
        run.carry(&mut course);
        if let Some(waited) = &course.waited {
            self.pending.push(waited.removal());
        }
        match halt {
            Some(Halt::Start(at)) => {
                let earlier = automation.setup.steps[..at].iter();
                let filled = earlier
                    .into_iter()
                    .any(|step| matches!(step.act, Step::Fill(_)));
                if !filled {
                    self.rollback();
                }
                let course = Course {
                    run: filled.then(|| first.clone()),
                    from: if filled { at } else { 0 },
                    ..course.clone()
                };
                match self.start_write(automation, (&table, row), &course) {
                    Ok(write) => {
                        self.pending.push(write);
                        run.changed.push(Changed::Starts);
                    }
                    Err(Error::Refused(reason)) if filled => refused = Some(Error::Refused(reason)),
                    Err(error) => return Err(error),
                }
                if !filled {
                    run.changed = vec![Changed::Starts];
                    idle = true;
                }
            }
            halt => self.hold_run(&mut run, course.clone(), halt, &first)?,
        }
        let mut ran = Ran {
            automation: automation.id.clone(),
            name: automation.setup.name.clone(),
            notices: Vec::new(),
            changed: Vec::new(),
            outcome: Ok(None),
        };
        if idle || (course.run.is_some() && run.idle()) {
            let writes = std::mem::take(&mut self.pending);
            self.store.migrate(&writes)?;
            ran.changed = run.changed;
        } else {
            let part = (id, first, course.cause.clone());
            let (action, notices, changed) = self.finish_run(run, part)?;
            (ran.notices, ran.changed, ran.outcome) = (notices, changed, Ok(Some(action)));
        }
        if let Some(refused) = refused {
            ran.outcome = Err(refused);
        }
        Ok(ran)
    }

    pub(crate) fn hold_run(
        &mut self,
        run: &mut Run,
        mut course: Course,
        halt: Option<Halt>,
        first: &ActionId,
    ) -> Result<(), Error> {
        run.carry(&mut course);
        let (automation, table, row) = (run.automation, run.table.clone(), run.row);
        let needs = match halt {
            None => return Ok(()),
            Some(Halt::Start(_)) => return Err(Error::WrongKind),
            Some(Halt::Ask(at, fields)) => {
                self.mark_waiting(automation, &table, row, &fields)?;
                run.touch(&table);
                course.from = at;
                Vec::new()
            }
            Some(Halt::Open(at, needs)) => {
                course.from = at;
                needs
            }
        };
        self.wait(automation, (&table, row), &course, first, needs)
    }

    pub(crate) fn take_steps(
        &mut self,
        run: &mut Run,
        part: Range<usize>,
    ) -> Result<Option<Halt>, Error> {
        let from = part.start;
        let Run {
            automation,
            table,
            row,
            given,
            alone,
            notices,
            changed,
            touched,
            made,
            last,
            filled,
            open,
            skipped,
            waiting,
            changing,
            room,
            ..
        } = run;
        let (table, row) = (table.clone(), *row);
        let role = Permission::Role(automation.role.clone());
        let mut set = false;
        for at in part {
            let step = &automation.setup.steps[at];
            let triggering = if matches!(automation.setup.trigger, Some(Trigger::TimeComes(..))) {
                HashMap::new()
            } else {
                self.database_index(&table)?
                    .1
                    .cells(row)
                    .cloned()
                    .ok_or_else(|| Error::Refused("its row was deleted".into()))?
            };
            let started = matches!(step.act, Step::Assign(_)) && matches!(given, Given::Worker(_));
            if let Step::Fill(fill) = &step.act
                && self.clear_waits(&automation.id, (&table, row), Some(&fill.fill))?
            {
                touched.push(Document::Table(table.clone()));
                changed.push(Changed::Table(table.clone()));
            }
            let needs = self.still_open(step, (&table, row), open)?;
            if !needs.is_empty() && !started {
                if matches!(given, Given::Plan) {
                    waiting.push((at + 1, needs));
                    continue;
                }
                return Ok(Some(Halt::Open(at, needs)));
            }
            if !started
                && let Some(reason) = self.unmet(&automation.role, &table, row, &step.only_if)?
            {
                last.skipped += 1;
                skipped.push(Skipped {
                    table: table.clone(),
                    step: at + 1,
                    kind: StepKind::of(&step.act),
                    reason,
                });
                continue;
            }
            match step.act {
                Step::Set { .. } | Step::Change { .. } if !set => {
                    last.set += 1;
                    set = true;
                }
                Step::AddRow { .. } => last.added += 1,
                _ => {}
            }
            match &step.act {
                Step::Set { field, value } => {
                    self.write_set_cell(&table, row, field, value, false)?;
                    open.retain(|open| open != field);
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
                    self.write_change_values(&table, row, &change, false)?;
                    touched.push(Document::Table(table.clone()));
                    changed.push(Changed::Table(table.clone()));
                }
                Step::AddRow { table: to, cells } => {
                    self.table_doc(to)?;
                    let (doc, index) = self.database_index(to)?;
                    let added = database::add_row(doc, index, to, Place::Last)?;
                    let mut filled = Vec::with_capacity(cells.len());
                    let mut copied = false;
                    for (field, input) in cells {
                        let place = (&table, row);
                        let value = self.given_value(place, &triggering, (to, field), input)?;
                        if let (CellInput::Trigger(_), Cell::Text(text)) = (input, &value) {
                            spend(room, text)?;
                        }
                        copied |= input.copies_text(&value);
                        self.write_set_cell(to, &added, field, &value, false)?;
                        filled.push((field.clone(), value));
                    }
                    if copied {
                        self.keep_origin((&table, row), (to, &added))?;
                    }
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
                Step::ChangeRows(change) => {
                    let rows = self.change_rows(&role, (&table, row), &triggering, change, room)?;
                    if matches!(given, Given::Plan) {
                        let count = rows.len();
                        let (fields, rows) = self.rows_as_planned(automation, change, &rows)?;
                        changing.push(Changing {
                            step: at + 1,
                            count,
                            fields,
                            rows,
                        });
                    }
                    if rows.is_empty() {
                        continue;
                    }
                    for (_, cells) in rows
                        .iter()
                        .filter(|(changed, _)| change.table == table && changed == row)
                    {
                        open.retain(|open| !cells.iter().any(|cell| cell.field == *open));
                    }
                    last.changed += rows.len();
                    touched.push(Document::Table(change.table.clone()));
                    changed.push(Changed::Table(change.table.clone()));
                    let sets = rows.into_iter();
                    let set = Mutation::SetRows {
                        block: change.table.clone(),
                        sets: sets
                            .map(|(row, cells)| {
                                let cells = cells.into_iter();
                                (
                                    vec![row],
                                    cells.map(|cell| (cell.field, cell.after)).collect(),
                                )
                            })
                            .collect(),
                        placed: None,
                    };
                    made.push((set, Written::default()));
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
                    spend(room, title.unwrap_or_default())?;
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
                    notices.push(self.render(&role, &table, row, message, room)?);
                    last.notified += 1;
                }
                Step::Assign(assign) => {
                    let Assigned {
                        id: _,
                        grant,
                        over,
                        pairing,
                        worker,
                    } = match given {
                        Given::Worker(assigned) => *assigned,
                        Given::Plan => continue,
                        _ if *alone => continue,
                        _ => return Ok(Some(Halt::Start(at))),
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
                            &over
                                .as_ref()
                                .map_or(Through::Here { expires: None }, Through::Link),
                        )?;
                        changed.push(Changed::Workspace);
                    } else if worker.agent.is_none()
                        && self.granted_through(worker, pairing.as_deref())?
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
                Step::Fill(fill) => {
                    let empty = self.empty_fields(&table, row, fill)?;
                    if empty.is_empty() {
                        continue;
                    }
                    match given {
                        Given::Plan => open.extend(empty),
                        Given::Answers(asked, answers) if at == from => {
                            let wrote = self.write_answers(
                                automation,
                                (&table, row),
                                fill,
                                asked,
                                answers,
                            )?;
                            last.filled += wrote.fields.len();
                            last.unsure += wrote.open.len();
                            open.retain(|open| !wrote.fields.contains(open));
                            open.extend(wrote.open.iter().cloned());
                            *filled = Some(wrote);
                            touched.push(Document::Table(table.clone()));
                            changed.push(Changed::Table(table.clone()));
                        }
                        _ => return Ok(Some(Halt::Ask(at, empty))),
                    }
                }
            }
        }
        Ok(None)
    }

    pub(crate) fn finish_run(
        &mut self,
        mut run: Run,
        (id, first, cause): (ActionId, ActionId, Option<ActionId>),
    ) -> Result<(ActionId, Vec<String>, Vec<Changed>), Error> {
        run.last.run = Some(first.clone());
        let mut writes = Vec::new();
        for (mutation, written) in &run.made {
            writes.extend(self.index_writes(mutation, written, None)?);
        }
        self.refresh_shown_values(&mut run.touched, &mut run.changed, &mut writes)?;
        self.write_last(run.automation, &run.last)?;
        let mut changed = run.changed;
        changed.push(Changed::Automations);
        changed.dedup();
        let role = Permission::Role(run.automation.role.clone());
        let told = Told {
            manual: run.manual,
            id: Some(id.clone()),
            cause,
            skipped: run.skipped,
            stopped: None,
            run: Some(first).filter(|first| *first != id),
            filled: run.filled,
        };
        let by = &run.automation.id;
        self.record_run(by, role, run.touched, writes, told, &mut changed)?;
        self.settle_files(&mut changed);
        Ok((id, run.notices, changed))
    }

    pub(crate) fn record_run(
        &mut self,
        automation: &AutomationId,
        permission: Permission,
        mut touched: Vec<Document>,
        writes: Vec<crate::IndexWrite>,
        told: Told,
        changed: &mut Vec<Changed>,
    ) -> Result<(), Error> {
        touched.sort_by_key(Document::key);
        touched.dedup();
        let id = match told.id {
            Some(id) => id,
            None => ActionId::new()?,
        };
        self.stamp_new_apps(&id)?;
        let action = Action {
            id,
            actor: Actor::Automation(automation.clone()),
            origin: if told.manual {
                Origin::Ui
            } else {
                Origin::Automation
            },
            permission,
            operation: Operation::Run {
                automation: automation.clone(),
                cause: told.cause,
                skipped: told.skipped,
                stopped: told.stopped,
                run: told.run,
                filled: told.filled,
            },
            changes: Vec::new(),
            heads: Vec::new(),
            at: 0,
            began: None,
            approver: None,
            quiet: false,
            turn: None,
        };
        self.record(action, &touched, Vec::new(), writes, changed)
    }

    fn render(
        &mut self,
        role: &Permission,
        table: &BlockId,
        row: &RowId,
        message: &str,
        room: &mut usize,
    ) -> Result<String, Error> {
        let mut values: HashMap<_, _> = tokens(message).map(|id| (id, String::new())).collect();
        if values.is_empty() {
            return Ok(message.to_string());
        }
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        let hidden = self.hidden_fields(role, table, &database, &[])?;
        let mut shown = self.calculated_row(table, row)?;
        self.finish_rows(role, table, std::slice::from_mut(&mut shown))?;
        for field in &database.fields {
            let Some(text) = values.get_mut(field.id.as_str()) else {
                continue;
            };
            *text = match hidden.contains(&field.id) {
                true => "hidden".to_owned(),
                false => {
                    let value = field_text(field, &shown);
                    if value.trim().is_empty() && database.title() == Some(field) {
                        "Untitled".to_owned()
                    } else {
                        value
                    }
                }
            };
        }
        for token in tokens(message) {
            spend(room, values.get(token).map_or("", String::as_str))?;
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

pub(crate) fn failed(automation: &Automation, error: Error) -> Ran {
    Ran {
        automation: automation.id.clone(),
        name: automation.setup.name.clone(),
        notices: Vec::new(),
        changed: Vec::new(),
        outcome: Err(error),
    }
}

fn joined(mut ran: Vec<Ran>) -> Ran {
    let mut last = ran.remove(ran.len() - 1);
    for earlier in ran {
        last.changed.extend(earlier.changed);
    }
    last
}

pub(crate) fn spend(room: &mut usize, text: &str) -> Result<(), Error> {
    *room = room.checked_sub(text.len()).ok_or(Error::Limit(Limit {
        name: "MAX_CHANGE_BYTES",
        value: MAX_CHANGE_BYTES,
    }))?;
    Ok(())
}

pub(crate) fn starts_automations(actor: &Actor) -> bool {
    matches!(actor, Actor::Person(_))
}

fn turn_off(doc: &mut AutoCommit, entry: &ObjId, attention: &Attention) -> Result<(), Error> {
    doc.put(entry, ON, false)?;
    doc.put(entry, ATTENTION, encode(attention)?)?;
    Ok(())
}
