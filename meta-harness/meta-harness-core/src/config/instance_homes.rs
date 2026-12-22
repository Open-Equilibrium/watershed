use std::path::{Component, Path, PathBuf};

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::Blocks;
use super::homes::{CODEX_LOGIN, Homes, failed, link, link_folder, real_folder, write};
use crate::store::{self, Store};
use crate::util::lock;

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS instance_home (
    instance TEXT PRIMARY KEY, harness TEXT NOT NULL, home TEXT NOT NULL, login TEXT NOT NULL,
    told INTEGER NOT NULL);
";

const CLAUDE_LOGIN: &str = "CLAUDE_SECURESTORAGE_CONFIG_DIR";

const CODEX_THREADS: [&str; 3] = ["sessions", "archived_sessions", "thread-writer-locks"];

const CLAUDE_THREADS: [&str; 5] = ["projects", "tasks", "todos", "plans", "file-history"];

const CODEX_UNUSED: [&str; 7] = [
    "AGENTS.md",
    "AGENTS.override.md",
    "config.toml",
    "hooks.json",
    "prompts",
    "rules",
    "skills",
];

const CLAUDE_UNUSED: [&str; 7] = [
    "CLAUDE.md",
    "settings.json",
    "agents",
    "commands",
    "output-styles",
    "rules",
    "skills",
];

const CLAUDE_KEEPS_THREADS: &str = "{\"cleanupPeriodDays\": 36500}\n";

