use std::collections::{BTreeMap, BTreeSet};

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Blocks, McpServer};
use crate::store::{failed, parse};

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS mcp_value (
    server TEXT NOT NULL, kind TEXT NOT NULL, key TEXT NOT NULL, value TEXT NOT NULL, target TEXT,
    PRIMARY KEY (server, kind, key));
";

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum ValueKind {
    Env,
    Header,
}

impl ValueKind {
    fn column(self) -> &'static str {
        match self {
            Self::Env => "env",
            Self::Header => "header",
        }
    }

    fn of(column: &str) -> Self {
        match column {
            "env" => Self::Env,
            _ => Self::Header,
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct ValueKeys {
    #[serde(default)]
    pub env: BTreeSet<String>,
    #[serde(default)]
    pub headers: BTreeSet<String>,
}

impl ValueKeys {
    fn add(&mut self, kind: ValueKind, key: String) {
        match kind {
            ValueKind::Env => self.env.insert(key),
            ValueKind::Header => self.headers.insert(key),
        };
    }
}

const LONG: usize = 8;
const CUT_OFF: usize = 4;

fn has(text: &str, value: &str) -> bool {
    let inside = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    !value.is_empty()
        && text.match_indices(value).any(|(at, _)| {
            let (before, after) = (&text[..at], &text[at + value.len()..]);
            let joined = inside(before.chars().next_back()) || inside(after.chars().next());
            value.len() >= LONG || !joined
        })
}

#[derive(Default, Clone, PartialEq, Eq)]
pub(crate) struct HostValues(BTreeMap<(String, ValueKind, String), String>);

impl HostValues {
    pub fn get(&self, server: &str, kind: ValueKind, key: &str) -> Option<&str> {
        self.0
            .get(&(server.to_owned(), kind, key.to_owned()))
            .map(String::as_str)
    }

    pub fn insert(&mut self, server: &str, kind: ValueKind, key: &str, value: &str) {
        self.0
            .insert((server.to_owned(), kind, key.to_owned()), value.to_owned());
    }

    pub fn hide_in(&self, error: String) -> String {
        if self.repeated_in(&error) {
            "T3 refused the MCP servers, and its reason repeats a stored value.".to_owned()
        } else {
            error
        }
    }

    pub fn repeated_in(&self, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }
        let cut = text.trim_end().strip_suffix('…').map(str::trim_end);
        let shows = |part: &str| {
            let quoted = json!(part).to_string();
            let begun = part.char_indices().skip(CUT_OFF).map(|(at, _)| &part[..at]);
            has(text, part)
                || has(text, &quoted[1..quoted.len() - 1])
                || cut.is_some_and(|cut| begun.into_iter().any(|begun| cut.ends_with(begun)))
        };
        self.0.values().any(|value| {
            let words = value.split_whitespace().filter(|word| word.len() >= LONG);
            std::iter::once(value.trim()).chain(words).any(shows)
        })
    }

    pub fn keys(&self, blocks: &Blocks) -> BTreeMap<String, ValueKeys> {
        let mut keys: BTreeMap<String, ValueKeys> = BTreeMap::new();
        for (server, kind, key) in self.0.keys() {
            if !named(blocks, server, *kind, key) {
                continue;
            }
            let entry = keys.entry(server.clone()).or_default();
            entry.add(*kind, key.clone());
        }
        keys
    }
}

impl std::fmt::Debug for HostValues {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_set().entries(self.0.keys()).finish()
    }
}

fn target(server: &McpServer) -> String {
    match server {
        McpServer::Command { command, args, .. } => json!({"command": command, "args": args}),
        McpServer::Url { url, .. } => json!({"url": url}),
    }
    .to_string()
}

fn named(blocks: &Blocks, server: &str, kind: ValueKind, key: &str) -> bool {
    match (blocks.mcp_servers.get(server), kind) {
        (Some(McpServer::Command { env, .. }), ValueKind::Env) => env.contains(key),
        (Some(McpServer::Url { headers, .. }), ValueKind::Header) => headers.contains(key),
        _ => false,
    }
}

