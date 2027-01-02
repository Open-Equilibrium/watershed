use std::collections::{BTreeMap, BTreeSet};

use rusqlite::{Connection, params};
use serde_json::{Map, Value, json};

use super::{Blocks, HostValues, McpServer, ValueKind};
use crate::database::Database;

pub(crate) const SCHEMA: &str = "
CREATE TABLE managed_tool (
    kind TEXT NOT NULL, name TEXT NOT NULL, target TEXT, PRIMARY KEY (kind, name));
";

pub(crate) const LIQUID_SKILLS: [&str; 3] = ["liquid-apps", "liquid-tables", "liquid-workspace"];

const T3_SERVERS: [&str; 2] = ["t3-code", "t3-code-direct"];

const T3_NAME: usize = 48;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Managed {
    pub servers: BTreeMap<String, String>,
    pub pending: BTreeMap<String, String>,
    pub skills: BTreeSet<String>,
}

pub(crate) fn target(entry: &Value) -> String {
    let transport = &entry["transport"];
    match transport["type"].as_str() {
        Some("stdio") => super::json(&(&transport["command"], &transport["args"])),
        Some("http") => super::json(&transport["url"]),
        _ => String::new(),
    }
}

pub(crate) fn intended(server: &McpServer) -> String {
    match server {
        McpServer::Command { command, args, .. } => super::json(&(command.trim(), args)),
        McpServer::Url { url, .. } => super::json(&url.trim()),
    }
}

fn project_uses(settings: &Value, name: &str) -> bool {
    settings["projectSettingsOverrides"]
        .as_object()
        .into_iter()
        .flat_map(|projects| projects.values())
        .any(|project| project["mcpServers"][name]["transport"].is_object())
}

impl Managed {
    pub fn owns(&self, name: &str, settings: &Value) -> bool {
        let held = target(&settings["mcpServers"][name]);
        !held.is_empty()
            && (self
                .servers
                .get(name)
                .is_some_and(|known| known.is_empty() || known == &held)
                || self.pending.get(name) == Some(&held))
    }

    pub fn observe(&mut self, settings: &Value) {
        self.servers.retain(|name, recorded| {
            let actual = target(&settings["mcpServers"][name]);
            !actual.is_empty() && (recorded.is_empty() || actual == *recorded)
        });
        self.pending
            .retain(|name, recorded| target(&settings["mcpServers"][name]) == *recorded);
        self.servers.append(&mut self.pending);
        self.pending.extend(
            self.servers
                .extract_if(.., |name, _| project_uses(settings, name)),
        );
    }
}

pub(crate) fn digest(text: &str) -> String {
    use sha2::Digest as _;
    crate::util::hex(&sha2::Sha256::digest(text)[..8])
}

pub(crate) struct Catalog {
    pub blocks: Blocks,
    pub values: HostValues,
    pub sets: bool,
    pub managed: Managed,
}

pub(crate) struct Placement {
    pub patch: Map<String, Value>,
    pub skills: BTreeSet<String>,
    pub refused: BTreeMap<String, String>,
}

impl Catalog {
    pub fn placed_in(&mut self, settings: &Value) -> Placement {
        self.placement(settings, false)
    }

    pub fn placement(&mut self, settings: &Value, missing_only: bool) -> Placement {
        self.managed.observe(settings);
        let mut placement = Placement {
            patch: Map::new(),
            skills: BTreeSet::new(),
            refused: BTreeMap::new(),
        };
        self.place_servers(settings, &mut placement, missing_only);
        if missing_only {
            placement.skills = self.managed.skills.clone();
        } else {
            self.place_skills(&settings["disabledSkills"], &mut placement);
        }
        placement
    }

    fn place_servers(&mut self, settings: &Value, placement: &mut Placement, missing_only: bool) {
        let held = &settings["mcpServers"];
        let present = self.values.present(&self.blocks, &self.managed, settings);
        let mut patch = Map::new();
        for (name, server) in &self.blocks.mcp_servers {
            let transport = transport(name, server, &present);
            let entry = json!({"enabled": !self.sets, "transport": transport});
            if missing_only
                && let Some(actual) = held.get(name)
                && (actual["enabled"] != entry["enabled"]
                    || actual["transport"] != entry["transport"])
            {
                self.managed.servers.remove(name);
                self.managed.pending.remove(name);
                placement.refused.insert(
                    name.clone(),
                    format!("MCP server {name} was changed in T3."),
                );
                continue;
            }
            let refusal = refusal(name, server).or_else(|| {
                if project_uses(settings, name) {
                    return Some(format!("A T3 project already uses {name}. This removes the managed server and its values. Enter them again after resolving the conflict."));
                }
                (held.get(name).is_some() && !self.managed.servers.contains_key(name)).then(|| {
                    format!("T3 already has its own MCP server {name}. Rename or remove one.")
                })
            });
            if let Some(reason) = refusal {
                if missing_only {
                    self.managed.servers.remove(name);
                }
                placement.refused.insert(name.clone(), reason);
            } else if !missing_only || held.get(name).is_none() {
                patch.insert(name.clone(), entry);
            }
        }
        for name in self
            .managed
            .servers
            .keys()
            .chain(self.managed.pending.keys())
        {
            if !missing_only && !patch.contains_key(name) {
                patch.insert(name.clone(), Value::Null);
            }
        }
        let before: Vec<_> = crate::t3::answer::each(&settings["eagerMcpServers"])
            .filter_map(Value::as_str)
            .collect();
        let mut eager: Vec<_> = before
            .iter()
            .copied()
            .filter(|name| !patch.contains_key(*name))
            .collect();
        for (name, server) in &patch {
            if server["transport"]["type"] == "stdio" {
                eager.push(name.as_str());
            }
        }
        if eager != before {
            placement
                .patch
                .insert("eagerMcpServers".to_owned(), json!(eager));
        }
        if !patch.is_empty() {
            placement
                .patch
                .insert("mcpServers".to_owned(), patch.into());
        }
    }

