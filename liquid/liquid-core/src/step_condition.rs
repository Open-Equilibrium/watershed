use serde::{Deserialize, Serialize};

use crate::assign::plain;
use crate::automation::{Run, tokens};
use crate::calculation::value_of;
use crate::database::Database;
use crate::store::Store;
use crate::{
    Assignee, Automation, AutomationId, AutomationSetup, BlockId, Cell, CellInput, Error, Field,
    FieldId, FieldKind, Filter, Match, Permission, Row, RowId, Step, Value, Workspace,
    database_query,
};

const LONGEST_VALUE: usize = 80;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutomationStep {
    #[serde(flatten)]
    pub act: Step,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub only_if: Vec<Filter>,
}

impl From<Step> for AutomationStep {
    fn from(act: Step) -> Self {
        Self {
            act,
            only_if: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Skipped {
    pub table: BlockId,
    pub step: usize,
    pub what: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedStep {
    pub what: String,
    pub skipped: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TestPlan {
    pub title: String,
    pub steps: Vec<PlannedStep>,
    pub failure: Option<Error>,
}

impl AutomationSetup {
    pub(crate) fn filters(&self) -> impl Iterator<Item = &Filter> {
        self.conditions
            .iter()
            .chain(self.steps.iter().flat_map(|step| &step.only_if))
    }

    pub(crate) fn assign_step(&self) -> Option<(usize, &AutomationStep)> {
        let assigning = |(_, step): &(usize, &AutomationStep)| matches!(step.act, Step::Assign(_));
        self.steps.iter().enumerate().find(assigning)
    }
}

pub(crate) fn holds(shown: &Row, condition: &Filter) -> bool {
    match shown.computed(&condition.field) {
        Some(Value::Error(_)) => false,
        Some(value) => database_query::matches(
            database_query::value_cell(value).as_ref(),
            &condition.matches,
        ),
        None => database_query::matches(shown.cell(&condition.field), &condition.matches),
    }
}

fn reads(act: &Step) -> Vec<FieldId> {
    let named = |text: &str| tokens(text).map(FieldId::stored).collect();
    match act {
        Step::Set { .. } => Vec::new(),
        Step::AddRow { cells, .. } => cells
            .iter()
            .filter_map(|(_, input)| match input {
                CellInput::Trigger(from) => Some(from.clone()),
                CellInput::Value(_) => None,
            })
            .collect(),
        Step::CreatePage { title, .. } => title.iter().cloned().collect(),
        Step::Notify { message } => named(message),
        Step::Assign(assign) => named(&assign.task),
    }
}

fn known<'a>(database: &'a Database, field: &FieldId) -> Option<&'a Field> {
    database.fields.iter().find(|known| known.id == *field)
}

fn quoted(text: &str) -> String {
    let more = match text.chars().count() > LONGEST_VALUE {
        true => "…",
        false => "",
    };
    format!("“{}{more}”", plain(text))
}

pub(crate) fn condition_text(database: &Database, condition: &Filter) -> String {
    let Some(field) = known(database, &condition.field) else {
        return "a deleted field is met".into();
    };
    let shown = |value: &Cell| quoted(&value_of(Some(value), field).to_string());
    let checked = |yes: bool| if yes { "is checked" } else { "is not checked" }.to_owned();
    let dated = |value: &Cell| matches!(value, Cell::Date(_));
    let said = match &condition.matches {
        Match::Empty | Match::Is(Cell::Empty) => "is empty".into(),
        Match::NotEmpty | Match::IsNot(Cell::Empty) => "is not empty".into(),
        Match::Is(Cell::Checkbox(yes)) => checked(*yes),
        Match::IsNot(Cell::Checkbox(yes)) => checked(!yes),
        Match::Is(value) => format!("is {}", shown(value)),
        Match::IsNot(value) => format!("is not {}", shown(value)),
        Match::Contains(text) => format!("contains {}", quoted(text)),
        Match::Above(value) if dated(value) => format!("is after {}", shown(value)),
        Match::Below(value) if dated(value) => format!("is before {}", shown(value)),
        Match::Above(value) => format!("is more than {}", shown(value)),
        Match::Below(value) => format!("is less than {}", shown(value)),
        Match::Between(from, to) => format!("is between {} and {}", quoted(from), quoted(to)),
    };
    format!("{} {said}", quoted(&field.name))
}

pub(crate) fn only_if_text(database: &Database, conditions: &[Filter]) -> String {
    let said: Vec<_> = conditions
        .iter()
        .map(|condition| condition_text(database, condition))
        .collect();
    format!("only if {}", said.join(" and "))
}

impl<S: Store> Workspace<S> {
    pub(crate) fn check_condition(
        &mut self,
        table: &BlockId,
        condition: &Filter,
    ) -> Result<(), Error> {
        if matches!(condition.matches, Match::Between(..)) {
            return Err(Error::WrongKind);
        }
        let doc = self.table_doc(table)?;
        if crate::database::field_kind(doc, table, &condition.field)? != FieldKind::Formula {
            return database_query::check_filter(doc, table, condition);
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

    pub(crate) fn step_name(&mut self, table: &BlockId, act: &Step) -> Result<String, Error> {
        Ok(match act {
            Step::Set { field, .. } => {
                let database = self.database(table)?.ok_or(Error::NotFound)?;
                match known(&database, field) {
                    Some(field) => format!("set {}", quoted(&field.name)),
                    None => "set a deleted field".into(),
                }
            }
            Step::AddRow { table: to, .. } => match self.table_name(to)? {
                Some(name) => format!("add a row to {}", quoted(&name)),
                None => "add a row to a deleted Table".into(),
            },
            Step::CreatePage { .. } => "create a Page".into(),
            Step::Notify { .. } => "show a notification".into(),
            Step::Assign(assign) => match &assign.to {
                Assignee::Agent(agent) => format!("assign to {}", quoted(&agent.name)),
                Assignee::Thread(_) => "assign to a new thread".into(),
            },
        })
    }

    pub(crate) fn unmet(
        &mut self,
        role: &Permission,
        table: &BlockId,
        row: &RowId,
        (at, step): (usize, &AutomationStep),
    ) -> Result<Option<String>, Error> {
        let number = at + 1;
        let used = reads(&step.act);
        if used.is_empty() && step.only_if.is_empty() {
            return Ok(None);
        }
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        if !step.only_if.is_empty() {
            let hidden = self.hidden_fields(role, table, &database, &[])?;
            for condition in &step.only_if {
                let refuse = |why: String| {
                    Error::Refused(format!("the condition of step {number} uses {why}"))
                };
                let Some(field) = known(&database, &condition.field) else {
                    return Err(refuse("a field that was deleted".into()));
                };
                let name = quoted(&field.name);
                if hidden.contains(&field.id) {
                    return Err(refuse(format!("{name}, which its Role may not read")));
                }
                match self.check_condition(table, condition) {
                    Err(Error::NotFound) => {
                        return Err(refuse(format!("an option of {name} that was deleted")));
                    }
                    Err(Error::WrongKind) => {
                        return Err(refuse(format!("{name}, whose type was changed")));
                    }
                    checked => checked?,
                }
            }
            let shown = self.calculated_row(table, row)?;
            for condition in &step.only_if {
                if matches!(shown.computed(&condition.field), Some(Value::Error(_))) {
                    let name = known(&database, &condition.field).map_or("", |field| &field.name);
                    return Ok(Some(format!("{} shows an error", quoted(name))));
                }
                if !holds(&shown, condition) {
                    let said = only_if_text(&database, std::slice::from_ref(condition));
                    return Ok(Some(said));
                }
            }
        }
        if used.iter().any(|field| known(&database, field).is_none()) {
            return Err(Error::Refused(format!(
                "step {number} uses a field that was deleted"
            )));
        }
        Ok(None)
    }

    pub(crate) fn rehearse<T>(
        &mut self,
        automation: &Automation,
        table: &BlockId,
        row: &RowId,
        until: usize,
        look: impl FnOnce(&mut Self, &Run) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let mut run = Run::new(automation, table.clone(), row, None);
        let seen = self
            .permitted(automation, table)
            .and_then(|()| self.take_steps(&mut run, 0..until))
            .and_then(|()| look(self, &run));
        self.rollback();
        seen
    }

    pub(crate) fn starts_agent(
        &mut self,
        automation: &Automation,
        row: &RowId,
    ) -> Result<bool, Error> {
        let trigger = automation.setup.trigger.as_ref();
        let table = trigger.ok_or(Error::NotFound)?.table().clone();
        match automation.setup.assign_step() {
            None => Ok(false),
            Some((_, step)) if step.only_if.is_empty() => Ok(true),
            Some((at, step)) => {
                let role = Permission::Role(automation.role.clone());
                self.rehearse(automation, &table, row, at, |this, _| {
                    Ok(this.unmet(&role, &table, row, (at, step))?.is_none())
                })
            }
        }
    }

    pub(crate) fn assign_condition(&mut self, setup: &AutomationSetup) -> Result<String, Error> {
        let (Some(trigger), Some((_, step))) = (&setup.trigger, setup.assign_step()) else {
            return Ok(String::new());
        };
        if step.only_if.is_empty() {
            return Ok(String::new());
        }
        let database = self.database(trigger.table())?.ok_or(Error::NotFound)?;
        Ok(format!(", {}", only_if_text(&database, &step.only_if)))
    }

    pub fn test_plan(&mut self, automation: &AutomationId) -> Result<TestPlan, Error> {
        let automation = self.automation(automation)?;
        let (table, row) = self.test_row(&automation)?;
        let mut steps = Vec::new();
        for step in &automation.setup.steps {
            steps.push(PlannedStep {
                what: self.step_name(&table, &step.act)?,
                skipped: None,
            });
        }
        let skipped = self.rehearse(&automation, &table, &row, steps.len(), |_, run| {
            Ok(run.skipped.clone())
        });
        let failure = match skipped {
            Ok(skipped) => {
                for skip in skipped {
                    steps[skip.step - 1].skipped = Some(skip.reason);
                }
                None
            }
            Err(error) => Some(error),
        };
        Ok(TestPlan {
            title: self.title_for(&automation.role, &table, &row)?,
            steps,
            failure,
        })
    }
}
