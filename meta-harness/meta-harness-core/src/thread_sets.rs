use std::collections::{BTreeMap, BTreeSet};

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::config::tools::skill_names;
use crate::config::{Managed, json as text_of};
use crate::store::failed;
use crate::{Blocks, CapabilitySet, SetChoice, Sets, ToolChanges, ToolChoice};

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS thread_set (
    thread TEXT PRIMARY KEY, set_id TEXT, changes TEXT NOT NULL, notice INTEGER);
CREATE TABLE IF NOT EXISTS existing_bound (once INTEGER PRIMARY KEY);
";

pub(crate) fn migrate(db: &Connection) -> Result<(), String> {
    let copied = ("copied", "INTEGER NOT NULL DEFAULT 0");
    crate::store::add_columns(db, "thread_set", &[copied]).map(|_| ())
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

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Binding {
    pub set: Option<String>,
    pub changes: ToolChanges,
}

pub(crate) fn to_t3(tools: &ToolChanges) -> Value {
    json!({"mcpServers": tools.servers, "skills": tools.skills})
}

pub(crate) async fn push(
    client: &crate::t3::Client,
    thread: &str,
    tools: &ToolChanges,
) -> Result<u64, String> {
    let command = json!({
        "type": "thread.tool-overrides.set",
        "threadId": thread,
        "toolOverrides": to_t3(tools),
    });
    let answer = client
        .command("orchestration.dispatchCommand", command)
        .await?;
    Ok(answer["sequence"].as_u64().unwrap_or_default())
}

pub(crate) fn from_t3(overrides: &Value) -> ToolChanges {
    let read = |key: &str| -> BTreeMap<String, bool> {
        let switches = overrides[key].as_object().into_iter().flatten();
        switches
            .filter_map(|(name, on)| Some((name.clone(), on.as_bool()?)))
            .collect()
    };
    ToolChanges {
        skills: read("skills"),
        servers: read("mcpServers"),
    }
}

pub(crate) const MARK: char = '#';
const UNKNOWN: &str = "#unknown";
const DIRECT: &str = "#direct:";

type Ids = BTreeMap<String, String>;

#[derive(Debug, Default)]
pub(crate) struct Offered {
    pub sets: Option<Sets>,
    named: BTreeMap<String, String>,
    managed: Managed,
    limited: BTreeMap<String, String>,
    lost: BTreeSet<String>,
}

impl Offered {
    pub(crate) fn of(
        sets: Option<Sets>,
        blocks: &Blocks,
        managed: Managed,
        mut lost: BTreeSet<String>,
    ) -> Self {
        let mut named = BTreeMap::new();
        for (folder, files) in &blocks.skills {
            let name = skill_names(folder, files).find(|name| name != folder);
            named.extend(name.map(|name| (folder.clone(), name.to_owned())));
        }
        let mut limited = sets.as_ref().map(Sets::limited_servers).unwrap_or_default();
        limited.retain(|name, _| managed.servers.contains(name));
        lost.retain(|name| !limited.contains_key(name));
        Self {
            sets,
            named,
            managed,
            limited,
            lost,
        }
    }

    pub(crate) fn chosen(&self, choice: &SetChoice, changes: ToolChanges) -> Option<Binding> {
        if self.sets.is_none() && *choice == SetChoice::Default && changes.is_empty() {
            return None;
        }
        let set = match choice {
            SetChoice::Default => self.sets.as_ref().and_then(|sets| sets.default.clone()),
            SetChoice::None => None,
            SetChoice::Id(id) => Some(id.clone()),
        };
        Some(Binding { set, changes })
    }

    pub(crate) fn set(&self, bound: &Binding) -> Option<&CapabilitySet> {
        let id = bound.set.as_ref()?;
        self.sets.as_ref()?.sets.iter().find(|set| set.id == *id)
    }

    pub(crate) fn tools(&self, bound: &Binding) -> ToolChanges {
        let set = self.set(bound);
        let on = |named: Option<&BTreeSet<String>>, changes: &BTreeMap<String, bool>| {
            let named = named.into_iter().flatten();
            let mut on: BTreeMap<_, _> = named.map(|name| (name.clone(), true)).collect();
            on.extend(changes.clone());
            on.retain(|_, on| *on);
            on
        };
        let mut skills = on(set.map(|set| &set.skills), &bound.changes.skills);
        let named = self.named.iter();
        let named = named.filter(|(folder, _)| skills.contains_key(*folder));
        let named: Vec<_> = named.map(|(_, name)| (name.clone(), true)).collect();
        skills.extend(named);
        skills.retain(|name, _| self.managed.skills.contains(name));
        let mut servers = BTreeMap::new();
        for (name, _) in on(set.map(|set| &set.servers), &bound.changes.servers) {
            let limit = set.and_then(|set| set.limit(&name));
            let mark = limit.and_then(ToolChoice::mark);
            let direct = self.direct(&name);
            let entry = match (mark, direct) {
                _ if !self.managed.servers.contains(&name) => continue,
                (Some(_), Some(_)) => continue,
                (Some(_), None) if !self.managed.relayed.contains(&name) => continue,
                (Some(mark), None) => {
                    servers.insert(format!("{name}{MARK}{mark}"), true);
                    name
                }
                (None, Some(direct)) => {
                    servers.insert(format!("{name}{DIRECT}{direct}"), true);
                    direct.clone()
                }
                (None, None) => name,
            };
            servers.insert(entry, true);
        }
        ToolChanges { skills, servers }
    }

    fn direct(&self, server: &str) -> Option<&String> {
        let direct = self.limited.get(server)?;
        self.managed.servers.contains(direct).then_some(direct)
    }

    fn own_names(actual: &ToolChanges) -> BTreeMap<String, bool> {
        let marks = actual
            .servers
            .iter()
            .filter(|(name, _)| name.contains(MARK));
        let direct = marks.filter_map(|(mark, on)| Some((mark.split_once(DIRECT)?, *on)));
        let direct: Vec<_> = direct.collect();
        let mut servers = actual.servers.clone();
        servers.retain(|name, _| {
            !name.contains(MARK) && !direct.iter().any(|((_, direct), _)| name == direct)
        });
        let on = direct.into_iter().filter(|(_, on)| *on);
        servers.extend(on.map(|((server, _), on)| (server.to_owned(), on)));
        servers
    }

    pub(crate) fn unknown(&self, actual: &ToolChanges) -> ToolChanges {
        let mut tools = ToolChanges {
            servers: Self::own_names(actual),
            skills: actual.skills.clone(),
        };
        let held = actual.servers.iter().filter(|(_, on)| **on);
        for name in held.filter_map(|(name, _)| name.strip_suffix(UNKNOWN)) {
            tools.servers.insert(name.to_owned(), true);
        }
        for name in self.limited.keys() {
            if let Some(on) = tools.servers.get_mut(name).filter(|on| **on) {
                *on = self.managed.relayed.contains(name);
                tools.servers.insert(format!("{name}{UNKNOWN}"), true);
            }
        }
        let marks = actual.servers.keys().filter(|name| !name.contains(DIRECT));
        for (name, _) in marks.filter_map(|name| name.split_once(MARK)) {
            if self.lost.contains(name) {
                tools.servers.remove(name);
            }
        }
        tools
    }

    pub(crate) fn choice(&self, bound: &Binding, server: &str) -> Option<ToolChoice> {
        let on = Self::own_names(&self.tools(bound)).contains_key(server);
        let limit = self.set(bound).and_then(|set| set.limit(server));
        on.then(|| limit.cloned().unwrap_or_default())
    }

    pub(crate) fn shown(
        &self,
        bound: Option<&Binding>,
        actual: &ToolChanges,
    ) -> Option<ThreadTools> {
        self.sets.as_ref()?;
        if bound.is_none() && !actual.is_empty() {
            let mut changes = actual.clone();
            changes.servers = Self::own_names(actual);
            for (folder, name) in &self.named {
                if changes.skills.contains_key(folder) {
                    changes.skills.remove(name);
                }
            }
            return Some(ThreadTools {
                set: ThreadSet::Custom,
                changes,
                pending: false,
            });
        }
        let nothing = Binding::default();
        let bound = bound.unwrap_or(&nothing);
        let set = self.set(bound);
        let deviating = |named: Option<&BTreeSet<String>>, changes: &BTreeMap<String, bool>| {
            let has = |name: &String| named.is_some_and(|named| named.contains(name));
            let changes = changes.iter().filter(|(name, on)| has(name) != **on);
            changes.map(|(name, on)| (name.clone(), *on)).collect()
        };
        Some(ThreadTools {
            set: set.map_or(ThreadSet::None, |set| ThreadSet::Id(set.id.clone())),
            changes: ToolChanges {
                skills: deviating(set.map(|set| &set.skills), &bound.changes.skills),
                servers: deviating(set.map(|set| &set.servers), &bound.changes.servers),
            },
            pending: self.tools(bound) != *actual,
        })
    }
}

pub(crate) fn bound(db: &Connection, thread: &str) -> Result<Option<Binding>, String> {
    db.query_row(
        "SELECT set_id, changes FROM thread_set WHERE thread = ?1",
        [thread],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .optional()
    .map_err(failed)?
    .map(read)
    .transpose()
}

pub(crate) fn all(db: &Connection) -> Result<BTreeMap<String, Binding>, String> {
    let mut query = db
        .prepare("SELECT thread, set_id, changes FROM thread_set")
        .map_err(failed)?;
    let rows = query
        .query_map([], |row| Ok((row.get(0)?, (row.get(1)?, row.get(2)?))))
        .map_err(failed)?;
    rows.map(|row| {
        let (thread, columns) = row.map_err(failed)?;
        Ok((thread, read(columns)?))
    })
    .collect()
}

pub(crate) fn counted(
    db: &Connection,
    listed: &BTreeSet<String>,
) -> Result<BTreeMap<String, u64>, String> {
    let mut query = db
        .prepare(
            "SELECT thread, set_id FROM thread_set WHERE set_id IS NOT NULL
             AND thread NOT IN (SELECT thread FROM agent_profile)",
        )
        .map_err(failed)?;
    let rows = query
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .map_err(failed)?;
    let mut threads = BTreeMap::new();
    for row in rows {
        let (thread, set): (String, String) = row.map_err(failed)?;
        if listed.contains(&thread) {
            *threads.entry(set).or_default() += 1;
        }
    }
    Ok(threads)
}

fn read((set, changes): (Option<String>, String)) -> Result<Binding, String> {
    let changes = serde_json::from_str(&changes).map_err(|e| e.to_string())?;
    Ok(Binding { set, changes })
}

fn bind(
    db: &Connection,
    thread: &str,
    binding: &Binding,
    notice: Option<u64>,
) -> Result<(), String> {
    db.execute(
        "INSERT OR REPLACE INTO thread_set (thread, set_id, changes, notice)
         VALUES (?1, ?2, ?3, ?4)",
        params![
            thread,
            binding.set,
            text_of(&binding.changes),
            notice.map(crate::store::sql)
        ],
    )
    .map_err(failed)
    .map(|_| ())
}

pub(crate) fn set(db: &Connection, thread: &str, binding: Option<&Binding>) -> Result<(), String> {
    match binding {
        Some(binding) => bind(db, thread, binding, None),
        None => forget(db, thread),
    }
}

pub(crate) fn inherit(db: &Connection, thread: &str, made: &Binding) -> Result<Binding, String> {
    db.execute(
        "INSERT OR IGNORE INTO thread_set (thread, set_id, changes) VALUES (?1, ?2, ?3)",
        params![thread, made.set, text_of(&made.changes)],
    )
    .map_err(failed)?;
    Ok(bound(db, thread)?.unwrap_or_default())
}

struct Names<'a, T> {
    ids: [&'a Ids; 2],
    items: [&'a BTreeMap<String, T>; 2],
}

fn same_id<'a>([from, to]: [&'a Ids; 2], name: &str) -> Option<&'a String> {
    let id = from.get(name)?;
    let mut names = to.iter().filter(|(_, other)| *other == id);
    names.next().map(|(name, _)| name)
}

