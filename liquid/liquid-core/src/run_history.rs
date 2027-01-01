use std::collections::HashMap;

use crate::agent_turn::turn_of;
use crate::store::Store;
use crate::told_name::fields_later;
use crate::{Action, ActionId, FieldId, Filled, Operation, RowId, SkippedStep, Workspace};

pub(crate) fn run_of(action: &Action) -> Option<&ActionId> {
    match &action.operation {
        Operation::Run { run, .. } => Some(run.as_ref().unwrap_or(&action.id)),
        _ => None,
    }
}

pub(crate) fn group_of(action: &Action, turns: bool) -> Option<&ActionId> {
    run_of(action).or_else(|| turn_of(action).filter(|_| turns))
}

pub(crate) fn parts_of<'a>(
    newest_first: impl Iterator<Item = &'a Action>,
    turns: bool,
) -> HashMap<ActionId, Vec<Action>> {
    let mut parts: HashMap<ActionId, Vec<Action>> = HashMap::new();
    for action in newest_first {
        if let Some(run) = group_of(action, turns) {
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

pub(crate) fn nameless_filled(parts: &[Action]) -> Option<String> {
    let table = parts.iter().find_map(filled)?.table.clone();
    let mut sure: Vec<FieldId> = Vec::new();
    let mut rows: HashMap<&RowId, (bool, Vec<FieldId>)> = HashMap::new();
    for part in parts.iter().rev().filter_map(filled) {
        let (wrote, open) = rows.entry(&part.row).or_default();
        *wrote |= !part.fields.is_empty();
        open.extend(part.open.iter().cloned());
        open.retain(|field| !part.fields.contains(field));
        for field in &part.fields {
            if !sure.contains(field) {
                sure.push(field.clone());
            }
        }
    }
    let names = fields_later(&table, &sure);
    let all = rows.len();
    let wrote = rows.values().filter(|(wrote, _)| *wrote).count();
    let open: Vec<&Vec<FieldId>> = rows.values().map(|(_, open)| open).collect();
    let unsure = open.iter().filter(|open| !open.is_empty()).count();
    if all == 1 {
        let about = fields_later(&table, open[0]);
        return Some(match (wrote, unsure) {
            (_, 0) => format!("Filled in {names} with AI"),
            (0, _) => format!("AI was not sure about {about}"),
            _ => format!("Filled in {names} with AI, not sure about {about}"),
        });
    }
    let told = match wrote == all {
        true => format!("Filled in {names} in {all} rows with AI"),
        false => format!("Filled in {names} in {wrote} of {all} rows with AI"),
    };
    Some(match (wrote, unsure) {
        (0, _) => format!("AI was not sure in {all} rows"),
        (_, 0) => told,
        _ => format!("{told}, {unsure} not sure"),
    })
}

impl<S: Store> Workspace<S> {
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
