use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::Blocks;
use super::by_products::remove_by_products;
use super::homes::{
    CODEX_LOGIN, Homes, failed, is_link, link, link_folder, provider_instances, real_folder,
    remove, remove_link, write,
};
use crate::database::{self, Database};
use crate::store::{self, Store};
use crate::util::lock;
use crate::{ShownName, visible_name};

pub(crate) const SCHEMA: &str = "
CREATE TABLE instance_home (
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

const UNCLEARED: &str = "is not cleared yet, so Meta-Harness tries again.";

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
    login: String,
    told: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct UnusedHome {
    pub folder: ShownName,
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

    fn threads(self) -> &'static [&'static str] {
        match self {
            Self::Claude => &CLAUDE_THREADS,
            Self::Codex => &CODEX_THREADS,
        }
    }

    fn of_folder(folder: &Path) -> Option<Self> {
        let name = folder.file_name()?.to_string_lossy();
        [Self::Claude, Self::Codex].into_iter().find(|harness| {
            let rest = name.strip_prefix(harness.name());
            rest.is_some_and(|rest| rest.starts_with('-'))
        })
    }

    fn home_variable(self) -> &'static str {
        match self {
            Self::Claude => "CLAUDE_CONFIG_DIR",
            Self::Codex => "CODEX_HOME",
        }
    }

    fn added(instance: &str, entry: &Value) -> Option<Self> {
        let driver = entry["driver"].as_str()?;
        Self::of(driver).filter(|_| driver != instance)
    }
}

impl Person {
    pub fn of_this_process() -> Result<Self, String> {
        Self::new(
            std::env::home_dir(),
            std::env::var_os("CODEX_HOME").map(PathBuf::from),
            std::env::var("CLAUDE_CONFIG_DIR").ok(),
        )
    }

    pub fn new(
        folder: Option<PathBuf>,
        codex: Option<PathBuf>,
        claude: Option<String>,
    ) -> Result<Self, String> {
        let codex = codex
            .filter(|codex| !codex.as_os_str().is_empty())
            .or_else(|| folder.as_ref().map(|folder| folder.join(".codex")))
            .ok_or("The home folder is unknown.")?;
        Ok(Self {
            folder: folder.unwrap_or_default(),
            codex: std::path::absolute(&codex).unwrap_or(codex),
            claude: claude.map(|claude| match std::path::absolute(&claude) {
                Ok(found) if Path::new(&claude).is_relative() => text(&found),
                _ => claude,
            }),
        })
    }