impl<T: PartialEq> Names<'_, T> {
    fn renamed(&self, changes: &BTreeMap<String, bool>) -> BTreeMap<String, bool> {
        let own = changes.iter();
        let own = own.filter(|(name, _)| !self.ids[0].contains_key(*name));
        let mut next: BTreeMap<_, _> = own.map(|(name, on)| (name.clone(), *on)).collect();
        let named = changes.iter();
        next.extend(named.filter_map(|(name, on)| Some((same_id(self.ids, name)?.clone(), *on))));
        next
    }

    fn moved(
        &self,
        changes: &BTreeMap<String, bool>,
        limits: impl Fn(&str) -> Option<ToolChoice>,
        given: impl Fn(&str) -> Option<ToolChoice>,
    ) -> BTreeMap<String, bool> {
        let [before, after] = self.ids;
        let [had, held] = self.items;
        let names: BTreeSet<_> = after
            .keys()
            .chain(held.keys())
            .chain(changes.keys())
            .collect();
        let follow = |name: &String| {
            let stayed = held
                .get(name)
                .is_some_and(|item| had.get(name) == Some(item));
            let known = same_id([after, before], name);
            let named = (stayed || known.is_none()).then_some(name);
            let earlier = || [named, known].into_iter().flatten();
            let mut limits = earlier().filter_map(|name| limits(name)).peekable();
            let limited = limits.peek().is_some();
            let now = given(name);
            let wider = now
                .as_ref()
                .is_some_and(|now| limits.any(|limit| !now.is_within(&limit)));
            if wider || earlier().any(|name| changes.get(name) == Some(&false)) {
                return Some(false);
            }
            let source = if stayed { Some(name) } else { known };
            let held = |name: &&String| had.contains_key(*name) && changes.contains_key(*name);
            let on = source.filter(held).is_some();
            (on && (now.is_some() || !limited)).then_some(true)
        };
        let next = names
            .into_iter()
            .filter_map(|name| Some((name.clone(), follow(name)?)));
        next.collect()
    }
}

