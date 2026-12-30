use std::ops::Range;

use serde::{Deserialize, Serialize};
use visible_text::{hides_in_name, visible_lines};

use crate::assign::on_one_line;
use crate::automation::{Course, Given, Run, tokens};
use crate::calculation::value_of;
use crate::change_rows::{MAX_CHANGED_ROWS, PlannedRow};
use crate::moving_date::Today;
use crate::skipped_step::{SkipReason, StepKind, field_names, listed};
use crate::store::Store;
use crate::told_name::{self, ToldName};
use crate::{
    Automation, AutomationId, AutomationSetup, BlockId, Cell, CellInput, Error, Field, FieldId,
    Filter, Match, Part, Row, RowId, Step, Value, Workspace, database_query, shown_id,
};

pub(crate) const SHORT: usize = 80;
pub(crate) const WHOLE: usize = usize::MAX;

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

#[derive(Clone, Debug, PartialEq)]
pub struct PlannedStep {
    pub what: String,
    pub skipped: Option<String>,
    pub waits: Option<String>,
    pub fields: Vec<Field>,
    pub rows: Vec<PlannedRow>,
    pub more: usize,
}

#[derive(Clone, Debug, PartialEq)]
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

pub(crate) fn holds(shown: &Row, condition: &Filter, today: Today) -> bool {
    let days = condition.matches.on(today);
    let wanted = days.as_ref().unwrap_or(&condition.matches);
    match shown.computed(&condition.field) {
        Some(Value::Error(_)) => false,
        Some(value) => database_query::matches(database_query::value_cell(value).as_ref(), wanted),
        None => database_query::matches(shown.cell(&condition.field), wanted),
    }
}

pub(crate) fn reads(act: &Step) -> Vec<FieldId> {
    let named = |text: &str| tokens(text).map(FieldId::stored).collect();
    match act {
        Step::Set { .. } | Step::Change { .. } => Vec::new(),
        Step::AddRow { cells, .. } => cells
            .iter()
            .filter_map(|(_, input)| match input {
                CellInput::Trigger(from) => Some(from.clone()),
                CellInput::Value(_) | CellInput::TriggerRow => None,
            })
            .collect(),
        Step::ChangeRows(change) => change.reads().cloned().collect(),
        Step::CreatePage { title, .. } => title.iter().cloned().collect(),
        Step::Notify { message } => named(message),
        Step::Assign(assign) => {
            let mut used: Vec<_> = named(&assign.task);
            used.extend(assign.field.clone());
            used
        }
        Step::Fill(fill) => fill.read.clone(),
    }
}

pub(crate) fn known<'a>(fields: &'a [Field], field: &FieldId) -> Option<&'a Field> {
    fields.iter().find(|known| known.id == *field)
}

fn cut(text: &str, most: usize) -> String {
    if most == WHOLE {
        return visible_lines(text);
    }
    let more = match text.chars().count() > most {
        true => "…",
        false => "",
    };
    on_one_line(text, most) + more
}

pub(crate) fn quoted(name: &str, most: usize) -> String {
    told_name::quoted(&cut(name, most))
}

pub(crate) fn value(text: &str, most: usize) -> String {
    told_name::quoted_value(&cut(text, most))
}

pub(crate) fn looks(name: &str) -> String {
    let shown = told_name::quoted(name);
    let seen = |letter: &char| !letter.is_whitespace() && !hides_in_name(*letter);
    shown.chars().filter(seen).collect()
}

pub(crate) fn of_same_name(is_it: impl Iterator<Item = bool>) -> String {
    let is_it: Vec<bool> = is_it.collect();
    match (is_it.iter().position(|it| *it), is_it.len()) {
        (Some(at), all) if all > 1 => format!(" ({} of {all})", at + 1),
        _ => String::new(),
    }
}

pub(crate) fn field_name(fields: &[Field], field: &FieldId, most: usize) -> String {
    let Some(found) = known(fields, field) else {
        return "a deleted field".into();
    };
    let shown = looks(&found.name);
    let same = fields.iter().filter(|other| looks(&other.name) == shown);
    quoted(&found.name, most) + &of_same_name(same.map(|other| other.id == *field))
}

pub(crate) fn cell_text(field: &Field, cell: &Cell, most: usize) -> String {
    match cell {
        Cell::Number(number) if !field.prefix.is_empty() => {
            value(&shown_id::written(&field.prefix, *number as u64), most)
        }
        Cell::Checkbox(yes) => if *yes { "checked" } else { "not checked" }.into(),
        Cell::Links(rows) if most == WHOLE && !rows.is_empty() => {
            let named = |row: &RowId| match &field.link {
                Some(table) => ToldName::Row(table.clone(), row.clone()).later(),
                None => "a row".into(),
            };
            listed(rows.iter().map(named).collect())
        }
        Cell::Links(rows) if rows.len() == 1 => "the chosen row".into(),
        Cell::Links(rows) => format!("the {} chosen rows", rows.len()),
        Cell::Empty => "nothing".into(),
        _ => value(&value_of(Some(cell), field).to_string(), most),
    }
}

