mod files;
mod servers;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;

use super::{
    BlockKind, Change, Current, MAX_ENTRIES, MAX_TEXT, MAX_TOTAL, McpServer, Submission, apply,
    check_change, check_name, check_size, values,
};
use files::Folder;

fn encoded(text: &str) -> bool {
    text.split(|c: char| !c.is_ascii_alphanumeric() && !"+/=_-".contains(c))
        .any(|word| {
            word.len() > 48
                || word.len() >= 12 && word.ends_with('=')
                || word.len() >= 24
                    && (word.bytes().any(|c| c.is_ascii_digit())
                        || word.ends_with('=')
                        || word.bytes().any(|c| c.is_ascii_uppercase()))
        })
}

fn doubtful(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let markers = "bearer password passwd token secret api_key api-key apikey authorization credential cookie sk- ghp_ github_pat_ akia xoxb- access_key access-key pwd ${ $( -----begin";
    text.chars()
        .any(|c| visible_text::hides(c) || c.is_whitespace() && !c.is_ascii())
        || encoded(text)
        || markers
            .split_ascii_whitespace()
            .chain(["basic ", "api key", "private key", "access key"])
            .any(|word| lower.contains(word))
        || lower
            .split_whitespace()
            .any(|word| word.contains("://") && word.contains(['@', '?', '#', '%']))
}

fn inspect(path: &str, text: &str) -> Result<(), String> {
    for (i, line) in text.lines().enumerate() {
        let start = line.trim_start().to_ascii_lowercase();
        if doubtful(line)
            || line.contains('@')
            || start.starts_with("paths:")
            || start.starts_with("hooks:")
            || start.starts_with("!`")
        {
            return Err(format!(
                "{path}, line {} has doubtful text or unsupported rules",
                i + 1
            ));
        }
    }
    Ok(())
}

#[derive(Default, PartialEq)]
struct Scan {
    items: Vec<(String, Change)>,
    omitted: String,
    digests: Vec<String>,
    remaining: usize,
    bytes: usize,
}

impl Scan {
    fn omit(&mut self, location: &str, reason: &str) {
        let _ = writeln!(self.omitted, "Left out {location} — {reason}.");
    }

    fn record(&mut self, location: String, result: Result<Change, String>) {
        match result {
            Ok(change) if check_change(&change).is_ok() => self.items.push((location, change)),
            Ok(_) => self.omit(&location, "invalid or over configuration limits"),
            Err(reason) => self.omit(&location, &reason),
        }
    }

    fn instructions(&mut self, dir: &Folder, root: &str, files: &[&str]) {
        for &name in files {
            let location = format!("{root}/{name}");
            match dir.read(name, self, MAX_TEXT) {
                Ok(Some(text)) if !text.trim().is_empty() => {
                    self.record(
                        location,
                        inspect(name, &text).map(|()| Change::Instruction {
                            name: files.last().expect("instruction name").to_string(),
                            text: Some(text),
                        }),
                    );
                }
                Ok(_) => continue,
                Err(reason) => self.omit(&location, reason),
            }
            break;
        }
    }

    fn skills(&mut self, dir: &Folder, root: &str) -> Result<(), &'static str> {
        let Some(skills) = dir.folder("skills")? else {
            return Ok(());
        };
        let names = skills.names(self)?;
        if names.len() > MAX_ENTRIES {
            return Err("too many Skill folders");
        }
        for (i, name) in names.into_iter().enumerate() {
            if check_name(&name).is_err() || files::excluded(&name) {
                self.omit(
                    &format!("{root}/skills, entry {}", i + 1),
                    "excluded or questionable name",
                );
                continue;
            }
            let location = format!("{root}/skills/{name}");
            let result = (|| {
                let folder = skills.folder(&name)?.ok_or("missing folder")?;
                let mut files = BTreeMap::new();
                folder.skill(self, "", &mut files)?;
                Ok(Change::Skill {
                    name,
                    files: Some(files),
                })
            })();
            self.record(location, result);
        }
        Ok(())
    }

    fn config(&mut self, dir: &Folder, name: &str, source: &str) {
        let result = dir
            .read(name, self, MAX_TOTAL / 4)
            .and_then(|text| match text {
                Some(text) => self.servers(source, &text),
                None => Ok(()),
            });
        if let Err(reason) = result {
            self.omit(source, reason);
        }
    }

    fn read(path: &Path, choice: &str) -> Result<Self, String> {
        let home = Folder::home(path)?;
        let mut scan = Self {
            remaining: 4096,
            bytes: MAX_TOTAL,
            ..Self::default()
        };
        for (provider, root, files) in [
            ("claude", ".claude", &["CLAUDE.md"][..]),
            ("codex", ".codex", &["AGENTS.override.md", "AGENTS.md"][..]),
        ] {
            if choice != "both" && choice != provider {
                continue;
            }
            if provider == "claude" {
                scan.config(&home, ".claude.json", "~/.claude.json");
            }
            let location = format!("~/{root}");
            match home.folder(root) {
                Ok(Some(folder)) => {
                    scan.instructions(&folder, &location, files);
                    if let Err(reason) = scan.skills(&folder, &location) {
                        scan.omit(&format!("{location}/skills"), reason);
                    }
                    if provider == "codex" {
                        scan.config(&folder, "config.toml", "~/.codex/config.toml");
                    }
                }
                Ok(None) => (),
                Err(reason) => scan.omit(&location, reason),
            }
        }
        Ok(scan)
    }

    fn offers(&self, base: &Current, out: &mut String) -> Vec<Change> {
        let mut counts = BTreeMap::new();
        let id = |change: &Change| {
            let block = change.block();
            (block.kind, block.name.to_ascii_lowercase())
        };
        for (_, change) in &self.items {
            *counts.entry(id(change)).or_insert(0) += 1;
        }
        let mut offers = Vec::new();
        for (source, change) in &self.items {
            let block = change.block();
            let name = &block.name;
            let old = &base.blocks;
            let names = match block.kind {
                BlockKind::Instruction => old.instructions.keys().collect::<Vec<_>>(),
                BlockKind::Skill => old.skills.keys().collect(),
                BlockKind::McpServer => old.mcp_servers.keys().collect(),
            };
            let conflict = counts[&id(change)] > 1
                || names
                    .iter()
                    .any(|&n| n != name && n.eq_ignore_ascii_case(name));
            let loses_files = match change {
                Change::Skill {
                    files: Some(files), ..
                } => old
                    .skills
                    .get(name)
                    .is_some_and(|prior| prior.keys().any(|p| !files.contains_key(p))),
                _ => false,
            };
            if conflict || loses_files {
                let _ = writeln!(
                    out,
                    "Left out {source} — ambiguous name or missing existing files."
                );
            } else if !change.stands_in(old) {
                let status = if old.holds(&block) { "changed" } else { "new" };
                offers.push(change.clone());
                let _ = writeln!(
                    out,
                    "{}. {status} {source} -> {:?} {name}",
                    offers.len(),
                    block.kind
                );
            }
        }
        offers
    }
}