pub(crate) fn follow_names(
    db: &Connection,
    [before, after]: [&Sets; 2],
    [had, held]: [&Blocks; 2],
) -> Result<(), String> {
    let skills = Names {
        ids: [&before.skill_ids, &after.skill_ids],
        items: [&had.skills, &held.skills],
    };
    let servers = Names {
        ids: [&before.server_ids, &after.server_ids],
        items: [&had.mcp_servers, &held.mcp_servers],
    };
    for (thread, Binding { set, changes }) in all(db)? {
        let of = |sets: &Sets| {
            let mut sets = sets.sets.iter();
            sets.find(|held| Some(&held.id) == set.as_ref()).cloned()
        };
        let (was, now) = (of(before), of(after));
        let limits = |name: &str| was.as_ref()?.limit(name).cloned();
        let given = |name: &str| {
            let set = now.as_ref().filter(|set| set.servers.contains(name))?;
            Some(set.limit(name).cloned().unwrap_or_default())
        };
        let next = if before.workspace() == after.workspace() {
            let mut own = changes.servers.clone();
            own.retain(|name, on| {
                let named = same_id(servers.ids, name).unwrap_or(name);
                !*on || limits(name).is_none() || given(named).is_some()
            });
            ToolChanges {
                skills: skills.renamed(&changes.skills),
                servers: servers.renamed(&own),
            }
        } else {
            ToolChanges {
                skills: skills.moved(&changes.skills, |_| None, |_| None),
                servers: servers.moved(&changes.servers, limits, given),
            }
        };
        if next != changes {
            db.execute(
                "UPDATE thread_set SET changes = ?2 WHERE thread = ?1",
                params![thread, text_of(&next)],
            )
            .map_err(failed)?;
        }
    }
    Ok(())
}

