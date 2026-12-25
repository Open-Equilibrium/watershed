use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub const MAX_TOOLS: usize = 512;
const MAX_TOOL_NAME: usize = 128;

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ToolChoice {
    #[default]
    All,
    ReadOnly,
    Selected(BTreeMap<String, bool>),
}

impl ToolChoice {
    pub fn is_limited(&self) -> bool {
        *self != Self::All
    }

    pub fn gives(&self, tool: &str, reads: bool) -> bool {
        match self {
            Self::All => true,
            Self::ReadOnly => reads,
            Self::Selected(tools) => tools.get(tool) == Some(&true),
        }
    }

    pub fn is_within(&self, other: &Self) -> bool {
        match (self, other) {
            (_, Self::All) | (Self::ReadOnly, Self::ReadOnly) => true,
            (Self::Selected(now), Self::Selected(before)) => {
                let mut on = now.iter().filter(|(_, on)| **on);
                on.all(|(tool, _)| before.get(tool) == Some(&true))
            }
            _ => false,
        }
    }

    pub fn names(&self) -> impl Iterator<Item = &String> {
        let tools = match self {
            Self::Selected(tools) => Some(tools.keys()),
            _ => None,
        };
        tools.into_iter().flatten()
    }

    pub fn check(&self) -> Result<(), String> {
        let Self::Selected(tools) = self else {
            return Ok(());
        };
        if tools.len() > MAX_TOOLS {
            return Err(format!(
                "A capability set names at most {MAX_TOOLS} tools of one MCP server."
            ));
        }
        match tools.keys().find(|tool| !is_tool_name(tool)) {
            Some(tool) => Err(format!(
                "The tool name {tool:?} must be 1 to {MAX_TOOL_NAME} bytes without control or \
                 format characters or spaces at its ends."
            )),
            None => Ok(()),
        }
    }
}

pub fn is_tool_name(name: &str) -> bool {
    (1..=MAX_TOOL_NAME).contains(&name.len())
        && name.trim() == name
        && !name.chars().any(visible_text::hides_in_name)
}
