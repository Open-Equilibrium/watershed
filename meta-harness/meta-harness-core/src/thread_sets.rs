use std::collections::{BTreeMap, BTreeSet};

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::config::tools::{may_be_off, skill_names};
use crate::config::{Managed, json as text_of, server_tools};
use crate::store::failed;
use crate::{Blocks, CapabilitySet, SetChoice, Sets, ToolChanges, ToolChoice};

mod ceilings;

pub use ceilings::Ceilings;
use ceilings::Servers;

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS thread_set (
    thread TEXT PRIMARY KEY, set_id TEXT, changes TEXT NOT NULL, notice INTEGER);
CREATE TABLE IF NOT EXISTS existing_bound (once INTEGER PRIMARY KEY);
CREATE TABLE IF NOT EXISTS host_ceilings (
    only INTEGER PRIMARY KEY CHECK (only = 0), ceilings TEXT NOT NULL);
";

pub(crate) fn migrate(db: &Connection) -> Result<(), String> {
    let added = [
        ("copied", "INTEGER NOT NULL DEFAULT 0"),
        ("ceilings", "TEXT NOT NULL DEFAULT '[]'"),
        ("given", "TEXT"),
        ("confined", "INTEGER NOT NULL DEFAULT 0"),
        ("assumed", "INTEGER NOT NULL DEFAULT 0"),
    ];
    crate::store::add_columns(db, "thread_set", &added).map(|_| ())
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
    #[serde(default)]
    pub reaches_lost: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct CarriedTools {
    pub workspace: String,
    pub set: Option<String>,
    #[serde(default)]
    pub given: bool,
    pub changes: ToolChanges,
    #[serde(default)]
    pub ceilings: Ceilings,
    #[serde(default)]
    pub assumed: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Binding {
    pub set: Option<String>,
    pub changes: ToolChanges,
    pub ceilings: Ceilings,
    pub confined: bool,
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

const MARK: char = '#';
const NOTHING: &str = "#none";

impl ToolChanges {
    pub(crate) fn limited(&self) -> bool {
        let mut names = self.servers.keys();
        names.any(|name| name != NOTHING && name.contains(MARK))
    }

    fn reach(&self) -> BTreeMap<&str, bool> {
        let on = || self.servers.iter().filter(|(_, on)| **on);
        let plain = on().filter(|(name, _)| !name.contains(MARK));
        let mut reach: BTreeMap<_, _> = plain.map(|(name, _)| (name.as_str(), true)).collect();
        for (name, _) in on() {
            if let Some((server, direct)) = name.split_once(DIRECT) {
                if reach.remove(direct).is_some() {
                    reach.insert(server, true);
                }
            } else if let Some((server, _)) = name.split_once(MARK)
                && let Some(whole) = reach.get_mut(server)
            {
                *whole = false;
            }
        }
        reach
    }

    pub(crate) fn may_lose(&self, next: &Self, sets: bool) -> bool {
        if self == next {
            return false;
        }
        let switches = [(&self.skills, &next.skills), (&self.servers, &next.servers)];
        let from_before_sets =
            self.is_empty() || switches.iter().any(|(now, _)| now.values().any(|on| !on));
        let turned_off = |(now, next): &(&BTreeMap<String, bool>, &BTreeMap<String, bool>)| {
            let mut off = next.iter().filter(|(_, on)| !**on);
            off.any(|(name, _)| now.get(name) != Some(&false))
        };
        if sets && from_before_sets || switches.iter().any(turned_off) {
            return true;
        }
        let mut skills = self.skills.iter().filter(|(_, on)| **on);
        let reach = next.reach();
        let mut servers = self.reach().into_iter();
        sets && skills.any(|(name, _)| !next.skills.contains_key(name))
            || servers.any(|(server, whole)| match reach.get(server) {
                Some(still_whole) => whole && !still_whole,
                None => sets,
            })
    }
}

const UNKNOWN: &str = "#unknown";
const DIRECT: &str = "#direct:";

type Ids = BTreeMap<String, String>;

#[derive(Debug, Default)]
pub(crate) struct Offered {
    pub sets: Option<Sets>,
    named: BTreeMap<String, String>,
    managed: Managed,
    skills: BTreeSet<String>,
    limited: BTreeMap<String, String>,
    pub servers: Servers,
    ceilings: Ceilings,
    gives_all: bool,
}

fn set_of<'a>(sets: Option<&'a Sets>, bound: &Binding) -> Option<&'a CapabilitySet> {
    let id = bound.set.as_ref()?;
    sets?.sets.iter().find(|set| set.id == *id)
}

fn seen(bound: &Binding, sets: Option<&Sets>, servers: &Servers) -> Ceilings {
    let mut ceilings = bound.ceilings.clone();
    let off = bound.changes.servers.iter().filter(|(_, on)| !**on);
    off.for_each(|(name, _)| ceilings.record(&servers.identity(name), None));
    if let Some(set) = set_of(sets, bound) {
        limits(set, servers, &mut ceilings);
    }
    ceilings.spread(servers);
    ceilings
}

fn limits(set: &CapabilitySet, servers: &Servers, ceilings: &mut Ceilings) {
    for name in &set.servers {
        if let Some(limit) = set.limit(name) {
            ceilings.record(&servers.identity(name), Some(limit.clone()));
        }
    }
}

impl Offered {
    pub(crate) fn of(
        sets: Option<Sets>,
        blocks: &Blocks,
        managed: Managed,
        ceilings: Ceilings,
    ) -> Self {
        let mut named = BTreeMap::new();
        for (folder, files) in &blocks.skills {
            let name = skill_names(folder, files).find(|name| name != folder);
            named.extend(name.map(|name| (folder.clone(), name)));
        }
        let mut limited = sets.as_ref().map(Sets::limited_servers).unwrap_or_default();
        limited.retain(|name, _| managed.servers.contains(name));
        let skills = may_be_off(&blocks.skills);
        let gives = !managed.servers.is_empty() || !skills.is_empty();
        Self {
            gives_all: sets.is_none() && gives,
            servers: Servers::of(sets.as_ref(), blocks),
            sets,
            named,
            managed,
            skills,
            limited,
            ceilings,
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
        Some(Binding {
            set,
            changes,
            ..Binding::default()
        })
    }

    pub(crate) fn switched(
        &self,
        earlier: Option<&Binding>,
        choice: &SetChoice,
        mut changes: ToolChanges,
        turned: &BTreeMap<String, bool>,
    ) -> Option<Binding> {
        let Some(earlier) = earlier else {
            return self.chosen(choice, changes);
        };
        changes.servers.retain(|name, on| {
            let own = |switches: &BTreeMap<_, _>| switches.get(name) == Some(&false);
            *on || own(turned) || own(&earlier.changes.servers) || !self.refuses(earlier, name)
        });
        let mut ceilings = self.seen(earlier);
        for (name, _) in turned.iter().filter(|(_, on)| **on) {
            ceilings.lift(&self.servers.identity(name));
        }
        let binding = self.chosen(choice, changes);
        let confined = earlier.confined;
        (binding.is_some() || confined || !ceilings.is_empty()).then(|| Binding {
            ceilings,
            confined,
            ..binding.unwrap_or_default()
        })
    }

    pub(crate) fn holds_limits(&self) -> bool {
        !self.gives_all
    }

    pub(crate) fn seen(&self, bound: &Binding) -> Ceilings {
        seen(bound, self.sets.as_ref(), &self.servers)
    }

    pub(crate) fn set(&self, bound: &Binding) -> Option<&CapabilitySet> {
        set_of(self.sets.as_ref(), bound)
    }

    fn refuses(&self, bound: &Binding, server: &str) -> bool {
        let set = self.set(bound).filter(|set| set.servers.contains(server));
        let on = bound.changes.servers.get(server).copied();
        if bound.ceilings.is_empty() || !on.unwrap_or(set.is_some()) {
            return false;
        }
        let limit = set.and_then(|set| set.limit(server));
        let (given, server) = (
            limit.unwrap_or(&ToolChoice::All),
            self.servers.identity(server),
        );
        !bound.ceilings.allow(&server, given, set.is_some())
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
        let confined = bound.confined && self.sets.is_none();
        let off = self
            .skills
            .iter()
            .filter(|name| !skills.contains_key(*name));
        let off: Vec<_> = off.map(|name| (name.clone(), false)).collect();
        skills.retain(|name, _| self.managed.skills.contains(name));
        if confined {
            skills.extend(off);
        }
        let mut servers = BTreeMap::new();
        for (name, _) in on(set.map(|set| &set.servers), &bound.changes.servers) {
            let limit = set.and_then(|set| set.limit(&name));
            let mark = limit.and_then(server_tools::mark);
            let direct = self.direct(&name);
            let entry = match (mark, direct) {
                _ if !self.managed.servers.contains(&name) || self.refuses(bound, &name) => {
                    continue;
                }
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
        for name in self.managed.servers.iter().filter(|_| confined) {
            servers.entry(name.clone()).or_insert(false);
        }
        self.told(ToolChanges { skills, servers })
    }

    fn told(&self, mut tools: ToolChanges) -> ToolChanges {
        if self.sets.is_some() && tools.is_empty() {
            tools.servers.insert(NOTHING.to_owned(), true);
        }
        tools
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
        tools.servers.retain(|name, on| {
            let relayed = name.contains(MARK) || self.limited.contains_key(name);
            !*on || relayed || !self.ceilings.holds(&self.servers.identity(name))
        });
        self.told(tools)
    }

    pub(crate) fn within(&self, limits: &Ceilings, mut tools: ToolChanges) -> ToolChanges {
        tools.servers.retain(|name, on| {
            let relayed = name.contains(MARK) || self.limited.contains_key(name);
            let server = self.servers.identity(name);
            !*on || relayed || limits.allow(&server, &ToolChoice::All, false)
        });
        self.told(tools)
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
        if bound.is_none() && *actual != self.told(ToolChanges::default()) && !actual.is_empty() {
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
                reaches_lost: false,
            });
        }
        let nothing = Binding::default();
        let bound = bound.unwrap_or(&nothing);
        let set = self.set(bound);
        let deviating = |named: Option<&BTreeSet<String>>, changes: &BTreeMap<String, bool>| {
            let has = |name: &String| named.is_some_and(|named| named.contains(name));
            let changes = changes.iter().filter(|(name, on)| has(name) != **on);
            changes
                .map(|(name, on)| (name.clone(), *on))
                .collect::<BTreeMap<_, _>>()
        };
        let mut servers = deviating(set.map(|set| &set.servers), &bound.changes.servers);
        servers.retain(|name, on| !*on || !self.refuses(bound, name));
        let named = set.into_iter().flat_map(|set| &set.servers);
        let refused = named.filter(|name| self.refuses(bound, name));
        servers.extend(refused.map(|name| (name.clone(), false)));
        Some(ThreadTools {
            set: set.map_or(ThreadSet::None, |set| ThreadSet::Id(set.id.clone())),
            changes: ToolChanges {
                skills: deviating(set.map(|set| &set.skills), &bound.changes.skills),
                servers,
            },
            pending: self.tools(bound) != *actual,
            reaches_lost: false,
        })
    }
}

pub(crate) fn bound(db: &Connection, thread: &str) -> Result<Option<Binding>, String> {
    recorded(db, thread, false)
}

fn recorded(db: &Connection, thread: &str, copied: bool) -> Result<Option<Binding>, String> {
    db.query_row(
        "SELECT set_id, changes, ceilings, confined FROM thread_set
         WHERE thread = ?1 AND copied = ?2",
        params![thread, copied],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )
    .optional()
    .map_err(failed)?
    .map(read)
    .transpose()
}

fn brought(db: &Connection, thread: &str) -> Result<Ceilings, String> {
    let copy = recorded(db, thread, true)?;
    Ok(copy.unwrap_or_default().ceilings)
}

pub(crate) fn earlier(db: &Connection, thread: &str) -> Result<Option<Binding>, String> {
    if let Some(bound) = bound(db, thread)? {
        return Ok(Some(bound));
    }
    let ceilings = brought(db, thread)?;
    Ok((!ceilings.is_empty()).then(|| Binding {
        ceilings,
        ..Binding::default()
    }))
}

pub(crate) fn all(db: &Connection) -> Result<BTreeMap<String, Binding>, String> {
    all_recorded(db, false)
}

pub(crate) fn all_brought(db: &Connection) -> Result<BTreeMap<String, Ceilings>, String> {
    let copies = all_recorded(db, true)?.into_iter();
    let limits = copies.map(|(thread, copy)| (thread, copy.ceilings));
    Ok(limits.filter(|(_, limits)| !limits.is_empty()).collect())
}

fn all_recorded(db: &Connection, copied: bool) -> Result<BTreeMap<String, Binding>, String> {
    let mut query = db
        .prepare(
            "SELECT thread, set_id, changes, ceilings, confined FROM thread_set WHERE copied = ?1",
        )
        .map_err(failed)?;
    let rows = query
        .query_map([copied], |row| {
            let columns = (row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?);
            Ok((row.get(0)?, columns))
        })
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
            "SELECT thread, set_id FROM thread_set WHERE set_id IS NOT NULL AND NOT copied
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

type Columns = (Option<String>, String, String, bool);

fn read((set, changes, ceilings, confined): Columns) -> Result<Binding, String> {
    Ok(Binding {
        set,
        changes: serde_json::from_str(&changes).map_err(|e| e.to_string())?,
        ceilings: serde_json::from_str(&ceilings).map_err(|e| e.to_string())?,
        confined,
    })
}

fn bind(
    db: &Connection,
    thread: &str,
    binding: &Binding,
    notice: Option<u64>,
) -> Result<(), String> {
    db.execute(
        "INSERT OR REPLACE INTO thread_set (thread, set_id, changes, ceilings, confined, notice)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            thread,
            binding.set,
            text_of(&binding.changes),
            text_of(&binding.ceilings),
            binding.confined,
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

pub(crate) fn inherit(
    db: &Connection,
    thread: &str,
    made: &Binding,
) -> Result<Option<Binding>, String> {
    db.execute(
        "INSERT OR IGNORE INTO thread_set (thread, set_id, changes, ceilings, confined)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            thread,
            made.set,
            text_of(&made.changes),
            text_of(&made.ceilings),
            made.confined
        ],
    )
    .map_err(failed)?;
    bound(db, thread)
}

pub(crate) fn assume(db: &Connection, thread: &str) -> Result<(), String> {
    inherit(db, thread, &Binding::default())?;
    mark_assumed(db, thread)
}

fn mark_assumed(db: &Connection, thread: &str) -> Result<(), String> {
    let sql = "UPDATE thread_set SET assumed = 1 WHERE thread = ?1";
    db.execute(sql, [thread]).map_err(failed).map(|_| ())
}

pub(crate) fn assumed(db: &Connection, thread: &str) -> Result<bool, String> {
    let sql = "SELECT 1 FROM thread_set WHERE thread = ?1 AND NOT assumed";
    let known = db.query_row(sql, [thread], |_| Ok(())).optional();
    Ok(known.map_err(failed)?.is_none())
}

pub(crate) fn drop_assumed(db: &Connection, thread: &str) -> Result<(), String> {
    let sql = "DELETE FROM thread_set WHERE thread = ?1 AND assumed AND NOT copied";
    db.execute(sql, [thread]).map_err(failed).map(|_| ())
}

struct Names<'a, T> {
    ids: [&'a Ids; 2],
    names: [BTreeMap<&'a String, &'a String>; 2],
    items: [&'a BTreeMap<String, T>; 3],
    moved: bool,
}

impl<'a, T: PartialEq> Names<'a, T> {
    fn new(ids: [&'a Ids; 2], items: [&'a BTreeMap<String, T>; 3], moved: bool) -> Self {
        Self {
            ids,
            names: ids.map(|ids| ids.iter().map(|(name, id)| (id, name)).collect()),
            items,
            moved,
        }
    }

    fn stayed(&self, name: &str) -> bool {
        let [_, had, held] = self.items;
        had.get(name).is_some_and(|had| held.get(name) == Some(had))
    }

    fn is_hosts(&self, name: &str) -> bool {
        let [placed, had, _] = self.items;
        had.get(name)
            .is_some_and(|had| placed.get(name) != Some(had))
    }

    fn replaced(&self) -> impl Iterator<Item = &'a String> {
        let [_, had, held] = self.items;
        let names: BTreeSet<_> = had.keys().chain(held.keys()).collect();
        let [placed, ..] = self.items;
        names.into_iter().filter(move |name| {
            had.get(*name) != placed.get(*name) && had.get(*name) != held.get(*name)
        })
    }

    fn follow(&self, changes: &BTreeMap<String, bool>) -> BTreeMap<String, bool> {
        let ([before, after], [_, had, held]) = (self.ids, self.items);
        let mut next = BTreeMap::new();
        for (name, on) in changes {
            let (stayed, hosts) = (self.stayed(name), self.is_hosts(name));
            let renamed = before.get(name).and_then(|id| self.names[1].get(id));
            let unknown = || {
                let id = after.get(name);
                id.is_none_or(|id| !self.names[0].contains_key(id))
            };
            let new = !had.contains_key(name) && held.contains_key(name);
            let stays = match (self.moved, *on) {
                (true, true) => stayed,
                (true, false) => stayed || unknown(),
                (false, true) if before.contains_key(name) => hosts && stayed,
                (false, true) => stayed || !hosts && !new,
                (false, false) => hosts && stayed || !before.contains_key(name),
            };
            let follows = |to: &&&String| {
                let taken = **to != name && self.stayed(to) && held.get(**to) != had.get(name);
                !*on || !hosts && !taken && (!self.moved || had.contains_key(name))
            };
            let renamed = renamed.filter(follows).copied();
            for to in renamed.into_iter().chain(stays.then_some(name)) {
                *next.entry(to.clone()).or_insert(true) &= *on;
            }
        }
        next
    }
}

pub(crate) fn follow(
    db: &Connection,
    [before, after]: [&Sets; 2],
    blocks: [&Blocks; 3],
) -> Result<(), String> {
    let moved = before.workspace() != after.workspace();
    let skills = Names::new(
        [&before.skill_ids, &after.skill_ids],
        blocks.map(|blocks| &blocks.skills),
        moved,
    );
    let servers = Names::new(
        [&before.server_ids, &after.server_ids],
        blocks.map(|blocks| &blocks.mcp_servers),
        moved,
    );
    let known = [(before, blocks[1]), (after, blocks[2])];
    let known = known.map(|(sets, blocks)| Servers::of(Some(sets), blocks));
    let replaced: Vec<_> = servers
        .replaced()
        .flat_map(|name| [known[0].identity(name), known[1].identity(name)])
        .collect();
    let settle = |ceilings: &mut Ceilings| {
        ceilings.spread(&known[1]);
        ceilings.hold((!moved).then_some(&replaced[..]));
    };
    let mut host = host_ceilings(db)?;
    before
        .sets
        .iter()
        .for_each(|set| limits(set, &known[0], &mut host));
    host.spread(&known[0]);
    let copies = all_recorded(db, true)?;
    for (thread, was) in all(db)?.into_iter().chain(copies) {
        let mut ceilings = seen(&was, Some(before), &known[0]);
        settle(&mut ceilings);
        host.extend(ceilings.clone().held());
        let now = Binding {
            set: was.set.clone(),
            changes: ToolChanges {
                skills: skills.follow(&was.changes.skills),
                servers: servers.follow(&was.changes.servers),
            },
            ceilings,
            confined: was.confined,
        };
        if now != was {
            db.execute(
                "UPDATE thread_set SET changes = ?2, ceilings = ?3 WHERE thread = ?1",
                params![thread, text_of(&now.changes), text_of(&now.ceilings)],
            )
            .map_err(failed)?;
        }
    }
    settle(&mut host);
    save_host_ceilings(db, &host)
}

pub(crate) fn host_ceilings(db: &Connection) -> Result<Ceilings, String> {
    let held: Option<String> = db
        .query_row("SELECT ceilings FROM host_ceilings", [], |row| row.get(0))
        .optional()
        .map_err(failed)?;
    held.map_or(Ok(Ceilings::default()), |text| {
        serde_json::from_str(&text).map_err(|e| e.to_string())
    })
}

fn save_host_ceilings(db: &Connection, ceilings: &Ceilings) -> Result<(), String> {
    db.execute(
        "INSERT OR REPLACE INTO host_ceilings (only, ceilings) VALUES (0, ?1)",
        [text_of(&ceilings.off())],
    )
    .map_err(failed)
    .map(|_| ())
}

pub(crate) fn copy(db: &Connection, from: &str, to: &str) -> Result<(), String> {
    set(db, to, bound(db, from)?.as_ref())?;
    copy_limits(db, from, to).map(|_| ())
}

pub(crate) fn copy_limits(db: &Connection, from: &str, to: &str) -> Result<bool, String> {
    let limits = brought(db, from)?;
    if limits.is_empty() {
        return Ok(false);
    }
    db.execute(
        "INSERT OR IGNORE INTO thread_set (thread, changes, ceilings, copied)
         VALUES (?1, '{}', ?2, 1)",
        [to, &text_of(&limits)],
    )
    .map_err(failed)
    .map(|stored| stored > 0)
}

pub(crate) fn arrive(
    db: &Connection,
    offered: &Offered,
    workspace: Option<&str>,
    thread: &str,
    turn: u64,
    carried: CarriedTools,
) -> Result<(), String> {
    let here = workspace == Some(carried.workspace.as_str());
    let CarriedTools {
        set,
        given,
        changes,
        mut ceilings,
        assumed,
        ..
    } = carried;
    ceilings.spread(&offered.servers);
    let confined = offered.sets.is_none();
    let known = bound(db, thread)?;
    let mut binding = Binding {
        set,
        changes,
        ..Binding::default()
    };
    let knows = binding.set.is_none() || offered.set(&binding).is_some();
    let stays = known.is_none() && here && knows;
    if !stays {
        ceilings.hold(None);
        let mut host = host_ceilings(db)?;
        host.extend(ceilings.clone());
        save_host_ceilings(db, &host)?;
    }
    if let Some(mut known) = known {
        let before = known.clone();
        known.ceilings.extend(ceilings);
        known.confined |= confined;
        if known == before {
            return Ok(());
        }
        db.execute(
            "UPDATE thread_set SET ceilings = ?2, confined = ?3 WHERE thread = ?1",
            params![thread, text_of(&known.ceilings), known.confined],
        )
        .map_err(failed)?;
        return Ok(());
    }
    let nothing = Binding::default();
    let notice = (!stays && binding != nothing).then_some(turn);
    if !stays {
        binding = nothing;
    }
    (binding.ceilings, binding.confined) = (ceilings, confined);
    bind(db, thread, &binding, notice)?;
    if given {
        let sql = "UPDATE thread_set SET given = set_id WHERE thread = ?1";
        db.execute(sql, [thread]).map_err(failed)?;
    }
    if assumed {
        mark_assumed(db, thread)?;
    }
    Ok(())
}

pub(crate) fn only_given(db: &Connection, thread: &str) -> Result<bool, String> {
    let sql = "SELECT 1 FROM thread_set WHERE thread = ?1 AND given IS NOT NULL AND NOT copied";
    let given = db.query_row(sql, [thread], |_| Ok(()));
    Ok(given.optional().map_err(failed)?.is_some())
}

pub(crate) fn take_given(db: &Connection, thread: &str) -> Result<Option<String>, String> {
    let sql = "SELECT given FROM thread_set WHERE thread = ?1 AND given IS NOT NULL";
    let given = db.query_row(sql, [thread], |row| row.get(0));
    let given = given.optional().map_err(failed)?;
    let hidden = "UPDATE thread_set SET copied = 1 WHERE thread = ?1 AND given IS NOT NULL";
    db.execute(hidden, [thread]).map_err(failed)?;
    Ok(given)
}

pub(crate) fn drop_copy(db: &Connection, thread: &str) -> Result<(), String> {
    on_copy(db, thread, "DELETE FROM thread_set")
}

pub(crate) fn empty_copy(db: &Connection, thread: &str) -> Result<(), String> {
    let emptied = "UPDATE thread_set
         SET set_id = given, changes = '{}', notice = NULL, copied = given IS NULL";
    on_copy(db, thread, emptied)?;
    if brought(db, thread)?.is_empty() {
        drop_copy(db, thread)?;
    }
    Ok(())
}

pub(crate) fn keep_copy(db: &Connection, thread: &str) -> Result<(), String> {
    on_copy(db, thread, "UPDATE thread_set SET copied = 0, given = NULL")
}

fn on_copy(db: &Connection, thread: &str, change: &str) -> Result<(), String> {
    db.execute(&format!("{change} WHERE thread = ?1 AND copied"), [thread])
        .map_err(failed)
        .map(|_| ())
}

pub(crate) fn mark_copy(db: &Connection, thread: &str, given: Option<&str>) -> Result<(), String> {
    db.execute(
        "UPDATE thread_set SET copied = 1, given = ?2 WHERE thread = ?1",
        params![thread, given],
    )
    .map_err(failed)
    .map(|_| ())
}

pub(crate) fn notice(db: &Connection, thread: &str) -> Result<Option<u64>, String> {
    let sql = "SELECT notice FROM thread_set WHERE thread = ?1 AND NOT copied";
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
    let unbound = "INSERT OR IGNORE INTO thread_set (thread, set_id, changes, given)";
    tx.execute(
        &format!("{unbound} SELECT thread, set_id, '{{}}', set_id FROM agent_profile"),
        [],
    )
    .map_err(failed)?;
    for thread in threads {
        tx.execute(
            &format!("{unbound} VALUES (?1, ?2, '{{}}', ?2)"),
            [thread, default],
        )
        .map_err(failed)?;
    }
    tx.commit().map_err(failed)
}