pub(crate) fn copy(db: &Connection, from: &str, to: &str) -> Result<(), String> {
    set(db, to, bound(db, from)?.as_ref())
}

pub(crate) fn arrive(
    db: &Connection,
    offered: &Offered,
    workspace: Option<&str>,
    thread: &str,
    turn: u64,
    carried: CarriedTools,
) -> Result<(), String> {
    if offered.sets.is_none() || bound(db, thread)?.is_some() {
        return Ok(());
    }
    let here = workspace == Some(carried.workspace.as_str());
    let CarriedTools { set, changes, .. } = carried;
    let binding = Binding { set, changes };
    if here && (binding.set.is_none() || offered.set(&binding).is_some()) {
        return bind(db, thread, &binding, None);
    }
    let nothing = Binding::default();
    let notice = (binding != nothing).then_some(turn);
    bind(db, thread, &nothing, notice)
}

pub(crate) fn drop_copy(db: &Connection, thread: &str) -> Result<(), String> {
    on_copy(db, thread, "DELETE FROM thread_set")
}

pub(crate) fn empty_copy(db: &Connection, thread: &str) -> Result<(), String> {
    let emptied = "UPDATE thread_set SET set_id = NULL, changes = '{}', notice = NULL";
    on_copy(db, thread, emptied)
}

