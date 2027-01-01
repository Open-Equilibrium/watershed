use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

macro_rules! for_kinds {
    ($action:ident) => {
        $action!(instructions, Instruction, text);
        $action!(skills, Skill, files);
        $action!(mcp_servers, McpServer, server);
    };
}

mod by_name;
mod by_products;
mod check;
mod claude_state;
pub(crate) mod desired;
mod homes;
mod import;
pub use import::review_import;
pub(crate) mod instance_homes;
pub(crate) mod kept;
mod keys;
mod proposal;
pub use proposal::{SkillSource, Submission};
pub(crate) mod sets;
pub(crate) mod shared;
mod skill_folders;
pub(crate) mod tools;
pub(crate) mod values;
mod version_order;
pub(crate) mod versions;

pub(crate) use check::Checker;
pub use check::{Diagnostic, SyntaxCheck};
pub use desired::{ApplyReport, Block, BlockKind, BlockReport, BlockState, Choices, Follows};
pub(crate) use homes::{Homes, provider_instances, sign_out_codex};
pub(crate) use instance_homes::Person;
pub use instance_homes::UnusedHome;
pub use sets::{CapabilitySet, HostSets, Sent, SentBlock, SetChoice, Sets, ToolChanges};
pub(crate) use tools::{Catalog, Managed};
pub(crate) use values::HostValues;
pub use values::{ValueKeys, ValueKind};
pub use versions::{ServerVersion, Versions, fixed_version};

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct Blocks {
    #[serde(default)]
    pub instructions: BTreeMap<String, String>,
    #[serde(default)]
    pub skills: BTreeMap<String, BTreeMap<String, String>>,
    #[serde(default)]
    pub mcp_servers: BTreeMap<String, McpServer>,
}

