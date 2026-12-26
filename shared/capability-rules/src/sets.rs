use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::ToolChoice;

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct CapabilitySet {
    pub id: String,
    pub name: String,
    pub skills: BTreeSet<String>,
    pub servers: BTreeSet<String>,
    #[serde(default)]
    pub tools: BTreeMap<String, ToolChoice>,
}

impl CapabilitySet {
    pub fn limit(&self, server: &str) -> Option<&ToolChoice> {
        let choice = self
            .tools
            .get(server)
            .filter(|_| self.servers.contains(server));
        choice.filter(|choice| choice.is_limited())
    }
}