#[derive(Debug, Default)]
pub(crate) struct Person {
    pub folder: PathBuf,
    pub codex: PathBuf,
    pub claude: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Harness {
    Claude,
    Codex,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct InstanceHome {
    instance: String,
    harness: Harness,
    home: PathBuf,
    login: PathBuf,
    told: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct UnusedHome {
    pub folder: String,
    pub holds: Vec<String>,
}

impl Harness {
    fn of(driver: &str) -> Option<Self> {
        match driver {
            "claudeAgent" => Some(Self::Claude),
            "codex" => Some(Self::Codex),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
        }
    }

    pub(super) fn instructions(self) -> &'static str {
        match self {
            Self::Claude => "CLAUDE.md",
            Self::Codex => "AGENTS.md",
        }
    }

    fn added(instance: &str, entry: &Value) -> Option<Self> {
        let driver = entry["driver"].as_str()?;
        Self::of(driver).filter(|_| driver != instance)
    }
}

impl Person {
    pub fn of_this_process() -> Result<Self, String> {
        let folder = std::env::home_dir();
        let codex = std::env::var_os("CODEX_HOME")
            .map(PathBuf::from)
            .or_else(|| folder.as_ref().map(|folder| folder.join(".codex")))
            .ok_or("The home folder is unknown.")?;
        Ok(Self {
            folder: folder.unwrap_or_default(),
            codex,
            claude: std::env::var("CLAUDE_CONFIG_DIR").ok(),
        })
    }

    fn login(&self, harness: Harness) -> PathBuf {
        match harness {
            Harness::Claude => self.claude.clone().unwrap_or_default().into(),
            Harness::Codex => self.codex.clone(),
        }
    }

    fn path(&self, written: &str) -> PathBuf {
        let inside = written
            .strip_prefix("~/")
            .or_else(|| written.strip_prefix("~\\"));
        let path = match inside {
            Some(rest) => self.folder.join(rest),
            None if written == "~" => self.folder.clone(),
            None => std::path::absolute(written).unwrap_or_else(|_| written.into()),
        };
        let mut plain = PathBuf::new();
        for part in path.components() {
            match part {
                Component::ParentDir => drop(plain.pop()),
                Component::CurDir => {}
                part => plain.push(part),
            }
        }
        plain
    }

    fn home_of(
        &self,
        instance: &str,
        harness: Harness,
        entry: &Value,
        known: Option<&InstanceHome>,
    ) -> InstanceHome {
        let variable = match harness {
            Harness::Claude => "CLAUDE_CONFIG_DIR",
            Harness::Codex => "CODEX_HOME",
        };
        let named = filled(&entry["config"]["homePath"]).or_else(|| variable_of(entry, variable));
        let (home, login) = match named {
            Some(home) => (self.path(home), self.path(home)),
            None => {
                let login = self.login(harness);
                if login.as_os_str().is_empty() {
                    (self.folder.join(".claude"), login)
                } else {
                    (login.clone(), login)
                }
            }
        };
        let own = match harness {
            Harness::Claude => variable_of(entry, CLAUDE_LOGIN)
                .filter(|login| known.is_none_or(|known| known.login != Path::new(login))),
            Harness::Codex => filled(&entry["config"]["shadowHomePath"]),
        };
        InstanceHome {
            instance: instance.to_owned(),
            harness,
            told: known.is_some_and(|known| known.told && known.home == home),
            home,
            login: own.map_or(login, |own| self.path(own)),
        }
    }
}

impl Homes {
    pub fn load(&self, store: &Store) -> Result<(), String> {
        let homes = load(&store.db())?;
        *lock(&self.added) = homes;
        Ok(())
    }

    pub fn own_login(&self, instance: &str, person: &Person) -> Option<bool> {
        let added = lock(&self.added);
        let home = added.iter().find(|home| home.instance == instance)?;
        Some(home.login != person.login(home.harness))
    }

    pub fn unused(&self, instance: &str) -> Option<UnusedHome> {
        let added = lock(&self.added);
        let home = added.iter().find(|home| home.instance == instance)?;
        let names = match home.harness {
            Harness::Claude => CLAUDE_UNUSED,
            Harness::Codex => CODEX_UNUSED,
        };
        let holds: Vec<String> = names
            .into_iter()
            .filter(|name| !home.told && holds_something(&home.home.join(name)))
            .map(str::to_owned)
            .collect();
        (!holds.is_empty()).then(|| UnusedHome {
            folder: home.home.to_string_lossy().into_owned(),
            holds,
        })
    }

    pub fn told(&self, store: &Store, instance: &str) -> Result<(), String> {
        let db = store.db();
        let mut added = lock(&self.added);
        let mut homes = added.iter_mut();
        let home = homes
            .find(|home| home.instance == instance)
            .ok_or_else(|| format!("The provider {instance} has no home of its own."))?;
        db.execute(
            "UPDATE instance_home SET told = 1 WHERE instance = ?1",
            [instance],
        )
        .map_err(store::failed)?;
        home.told = true;
        Ok(())
    }

    pub fn codex_login(&self, instance: &str, person_codex: &Path) -> Option<(PathBuf, PathBuf)> {
        if instance == "codex" {
            return Some((self.codex.clone(), person_codex.to_path_buf()));
        }
        let added = lock(&self.added);
        let home = added.iter().find(|home| home.instance == instance)?;
        (home.harness == Harness::Codex).then(|| {
            let managed = self.folder(instance, home.harness);
            (managed, home.login.clone())
        })
    }

    pub fn misses<'a>(&self, mut listed: impl Iterator<Item = (&'a str, &'a str)>) -> bool {
        let added = lock(&self.added);
        listed.any(|(instance, driver)| {
            driver != instance
                && Harness::of(driver).is_some()
                && !added.iter().any(|home| home.instance == instance)
        })
    }

    pub fn prepare(
        &self,
        store: &Store,
        person: &Person,
        instance: &str,
        entry: &mut Value,
    ) -> Result<(), String> {
        let Some(harness) = Harness::added(instance, entry) else {
            return Ok(());
        };
        let home = person.home_of(instance, harness, entry, None);
        let mut wanted = lock(&self.added).clone();
        wanted.retain(|known| known.instance != instance);
        wanted.push(home.clone());
        self.keep(store, person, &wanted)?;
        self.link_own(&home)?;
        *entry = self.pointed(&home, entry);
        Ok(())
    }

    pub fn settle(
        &self,
        store: &Store,
        person: &Person,
        instances: &Map<String, Value>,
    ) -> (Vec<(String, Value)>, Vec<String>) {
        let known = lock(&self.added).clone();
        let mut lost = Vec::new();
        let mut wanted = Vec::new();
        for (instance, entry) in instances {
            let Some(harness) = Harness::added(instance, entry) else {
                continue;
            };
            let managed = self.folder(instance, harness);
            let same =
                |known: &&InstanceHome| known.instance == *instance && known.harness == harness;
            let known = known.iter().find(same);
            let mut home = person.home_of(instance, harness, entry, known);
            if home.home == person.path(&managed.to_string_lossy()) {
                let Some(known) = known else {
                    lost.push(format!(
                        "Meta-Harness no longer knows which login the provider {instance} uses. \
                         Remove the provider and add it again."
                    ));
                    continue;
                };
                let login = match filled(&entry["config"]["shadowHomePath"]) {
                    Some(login) => person.path(login),
                    None => known.login.clone(),
                };
                home = InstanceHome {
                    login,
                    ..known.clone()
                };
            }
            wanted.push(home);
        }
        let mut failures = lost;
        failures.extend(self.keep(store, person, &wanted).err());
        let added = lock(&self.added).clone();
        let mut moved = Vec::new();
        for home in wanted.into_iter().filter(|home| added.contains(home)) {
            let entry = &instances[&home.instance];
            let pointed = self.pointed(&home, entry);
            match self.link_own(&home) {
                Ok(()) if pointed != *entry => moved.push((home.instance, pointed)),
                Ok(()) => {}
                Err(error) if pointed != *entry => failures.push(error),
                Err(error) => eprintln!("meta: {error}"),
            }
        }
        (moved, failures)
    }

    pub fn sweep(&self, instances: &Map<String, Value>) -> Result<(), String> {
        let used: Vec<PathBuf> = instances
            .iter()
            .filter_map(|(instance, entry)| {
                Some(self.folder(instance, Harness::added(instance, entry)?))
            })
            .collect();
        real_folder(&self.instances)?;
        let folders =
            std::fs::read_dir(&self.instances).map_err(|e| failed(&self.instances, &e))?;
        for folder in folders {
            let path = folder.map_err(|e| failed(&self.instances, &e))?.path();
            if used.contains(&path) {
                continue;
            }
            let plain = std::fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_dir());
            let removed = if plain {
                std::fs::remove_dir_all(&path)
            } else {
                std::fs::remove_file(&path).or_else(|_| std::fs::remove_dir(&path))
            };
            removed.map_err(|e| format!("Could not remove {}: {e}", path.display()))?;
        }
        Ok(())
    }

