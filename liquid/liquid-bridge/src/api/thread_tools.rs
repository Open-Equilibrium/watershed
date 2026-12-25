use std::collections::HashMap;

use flutter_rust_bridge::frb;
use meta_harness_core::McpServer;

use crate::api::capability_sets::BridgeToolChoice;
use crate::api::session::{AgentHost, AgentSession, run};
use crate::mirror::Mirror;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeHostSet {
    pub id: String,
    pub name: String,
    pub skills: Vec<String>,
    pub servers: Vec<String>,
    pub tools: Vec<BridgeToolChoice>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeSetEntry {
    pub name: String,
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeHostSets {
    pub default_set: Option<String>,
    pub sets: Vec<BridgeHostSet>,
    pub skills: Vec<BridgeSetEntry>,
    pub servers: Vec<BridgeSetEntry>,
    pub liquid_skills: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeFollowedSets {
    pub workspace: Option<String>,
    pub sets: Option<BridgeHostSets>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeSetChoiceKind {
    DefaultSet,
    NoSet,
    OneSet,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeSetChoice {
    pub kind: BridgeSetChoiceKind,
    pub id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeToolSwitch {
    pub name: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BridgeToolChanges {
    pub skills: Vec<BridgeToolSwitch>,
    pub servers: Vec<BridgeToolSwitch>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeThreadSetKind {
    NoSet,
    OneSet,
    Custom,
}

#[frb]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeThreadTools {
    pub kind: BridgeThreadSetKind,
    pub set_id: Option<String>,
    pub changes: BridgeToolChanges,
    pub pending: bool,
    #[frb(default = false)]
    pub reaches_lost: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeInstructionOrigin {
    EveryAgent,
    Project,
    Agent,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeInstructionSource {
    pub origin: BridgeInstructionOrigin,
    pub name: String,
    pub changed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeServerVersion {
    pub server: String,
    pub package: String,
    pub current: String,
    pub latest: Option<String>,
    pub newer: bool,
    pub released_ms: Option<i64>,
    pub checked_ms: Option<i64>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeVersions {
    pub check: bool,
    pub servers: Vec<BridgeServerVersion>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeServerTool {
    pub name: String,
    pub description: String,
    pub reads: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeServerTools {
    pub server: String,
    pub tools: Vec<BridgeServerTool>,
    pub signs_in: bool,
    pub seen_ms: i64,
}

impl AgentHost {
    pub fn capabilities_sets(&self) -> Result<BridgeFollowedSets, String> {
        run(self.host.sets()).map(Mirror::mirror)
    }

    pub fn capabilities_versions(&self) -> Result<BridgeVersions, String> {
        run(self.host.versions()).map(Mirror::mirror)
    }

    pub fn capabilities_server_tools(&self) -> Result<Vec<BridgeServerTools>, String> {
        run(self.host.server_tools()).map(Mirror::mirror)
    }

    pub fn capabilities_look_up_tools(&self, server: String) -> Result<BridgeServerTools, String> {
        let seen = run(self.host.look_up_tools(&server))?;
        Ok((server, seen).mirror())
    }

    pub fn capabilities_set_version_check(&self, enabled: bool) -> Result<(), String> {
        run(self.host.set_version_check(enabled))
    }

    pub fn capabilities_fix_version(&self, server: String) -> Result<Vec<String>, String> {
        let server = serde_json::from_str(&server).map_err(|error| error.to_string())?;
        match run(self.host.fix_version(server))? {
            McpServer::Command { args, .. } => Ok(args),
            McpServer::Url { .. } => Err("Only a command starts a package.".into()),
        }
    }

    pub fn capabilities_set_threads(&self) -> Result<HashMap<String, u64>, String> {
        run(self.host.set_threads()).map(|threads| threads.into_iter().collect())
    }
}

impl AgentSession {
    pub fn set_tools(
        &self,
        choice: BridgeSetChoice,
        changes: BridgeToolChanges,
        turned: Vec<BridgeToolSwitch>,
    ) -> Result<(), String> {
        let (choice, changes) = (choice.to_core()?, changes.mirror());
        run(self.thread.set_tools(choice, changes, turned.mirror()))
    }
}