impl Blocks {
    pub(crate) fn holds(&self, block: &Block) -> bool {
        match block.kind {
            BlockKind::Instruction => self.instructions.contains_key(&block.name),
            BlockKind::Skill => self.skills.contains_key(&block.name),
            BlockKind::McpServer => self.mcp_servers.contains_key(&block.name),
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(try_from = "keys::McpObject", into = "keys::McpFile")]
pub enum McpServer {
    Command {
        command: String,
        args: Vec<String>,
        env: BTreeSet<String>,
    },
    Url {
        url: String,
        headers: BTreeSet<String>,
    },
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    Instruction {
        name: String,
        text: Option<String>,
    },
    Skill {
        name: String,
        #[serde(default, deserialize_with = "proposal::files")]
        files: Option<BTreeMap<String, String>>,
    },
    McpServer {
        name: String,
        server: Option<McpServer>,
    },
}

impl Change {
    pub(crate) fn block(&self) -> Block {
        let (kind, name) = match self {
            Self::Instruction { name, .. } => (BlockKind::Instruction, name),
            Self::Skill { name, .. } => (BlockKind::Skill, name),
            Self::McpServer { name, .. } => (BlockKind::McpServer, name),
        };
        Block {
            kind,
            name: name.clone(),
        }
    }

    pub(crate) fn stands_in(&self, blocks: &Blocks) -> bool {
        match self {
            Self::Instruction { name, text } => blocks.instructions.get(name) == text.as_ref(),
            Self::Skill { name, files } => blocks.skills.get(name) == files.as_ref(),
            Self::McpServer { name, server } => blocks.mcp_servers.get(name) == server.as_ref(),
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Proposed {
    Changes(Vec<Change>),
    Sourced {
        base_revision: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reviewed_import: Option<String>,
        changes: Vec<Change>,
        sources: BTreeMap<String, SkillSource>,
    },
    Restore(u64),
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Proposal {
    pub number: u64,
    pub summary: String,
    pub proposed: Proposed,
    pub client: String,
    pub at_ms: u64,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Proposed,
    Approved,
    Rejected,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct LogEntry {
    pub number: u64,
    pub at_ms: u64,
    pub client: String,
    pub action: Action,
    pub proposal: u64,
    pub revision: Option<u64>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Current {
    pub revision: u64,
    pub blocks: Blocks,
    pub values: BTreeMap<String, ValueKeys>,
    pub sets: Option<Sets>,
}

pub(crate) fn apply(blocks: &mut Blocks, change: Change) {
    fn set<T>(map: &mut BTreeMap<String, T>, name: String, value: Option<T>) {
        match value {
            Some(value) => map.insert(name, value),
            None => map.remove(&name),
        };
    }
    match change {
        Change::Instruction { name, text } => set(&mut blocks.instructions, name, text),
        Change::Skill { name, files } => set(&mut blocks.skills, name, files),
        Change::McpServer { name, server } => set(&mut blocks.mcp_servers, name, server),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeDirection {
    Add,
    Replace,
    Remove,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Difference {
    pub direction: ChangeDirection,
    pub change: Change,
}

pub fn diff_blocks(from: &Blocks, to: &Blocks) -> Vec<Difference> {
    let mut differences = Vec::new();
    macro_rules! diff {
        ($field:ident, $kind:ident, $value:ident) => {
            diff_map(
                &mut differences,
                &from.$field,
                &to.$field,
                |name, $value| Change::$kind { name, $value },
            )
        };
    }
    for_kinds!(diff);
    differences
}

fn diff_map<T: Clone + PartialEq>(
    differences: &mut Vec<Difference>,
    from: &BTreeMap<String, T>,
    to: &BTreeMap<String, T>,
    change: impl Fn(String, Option<T>) -> Change,
) {
    for (name, value) in from {
        let direction = match to.get(name) {
            Some(existing) if existing == value => continue,
            Some(_) => ChangeDirection::Replace,
            None => ChangeDirection::Add,
        };
        differences.push(Difference {
            direction,
            change: change(name.clone(), Some(value.clone())),
        });
    }
    for name in to.keys().filter(|name| !from.contains_key(*name)) {
        differences.push(Difference {
            direction: ChangeDirection::Remove,
            change: change(name.clone(), None),
        });
    }
}

const MAX_NAME: usize = 64;
pub(crate) const MAX_SUMMARY: usize = 1000;
const MAX_TEXT: usize = 256 * 1024;
pub(crate) const MAX_ENTRIES: usize = 256;
const MAX_FIELD: usize = 4096;
const MAX_TOTAL: usize = 8 * 1024 * 1024;

pub(crate) fn check_change(change: &Change) -> Result<(), String> {
    match change {
        Change::Instruction { name, text } => {
            check_instruction_name(name)?;
            text.as_deref()
                .map_or(Ok(()), |t| check_text("An instruction", t, MAX_TEXT))
        }
        Change::Skill { name, files } => {
            check_name(name)?;
            files
                .as_ref()
                .map_or(Ok(()), check_skill)
                .map_err(|error| format!("Skill {name:?} is incomplete. {error}"))
        }
        Change::McpServer { name, server } => {
            check_name(name)?;
            server.as_ref().map_or(Ok(()), check_server)
        }
    }
}

pub(crate) fn check_instruction_name(name: &str) -> Result<(), String> {
    let fine = !name.is_empty()
        && name.len() <= MAX_NAME
        && name.trim() == name
        && name
            .chars()
            .all(|c| !visible_text::hides_in_name(c) && c != '/' && c != '\\');
    if fine {
        Ok(())
    } else {
        Err(format!(
            "The instruction name {name:?} must be 1 to {MAX_NAME} bytes without control or format characters, / or \\, or leading or trailing spaces."
        ))
    }
}

pub(crate) fn check_name(name: &str) -> Result<(), String> {
    let fine = !name.is_empty()
        && name.len() <= MAX_NAME
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if fine {
        Ok(())
    } else {
        Err(format!(
            "The name {name:?} must be 1 to {MAX_NAME} letters, digits, - or _."
        ))
    }
}

pub(crate) fn check_text(what: &str, text: &str, max: usize) -> Result<(), String> {
    if text.len() > max || text.contains('\0') {
        Err(format!(
            "{what} is too large or holds a NUL character (at most {max} bytes)."
        ))
    } else {
        Ok(())
    }
}

fn check_skill(files: &BTreeMap<String, String>) -> Result<(), String> {
    if !files.contains_key("SKILL.md") {
        return Err("A skill needs a SKILL.md.".to_owned());
    }
    tools::front_name(files)
        .map_or(Ok(()), check_name)
        .map_err(|error| format!("SKILL.md: {error}"))?;
    if let Some(path) = files.keys().nth(MAX_ENTRIES) {
        return Err(format!(
            "Refused {path:?}. A skill holds at most {MAX_ENTRIES} files."
        ));
    }
    let folded: BTreeMap<_, _> = files.keys().map(|p| (p.to_ascii_lowercase(), p)).collect();
    for (path, text) in files {
        let fine = path.len() <= 255
            && path.split('/').all(|part| {
                !part.is_empty()
                    && !part.starts_with('.')
                    && !part.ends_with('.')
                    && part
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
            });
        if !fine {
            return Err(format!(
                "The skill path {path:?} must be relative, without empty, hidden or .. parts or a dot at the end of a name."
            ));
        }
        let key = path.to_ascii_lowercase();
        let other = folded[&key];
        if other != path {
            return Err(format!("Skill paths {path:?} and {other:?} clash in case."));
        }
        for (at, _) in key.match_indices('/') {
            if let Some(parent) = folded.get(&key[..at]) {
                return Err(format!("Skill paths {path:?} and {parent:?} clash."));
            }
        }
        check_text(&format!("Skill file {path:?}"), text, MAX_TEXT)?;
    }
    Ok(())
}

pub(crate) fn check_server(server: &McpServer) -> Result<(), String> {
    match server {
        McpServer::Command { command, args, env } => {
            if command.is_empty() {
                return Err("An MCP server needs a command.".to_owned());
            }
            if args.len() > MAX_ENTRIES || env.len() > MAX_ENTRIES {
                return Err(format!(
                    "An MCP server has at most {MAX_ENTRIES} arguments and variables."
                ));
            }
            for text in std::iter::once(command).chain(args) {
                check_text("An MCP server field", text, MAX_FIELD)?;
            }
            env.iter()
                .try_for_each(|key| check_key(ValueKind::Env, key))
        }
        McpServer::Url { url, headers } => {
            check_text("An MCP server address", url, MAX_FIELD)?;
            if !(url.starts_with("https://") || url.starts_with("http://")) {
                return Err(format!(
                    "The MCP server address {url:?} must use http or https."
                ));
            }
            if headers.len() > MAX_ENTRIES {
                return Err(format!("An MCP server has at most {MAX_ENTRIES} headers."));
            }
            headers
                .iter()
                .try_for_each(|key| check_key(ValueKind::Header, key))
        }
    }
}

pub(crate) fn check_key(kind: ValueKind, key: &str) -> Result<(), String> {
    let fine = !key.is_empty()
        && key.len() <= MAX_NAME
        && match kind {
            ValueKind::Env => {
                !key.as_bytes()[0].is_ascii_digit()
                    && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            }
            ValueKind::Header => key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
        };
    match (fine, kind) {
        (true, _) => Ok(()),
        (false, ValueKind::Env) => Err(format!(
            "The variable name {key:?} must be letters, digits and _."
        )),
        (false, ValueKind::Header) => Err(format!(
            "The header name {key:?} must be letters, digits, - and _."
        )),
    }
}

pub(crate) fn check_value(kind: ValueKind, value: &str) -> Result<(), String> {
    check_text("A value", value, MAX_FIELD)?;
    if kind == ValueKind::Header && value.contains(['\r', '\n']) {
        return Err("A header value cannot hold a line break.".to_owned());
    }
    Ok(())
}

pub(crate) fn check_blocks(blocks: &Blocks) -> Result<(), String> {
    check_size(blocks)?;
    let changes = diff_blocks(blocks, &Blocks::default());
    changes
        .iter()
        .try_for_each(|difference| check_change(&difference.change))
}

pub(crate) fn check_capacity(blocks: &Blocks) -> Result<(), String> {
    let entries = [
        blocks.instructions.len(),
        blocks.skills.len(),
        blocks.mcp_servers.len(),
    ];
    if entries.iter().any(|n| *n > MAX_ENTRIES) || !crate::util::json_fits(blocks, MAX_TOTAL) {
        return Err(format!(
            "A revision holds at most {MAX_ENTRIES} blocks of each kind and {MAX_TOTAL} bytes."
        ));
    }
    Ok(())
}

pub(crate) fn check_size(blocks: &Blocks) -> Result<(), String> {
    check_capacity(blocks)?;
    let folded: std::collections::BTreeSet<String> = blocks
        .skills
        .keys()
        .map(|n| n.to_ascii_lowercase())
        .collect();
    if folded.len() < blocks.skills.len() {
        return Err("Two skills differ only in case, so they would share one folder.".to_owned());
    }
    let mut owners = BTreeMap::new();
    for (folder, files) in &blocks.skills {
        for name in tools::skill_names(folder, files) {
            let owner = owners.insert(name.to_ascii_lowercase(), folder);
            if let Some(other) = owner.filter(|other| *other != folder) {
                return Err(format!(
                    "The skills {other} and {folder} share the name {name}, so a capability set \
                     could not tell them apart."
                ));
            }
        }
    }
    Ok(())
}

pub(crate) fn json(value: &impl Serialize) -> String {
    serde_json::to_string(value).expect("configuration values serialize")
}
