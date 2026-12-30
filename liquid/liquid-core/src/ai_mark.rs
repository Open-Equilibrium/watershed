use serde::{Deserialize, Serialize};

use crate::database::ID_BYTES;
use crate::{AutomationId, Cell, FieldId, OptionId};

pub(crate) const MARK: &str = "ai.";
pub(crate) const NOT_SORTED: &str = "not_sorted.";
const BESIDE_CELLS: [&str; 2] = [MARK, NOT_SORTED];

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

    pub(crate) fn held_bytes(&self) -> usize {
        2 * ID_BYTES + self.chances.len() * (size_of::<Chance>() + ID_BYTES)
    }

    pub(crate) fn waits(&self) -> bool {
        matches!(self.state, MarkState::Waits { .. })
    }

    pub(crate) fn open(&self) -> bool {
        !matches!(self.state, MarkState::Filled(_))
    }
}

pub(crate) fn filled(stored: &str) -> Option<Choice> {
    match serde_json::from_str::<AiMark>(stored).ok()?.state {
        MarkState::Filled(choice) => Some(choice),
        _ => None,
    }
}

pub(crate) fn beside_cell(key: &str) -> Option<&str> {
    BESIDE_CELLS
        .iter()
        .find_map(|beside| key.strip_prefix(beside))
}

pub(crate) fn mark_key(field: &FieldId) -> String {
    format!("{MARK}{field}")
}

pub(crate) fn is_open_mark(key: &str, stored: &str) -> bool {
    let mark = key.strip_prefix(MARK);
    mark.is_some_and(|_| serde_json::from_str::<AiMark>(stored).is_ok_and(|mark| mark.open()))
}

pub(crate) fn not_sorted_key(field: &str, choice: &str) -> String {
    format!("{NOT_SORTED}{field}/{choice}")
}

pub(crate) fn choices(cell: &Cell) -> Vec<&str> {
    match cell {
        Cell::Checkbox(true) => vec!["true"],
        Cell::Checkbox(false) => vec!["false"],
        Cell::Select(_) | Cell::Options(_) => crate::values::ids(cell),
        Cell::Text(_) | Cell::Number(_) | Cell::Date(_) => vec![""],
        _ => Vec::new(),
    }
}