pub(crate) fn keep_copy(db: &Connection, thread: &str) -> Result<(), String> {
    on_copy(db, thread, "UPDATE thread_set SET copied = 0")
}

fn on_copy(db: &Connection, thread: &str, change: &str) -> Result<(), String> {
    db.execute(&format!("{change} WHERE thread = ?1 AND copied"), [thread])
        .map_err(failed)
        .map(|_| ())
}

pub(crate) fn mark_copy(db: &Connection, thread: &str) -> Result<(), String> {
    db.execute(
        "UPDATE thread_set SET copied = 1 WHERE thread = ?1",
        [thread],
    )
    .map_err(failed)
    .map(|_| ())
}

pub(crate) fn notice(db: &Connection, thread: &str) -> Result<Option<u64>, String> {
    let sql = "SELECT notice FROM thread_set WHERE thread = ?1";
    let turn: Option<Option<i64>> = db
        .query_row(sql, [thread], |row| row.get(0))
        .optional()
        .map_err(failed)?;
    Ok(turn.flatten().map(crate::store::count))
}

pub(crate) fn forget(db: &Connection, thread: &str) -> Result<(), String> {
    db.execute("DELETE FROM thread_set WHERE thread = ?1", [thread])
        .map_err(failed)
        .map(|_| ())
}

pub(crate) fn drop_removed(db: &Connection, thread: &str) -> Result<(), String> {
    db.execute(
        "DELETE FROM thread_set WHERE thread = ?1
         AND thread NOT IN (SELECT thread FROM agent_profile)",
        [thread],
    )
    .map_err(failed)
    .map(|_| ())
}

pub(crate) fn bind_existing<'a>(
    db: &mut Connection,
    sets: &Sets,
    threads: impl Iterator<Item = &'a str>,
) -> Result<(), String> {
    let tx = db.transaction().map_err(failed)?;
    let first = tx
        .execute("INSERT OR IGNORE INTO existing_bound (once) VALUES (1)", [])
        .map_err(failed)?;
    let (Some(default), 1) = (&sets.default, first) else {
        return tx.commit().map_err(failed);
    };
    tx.execute(
        "UPDATE agent_profile SET set_id = ?1
         WHERE set_id IS NULL AND thread NOT IN (SELECT thread FROM thread_set)",
        [default],
    )
    .map_err(failed)?;
    let unbound = "INSERT OR IGNORE INTO thread_set (thread, set_id, changes)";
    tx.execute(
        &format!("{unbound} SELECT thread, set_id, '{{}}' FROM agent_profile"),
        [],
    )
    .map_err(failed)?;
    for thread in threads {
        tx.execute(
            &format!("{unbound} VALUES (?1, ?2, '{{}}')"),
            [thread, default],
        )
        .map_err(failed)?;
    }
    tx.commit().map_err(failed)
}
