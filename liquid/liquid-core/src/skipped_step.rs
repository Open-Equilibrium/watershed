use serde::{Deserialize, Serialize};

use crate::step_condition::{condition_text, known, quoted};
use crate::store::Store;
use crate::{
    Assignee, BlockId, Document, Error, Field, FieldId, Filter, Step, Workspace, database,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StepKind {
    Set(FieldId),
    Change(FieldId),
    AddRow(BlockId),
    ChangeRows(BlockId),
    CreatePage,
    Notify,
    AssignThread,
    AssignAgent(String),
    Fill(Vec<FieldId>),
}

impl StepKind {
    pub(crate) fn of(act: &Step) -> Self {
        match act {
            Step::Set { field, .. } => Self::Set(field.clone()),
            Step::Change { field, .. } => Self::Change(field.clone()),
            Step::AddRow { table, .. } => Self::AddRow(table.clone()),
            Step::ChangeRows(change) => Self::ChangeRows(change.table.clone()),
            Step::CreatePage { .. } => Self::CreatePage,
            Step::Notify { .. } => Self::Notify,
            Step::Assign(assign) => match &assign.to {
                Assignee::Thread(_) => Self::AssignThread,
                Assignee::Agent(agent) => Self::AssignAgent(agent.id.clone()),
            },
            Step::Fill(fill) => Self::Fill(fill.fill.clone()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SkipReason {
    NotMet(Filter),
    FormulaError(FieldId),
}

impl SkipReason {
    pub(crate) fn text(&self, fields: &[Field]) -> String {
        match self {
            Self::NotMet(condition) => format!("only if {}", condition_text(fields, condition)),
            Self::FormulaError(field) => match known(fields, field) {
                Some(field) => format!("{} shows an error", quoted(&field.name)),
                None => "a deleted field shows an error".into(),
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Skipped {
    pub table: BlockId,
    pub step: usize,
    pub kind: StepKind,
    pub reason: SkipReason,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkippedStep {
    pub step: usize,
    pub what: String,
    pub reason: String,
}

pub(crate) fn field_names(fields: &[Field], named: &[FieldId]) -> String {
    let names = named
        .iter()
        .map(|field| match known(fields, field) {
            Some(field) => quoted(&field.name),
            None => "a deleted field".into(),
        })
        .collect();
    listed(names)
}

pub(crate) fn listed(mut names: Vec<String>) -> String {
    let last = names.pop().unwrap_or_default();
    match names.is_empty() {
        true => last,
        false => format!("{} and {last}", names.join(", ")),
    }
}

impl<S: Store> Workspace<S> {
    pub(crate) fn fields_of(&mut self, table: &BlockId) -> Result<Vec<Field>, Error> {
        let doc = self.doc(&Document::Table(table.clone()));
        let read = crate::assign::known(doc.and_then(|doc| database::read(doc, table)))?.flatten();
        Ok(read.map(|database| database.fields).unwrap_or_default())
    }

    pub(crate) fn step_text(&mut self, fields: &[Field], kind: &StepKind) -> Result<String, Error> {
        Ok(match kind {
            StepKind::Set(field) => match known(fields, field) {
                Some(field) => format!("set {}", quoted(&field.name)),
                None => "set a deleted field".into(),
            },
            StepKind::Change(field) => match known(fields, field) {
                Some(field) => format!("change {}", quoted(&field.name)),
                None => "change a deleted field".into(),
            },
            StepKind::AddRow(to) => match self.any_table_name(to) {
                Some(name) if !name.is_empty() => format!("add a row to {}", quoted(&name)),
                _ => "add a row to a deleted Table".into(),
            },
            StepKind::ChangeRows(to) => match self.any_table_name(to) {
                Some(name) if !name.is_empty() => format!("change rows in {}", quoted(&name)),
                _ => "change rows in a deleted Table".into(),
            },
            StepKind::CreatePage => "create a Page".into(),
            StepKind::Notify => "show a notification".into(),
            StepKind::AssignThread => "assign to a new thread".into(),
            StepKind::AssignAgent(agent) => match self.agent_name(agent)? {
                Some(name) => format!("assign to {}", quoted(&name)),
                None => "assign to a persistent agent".into(),
            },
            StepKind::Fill(filled) => format!("fill in {} with AI", field_names(fields, filled)),
        })
    }

    fn agent_name(&mut self, agent: &str) -> Result<Option<String>, Error> {
        let kept = self.automations()?;
        let mut named = kept
            .iter()
            .filter_map(|automation| automation.setup.assigns());
        Ok(named.find_map(|assign| match &assign.to {
            Assignee::Agent(known) if known.id == agent => Some(known.name.clone()),
            _ => None,
        }))
    }

    pub(crate) fn skipped_steps(&mut self, skipped: &[Skipped]) -> Result<Vec<SkippedStep>, Error> {
        let Some(first) = skipped.first() else {
            return Ok(Vec::new());
        };
        let fields = self.fields_of(&first.table)?;
        let mut shown = Vec::new();
        for skip in skipped {
            shown.push(SkippedStep {
                step: skip.step,
                what: self.step_text(&fields, &skip.kind)?,
                reason: skip.reason.text(&fields),
            });
        }
        Ok(shown)
    }
}
