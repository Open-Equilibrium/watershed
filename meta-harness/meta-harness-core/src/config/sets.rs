use std::collections::{BTreeMap, BTreeSet};

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::desired::{Plan, Verdict};
use super::server_tools::digest;
use super::tools::T3_NAME;
use super::{
    Block, Blocks, Follows, MAX_ENTRIES, MAX_NAME, MAX_TOTAL, ToolChoice, check_name, json,
};
use crate::store::failed;

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS capability_sets (
    only INTEGER PRIMARY KEY CHECK (only = 0), sets TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS lost_limit (server TEXT PRIMARY KEY);
";

const MAX_SETS: usize = 64;

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct Sets {
    pub default: Option<String>,
    pub sets: Vec<CapabilitySet>,
    #[serde(default)]
    pub skill_ids: BTreeMap<String, String>,
    #[serde(default)]
    pub server_ids: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sent: Option<Sent>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Sent {
    pub workspace: String,
    pub blocks: Vec<SentBlock>,
    pub own: Vec<String>,
    #[serde(default)]
    pub taken: Vec<TakenBlock>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct SentBlock {
    pub block: Block,
    pub id: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct TakenBlock {
    pub take_over: String,
    pub block: Block,
}

impl Sent {
    pub(crate) fn taken(mut self, plan: &Plan, before: Option<&Self>) -> Self {
        let kept = |block: &Block| {
            let mut verdicts = plan.verdicts.iter();
            verdicts.any(|(at, verdict)| at == block && matches!(verdict, Verdict::Keep(_)))
        };
        let differing = self.blocks.iter().filter(|sent| kept(&sent.block));
        let differing: Vec<String> = differing.filter_map(|sent| sent.id.clone()).collect();
        let had = |id: &String| before.is_some_and(|before| before.own.contains(id));
        self.own.retain(|id| had(id) || !differing.contains(id));
        let had = |take_over: &String| {
            let mut taken = before.iter().flat_map(|before| &before.taken);
            taken.any(|had| had.take_over == *take_over)
        };
        self.taken
            .retain(|taken| had(&taken.take_over) || plan.own.contains(&taken.block));
        self.blocks
            .retain(|sent| plan.target.holds(&sent.block) && !kept(&sent.block));
        self
    }
}

fn direct_name(server: &str, sets: &BTreeSet<&String>) -> String {
    let end = format!("-direct-{}", &digest(&json(&(server, sets)))[..6]);
    crate::util::prefix(server, T3_NAME - end.len()).to_owned() + &end
}

impl Sets {
    pub(crate) fn workspace(&self) -> Option<&str> {
        self.sent.as_ref().map(|sent| sent.workspace.as_str())
    }

    pub(crate) fn limited_servers(&self) -> BTreeMap<String, String> {
        let mut limited: BTreeMap<&String, BTreeSet<&String>> = BTreeMap::new();
        for set in &self.sets {
            for server in set.servers.iter().filter(|name| set.limit(name).is_some()) {
                limited.entry(server).or_default().insert(&set.id);
            }
        }
        limited
            .into_iter()
            .map(|(server, sets)| (server.clone(), direct_name(server, &sets)))
            .collect()
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct HostSets {
    pub follows: Option<Follows>,
    pub sets: Option<Sets>,
}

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
    pub(crate) fn limit(&self, server: &str) -> Option<&ToolChoice> {
        let choice = self
            .tools
            .get(server)
            .filter(|_| self.servers.contains(server));
        choice.filter(|choice| choice.is_limited())
    }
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

pub(crate) fn check(sets: &Sets, blocks: &Blocks) -> Result<(), String> {
    let full = |set: &CapabilitySet| {
        let entries = [set.skills.len(), set.servers.len(), set.tools.len()];
        entries.into_iter().any(|entries| entries > MAX_ENTRIES)
    };
    if sets.sets.len() > MAX_SETS || sets.sets.iter().any(full) {
        return Err(format!(
            "A Workspace has at most {MAX_SETS} capability sets, each with at most {MAX_ENTRIES} \
             Skills and {MAX_ENTRIES} MCP servers."
        ));
    }
    let (mut ids, mut names) = (BTreeSet::new(), BTreeSet::new());
    for set in &sets.sets {
        check_label("id", &set.id)?;
        check_label("name", &set.name)?;
        set.skills
            .iter()
            .chain(&set.servers)
            .chain(set.tools.keys())
            .try_for_each(|name| check_name(name))?;
        set.tools.values().try_for_each(ToolChoice::check)?;
        if !ids.insert(&set.id) || !names.insert(set.name.to_lowercase()) {
            return Err(format!(
                "Two capability sets share the name {:?} or its id.",
                set.name
            ));
        }
    }
    if let Some(default) = &sets.default
        && !ids.contains(default)
    {
        return Err("The default capability set is not one of the sets.".to_owned());
    }
    if !crate::util::json_fits(&(blocks, sets), MAX_TOTAL) {
        return Err(format!(
            "The blocks and capability sets hold at most {MAX_TOTAL} bytes together."
        ));
    }
    Ok(())
}

fn check_label(what: &str, text: &str) -> Result<(), String> {
    let fine = !text.is_empty()
        && text.len() <= MAX_NAME
        && text.trim() == text
        && !text.chars().any(crate::visible::hides_in_name);
    if fine {
        Ok(())
    } else {
        Err(format!(
            "The capability set {what} {text:?} must be 1 to {MAX_NAME} bytes without control or \
             format characters or leading or trailing spaces."
        ))
    }
}

pub(crate) fn load(db: &Connection) -> Result<Option<Sets>, String> {
    db.query_row("SELECT sets FROM capability_sets", [], |row| {
        row.get::<_, String>(0)
    })
    .optional()
    .map_err(failed)?
    .map(|text| {
        serde_json::from_str(&text).map_err(|e| format!("The Meta-Harness store is damaged: {e}"))
    })
    .transpose()
}

pub(crate) fn lost_limits(db: &Connection) -> Result<BTreeSet<String>, String> {
    db.prepare("SELECT server FROM lost_limit")
        .map_err(failed)?
        .query_map([], |row| row.get(0))
        .map_err(failed)?
        .collect::<Result<_, _>>()
        .map_err(failed)
}

pub(crate) fn lose_limits(db: &Connection, before: &Sets) -> Result<(), String> {
    for server in before.limited_servers().keys() {
        db.execute(
            "INSERT OR IGNORE INTO lost_limit (server) VALUES (?1)",
            [server],
        )
        .map_err(failed)?;
    }
    Ok(())
}

pub(crate) fn save(db: &Connection, sets: &Sets) -> Result<(), String> {
    db.execute(
        "INSERT OR REPLACE INTO capability_sets (only, sets) VALUES (0, ?1)",
        [json(sets)],
    )
    .map(drop)
    .map_err(failed)
}