pub(crate) fn load(db: &Connection) -> Result<HostValues, String> {
    let mut statement = db
        .prepare("SELECT server, kind, key, value FROM mcp_value")
        .map_err(failed)?;
    let rows = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        })
        .map_err(failed)?;
    let mut values = HostValues::default();
    for row in rows {
        let (server, kind, key, value) = row.map_err(failed)?;
        values.insert(&server, ValueKind::of(&kind), &key, &value);
    }
    Ok(values)
}

pub(crate) fn set(
    db: &Connection,
    blocks: &Blocks,
    server: &str,
    kind: ValueKind,
    key: &str,
    value: &str,
) -> Result<(), String> {
    if !named(blocks, server, kind, key) {
        let place = match kind {
            ValueKind::Env => "env",
            ValueKind::Header => "headers",
        };
        return Err(format!(
            "The MCP server {server} names no {key} under {place}; add the key in the configuration first."
        ));
    }
    super::check_value(kind, value)?;
    db.execute(
        "INSERT OR REPLACE INTO mcp_value (server, kind, key, value, target) \
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            server,
            kind.column(),
            key,
            value,
            target(&blocks.mcp_servers[server])
        ],
    )
    .map(drop)
    .map_err(failed)
}

type Row = (String, ValueKind, String);

fn dropped(db: &Connection, [from, to]: [&Blocks; 2]) -> Result<Vec<Row>, String> {
    let mut statement = db
        .prepare("SELECT server, kind, key, target FROM mcp_value")
        .map_err(failed)?;
    let rows = statement.query_map([], |row| {
        let kind: String = row.get(1)?;
        let target: Option<String> = row.get(3)?;
        let row: Row = (row.get(0)?, ValueKind::of(&kind), row.get(2)?);
        Ok((row, target))
    });
    let mut dropped = Vec::new();
    for row in rows.map_err(failed)? {
        let ((server, kind, key), set_for) = row.map_err(failed)?;
        let for_target = |mcp: &McpServer| set_for.as_ref() == Some(&target(mcp));
        let moves = |to: &McpServer| {
            let from = from.mcp_servers.get(&server);
            from.is_some_and(|from| {
                for_target(from) && super::versions::only_the_version_moves(from, to)
            })
        };
        let stays = to.mcp_servers.get(&server);
        let stays = stays.is_some_and(|to| for_target(to) || moves(to));
        if !stays || !named(to, &server, kind, &key) {
            dropped.push((server, kind, key));
        }
    }
    Ok(dropped)
}

pub(crate) fn deletes(
    db: &Connection,
    change: [&Blocks; 2],
) -> Result<BTreeMap<String, ValueKeys>, String> {
    let mut keys: BTreeMap<String, ValueKeys> = BTreeMap::new();
    for (server, kind, key) in dropped(db, change)? {
        keys.entry(server).or_default().add(kind, key);
    }
    Ok(keys)
}

pub(crate) fn prune(db: &Connection, blocks: &Blocks) -> Result<(), String> {
    let before = latest(db)?;
    for (server, kind, key) in dropped(db, [&before, blocks])? {
        db.execute(
            "DELETE FROM mcp_value WHERE server = ?1 AND kind = ?2 AND key = ?3",
            params![server, kind.column(), key],
        )
        .map_err(failed)?;
    }
    for (server, to) in &blocks.mcp_servers {
        db.execute(
            "UPDATE mcp_value SET target = ?1 WHERE server = ?2",
            params![target(to), server],
        )
        .map_err(failed)?;
    }
    Ok(())
}

pub(crate) fn bind(db: &Connection) -> Result<(), String> {
    crate::store::add_columns(db, "mcp_value", &[("target", "TEXT")])?;
    db.execute("DELETE FROM mcp_value WHERE target IS NULL", [])
        .map_err(failed)?;
    for (server, mcp) in &latest(db)?.mcp_servers {
        db.execute(
            "DELETE FROM mcp_value WHERE server = ?1 AND target IS NOT ?2",
            params![server, target(mcp)],
        )
        .map_err(failed)?;
    }
    Ok(())
}

fn latest(db: &Connection) -> Result<Blocks, String> {
    db.query_row(
        "SELECT blocks FROM revision ORDER BY number DESC LIMIT 1",
        [],
        |row| row.get::<_, String>(0),
    )
    .map_err(failed)
    .and_then(|text| super::shared::load(db, &text))
}