    fn own(&self, harness: Harness) -> (PathBuf, String) {
        match (harness, self.claude.as_deref().unwrap_or_default()) {
            (Harness::Codex, _) => (self.codex.clone(), text(&self.codex)),
            (Harness::Claude, "") => (self.folder.join(".claude"), String::new()),
            (Harness::Claude, claude) => (claude.into(), claude.to_owned()),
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

    fn as_written(&self, folder: &str) -> String {
        if Path::new(folder).is_absolute() {
            return folder.to_owned();
        }
        text(&self.path(folder))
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
        Some(home.login != person.own(home.harness).1)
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
            folder: home.home.to_string_lossy().into_owned().into(),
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
        db.run(
            "UPDATE instance_home SET told = 1 WHERE instance = ?1",
            [instance],
        )?;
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
            (managed, home.login.clone().into())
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
        let mut wanted = lock(&self.added).clone();
        wanted.retain(|known| known.instance != instance);
        let home = self.home_of(person, instance, harness, entry, &wanted)?;
        wanted.push(home.clone());
        let mut placed = self.place(store, person, &wanted)?;
        placed.pop().expect("a result for each home")?;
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
        let (mut wanted, mut unread, mut failures) = (Vec::new(), Vec::new(), Vec::new());
        for (instance, entry) in instances {
            let Some(harness) = Harness::added(instance, entry) else {
                continue;
            };
            match self.home_of(person, instance, harness, entry, &known) {
                Ok(home) => wanted.push(home),
                Err(error) => {
                    failures.push(error);
                    unread.extend(record(&known, instance, harness).cloned());
                }
            }
        }
        let resolved = wanted.len();
        wanted.append(&mut unread);
        let mut moved = Vec::new();
        match self.place(store, person, &wanted) {
            Ok(placed) => {
                for (at, (home, placed)) in wanted.iter().zip(placed).enumerate() {
                    let entry = &instances[&home.instance];
                    let pointed = self.pointed(home, entry);
                    match placed {
                        Err(error) => failures.push(error),
                        Ok(()) if at < resolved && pointed != *entry => {
                            moved.push((home.instance.clone(), pointed));
                        }
                        Ok(()) => {}
                    }
                }
            }
            Err(error) => failures.push(error),
        }
        let stored = Value::Object(instances.clone());
        match provider_instances(&stored, self, person.claude.as_deref()) {
            Ok(built_in) => {
                for instance in ["codex", "claudeAgent"] {
                    if built_in[instance] != stored[instance] {
                        moved.push((instance.to_owned(), built_in[instance].clone()));
                    }
                }
            }
            Err(error) => failures.push(error),
        }
        (moved, failures)
    }

    pub fn tidy(&self, person: &Person, instances: &Map<String, Value>) -> Result<(), String> {
        let (mut own, mut hidden) = (Vec::new(), None);
        let mut named = vec![
            (person.own(Harness::Codex).0, "codex"),
            (person.own(Harness::Claude).0, "claudeAgent"),
        ];
        let mut failures = Vec::new();
        for (instance, entry) in instances {
            if let Some(harness) = Harness::added(instance, entry) {
                let managed = self.folder(instance, harness);
                if entry["config"]["setupMode"] == "managed"
                    && entry["config"]["homePath"] == json!(managed)
                {
                    let shadow = self.shadows.join(instance).join("shadow");
                    failures.extend(unlink_old(&shadow, &managed).err());
                }
                own.push(person.path(&text(&managed)));
            }
            let variables = || entry["environment"].as_array().into_iter().flatten();
            hidden = hidden.or_else(|| {
                let name = variables().find_map(hidden_folder)?;
                Some((instance, name))
            });
            let paths = [
                &entry["config"]["homePath"],
                &entry["config"]["shadowHomePath"],
            ];
            let paths = paths.into_iter().chain(variables().map(|v| &v["value"]));
            let paths = paths.filter_map(filled).map(|path| person.path(path));
            named.extend(paths.map(|path| (path, instance.as_str())));
        }
        real_folder(&self.instances)?;
        let mut left = BTreeMap::new();
        let folders =
            std::fs::read_dir(&self.instances).map_err(|e| unread(&self.instances, &e))?;
        for folder in folders {
            let path = match folder {
                Ok(folder) => folder.path(),
                Err(error) => {
                    failures.push(unread(&self.instances, &error));
                    continue;
                }
            };
            let place = person.path(&text(&path));
            if own.iter().any(|own| own.starts_with(&place)) || !(is_link(&path) || path.is_dir()) {
                continue;
            }
            let real = std::fs::canonicalize(&path)
                .ok()
                .filter(|_| !is_link(&path));
            let user = named.iter().find(|(named, _)| {
                let leads = |real| std::fs::canonicalize(named).is_ok_and(|n| n.starts_with(real));
                named.starts_with(&place) || real.as_ref().is_some_and(leads)
            });
            let why = match (user, hidden) {
                (Some((_, user)), _) => Some(format!(
                    "stays as it is, because the provider {user} uses it."
                )),
                (None, Some((user, name))) => Some(format!(
                    "stays as it is: T3 keeps {name} of the provider {user} secret, so \
                     Meta-Harness cannot tell whether that provider uses this folder."
                )),
                (None, None) => self.clear(&path),
            };
            if let Some(why) = why {
                left.insert(path, why);
            }
        }
        let mut known = lock(&self.left);
        for (home, why) in &left {
            if known.get(home) != Some(why) {
                eprintln!("meta: {} {why}", home.display());
            }
        }
        *known = left;
        if failures.is_empty() {
            return Ok(());
        }
        Err(failures.join(" "))
    }

    pub fn left_by(&self, instance: &str) -> Option<String> {
        let left = lock(&self.left);
        let homes = [Harness::Claude, Harness::Codex].map(|harness| self.folder(instance, harness));
        let told = homes.iter().filter_map(|home| {
            std::fs::symlink_metadata(home).ok()?;
            let why = left.get(home).map_or(UNCLEARED, String::as_str);
            Some(format!("{} {why}", home.display()))
        });
        let told: Vec<String> = told.collect();
        (!told.is_empty()).then(|| told.join(" "))
    }

    fn clear(&self, home: &Path) -> Option<String> {
        if is_link(home) {
            let error = remove_link(home).err()?;
            return Some(format!("{UNCLEARED} {error}"));
        }
        let Some(harness) = Harness::of_folder(home) else {
            return Some("is not from Meta-Harness, so it stays.".to_owned());
        };
        let mut failures = Vec::new();
        let logins: &[&str] = match harness {
            Harness::Claude => &[],
            Harness::Codex => &CODEX_LOGIN,
        };
        for name in harness.threads().iter().chain(logins) {
            let path = home.join(name);
            if is_link(&path) {
                failures.extend(remove_link(&path).err());
            } else if crate::platform::hard_linked(&path) {
                failures.extend(remove(&path).err());
            }
        }
        let settings = home.join("settings.json");
        if std::fs::read_to_string(&settings).is_ok_and(|text| text == CLAUDE_KEEPS_THREADS) {
            failures.extend(remove(&settings).err());
        }
        remove_by_products(harness, home);
        failures.extend(self.unwrite(harness, home).err());
        let held = remove_empty(home).unwrap_or_else(|error| {
            failures.push(unread(home, &error));
            Vec::new()
        });
        let holds = (!held.is_empty()).then(|| {
            format!(
                "still holds {}. Meta-Harness deletes no threads, sign-ins, MCP servers or files \
                 it does not know, so delete them yourself once you no longer need them.",
                held.join(", ")
            )
        });
        let again = (!failures.is_empty()).then(|| format!("{UNCLEARED} {}", failures.join(" ")));
        let why: Vec<String> = holds.into_iter().chain(again).collect();
        (!why.is_empty()).then(|| why.join(" It "))
    }

    fn home_of(
        &self,
        person: &Person,
        instance: &str,
        harness: Harness,
        entry: &Value,
        known: &[InstanceHome],
    ) -> Result<InstanceHome, String> {
        let read = |name| variable_of(instance, entry, name);
        let config = &entry["config"];
        let (home, login) = match filled(&config["homePath"]) {
            Some(home) => (person.path(home), text(&person.path(home))),
            None if harness == Harness::Codex && config["setupMode"] == "managed" => {
                person.own(harness)
            }
            None => match read(harness.home_variable())?.filter(|home| !home.is_empty()) {
                Some(home) => (person.path(home), person.as_written(home)),
                None => person.own(harness),
            },
        };
        let (home, login) = match self.behind(person, instance, harness, &home, known)? {
            Some(account) => account,
            None => (home, login),
        };
        let before = record(known, instance, harness);
        let follows_home = |known: &&InstanceHome| {
            let own = person.own(harness);
            known.login == text(&known.home) || (&known.home, &known.login) == (&own.0, &own.1)
        };
        let placed = before
            .filter(follows_home)
            .map(|known| known.login.as_str());
        let named = match harness {
            Harness::Claude => read(CLAUDE_LOGIN)?.filter(|login| Some(*login) != placed),
            Harness::Codex => filled(&config["shadowHomePath"]),
        };
        let login = match named {
            None => login,
            Some("") => String::new(),
            Some(named) => {
                let folder = person.path(named);
                match self.behind(person, instance, harness, &folder, known)? {
                    Some((_, login)) => login,
                    None => person.as_written(named),
                }
            }
        };
        Ok(InstanceHome {
            instance: instance.to_owned(),
            harness,
            told: before.is_some_and(|known| known.told && known.home == home),
            home,
            login,
        })
    }

    fn behind(
        &self,
        person: &Person,
        instance: &str,
        harness: Harness,
        folder: &Path,
        known: &[InstanceHome],
    ) -> Result<Option<(PathBuf, String)>, String> {
        let place = |managed: &Path| person.path(&text(managed));
        let built_in = match harness {
            Harness::Claude => &self.claude,
            Harness::Codex => &self.codex,
        };
        if folder == place(built_in) {
            return Ok(Some(person.own(harness)));
        }
        if !folder.starts_with(place(&self.instances)) {
            return Ok(None);
        }
        let mut known = known.iter().filter(|known| known.harness == harness);
        known
            .find(|known| folder == place(&self.folder(&known.instance, harness)))
            .map(|known| Some((known.home.clone(), known.login.clone())))
            .ok_or_else(|| {
                format!(
                    "Meta-Harness no longer knows which login the provider {instance} uses. \
                     Remove the provider and add it again."
                )
            })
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
        for name in home.harness.threads() {
            link_folder(&managed.join(name), &home.home.join(name))?;
        }
        if home.harness == Harness::Codex {
            let login = Path::new(&home.login);
            for name in CODEX_LOGIN {
                link(&managed.join(name), &login.join(name))?;
            }
            std::fs::create_dir_all(login).map_err(|e| failed(login, &e))?;
        }
        Ok(())
    }

    fn place(
        &self,
        store: &Store,
        person: &Person,
        wanted: &[InstanceHome],
    ) -> Result<Vec<Result<(), String>>, String> {
        let mut db = store.db();
        let blocks = store::current(&db)?.blocks;
        let mut added = lock(&self.added);
        if *added != wanted {
            let tx = db.transaction().map_err(database::failed)?;
            save(&tx, wanted)?;
            tx.commit().map_err(database::failed)?;
            *added = wanted.to_vec();
        }
        let own = self.write_own(&blocks, &person.codex);
        store.set_reconciled(own.is_ok());
        own?;
        let place = |home| {
            self.write_added(home, &blocks)?;
            self.link_own(home)
        };
        Ok(wanted.iter().map(place).collect())
    }

    pub(super) fn all(&self) -> Vec<(Harness, PathBuf)> {
        let added = lock(&self.added);
        let added = added
            .iter()
            .map(|home| (home.harness, self.folder(&home.instance, home.harness)));
        let own = [
            (Harness::Claude, self.claude.clone()),
            (Harness::Codex, self.codex.clone()),
        ];
        own.into_iter().chain(added).collect()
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
            Harness::Claude => point_claude_login(&mut entry, &home.login),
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

fn variable_of<'a>(
    instance: &str,
    entry: &'a Value,
    name: &str,
) -> Result<Option<&'a str>, String> {
    let mut variables = entry["environment"].as_array().into_iter().flatten();
    let Some(variable) = variables.find(|variable| variable["name"] == name) else {
        return Ok(None);
    };
    match variable["value"].as_str() {
        Some(value) if variable["valueRedacted"] != true => Ok(Some(value.trim())),
        _ => Err(format!(
            "T3 keeps {name} of the provider {instance} secret, so Meta-Harness cannot tell which \
             account it uses and leaves it as it is, without your instructions and skills. Remove \
             the provider and add it again with that folder as its home, or save the variable in \
             T3 without hiding its value."
        )),
    }
}

fn record<'a>(
    known: &'a [InstanceHome],
    instance: &str,
    harness: Harness,
) -> Option<&'a InstanceHome> {
    let mut known = known.iter();
    known.find(|known| known.instance == instance && known.harness == harness)
}