pub fn review_import(
    home: &Path,
    base: &Current,
    mut ask: impl FnMut(&str) -> Result<String, String>,
) -> Result<Option<Submission>, String> {
    let choice = ask("Import from claude, codex or both (Enter cancels)? ")?;
    if !matches!(choice.as_str(), "claude" | "codex" | "both") {
        return Ok(None);
    }
    let scan = Scan::read(home, &choice)?;
    let mut out = String::from(
        "Hooks, rules, commands, agents, profiles, model settings and other unsupported settings are excluded. Correct omitted items at their source or enter them manually.\n",
    );
    out.push_str(&scan.omitted);
    let offers = scan.offers(base, &mut out);
    if offers.is_empty() {
        ask(&format!("{out}No changes to propose. Press Enter. "))?;
        return Ok(None);
    }
    out.push_str("Numbers to review, separated by spaces (Enter cancels)? ");
    let selection = ask(&out)?;
    let mut indexes = BTreeSet::new();
    let mut changes = Vec::new();
    let mut wanted = base.blocks.clone();
    for token in selection.split_whitespace() {
        let index = token
            .parse::<usize>()
            .ok()
            .and_then(|i| i.checked_sub(1))
            .ok_or("Invalid selection.")?;
        let change = offers.get(index).ok_or("Invalid selection.")?;
        if indexes.insert(index) {
            apply(&mut wanted, change.clone());
            changes.push(change.clone());
        }
    }
    if changes.is_empty() {
        return Ok(None);
    }
    if changes.len() > MAX_ENTRIES || check_size(&wanted).is_err() {
        return Err("Selection exceeds configuration limits or names clash.".into());
    }
    let lost = values::deletes(base, &wanted);
    out = String::from(
        "Check every line for passwords, including ordinary words. Instructions apply to all harnesses. New Skills and servers join no Capability set.\n",
    );
    for change in &changes {
        let name = change.block().name;
        match change {
            Change::Instruction {
                text: Some(text), ..
            } => {
                let _ = writeln!(out, "Instruction {name}\n{text}");
            }
            Change::Skill {
                files: Some(files), ..
            } => {
                for (path, text) in files {
                    let status = match base.blocks.skills.get(&name).and_then(|old| old.get(path)) {
                        None => "new",
                        Some(before) if before == text => "unchanged",
                        Some(_) => "changed",
                    };
                    let _ = writeln!(out, "Skill {name} — {status} {path}\n{text}");
                }
            }
            Change::McpServer {
                server: Some(server),
                ..
            } => {
                let _ = writeln!(out, "MCP server {name}\n{}", super::json(server));
                let (verb, keys, kind) = match server {
                    McpServer::Command { env, .. } => ("set-env", env, super::ValueKind::Env),
                    McpServer::Url { headers, .. } => {
                        ("set-header", headers, super::ValueKind::Header)
                    }
                };
                let has = |map: &BTreeMap<String, super::ValueKeys>, key: &str| {
                    map.get(&name).is_some_and(|k| match kind {
                        super::ValueKind::Env => k.env.contains(key),
                        super::ValueKind::Header => k.headers.contains(key),
                    })
                };
                for key in keys {
                    if !has(&base.values, key) || has(&lost, key) {
                        let _ = writeln!(
                            out,
                            "Unset after approval — meta config mcp {verb} {name} {key}"
                        );
                    }
                }
            }
            _ => unreachable!(),
        }
    }
    for (name, keys) in &lost {
        let _ = writeln!(
            out,
            "Approval will lose stored values for {name} — {}",
            super::json(keys)
        );
    }
    let confirm = if lost.is_empty() {
        "propose"
    } else {
        "replace"
    };
    let _ = write!(
        out,
        "Type {confirm} to create one proposal (Enter cancels). "
    );
    if ask(&out)? != confirm {
        return Ok(None);
    }
    if scan != Scan::read(home, &choice)? {
        return Err("Source files changed. Run the import again.".into());
    }
    Ok(Some(Submission {
        reviewed_revision: Some(base.revision),
        changes,
        sources: BTreeMap::new(),
    }))
}