    fn place_skills(&self, held: &Value, placement: &mut Placement) {
        let held: Vec<&str> = crate::t3::answer::each(held)
            .filter_map(Value::as_str)
            .collect();
        let mut off: Vec<String> = held
            .iter()
            .filter(|name| !self.managed.skills.contains(**name))
            .map(|name| (*name).to_owned())
            .collect();
        let mut seen: BTreeSet<String> = off
            .iter()
            .map(String::as_str)
            .chain(LIQUID_SKILLS)
            .map(str::to_lowercase)
            .collect();
        let skills = self.blocks.skills.iter().filter(|_| self.sets);
        for name in skills.flat_map(|(folder, files)| skill_names(folder, files)) {
            if seen.insert(name.to_lowercase()) {
                off.push(name.to_owned());
                placement.skills.insert(name.to_owned());
            }
        }
        if off != held {
            placement
                .patch
                .insert("disabledSkills".to_owned(), json!(off));
        }
    }
}

pub(super) fn front_name(files: &BTreeMap<String, String>) -> Option<&str> {
    let name = super::by_name::front_matter(files.get("SKILL.md")?, "name")?;
    let name = name.split(" #").next().unwrap_or_default().trim();
    let name = name.trim_matches(['"', '\'']).trim();
    (!name.is_empty()).then_some(name)
}

pub(crate) fn skill_names<'a>(
    folder: &'a str,
    files: &'a BTreeMap<String, String>,
) -> impl Iterator<Item = &'a str> {
    std::iter::once(folder).chain(front_name(files))
}

pub(crate) fn may_be_off(skills: &BTreeMap<String, BTreeMap<String, String>>) -> BTreeSet<String> {
    let names = skills.iter();
    let names = names.flat_map(|(folder, files)| skill_names(folder, files));
    let names = names.filter(|name| !LIQUID_SKILLS.contains(&&*name.to_lowercase()));
    names.map(str::to_owned).collect()
}

pub(super) fn refusal(name: &str, server: &McpServer) -> Option<String> {
    let fine = name.len() <= T3_NAME
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_');
    if !fine {
        Some(format!(
            "T3 takes only MCP server names of up to {T3_NAME} lowercase letters, digits, - and _ \
             that start with a letter; rename {name}."
        ))
    } else if T3_SERVERS.contains(&name) {
        Some(format!(
            "T3 keeps the name {name} for its own MCP server; rename this one."
        ))
    } else if matches!(server, McpServer::Command { command, .. } if command.trim().is_empty()) {
        Some(format!("The MCP server {name} needs a command."))
    } else {
        None
    }
}

fn transport(name: &str, server: &McpServer, values: &HostValues) -> Value {
    match server {
        McpServer::Command { command, args, env } => {
            json!({"type": "stdio", "command": command.trim(), "args": args,
                   "env": filled(name, ValueKind::Env, env, values)})
        }
        McpServer::Url { url, headers } => {
            json!({"type": "http", "url": url.trim(),
                   "headers": filled(name, ValueKind::Header, headers, values)})
        }
    }
}

fn filled(
    server: &str,
    kind: ValueKind,
    keys: &BTreeSet<String>,
    values: &HostValues,
) -> Vec<Value> {
    keys.iter()
        .filter_map(|key| {
            let source = values.source(server, kind, key)?;
            let mut variable = json!({"name":key,"value":"","sensitive":true,"valueRedacted":true});
            if source != server {
                variable["storedAs"] = json!({"server":source,"variable":key});
            }
            Some(variable)
        })
        .collect()
}

pub(crate) fn legacy(db: &Connection) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT NOT EXISTS (SELECT 1 FROM pragma_table_info('managed_tool') WHERE name='target')",
        [],
        |row| row.get(0),
    )
}

pub(crate) fn upgrade(db: &Connection, blocks: &Blocks) -> Result<(), String> {
    db.run("ALTER TABLE managed_tool ADD COLUMN target TEXT", [])?;
    for (name, server) in &blocks.mcp_servers {
        let recorded = intended(server);
        db.run(
            "UPDATE managed_tool SET target=?1 WHERE kind='mcp_server' AND name=?2",
            params![recorded, name],
        )?;
    }
    db.run(
        "UPDATE managed_tool SET target='' WHERE kind='mcp_server' AND target IS NULL",
        [],
    )
}

pub(crate) fn load(db: &Connection) -> Result<Managed, String> {
    let servers = |kind: &str| {
        db.all(
            "SELECT name,target FROM managed_tool WHERE kind=?1",
            [kind],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
    };
    Ok(Managed {
        servers: servers("mcp_server")?,
        pending: servers("mcp_pending")?,
        skills: db.all(
            "SELECT name FROM managed_tool WHERE kind='skill'",
            [],
            |row| row.get(0),
        )?,
    })
}

pub(crate) fn save(db: &Connection, managed: &Managed) -> Result<(), String> {
    db.run("DELETE FROM managed_tool", [])?;
    for (kind, servers) in [
        ("mcp_server", &managed.servers),
        ("mcp_pending", &managed.pending),
    ] {
        for (name, target) in servers {
            db.run(
                "INSERT INTO managed_tool (kind,name,target) VALUES (?1,?2,?3)",
                params![kind, name, target],
            )?;
        }
    }
    for name in &managed.skills {
        db.run(
            "INSERT INTO managed_tool (kind,name) VALUES ('skill',?1)",
            [name],
        )?;
    }
    Ok(())
}