type Found = BTreeMap<(String, ValueKind, String), (Option<String>, String)>;

pub(crate) fn migrate(db: &Connection) -> Result<(), String> {
    let mut found = Found::new();
    let revisions = rows(db, "SELECT number, blocks FROM revision ORDER BY number")?;
    let mut revised = Vec::new();
    for (number, text) in revisions {
        let mut blocks: Value = parse(&text)?;
        let mut changed = false;
        if let Some(servers) = blocks.get_mut("mcp_servers").and_then(Value::as_object_mut) {
            for (name, server) in servers {
                changed |= migrate_server(name, server, &mut found);
            }
        }
        if changed {
            revised.push(("revision", "blocks", number, blocks.to_string()));
        }
    }
    let pending = rows(
        db,
        "SELECT number, proposed FROM proposal \
         WHERE number NOT IN (SELECT proposal FROM log WHERE action != 'proposed') ORDER BY number",
    )?;
    let decided = rows(
        db,
        "SELECT number, proposed FROM proposal \
         WHERE number IN (SELECT proposal FROM log WHERE action != 'proposed') ORDER BY number",
    )?;
    let mut proposed = Found::new();
    for (rows, keep) in [(pending, true), (decided, false)] {
        for (number, text) in rows {
            let mut value: Value = parse(&text)?;
            let mut changed = false;
            let mut values = Found::new();
            for change in value
                .get_mut("changes")
                .and_then(Value::as_array_mut)
                .into_iter()
                .flatten()
            {
                if let Some(entry) = change.get_mut("mcp_server") {
                    let name = entry["name"].as_str().unwrap_or_default().to_owned();
                    if let Some(server) = entry.get_mut("server").filter(|s| s.is_object()) {
                        changed |= migrate_server(&name, server, &mut values);
                    }
                }
            }
            if keep {
                proposed.extend(values);
            }
            if changed {
                revised.push(("proposal", "proposed", number, value.to_string()));
            }
        }
    }
    if revised.is_empty() {
        return Ok(());
    }
    db.execute_batch(
        "DROP TRIGGER IF EXISTS revision_no_UPDATE; DROP TRIGGER IF EXISTS proposal_no_UPDATE;",
    )
    .map_err(failed)?;
    for (table, column, number, text) in revised {
        db.execute(
            &format!("UPDATE {table} SET {column} = ?1 WHERE number = ?2"),
            params![text, number],
        )
        .map_err(failed)?;
    }
    let blocks = latest(db)?;
    found.retain(|(server, kind, key), _| named(&blocks, server, *kind, key));
    for (key, value) in proposed {
        found.entry(key).or_insert(value);
    }
    for ((server, kind, key), (target, value)) in found {
        db.execute(
            "INSERT OR IGNORE INTO mcp_value (server, kind, key, value, target) \
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![server, kind.column(), key, value, target],
        )
        .map_err(failed)?;
    }
    Ok(())
}

fn migrate_server(name: &str, server: &mut Value, found: &mut Found) -> bool {
    let old = |field: &str| {
        server.as_object().is_some_and(|object| {
            object.len() == 1 && object.get(field).is_some_and(Value::is_object)
        })
    };
    let (field, kind, keys) = if old("command") {
        ("command", ValueKind::Env, "env")
    } else if old("url") {
        ("url", ValueKind::Header, "headers")
    } else {
        return false;
    };
    let mut inner = server[field].take();
    let mut texts = Vec::new();
    if let Some(map) = inner.get_mut(keys).and_then(Value::as_object_mut) {
        for (key, value) in map.iter_mut() {
            if let Value::String(text) = value.take() {
                texts.push((key.clone(), text));
            }
        }
    }
    let bound = serde_json::from_value(inner.clone())
        .ok()
        .map(|mcp: McpServer| target(&mcp));
    for (key, text) in texts {
        found.insert((name.to_owned(), kind, key), (bound.clone(), text));
    }
    *server = inner;
    true
}

fn rows(db: &Connection, query: &str) -> Result<Vec<(i64, String)>, String> {
    let mut statement = db.prepare(query).map_err(failed)?;
    statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .map_err(failed)?
        .collect::<Result<_, _>>()
        .map_err(failed)
}
