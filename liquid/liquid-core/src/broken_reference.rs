use serde::{Deserialize, Serialize};

use crate::automation::check_condition;
use crate::database_query::trimmed;
use crate::role::Scope;
use crate::step_condition::{SHORT, field_name, known, reads};
use crate::store::Store;
use crate::values::count;
use crate::{
    Automation, BlockId, Cell, Database, Error, Field, FieldId, Filter, Match, Permission, Step,
    Workspace, database,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Part {
    Condition,
    StepCondition(usize),
    Step(usize),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Problem {
    Deleted,
    Changed,
    FieldDeleted,
    OptionDeleted(FieldId),
    TypeChanged(FieldId),
    Hidden(FieldId),
    RowGone(FieldId),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Broken {
    pub table: BlockId,
    pub part: Part,
    pub problem: Problem,
}

impl Broken {
    pub(crate) fn text(&self, fields: &[Field]) -> String {
        let named = |field: &FieldId| field_name(fields, field, SHORT);
        let part = match self.part {
            Part::Condition => "its condition".to_owned(),
            Part::StepCondition(step) => format!("the condition of step {step}"),
            Part::Step(step) => format!("step {step}"),
        };
        let problem = match &self.problem {
            Problem::Deleted => "something that was deleted".to_owned(),
            Problem::Changed => "a field whose type was changed".to_owned(),
            Problem::FieldDeleted => "a field that was deleted".to_owned(),
            Problem::OptionDeleted(field) => {
                format!("an option of {} that was deleted", named(field))
            }
            Problem::TypeChanged(field) => format!("{}, whose type was changed", named(field)),
            Problem::Hidden(field) => {
                format!("{}, which its Role may not read", named(field))
            }
            Problem::RowGone(field) => format!(
                "a row in {} that was deleted or that its Role may not read",
                named(field)
            ),
        };
        format!("{part} uses {problem}")
    }
}

impl<S: Store> Workspace<S> {
    pub(crate) fn broken_text(&mut self, broken: &Broken) -> Result<String, Error> {
        Ok(broken.text(&self.fields_of(&broken.table)?))
    }

    pub fn stop_reason(&mut self, automation: &Automation) -> Result<Option<String>, Error> {
        let stopped = automation
            .last
            .as_ref()
            .and_then(|last| last.stopped.as_ref());
        stopped.map(|broken| self.broken_text(broken)).transpose()
    }

    pub(crate) fn broken(&mut self, automation: &Automation) -> Result<Option<Broken>, Error> {
        match self.broken_condition(automation)? {
            Some(broken) => Ok(Some(broken)),
            None => self.broken_step(automation),
        }
    }

    pub(crate) fn broken_step(&mut self, automation: &Automation) -> Result<Option<Broken>, Error> {
        let Some(trigger) = &automation.setup.trigger else {
            return Ok(None);
        };
        let table = trigger.table();
        for (at, step) in automation.setup.steps.iter().enumerate() {
            let part = Part::StepCondition(at + 1);
            if let Some(broken) = self.broken_filter(automation, part, &step.only_if)? {
                return Ok(Some(broken));
            }
            if let Step::ChangeRows(change) = &step.act
                && let Some(broken) = self.broken_change(automation, (table, at + 1), change)?
            {
                return Ok(Some(broken));
            }
            if let Some(problem) = self.broken_act(automation, table, &step.act)? {
                return Ok(Some(Broken {
                    table: table.clone(),
                    part: Part::Step(at + 1),
                    problem,
                }));
            }
        }
        Ok(None)
    }

    fn broken_act(
        &mut self,
        automation: &Automation,
        table: &BlockId,
        act: &Step,
    ) -> Result<Option<Problem>, Error> {
        let fields = self.fields_of(table)?;
        if (reads(act).iter()).any(|field| known(&fields, field).is_none()) {
            return Ok(Some(Problem::FieldDeleted));
        }
        if let Step::Fill(fill) = act {
            let read = |field: &FieldId| fill.read.contains(field);
            let hidden = self.hidden_among(automation, table, read)?;
            if let Some(field) = fill.read.iter().find(|field| hidden.contains(field)) {
                return Ok(Some(Problem::Hidden(field.clone())));
            }
        }
        match self.check_act(table, act) {
            Ok(()) => Ok(None),
            Err(Error::NotFound) => Ok(Some(Problem::Deleted)),
            Err(Error::WrongKind) => Ok(Some(Problem::Changed)),
            Err(error) => Err(error),
        }
    }

    pub(crate) fn hidden_among(
        &mut self,
        automation: &Automation,
        table: &BlockId,
        used: impl Fn(&FieldId) -> bool,
    ) -> Result<Vec<FieldId>, Error> {
        let mut database = self.database(table)?.ok_or(Error::NotFound)?;
        database.fields.retain(|field| used(&field.id));
        let role = Permission::Role(automation.role.clone());
        self.hidden_fields(&role, table, &database, &[])
    }

    pub(crate) fn broken_condition(
        &mut self,
        automation: &Automation,
    ) -> Result<Option<Broken>, Error> {
        self.broken_filter(automation, Part::Condition, &automation.setup.conditions)
    }

    pub(crate) fn broken_filter(
        &mut self,
        automation: &Automation,
        part: Part,
        conditions: &[Filter],
    ) -> Result<Option<Broken>, Error> {
        let (Some(trigger), false) = (&automation.setup.trigger, conditions.is_empty()) else {
            return Ok(None);
        };
        let table = trigger.table();
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        let used = |field: &FieldId| conditions.iter().any(|c| c.field == *field);
        let hidden = self.hidden_among(automation, table, used)?;
        for condition in conditions {
            let field = condition.field.clone();
            let problem = if known(&database.fields, &field).is_none() {
                Problem::FieldDeleted
            } else if hidden.contains(&field) {
                Problem::Hidden(field)
            } else {
                let live = trimmed(&database, condition);
                let left = live.matches.values().is_none_or(|left| count(left) > 0);
                match check_condition(&database, if left { &live } else { condition }) {
                    Ok(()) if self.gone_row(automation, &database, condition)? => {
                        Problem::RowGone(field)
                    }
                    Ok(()) => continue,
                    Err(Error::NotFound) => Problem::OptionDeleted(field),
                    Err(Error::WrongKind) => Problem::TypeChanged(field),
                    Err(error) => return Err(error),
                }
            };
            return Ok(Some(Broken {
                table: table.clone(),
                part,
                problem,
            }));
        }
        Ok(None)
    }

    pub(crate) fn gone_row(
        &mut self,
        automation: &Automation,
        database: &Database,
        condition: &Filter,
    ) -> Result<bool, Error> {
        let (Match::Is(Cell::Links(rows))
        | Match::IsNot(Cell::Links(rows))
        | Match::AnyOf(Cell::Links(rows))
        | Match::AllOf(Cell::Links(rows))
        | Match::NoneOf(Cell::Links(rows))) = &condition.matches
        else {
            return Ok(false);
        };
        let Some(target) = &database.field(&condition.field)?.link else {
            return Ok(true);
        };
        let role = Permission::Role(automation.role.clone());
        for row in rows {
            let (table, row) = self.living(target, row)?;
            if self.table_name(&table)?.is_none()
                || !self.reads_scope(&role, &Scope::Table(table.clone()))?
                || database::row_exists(self.table_doc(&table)?, &table, &row).is_err()
            {
                return Ok(true);
            }
        }
        Ok(false)
    }
}
