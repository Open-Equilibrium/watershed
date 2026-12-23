use std::collections::HashMap;

use crate::skipped_step::field_names;
use crate::store::Store;
use crate::{Action, ActionId, FieldId, Filled, Operation, RowId, SkippedStep, Workspace};

pub(crate) fn run_of(action: &Action) -> Option<&ActionId> {
    match &action.operation {
        Operation::Run { run, .. } => Some(run.as_ref().unwrap_or(&action.id)),
        _ => None,
    }
}

pub(crate) fn parts_of<'a>(
    newest_first: impl Iterator<Item = &'a Action>,
) -> HashMap<ActionId, Vec<Action>> {
    let mut parts: HashMap<ActionId, Vec<Action>> = HashMap::new();
    for action in newest_first {
        if let Some(run) = run_of(action) {
            parts.entry(run.clone()).or_default().push(action.clone());
        }
    }
    parts
}

fn filled(action: &Action) -> Option<&Filled> {
    match &action.operation {
        Operation::Run { filled, .. } => filled.as_ref(),
        _ => None,
    }
}

impl<S: Store> Workspace<S> {
    pub(crate) fn filled_title(&mut self, parts: &[Action]) -> Option<String> {
        let table = parts.iter().find_map(filled)?.table.clone();
        let mut asked: Vec<&FieldId> = Vec::new();
        let mut rows: HashMap<&RowId, bool> = HashMap::new();
        let mut unsure: Vec<FieldId> = Vec::new();
        for part in parts.iter().filter_map(filled) {
            for field in part.fields.iter().chain(&part.open) {
                if !asked.contains(&field) {
                    asked.push(field);
                }
            }
            *rows.entry(&part.row).or_default() |= !part.open.is_empty();
            unsure.extend(part.open.iter().cloned());
        }
        let asked: Vec<FieldId> = asked.into_iter().cloned().collect();
        let fields = self.fields_of(&table).ok()?;
        let names = field_names(&fields, &asked);
        let open = rows.values().filter(|open| **open).count();
        Some(match (rows.len(), open) {
            (1, 0) => format!("Filled in {names} with AI"),
            (1, _) if unsure.len() == asked.len() => format!("AI was not sure about {names}"),
            (1, _) => format!(
                "Filled in {names} with AI, not sure about {}",
                field_names(&fields, &unsure)
            ),
            (all, 0) => format!("Filled in {names} in {all} rows with AI"),
            (all, open) => {
                let sure = all - open;
                format!("Filled in {names} in {sure} of {all} rows with AI, {open} not sure")
            }
        })
    }

    pub(crate) fn skipped_in(
        &mut self,
        parts: &[Action],
    ) -> Result<Vec<SkippedStep>, crate::Error> {
        let mut shown = Vec::new();
        for part in parts.iter().rev() {
            if let Operation::Run { skipped, .. } = &part.operation {
                for step in self.skipped_steps(skipped)? {
                    if !shown.contains(&step) {
                        shown.push(step);
                    }
                }
            }
        }
        Ok(shown)
    }
}