    pub(super) fn write_added(&self, home: &InstanceHome, blocks: &Blocks) -> Result<(), String> {
        real_folder(&self.instances)?;
        let managed = self.folder(&home.instance, home.harness);
        self.write_blocks(home.harness, &managed, blocks)?;
        let settings = managed.join("settings.json");
        if home.harness == Harness::Claude && !settings.exists() {
            write(&settings, CLAUDE_KEEPS_THREADS)?;
        }
        Ok(())
    }

    fn link_own(&self, home: &InstanceHome) -> Result<(), String> {
        let managed = self.folder(&home.instance, home.harness);
        let threads: &[&str] = match home.harness {
            Harness::Claude => &CLAUDE_THREADS,
            Harness::Codex => &CODEX_THREADS,
        };
        for name in threads {
            let own = home.home.join(name);
            std::fs::create_dir_all(&own).map_err(|e| failed(&own, &e))?;
            link_folder(&managed.join(name), &own)?;
        }
        if home.harness == Harness::Codex {
            std::fs::create_dir_all(&home.login).map_err(|e| failed(&home.login, &e))?;
            for name in CODEX_LOGIN {
                link(&managed.join(name), &home.login.join(name))?;
            }
        }
        Ok(())
    }

    fn keep(&self, store: &Store, person: &Person, wanted: &[InstanceHome]) -> Result<(), String> {
        let mut db = store.db();
        let tx = db.transaction().map_err(store::failed)?;
        let blocks = store::current(&tx)?.blocks;
        let stale = !store.reconciled();
        let mut added = lock(&self.added);
        if !stale && *added == wanted {
            return Ok(());
        }
        let mut failures = Vec::new();
        if stale && let Err(error) = self.write_own(&blocks, &person.codex) {
            failures.push(error);
        }
        let mut kept = Vec::new();
        for home in wanted {
            if (stale || !added.contains(home))
                && let Err(error) = self.write_added(home, &blocks)
            {
                failures.push(error);
                let before = added.iter().find(|known| known.instance == home.instance);
                kept.extend(before.cloned());
                continue;
            }
            kept.push(home.clone());
        }
        save(&tx, &kept)?;
        tx.commit().map_err(store::failed)?;
        *added = kept;
        if failures.is_empty() {
            store.set_reconciled(true);
            return Ok(());
        }
        Err(failures.join(" "))
    }

