use std::collections::{BTreeMap, BTreeSet};

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Blocks, McpServer, Sets};
use crate::database::{Database, failed};

pub(crate) const SCHEMA: &str = "
CREATE TABLE mcp_value (
    server TEXT NOT NULL, kind TEXT NOT NULL, key TEXT NOT NULL, source TEXT NOT NULL,
    PRIMARY KEY (server, kind, key));
";

pub(crate) fn legacy(db: &Connection) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('mcp_value') WHERE name='value')",
        [],
        |row| row.get(0),
    )
}

pub(crate) fn forget_local_values(db: &Connection) -> Result<(), String> {
    if legacy(db).map_err(failed)? {
        db.execute_batch(
            "PRAGMA secure_delete = ON;
             UPDATE mcp_value SET value = '';
             VACUUM;",
        )
        .map_err(failed)?;
        let busy: i64 = db.one("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| row.get(0))?;
        if busy != 0 {
            return Err(
                "The Meta-Harness database is busy. Close other readers and retry.".to_owned(),
            );
        }
        db.execute_batch(
            "BEGIN IMMEDIATE;
             ALTER TABLE mcp_value DROP COLUMN value;
             ALTER TABLE mcp_value RENAME COLUMN target TO source;
             UPDATE mcp_value SET source = server;
             COMMIT;",
        )
        .map_err(failed)?;
    }
    Ok(())
}

stored_words::stored_words! {
    #[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
    #[serde(rename_all = "snake_case")]
    pub enum ValueKind {
        Env = "env",
        Header = "header",
    }
}

impl ValueKind {
    pub fn field(self) -> &'static str {
        match self {
            Self::Env => "env",
            Self::Header => "headers",
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct ValueKeys {
    pub env: BTreeSet<String>,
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

type Row = (String, ValueKind, String);

#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub(crate) struct HostValues(BTreeMap<Row, String>);

impl HostValues {
    pub fn source(&self, server: &str, kind: ValueKind, key: &str) -> Option<&str> {
        self.0
            .get(&(server.to_owned(), kind, key.to_owned()))
            .map(String::as_str)
    }

    pub fn keys(&self, blocks: &Blocks) -> BTreeMap<String, ValueKeys> {
        let mut keys: BTreeMap<String, ValueKeys> = BTreeMap::new();
        for (server, kind, key) in self.0.keys() {
            if named(blocks, server, *kind, key) {
                keys.entry(server.clone())
                    .or_default()
                    .add(*kind, key.clone());
            }
        }
        keys
    }
}

fn named(blocks: &Blocks, server: &str, kind: ValueKind, key: &str) -> bool {
    match (blocks.mcp_servers.get(server), kind) {
        (Some(McpServer::Command { env, .. }), ValueKind::Env) => env.contains(key),
        (Some(McpServer::Url { headers, .. }), ValueKind::Header) => headers.contains(key),
        _ => false,
    }
}

pub(crate) fn load(db: &Connection) -> Result<HostValues, String> {
    db.all(
        "SELECT server, kind, key, source FROM mcp_value",
        [],
        |row| {
            let kind = ValueKind::of(&row.get::<_, String>(1)?).unwrap_or(ValueKind::Header);
            Ok(((row.get(0)?, kind, row.get(2)?), row.get(3)?))
        },
    )
    .map(HostValues)
}

pub(crate) fn remember(
    db: &Connection,
    blocks: &Blocks,
    server: &str,
    kind: ValueKind,
    key: &str,
) -> Result<(), String> {
    if !named(blocks, server, kind, key) {
        return Err(format!(
            "The MCP server {server} names no {key} under {}; add the key in the configuration first.",
            kind.field()
        ));
    }
    db.run(
        "INSERT OR IGNORE INTO mcp_value (server,kind,key,source) VALUES (?1,?2,?3,?1)",
        params![server, kind.word(), key],
    )
}

fn remove(db: &Connection, (server, kind, key): &Row) -> Result<(), String> {
    db.run(
        "DELETE FROM mcp_value WHERE server=?1 AND kind=?2 AND key=?3",
        params![server, kind.word(), key],
    )
}

fn matches_target(transport: &Value, server: &McpServer) -> bool {
    match server {
        McpServer::Url { url, .. } => transport["type"] == "http" && transport["url"] == url.trim(),
        McpServer::Command { command, args, env } => {
            if transport["type"] != "stdio" || transport["command"] != command.trim() {
                return false;
            }
            if transport["args"]
                .as_array()
                .is_some_and(|held| held == args)
            {
                return true;
            }
            let Ok(args) = serde_json::from_value(transport["args"].clone()) else {
                return false;
            };
            let before = McpServer::Command {
                command: command.clone(),
                args,
                env: env.clone(),
            };
            super::versions::only_the_version_moves(&before, server)
        }
    }
}

impl HostValues {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn renamed(&self) -> impl Iterator<Item = &String> {
        self.0
            .iter()
            .filter(|(row, source)| row.0 != **source)
            .map(|(row, _)| &row.0)
    }

    pub fn present(&self, blocks: &Blocks, managed: &super::Managed, settings: &Value) -> Self {
        let mut found = Self::default();
        for (row, source) in &self.0 {
            let (server, kind, key) = row;
            let Some(target) = blocks.mcp_servers.get(server) else {
                continue;
            };
            let present = |name: &str| {
                let transport = &settings["mcpServers"][name]["transport"];
                managed.servers.contains(name)
                    && matches_target(transport, target)
                    && crate::t3::answer::each(&transport[kind.field()]).any(|variable| {
                        variable["name"] == *key
                            && variable["sensitive"] == true
                            && variable["valueRedacted"] == true
                    })
            };
            if present(source) {
                found.0.insert(row.clone(), source.clone());
            } else if source != server && present(server) {
                found.0.insert(row.clone(), server.clone());
            }
        }
        found
    }

    pub fn confirm(
        &self,
        db: &Connection,
        present: &Self,
        only: Option<&str>,
    ) -> Result<(), String> {
        for (row, source) in &self.0 {
            let (server, kind, key) = row;
            if only.is_some_and(|name| name != server) {
                continue;
            }
            if present.0.get(row) != Some(server) {
                remove(db, row)?;
            } else if source != server {
                db.run(
                    "UPDATE mcp_value SET source=server WHERE server=?1 AND kind=?2 AND key=?3",
                    params![server, kind.word(), key],
                )?;
            }
        }
        Ok(())
    }
}

fn target(server: &McpServer) -> Value {
    match server {
        McpServer::Command { command, args, .. } => json!({"command": command, "args": args}),
        McpServer::Url { url, .. } => json!({"url": url}),
    }
}

fn stays([from, to]: [&Blocks; 2], server: &str, kind: ValueKind, key: &str, name: &str) -> bool {
    let Some(before) = from.mcp_servers.get(server) else {
        return false;
    };
    named(to, name, kind, key)
        && to.mcp_servers.get(name).is_some_and(|after| {
            target(before) == target(after)
                || super::versions::only_the_version_moves(before, after)
        })
}

pub(crate) fn deletes(base: &super::Current, wanted: &Blocks) -> BTreeMap<String, ValueKeys> {
    let mut keys = base.values.clone();
    keys.retain(|name, keys| {
        let lost = |kind, key: &str| !stays([&base.blocks, wanted], name, kind, key, name);
        keys.env.retain(|key| lost(ValueKind::Env, key));
        keys.headers.retain(|key| lost(ValueKind::Header, key));
        !keys.env.is_empty() || !keys.headers.is_empty()
    });
    keys
}

pub(crate) fn prune(
    db: &Connection,
    [from, to]: [&Blocks; 2],
    sets: Option<[&Sets; 2]>,
) -> Result<(), String> {
    for row in load(db)?.0.into_keys() {
        let (server, kind, key) = &row;
        if stays([from, to], server, *kind, key, server) {
            continue;
        }
        let renamed = sets.and_then(|[old, new]| {
            let id = old.server_ids.get(server)?;
            let mut candidates = new.server_ids.iter().filter(|(_, other)| *other == id);
            let (name, _) = candidates.next()?;
            (old.workspace() == new.workspace()
                && !id.is_empty()
                && candidates.next().is_none()
                && old.server_ids.values().filter(|other| *other == id).count() == 1
                && !to.mcp_servers.contains_key(server)
                && !from.mcp_servers.contains_key(name)
                && stays([from, to], server, *kind, key, name))
            .then_some(name)
        });
        if let Some(name) = renamed {
            db.run(
                "UPDATE mcp_value SET server=?1 WHERE server=?2 AND kind=?3 AND key=?4",
                params![name, server, kind.word(), key],
            )?;
        } else {
            remove(db, &row)?;
        }
    }
    Ok(())
}
