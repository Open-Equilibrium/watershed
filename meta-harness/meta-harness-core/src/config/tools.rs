use std::collections::{BTreeMap, BTreeSet};

use rusqlite::{Connection, params};
use serde_json::{Map, Value, json};

use super::{Blocks, HostValues, McpServer, ValueKind};
use crate::database::Database;

pub(crate) const SCHEMA: &str = "
CREATE TABLE managed_tool (
    kind TEXT NOT NULL, name TEXT NOT NULL, PRIMARY KEY (kind, name));
";

pub(crate) const LIQUID_SKILLS: [&str; 3] = ["liquid-apps", "liquid-tables", "liquid-workspace"];

const T3_SERVERS: [&str; 2] = ["t3-code", "t3-code-direct"];

pub(super) const T3_NAME: usize = 48;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Managed {
    pub servers: BTreeSet<String>,
    pub skills: BTreeSet<String>,
    pub retired: BTreeSet<String>,
}

impl Managed {
    pub fn entry(&self, name: &str) -> String {
        if self.retired.contains(name) {
            format!(
                "{}-{}",
                crate::util::prefix(name, T3_NAME - 17),
                digest(name)
            )
        } else {
            name.to_owned()
        }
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
    pub managed: Managed,
    pub refused: BTreeMap<String, String>,
}

impl Catalog {
    pub fn placed_in(&self, settings: &Value) -> Placement {
        let mut placement = Placement {
            patch: Map::new(),
            managed: Managed::default(),
            refused: BTreeMap::new(),
        };
        placement.managed.retired.clone_from(&self.managed.retired);
        self.place_servers(settings, &mut placement);
        self.place_skills(&settings["disabledSkills"], &mut placement);
        placement
    }

    pub fn held_until_taken(&self, placed: &Managed) -> Managed {
        Managed {
            servers: &self.managed.servers | &placed.servers,
            skills: &self.managed.skills | &placed.skills,
            retired: self.managed.retired.clone(),
        }
    }

    fn place_servers(&self, settings: &Value, placement: &mut Placement) {
        let held = &settings["mcpServers"];
        let projects = settings["projectSettingsOverrides"].as_object();
        let foreign = |name: &String| {
            let mut projects = projects.into_iter().flat_map(|projects| projects.values());
            (held.get(name).is_some() && !self.managed.servers.contains(name))
                || projects.any(|project| project["mcpServers"][name]["transport"].is_object())
        };
        let mut patch = Map::new();
        for (name, server) in &self.blocks.mcp_servers {
            let entry = self.managed.entry(name);
            let refusal = refusal(name, server).or_else(|| {
                (foreign(name)
                    || foreign(&entry)
                    || entry != *name
                        && (self.blocks.mcp_servers.contains_key(&entry)
                            || self.managed.retired.contains(&entry))
                    || self
                        .managed
                        .retired
                        .iter()
                        .any(|old| self.managed.entry(old) == *name))
                .then(|| format!("T3 already has its own MCP server {name}; rename or remove one."))
            });
            if let Some(reason) = refusal {
                placement.refused.insert(name.clone(), reason);
                continue;
            }
            let transport = transport(name, server, &self.values);
            patch.insert(
                entry.clone(),
                json!({"enabled": !self.sets, "transport": transport}),
            );
            placement.managed.servers.insert(entry);
        }
        for name in self.managed.servers.difference(&placement.managed.servers) {
            if held.get(name).is_some() {
                patch.insert(name.clone(), Value::Null);
            }
        }
        let before: Vec<_> = crate::host::each(&settings["eagerMcpServers"])
            .filter_map(Value::as_str)
            .collect();
        let mut eager: Vec<_> = before
            .iter()
            .copied()
            .filter(|name| !self.managed.servers.contains(*name) && !patch.contains_key(*name))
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
        let held: Vec<&str> = crate::host::each(held).filter_map(Value::as_str).collect();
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
                placement.managed.skills.insert(name.to_owned());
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

fn refusal(name: &str, server: &McpServer) -> Option<String> {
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

pub(crate) fn filled(
    server: &str,
    kind: ValueKind,
    keys: &BTreeSet<String>,
    values: &HostValues,
) -> Vec<Value> {
    keys.iter()
        .filter_map(|key| {
            let value = values.get(server, kind, key)?;
            Some(json!({"name": key, "value": value, "sensitive": !value.is_empty()}))
        })
        .collect()
}

pub(crate) fn load(db: &Connection) -> Result<Managed, String> {
    let names = |kind: &str| -> Result<BTreeSet<String>, String> {
        db.all(
            "SELECT name FROM managed_tool WHERE kind = ?1",
            [kind],
            |row| row.get(0),
        )
    };
    Ok(Managed {
        servers: names("mcp_server")?,
        skills: names("skill")?,
        retired: names("relayed")?,
    })
}

pub(crate) fn save(db: &Connection, managed: &Managed) -> Result<(), String> {
    db.run("DELETE FROM managed_tool", [])?;
    for (kind, names) in [
        ("mcp_server", &managed.servers),
        ("skill", &managed.skills),
        ("relayed", &managed.retired),
    ] {
        for name in names {
            db.run(
                "INSERT INTO managed_tool (kind, name) VALUES (?1, ?2)",
                params![kind, name],
            )?;
        }
    }
    Ok(())
}