    fn folder(&self, instance: &str, harness: Harness) -> PathBuf {
        let mut name = format!("{}-", harness.name());
        for letter in instance.chars() {
            if letter.is_ascii_uppercase() {
                name.push('+');
            }
            name.push(letter.to_ascii_lowercase());
        }
        self.instances.join(name)
    }

    fn pointed(&self, home: &InstanceHome, entry: &Value) -> Value {
        let mut entry = entry.clone();
        if !entry["config"].is_object() {
            entry["config"] = json!({});
        }
        entry["config"]["homePath"] = json!(self.folder(&home.instance, home.harness));
        match home.harness {
            Harness::Claude => point_claude_login(&mut entry, &home.login.to_string_lossy()),
            Harness::Codex => {
                let config = entry["config"].as_object_mut().expect("a config object");
                if config.get("shadowHomePath").is_some_and(|path| path != "") {
                    config.remove("shadowHomePath");
                }
            }
        }
        entry
    }
}

pub(super) fn point_claude_login(entry: &mut Value, login: &str) {
    let mut environment = entry["environment"].as_array().cloned().unwrap_or_default();
    let wanted = json!({"name": CLAUDE_LOGIN, "value": login, "sensitive": false});
    if !environment.contains(&wanted) {
        environment.retain(|variable| variable["name"] != CLAUDE_LOGIN);
        environment.push(wanted);
    }
    entry["environment"] = Value::Array(environment);
}

fn holds_something(path: &Path) -> bool {
    match std::fs::read_dir(path) {
        Ok(entries) => entries
            .flatten()
            .any(|entry| !entry.file_name().to_string_lossy().starts_with('.')),
        Err(_) => std::fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.len() > 0),
    }
}

fn filled(value: &Value) -> Option<&str> {
    value
        .as_str()
        .map(str::trim)
        .filter(|text| !text.is_empty())
}

fn variable_of<'a>(entry: &'a Value, name: &str) -> Option<&'a str> {
    let mut variables = entry["environment"].as_array().into_iter().flatten();
    filled(&variables.find(|variable| variable["name"] == name)?["value"])
}

fn load(db: &Connection) -> Result<Vec<InstanceHome>, String> {
    let mut statement = db
        .prepare("SELECT instance, harness, home, login, told FROM instance_home ORDER BY rowid")
        .map_err(store::failed)?;
    let rows = statement
        .query_map([], |row| {
            let harness: String = row.get(1)?;
            Ok(InstanceHome {
                instance: row.get(0)?,
                harness: match harness.as_str() {
                    "claude" => Harness::Claude,
                    _ => Harness::Codex,
                },
                home: row.get::<_, String>(2)?.into(),
                login: row.get::<_, String>(3)?.into(),
                told: row.get(4)?,
            })
        })
        .map_err(store::failed)?;
    rows.collect::<Result<_, _>>().map_err(store::failed)
}

fn save(db: &Connection, homes: &[InstanceHome]) -> Result<(), String> {
    db.execute("DELETE FROM instance_home", [])
        .map_err(store::failed)?;
    for home in homes {
        let text = |path: &Path| path.to_string_lossy().into_owned();
        db.execute(
            "INSERT INTO instance_home (instance, harness, home, login, told)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                home.instance,
                home.harness.name(),
                text(&home.home),
                text(&home.login),
                home.told
            ],
        )
        .map_err(store::failed)?;
    }
    Ok(())
}
