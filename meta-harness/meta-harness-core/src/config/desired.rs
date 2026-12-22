use std::collections::{BTreeMap, BTreeSet};

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use super::{Blocks, Change, MAX_ENTRIES, MAX_SUMMARY, Sent, ValueKeys, check_text, json};
use crate::store::failed;

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS follows (
    only INTEGER PRIMARY KEY CHECK (only = 0), workspace TEXT NOT NULL, name TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS baseline (workspace TEXT PRIMARY KEY, blocks TEXT NOT NULL);
";

pub(crate) fn migrate(db: &Connection) -> Result<(), String> {
    let added = crate::store::add_columns(db, "baseline", &[("sent", "TEXT")])?;
    let last = super::sets::load(db)?.and_then(|sets| sets.sent);
    match last.filter(|_| !added.is_empty()) {
        Some(sent) => set_sent(db, &sent.workspace, Some(&sent)),
        None => Ok(()),
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Follows {
    pub workspace: String,
    pub name: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum BlockKind {
    Instruction,
    Skill,
    McpServer,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Block {
    pub kind: BlockKind,
    pub name: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BlockState {
    Applied,
    Pending,
    Differs(Change),
    Failed(String),
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct BlockReport {
    pub block: Block,
    pub state: BlockState,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ApplyReport {
    pub revision: u64,
    pub blocks: Vec<BlockReport>,
    pub values: BTreeMap<String, ValueKeys>,
}

pub(crate) enum Verdict {
    Same,
    Take,
    Keep(Change),
}

pub(crate) struct Plan {
    pub target: Blocks,
    pub baseline: Blocks,
    pub verdicts: Vec<(Block, Verdict)>,
    pub own: BTreeSet<Block>,
}

impl Plan {
    pub fn report(
        self,
        revision: u64,
        values: BTreeMap<String, ValueKeys>,
        taken: impl Fn() -> BlockState,
    ) -> ApplyReport {
        let blocks = self
            .verdicts
            .into_iter()
            .map(|(block, verdict)| BlockReport {
                block,
                state: match verdict {
                    Verdict::Same => BlockState::Applied,
                    Verdict::Take => taken(),
                    Verdict::Keep(host) => BlockState::Differs(host),
                },
            })
            .collect();
        ApplyReport {
            revision,
            blocks,
            values,
        }
    }
}

pub(crate) fn plan(
    host: &Blocks,
    baseline: &Blocks,
    desired: &Blocks,
    overwrite: &[Block],
    leave: &[Block],
) -> Plan {
    let mut plan = Plan {
        target: host.clone(),
        baseline: baseline.clone(),
        verdicts: Vec::new(),
        own: BTreeSet::new(),
    };
    let overwrite: BTreeSet<&Block> = overwrite.iter().collect();
    let leave: BTreeSet<&Block> = leave.iter().collect();
    macro_rules! reconcile {
        ($field:ident, $kind:ident, $value:ident) => {
            plan_map(
                BlockKind::$kind,
                [&host.$field, &baseline.$field, &desired.$field],
                [&overwrite, &leave],
                [&mut plan.target.$field, &mut plan.baseline.$field],
                (&mut plan.verdicts, &mut plan.own),
                |name, $value| Change::$kind { name, $value },
            )
        };
    }
    for_kinds!(reconcile);
    plan
}

fn plan_map<T: Clone + PartialEq>(
    kind: BlockKind,
    [host, baseline, desired]: [&BTreeMap<String, T>; 3],
    [overwrite, leave]: [&BTreeSet<&Block>; 2],
    [target, next]: [&mut BTreeMap<String, T>; 2],
    (verdicts, own): (&mut Vec<(Block, Verdict)>, &mut BTreeSet<Block>),
    change: impl Fn(String, Option<T>) -> Change,
) {
    fn set<T: Clone>(map: &mut BTreeMap<String, T>, name: &str, value: Option<&T>) {
        match value {
            Some(value) => map.insert(name.to_owned(), value.clone()),
            None => map.remove(name),
        };
    }
    let names: BTreeSet<&String> = host
        .keys()
        .chain(baseline.keys())
        .chain(desired.keys())
        .collect();
    for name in names {
        let (h, b, d) = (host.get(name), baseline.get(name), desired.get(name));
        let block = Block {
            kind,
            name: name.clone(),
        };
        let verdict = if h == d {
            set(next, name, d);
            Verdict::Same
        } else if overwrite.contains(&block) || h == b && !leave.contains(&block) {
            set(target, name, d);
            set(next, name, d);
            Verdict::Take
        } else {
            if leave.contains(&block) {
                set(next, name, d.filter(|_| h.is_none()));
            }
            Verdict::Keep(change(name.clone(), h.cloned()))
        };
        if h != b && !matches!(verdict, Verdict::Keep(_)) {
            own.insert(block.clone());
        }
        if h.is_some() || d.is_some() {
            verdicts.push((block, verdict));
        }
    }
}

pub(crate) fn check(follows: &Follows, overwrite: &[Block], leave: &[Block]) -> Result<(), String> {
    for (what, text) in [
        ("A Workspace id", &follows.workspace),
        ("A Workspace name", &follows.name),
    ] {
        if text.trim().is_empty() {
            return Err(format!("{what} cannot be empty."));
        }
        check_text(what, text, MAX_SUMMARY)?;
    }
    if overwrite.len().max(leave.len()) > 3 * MAX_ENTRIES {
        return Err(format!(
            "At most {} blocks can be overwritten or left alone at once.",
            3 * MAX_ENTRIES
        ));
    }
    Ok(())
}

pub(crate) fn follows(db: &Connection) -> Result<Option<Follows>, String> {
    db.query_row("SELECT workspace, name FROM follows", [], |row| {
        Ok(Follows {
            workspace: row.get(0)?,
            name: row.get(1)?,
        })
    })
    .optional()
    .map_err(failed)
}

pub(crate) fn follow(db: &Connection, follows: &Follows) -> Result<(), String> {
    db.execute(
        "INSERT OR REPLACE INTO follows (only, workspace, name) VALUES (0, ?1, ?2)",
        params![follows.workspace, follows.name],
    )
    .map(drop)
    .map_err(failed)
}

pub(crate) fn followed(db: &Connection, workspace: &str) -> Result<(), String> {
    match follows(db)? {
        Some(followed) if followed.workspace != workspace => Err(format!(
            "This agent host follows the Workspace {}, so it takes Capabilities only from that one.",
            followed.name
        )),
        _ => Ok(()),
    }
}

pub(crate) fn baseline(db: &Connection, workspace: &str) -> Result<Blocks, String> {
    db.query_row(
        "SELECT blocks FROM baseline WHERE workspace = ?1",
        [workspace],
        |row| row.get::<_, String>(0),
    )
    .optional()
    .map_err(failed)?
    .map_or(Ok(Blocks::default()), |text| {
        serde_json::from_str(&text).map_err(|e| format!("The Meta-Harness store is damaged: {e}"))
    })
}

pub(crate) fn set_baseline(
    db: &Connection,
    workspace: &str,
    blocks: &Blocks,
) -> Result<(), String> {
    db.execute(
        "INSERT INTO baseline (workspace, blocks) VALUES (?1, ?2)
         ON CONFLICT (workspace) DO UPDATE SET blocks = excluded.blocks",
        params![workspace, json(blocks)],
    )
    .map(drop)
    .map_err(failed)
}

pub(crate) fn sent(db: &Connection, workspace: &str) -> Result<Option<Sent>, String> {
    db.query_row(
        "SELECT sent FROM baseline WHERE workspace = ?1",
        [workspace],
        |row| row.get::<_, Option<String>>(0),
    )
    .optional()
    .map_err(failed)?
    .flatten()
    .map(|text| {
        serde_json::from_str(&text).map_err(|e| format!("The Meta-Harness store is damaged: {e}"))
    })
    .transpose()
}

pub(crate) fn set_sent(
    db: &Connection,
    workspace: &str,
    sent: Option<&Sent>,
) -> Result<(), String> {
    db.execute(
        "UPDATE baseline SET sent = ?2 WHERE workspace = ?1",
        params![workspace, sent.map(json)],
    )
    .map(drop)
    .map_err(failed)
}