fn unlink_old(shadow: &Path, managed: &Path) -> Result<(), String> {
    let Ok(entries) = std::fs::read_dir(shadow) else {
        return Ok(());
    };
    for entry in entries.flatten() {
        let elsewhere = std::fs::read_link(entry.path())
            .is_ok_and(|target| target.parent().is_some_and(|parent| parent != managed));
        let replaced = std::fs::symlink_metadata(managed.join(entry.file_name())).is_ok();
        if elsewhere && !replaced {
            remove_link(&entry.path())?;
        }
    }
    Ok(())
}

fn hidden_folder(variable: &Value) -> Option<&str> {
    let name = variable["name"].as_str()?;
    let hidden = variable["valueRedacted"] == true || !variable["value"].is_string();
    let upper = name.to_ascii_uppercase();
    let folder = ["HOME", "DIR", "PATH", "FOLDER"]
        .iter()
        .any(|word| upper.contains(word));
    (hidden && folder).then_some(name)
}

fn remove_empty(home: &Path) -> std::io::Result<Vec<String>> {
    let entries = |folder: &Path| match std::fs::read_dir(folder) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        entries => entries?.collect::<std::io::Result<Vec<_>>>(),
    };
    for entry in entries(home)? {
        if entry.file_type()?.is_dir() {
            let _ = std::fs::remove_dir(entry.path());
        }
    }
    let _ = std::fs::remove_dir(home);
    let mut names: Vec<String> = entries(home)?
        .iter()
        .map(|entry| visible_name(&entry.file_name().to_string_lossy()))
        .collect();
    names.sort();
    Ok(names)
}

fn unread(folder: &Path, error: &std::io::Error) -> String {
    format!("Could not read {}: {error}", folder.display())
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn load(db: &Connection) -> Result<Vec<InstanceHome>, String> {
    let sql = "SELECT instance, harness, home, login, told FROM instance_home ORDER BY rowid";
    db.all(sql, [], |row| {
        let harness: String = row.get(1)?;
        Ok(InstanceHome {
            instance: row.get(0)?,
            harness: match harness.as_str() {
                "claude" => Harness::Claude,
                _ => Harness::Codex,
            },
            home: row.get::<_, String>(2)?.into(),
            login: row.get(3)?,
            told: row.get(4)?,
        })
    })
}

fn save(db: &Connection, homes: &[InstanceHome]) -> Result<(), String> {
    db.run("DELETE FROM instance_home", [])?;
    for home in homes {
        db.run(
            "INSERT INTO instance_home (instance, harness, home, login, told)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                home.instance,
                home.harness.name(),
                text(&home.home),
                home.login,
                home.told
            ],
        )?;
    }
    Ok(())
}
