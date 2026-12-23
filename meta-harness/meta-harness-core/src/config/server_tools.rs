use std::collections::{BTreeMap, BTreeSet};

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::tools::filled;
use super::{Blocks, HostValues, McpServer, ValueKind, json};
use crate::store::failed;

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS server_tools (
    server TEXT PRIMARY KEY, given TEXT NOT NULL, seen TEXT NOT NULL);
";

pub(crate) const MAX_TOOLS: usize = 512;
const MAX_TOOL_NAME: usize = 128;
const MAX_DESCRIPTION: usize = 200;

const REPEATS: &str = "Not shown: this description repeats a stored value.";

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

    pub(crate) fn gives(&self, tool: &str, reads: bool) -> bool {
        match self {
            Self::All => true,
            Self::ReadOnly => reads,
            Self::Selected(tools) => tools.get(tool) == Some(&true),
        }
    }

    pub(crate) fn is_within(&self, other: &Self) -> bool {
        match (self, other) {
            (_, Self::All) | (Self::ReadOnly, Self::ReadOnly) => true,
            (Self::Selected(now), Self::Selected(before)) => {
                let mut on = now.iter().filter(|(_, on)| **on);
                on.all(|(tool, _)| before.get(tool) == Some(&true))
            }
            _ => false,
        }
    }

    pub(crate) fn mark(&self) -> Option<String> {
        let given: BTreeSet<&String> = match self {
            Self::All => return None,
            Self::ReadOnly => return Some("read-only".to_owned()),
            Self::Selected(tools) => tools
                .iter()
                .filter(|(_, on)| **on)
                .map(|(t, _)| t)
                .collect(),
        };
        Some(digest(&json(&given)))
    }

    pub(super) fn check(&self) -> Result<(), String> {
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

pub(crate) fn is_tool_name(name: &str) -> bool {
    (1..=MAX_TOOL_NAME).contains(&name.len())
        && name.trim() == name
        && !name.chars().any(crate::visible::hides_in_name)
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ServerTool {
    pub name: String,
    pub description: String,
    pub reads: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct ServerTools {
    pub tools: Vec<ServerTool>,
    pub signs_in: bool,
    pub seen_ms: u64,
}

impl ServerTools {
    pub(crate) fn add(&mut self, tool: &Value) {
        let Some(name) = tool["name"].as_str().filter(|name| is_tool_name(name)) else {
            return;
        };
        let reads = tool["annotations"]["readOnlyHint"] == true;
        if let Some(twin) = self.tools.iter_mut().find(|tool| tool.name == name) {
            twin.reads &= reads;
        } else if self.tools.len() < MAX_TOOLS {
            self.tools.push(ServerTool {
                name: name.to_owned(),
                description: shown(tool["description"].as_str().unwrap_or_default()),
                reads,
            });
        }
    }

    pub(crate) fn reads(&self, name: &str) -> bool {
        self.tools
            .iter()
            .any(|tool| tool.name == name && tool.reads)
    }

    pub(crate) fn asking_to_sign_in() -> Self {
        Self {
            signs_in: true,
            ..Self::default()
        }
    }

    fn tidied(mut self, values: &HostValues) -> Self {
        self.tools.truncate(MAX_TOOLS);
        self.tools.retain(|tool| is_tool_name(&tool.name));
        for tool in &mut self.tools {
            tool.description = shown(&tool.description);
            if values.repeated_in(&tool.description) {
                tool.description = REPEATS.to_owned();
            }
        }
        self
    }
}

fn shown(description: &str) -> String {
    let start = crate::util::prefix(description, MAX_DESCRIPTION * 8);
    let line = crate::util::collapse(start);
    let plain: String = line
        .chars()
        .filter(|c| !crate::visible::hides_in_name(*c))
        .collect();
    crate::util::clamp(&plain, MAX_DESCRIPTION)
}

pub(crate) fn digest(text: &str) -> String {
    use sha2::Digest as _;
    crate::util::hex(&sha2::Sha256::digest(text)[..8])
}

pub(crate) fn given(name: &str, server: &McpServer, values: &HostValues) -> String {
    let (kind, keys) = match server {
        McpServer::Command { env, .. } => (ValueKind::Env, env),
        McpServer::Url { headers, .. } => (ValueKind::Header, headers),
    };
    digest(&json(&(server, filled(name, kind, keys, values))))
}

pub(crate) fn save(
    db: &Connection,
    blocks: &Blocks,
    values: &HostValues,
    server: &str,
    asked: &str,
    seen: ServerTools,
    now: u64,
) -> Result<ServerTools, String> {
    let definition = blocks.mcp_servers.get(server);
    let definition =
        definition.ok_or_else(|| format!("There is no MCP server {server} on this host."))?;
    if given(server, definition, values) != asked {
        return Err(format!(
            "The MCP server {server} changed after it was asked for its tools; look them up again."
        ));
    }
    let seen = ServerTools {
        seen_ms: now,
        ..seen.tidied(values)
    };
    db.execute(
        "INSERT OR REPLACE INTO server_tools (server, given, seen) VALUES (?1, ?2, ?3)",
        params![server, asked, json(&seen)],
    )
    .map_err(failed)?;
    Ok(seen)
}

pub(crate) fn all(
    db: &Connection,
    blocks: &Blocks,
    values: &HostValues,
) -> Result<BTreeMap<String, ServerTools>, String> {
    let mut query = db
        .prepare("SELECT server, given, seen FROM server_tools")
        .map_err(failed)?;
    let rows = query
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .map_err(failed)?;
    let mut servers = BTreeMap::new();
    for row in rows {
        let (server, saved, seen): (String, String, String) = row.map_err(failed)?;
        let definition = blocks.mcp_servers.get(&server);
        if definition.is_some_and(|definition| given(&server, definition, values) == saved) {
            servers.insert(
                server,
                serde_json::from_str(&seen).map_err(|e| e.to_string())?,
            );
        }
    }
    Ok(servers)
}
