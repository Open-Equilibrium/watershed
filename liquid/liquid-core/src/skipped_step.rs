use serde::{Deserialize, Serialize};

use crate::step_condition::{SHORT, Said, condition, field_name, quoted};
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
    pub(crate) fn said(&self, fields: &[Field]) -> Vec<Said> {
        match self {
            Self::NotMet(filter) => {
                let first = std::iter::once(Said::Words("only if ".into()));
                first.chain(condition(fields, filter, SHORT)).collect()
            }
            Self::FormulaError(field) => vec![Said::Words(format!(
                "{} shows an error",
                field_name(fields, field, SHORT)
            ))],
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

#[derive(Clone, Debug, PartialEq)]
pub struct SkippedStep {
    pub step: usize,
    pub what: String,
    pub reason: Vec<Said>,
}

pub(crate) fn field_names(fields: &[Field], named: &[FieldId], most: usize) -> String {
    let name = |field| field_name(fields, field, most);
    listed(named.iter().map(name).collect())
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

    pub(crate) fn step_text(
        &mut self,
        fields: &[Field],
        kind: &StepKind,
        most: usize,
    ) -> Result<String, Error> {
        Ok(match kind {
            StepKind::Set(field) => format!("set {}", field_name(fields, field, most)),
            StepKind::Change(field) => format!("change {}", field_name(fields, field, most)),
            StepKind::AddRow(to) => format!("add a row to {}", self.table_told(to, most)?),
            StepKind::ChangeRows(to) => format!("change rows in {}", self.table_told(to, most)?),
            StepKind::CreatePage => "create a Page".into(),
            StepKind::Notify => "show a notification".into(),
            StepKind::AssignThread => "assign to a new thread".into(),
            StepKind::AssignAgent(agent) => match self.agent_name(agent)? {
                Some(name) => format!("assign to {}", quoted(&name, most)),
                None => "assign to a persistent agent".into(),
            },
            StepKind::Fill(filled) => {
                format!("fill in {} with AI", field_names(fields, filled, most))
            }
        })
    }

    pub(crate) fn table_told(&mut self, table: &BlockId, most: usize) -> Result<String, Error> {
        let lives = self.table_name(table)?.is_some();
        Ok(match self.any_table_name(table) {
            Some(name) if !name.trim().is_empty() => quoted(&name, most),
            _ if lives => "a Table without a name".into(),
            _ => "a deleted Table".into(),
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
                what: self.step_text(&fields, &skip.kind, SHORT)?,
                reason: skip.reason.said(&fields),
            });
        }
        Ok(shown)
    }
}