pub(crate) fn condition_text(fields: &[Field], condition: &Filter, most: usize) -> String {
    let Some(field) = known(fields, &condition.field) else {
        return "a deleted field is met".into();
    };
    let shown = |cell: &Cell| cell_text(field, cell, most);
    let checked = |yes: bool| if yes { "is checked" } else { "is not checked" }.to_owned();
    let dated = |value: &Cell| matches!(value, Cell::Date(_));
    let said = match &condition.matches {
        Match::Empty | Match::Is(Cell::Empty) => "is empty".into(),
        Match::NotEmpty | Match::IsNot(Cell::Empty) => "is not empty".into(),
        Match::Is(Cell::Checkbox(yes)) => checked(*yes),
        Match::IsNot(Cell::Checkbox(yes)) => checked(!yes),
        Match::Is(value) => format!("is {}", shown(value)),
        Match::IsNot(value) => format!("is not {}", shown(value)),
        Match::ThisRow => "is this row".into(),
        Match::AnyOf(values) => format!("contains any of {}", shown(values)),
        Match::AllOf(values) => format!("contains all of {}", shown(values)),
        Match::NoneOf(values) => format!("contains none of {}", shown(values)),
        Match::Contains(text) => format!("contains {}", value(text, most)),
        Match::Above(value) if dated(value) => format!("is after {}", shown(value)),
        Match::Below(value) if dated(value) => format!("is before {}", shown(value)),
        Match::Above(value) => format!("is more than {}", shown(value)),
        Match::Below(value) => format!("is less than {}", shown(value)),
        Match::Moving(moving) => moving.said(),
        Match::Between(from, to) => {
            format!("is between {} and {}", value(from, most), value(to, most))
        }
    };
    format!("{} {said}", field_name(fields, &field.id, most))
}

pub(crate) fn only_if_text(fields: &[Field], conditions: &[Filter], most: usize) -> String {
    let said: Vec<_> = conditions
        .iter()
        .map(|condition| condition_text(fields, condition, most))
        .collect();
    format!("only if {}", said.join(" and "))
}

impl<S: Store> Workspace<S> {
    pub(crate) fn unmet(
        &mut self,
        table: &BlockId,
        row: &RowId,
        conditions: &[Filter],
    ) -> Result<Option<SkipReason>, Error> {
        if conditions.is_empty() {
            return Ok(None);
        }
        let shown = self.calculated_row(table, row)?;
        let today = self.today();
        for condition in conditions {
            if matches!(shown.computed(&condition.field), Some(Value::Error(_))) {
                return Ok(Some(SkipReason::FormulaError(condition.field.clone())));
            }
            if !holds(&shown, condition, today) {
                return Ok(Some(SkipReason::NotMet(condition.clone())));
            }
        }
        Ok(None)
    }

    pub(crate) fn rehearse<T>(
        &mut self,
        automation: &Automation,
        table: &BlockId,
        row: &RowId,
        part: Range<usize>,
        look: impl FnOnce(&mut Self) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let course = Course::default();
        let mut run = Run::new(automation, table.clone(), row, Given::Plan, &course);
        let seen = self
            .permitted(automation, table)
            .and_then(|()| self.take_steps(&mut run, part))
            .and_then(|_| look(self));
        self.rollback();
        seen
    }

    pub fn test_plan(&mut self, automation: &AutomationId) -> Result<TestPlan, Error> {
        let automation = self.automation(automation)?;
        let (table, row) = self.test_row(&automation)?;
        let fields = self.fields_of(&table)?;
        let mut steps = Vec::new();
        for step in &automation.setup.steps {
            steps.push(PlannedStep {
                what: self.step_text(&fields, &StepKind::of(&step.act), SHORT)?,
                skipped: None,
                waits: None,
                fields: Vec::new(),
                rows: Vec::new(),
                more: 0,
            });
        }
        let broken = self.broken(&automation)?;
        let until = match broken.as_ref().map(|broken| &broken.part) {
            None => steps.len(),
            Some(Part::Condition) => 0,
            Some(Part::StepCondition(step) | Part::Step(step)) => step - 1,
        };
        let course = Course::default();
        let mut run = Run::new(&automation, table.clone(), &row, Given::Plan, &course);
        let tried = self
            .permitted(&automation, &table)
            .and_then(|()| self.take_steps(&mut run, 0..until));
        self.rollback();
        for skip in run.skipped {
            steps[skip.step - 1].skipped = Some(skip.reason.text(&fields));
        }
        for change in run.changing {
            let planned = &mut steps[change.step - 1];
            let rows = match change.count {
                1 => "1 row".into(),
                MAX_CHANGED_ROWS => "1,000 rows".into(),
                count => format!("{count} rows"),
            };
            planned.what = planned
                .what
                .replacen("change rows", &format!("change {rows}"), 1);
            planned.more = change.count - change.rows.len();
            planned.fields = change.fields;
            planned.rows = change.rows;
        }
        for (step, needs) in run.waiting {
            let needs = field_names(&fields, &needs, SHORT);
            steps[step - 1].waits = Some(format!("depends on what AI fills in for {needs}"));
        }
        Ok(TestPlan {
            title: self.title_for(&automation.role, &table, &row)?,
            steps,
            failure: match broken {
                Some(broken) => Some(Error::Refused(self.broken_text(&broken)?)),
                None => tried.err(),
            },
        })
    }
}
