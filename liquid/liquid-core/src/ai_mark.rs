use serde::{Deserialize, Serialize};

use crate::{AutomationId, Cell, FieldId, OptionId};

pub(crate) const MARK: &str = "ai.";
pub(crate) const NOT_SORTED: &str = "not_sorted.";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Choice {
    Option(OptionId),
    Checked(bool),
}

impl Choice {
    pub fn cell(&self) -> Cell {
        match self {
            Self::Option(option) => Cell::Select(option.clone()),
            Self::Checked(checked) => Cell::Checkbox(*checked),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chance {
    pub choice: Choice,
    pub percent: u8,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MarkState {
    Filled(Choice),
    Unsure,
    Waits {
        computer: String,
        #[serde(default)]
        replica: String,
        #[serde(skip)]
        here: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiMark {
    pub id: String,
    pub at: i64,
    pub automation: AutomationId,
    pub state: MarkState,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chances: Vec<Chance>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unsure: Option<u8>,
}

impl AiMark {
    pub(crate) fn fits(&self, cell: Option<&Cell>) -> bool {
        match &self.state {
            MarkState::Filled(choice) => cell == Some(&choice.cell()),
            MarkState::Unsure | MarkState::Waits { .. } => cell.is_none(),
        }
    }

    pub(crate) fn waits_elsewhere(&self, own: Option<&str>) -> Option<&str> {
        match &self.state {
            MarkState::Waits {
                computer, replica, ..
            } if own != Some(replica) => Some(computer),
            _ => None,
        }
    }

    pub(crate) fn open(&self) -> bool {
        !matches!(self.state, MarkState::Filled(_))
    }
}

pub(crate) fn mark_key(field: &FieldId) -> String {
    format!("{MARK}{field}")
}

pub(crate) fn not_sorted_key(field: &FieldId) -> String {
    format!("{NOT_SORTED}{field}")
}
