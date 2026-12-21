use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

pub(crate) const NOT_YET: &str = "This agent host does not take capability sets yet.";

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct Sets {
    pub default: Option<String>,
    pub sets: Vec<CapabilitySet>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct CapabilitySet {
    pub id: String,
    pub name: String,
    pub skills: BTreeSet<String>,
    pub servers: BTreeSet<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SetChoice {
    #[default]
    Default,
    None,
    Id(String),
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct ToolChanges {
    #[serde(default)]
    pub skills: BTreeMap<String, bool>,
    #[serde(default)]
    pub servers: BTreeMap<String, bool>,
}

impl ToolChanges {
    pub fn is_empty(&self) -> bool {
        self.skills.is_empty() && self.servers.is_empty()
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ThreadSet {
    None,
    Id(String),
    Custom,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ThreadTools {
    pub set: ThreadSet,
    pub changes: ToolChanges,
    pub pending: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct CarriedTools {
    pub workspace: String,
    pub set: Option<String>,
    pub changes: ToolChanges,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum InstructionOrigin {
    EveryAgent,
    Project,
    Agent,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct InstructionSource {
    pub origin: InstructionOrigin,
    pub name: String,
    pub changed: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ServerVersion {
    pub package: String,
    pub current: String,
    pub latest: Option<String>,
    pub released_ms: Option<u64>,
    pub checked_ms: Option<u64>,
    pub error: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct Versions {
    pub check: bool,
    pub servers: BTreeMap<String, ServerVersion>,
}
