use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Blocks, Checker, McpServer, version_order};
use crate::database::Database;
use crate::store::{Store, count, now_ms, sql};

pub(crate) const SCHEMA: &str = "
CREATE TABLE package_version (
    manager TEXT NOT NULL, name TEXT NOT NULL, latest TEXT, released_ms INTEGER,
    checked_ms INTEGER NOT NULL, error TEXT, PRIMARY KEY (manager, name));
CREATE TABLE version_check_off (only INTEGER PRIMARY KEY CHECK (only = 0));
";

const HOUR_MS: u64 = 60 * 60 * 1000;
const DAY_MS: u64 = 24 * HOUR_MS;

const TIMEOUT: Duration = Duration::from_secs(30);

const OUTPUT: u64 = 4 * 1024 * 1024;

const NPM: &[&str] = &[
    "view",
    "--json",
    "--color=false",
    "--workspaces=false",
    "--update-notifier=false",
    "--fetch-retries=0",
    "--logs-max=0",
    "--",
];

const UV: &[&str] = &[
    "pip",
    "compile",
    "--no-deps",
    "--no-build",
    "--no-python-downloads",
    "--no-header",
    "--no-annotate",
    "--color",
    "never",
    "-",
];

const OWN_REGISTRY: &str =
    "Couldn't check: this server sets its own package manager options, maybe another registry.";

const CHECK_OFF: &str = "Couldn't check: this agent host does not look for versions.";

static LOOKUP: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ServerVersion {
    pub package: String,
    pub newer: bool,
    pub current: String,
    pub latest: Option<String>,
    pub released_ms: Option<u64>,
    pub checked_ms: Option<u64>,
    pub error: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct Versions {
    pub check: bool,
    pub servers: BTreeMap<String, ServerVersion>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Manager {
    Npm,
    Uv,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Package {
    manager: Manager,
    name: String,
}

struct Pinned<'a> {
    package: Package,
    version: &'a str,
    at: usize,
}

struct Found {
    latest: Option<String>,
    released_ms: Option<u64>,
    checked_ms: u64,
    error: Option<String>,
}

impl Manager {
    fn program(self) -> &'static str {
        match self {
            Self::Npm => "npm",
            Self::Uv => "uv",
        }
    }

    fn option_prefix(self) -> &'static str {
        match self {
            Self::Npm => "npm_config_",
            Self::Uv => "uv_",
        }
    }

    fn names(self, name: &str) -> bool {
        let plain = match (self, name.strip_prefix('@')) {
            (Self::Npm, Some(scoped)) => match scoped.split_once('/') {
                Some((scope, plain)) if word(scope) => plain,
                _ => return false,
            },
            _ => name,
        };
        name.len() <= 214 && word(plain) && !archive(plain)
    }

    fn fixes(self, version: &str) -> bool {
        let fixed = match self {
            Self::Npm => {
                let (numbers, pre) = version.split_once('-').unwrap_or((version, "0"));
                numbers.split('.').count() == 3
                    && numbers.split('.').all(digits)
                    && word(pre)
                    && pre.bytes().all(|b| b != b'_')
            }
            Self::Uv => version.split('.').enumerate().all(|(at, part)| {
                let pre = part
                    .split_once("rc")
                    .or_else(|| part.split_once(['a', 'b']))
                    .is_some_and(|(number, pre)| digits(number) && digits(pre));
                let suffix = part
                    .strip_prefix("post")
                    .or_else(|| part.strip_prefix("dev"))
                    .is_some_and(digits);
                digits(part) || pre || at > 0 && suffix
            }),
        };
        version.len() <= 64 && fixed && !archive(version)
    }
}

fn digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

fn word(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_alphanumeric())
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

fn archive(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    [".tgz", ".tar", ".tar.gz"]
        .iter()
        .any(|end| text.ends_with(end))
}

fn spec(server: &McpServer) -> Option<(Manager, usize, &str)> {
    let McpServer::Command { command, args, .. } = server else {
        return None;
    };
    let (manager, at) = match command.as_str() {
        "npx" => {
            let yes = |arg: &&String| matches!(arg.as_str(), "-y" | "--yes");
            (Manager::Npm, args.iter().take_while(yes).count())
        }
        "uvx" => (Manager::Uv, 0),
        _ => return None,
    };
    Some((manager, at, args.get(at)?))
}

pub(super) fn package_argument(server: &McpServer) -> Option<usize> {
    let (manager, at, name) = spec(server)?;
    let name = name.strip_suffix("@latest").unwrap_or(name);
    (manager.names(name) || pinned(server).is_some()).then_some(at)
}

fn pinned(server: &McpServer) -> Option<Pinned<'_>> {
    let (manager, at, spec) = spec(server)?;
    let (name, version) = match manager {
        Manager::Npm => spec.rsplit_once('@')?,
        Manager::Uv => spec.split_once("==").or_else(|| spec.split_once('@'))?,
    };
    (manager.names(name) && manager.fixes(version)).then(|| Pinned {
        package: Package {
            manager,
            name: name.to_owned(),
        },
        version,
        at,
    })
}

pub fn fixed_version(server: &McpServer) -> Option<String> {
    pinned(server).map(|pin| pin.version.to_owned())
}

pub(crate) fn only_the_version_moves(from: &McpServer, to: &McpServer) -> bool {
    let without_version = |server: &McpServer| {
        let pin = pinned(server)?;
        let mut rest = server.clone();
        if let McpServer::Command { args, .. } = &mut rest {
            let spec = &mut args[pin.at];
            spec.truncate(spec.len() - pin.version.len());
        }
        Some(rest)
    };
    without_version(from).is_some_and(|rest| without_version(to) == Some(rest))
}

fn sets_own_options(server: &McpServer, manager: Manager) -> bool {
    matches!(server, McpServer::Command { env, .. } if env
        .iter()
        .any(|key| key.to_ascii_lowercase().starts_with(manager.option_prefix())))
}

pub(crate) fn switch(db: &Connection, on: bool) -> Result<(), String> {
    let sql = if on {
        "DELETE FROM version_check_off"
    } else {
        "INSERT OR IGNORE INTO version_check_off (only) VALUES (0)"
    };
    db.run(sql, [])
}

fn is_on(db: &Connection) -> Result<bool, String> {
    db.one(
        "SELECT NOT EXISTS (SELECT 1 FROM version_check_off)",
        [],
        |row| row.get(0),
    )
}

pub(crate) fn report(db: &Connection, blocks: &Blocks) -> Result<Versions, String> {
    let mut servers = BTreeMap::new();
    for (name, server) in &blocks.mcp_servers {
        let Some(pin) = pinned(server) else { continue };
        let mut version = ServerVersion {
            current: pin.version.to_owned(),
            latest: None,
            released_ms: None,
            checked_ms: None,
            error: None,
            package: pin.package.name.clone(),
            newer: false,
        };
        if sets_own_options(server, pin.package.manager) {
            version.error = Some(OWN_REGISTRY.to_owned());
        } else if let Some(found) = find(db, &pin.package)? {
            version.newer = found.latest.as_ref().is_some_and(|latest| {
                version_order::newer(pin.package.manager, latest, pin.version)
            });
            version.latest = found.latest;
            version.released_ms = found.released_ms;
            version.checked_ms = Some(found.checked_ms);
            version.error = found.error;
        }
        servers.insert(name.clone(), version);
    }
    Ok(Versions {
        check: is_on(db)?,
        servers,
    })
}

fn find(db: &Connection, package: &Package) -> Result<Option<Found>, String> {
    db.found(
        "SELECT latest, released_ms, checked_ms, error FROM package_version \
         WHERE manager = ?1 AND name = ?2",
        params![package.manager.program(), package.name],
        |row| {
            Ok(Found {
                latest: row.get(0)?,
                released_ms: row.get::<_, Option<i64>>(1)?.map(count),
                checked_ms: count(row.get(2)?),
                error: row.get(3)?,
            })
        },
    )
}

fn due(db: &Connection, blocks: &Blocks, now: u64) -> Result<Option<Package>, String> {
    if !is_on(db)? {
        return Ok(None);
    }
    for server in blocks.mcp_servers.values() {
        let Some(Pinned { package, .. }) = pinned(server) else {
            continue;
        };
        if sets_own_options(server, package.manager) {
            continue;
        }
        let waits = find(db, &package)?.is_some_and(|found| {
            let wait = if found.error.is_some() {
                HOUR_MS
            } else {
                DAY_MS
            };
            now.abs_diff(found.checked_ms) < wait
        });
        if !waits {
            return Ok(Some(package));
        }
    }
    Ok(None)
}

fn record(
    db: &Connection,
    package: &Package,
    answer: Result<(String, Option<u64>), String>,
    now: u64,
) -> Result<(), String> {
    let (manager, name) = (package.manager.program(), &package.name);
    match answer {
        Ok((latest, released)) => db.run(
            "INSERT OR REPLACE INTO package_version \
             (manager, name, latest, released_ms, checked_ms) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![manager, name, latest, released.map(sql), sql(now)],
        ),
        Err(error) => db.run(
            "INSERT INTO package_version (manager, name, checked_ms, error) \
             VALUES (?1, ?2, ?3, ?4) ON CONFLICT DO UPDATE SET checked_ms = ?3, error = ?4",
            params![manager, name, sql(now), error],
        ),
    }
}

fn forget(db: &Connection, blocks: &Blocks) -> Result<(), String> {
    let kept: Vec<Package> = blocks
        .mcp_servers
        .values()
        .filter_map(|server| pinned(server).map(|pin| pin.package))
        .collect();
    for manager in [Manager::Npm, Manager::Uv] {
        let names: Vec<&str> = kept
            .iter()
            .filter(|package| package.manager == manager)
            .map(|package| package.name.as_str())
            .collect();
        db.run(
            "DELETE FROM package_version \
             WHERE manager = ?1 AND name NOT IN (SELECT value FROM json_each(?2))",
            params![manager.program(), super::json(&names)],
        )?;
    }
    Ok(())
}

pub(crate) struct Registry {
    pub checker: Checker,
    pub folder: PathBuf,
}

impl Registry {
    pub fn of(home: &Path) -> Self {
        Self {
            checker: Checker {
                timeout: TIMEOUT,
                ..Checker::from_env()
            },
            folder: home.join("version-check"),
        }
    }

    pub async fn keep_looking(&self, store: &Store, every: Duration) {
        loop {
            tokio::time::sleep(every).await;
            if let Err(error) = self.look(store).await {
                eprintln!("meta: {error}");
            }
        }
    }

    pub async fn fix(&self, store: &Store, mut server: McpServer) -> Result<McpServer, String> {
        let Some((manager, at, name)) = spec(&server) else {
            return Ok(server);
        };
        if !manager.names(name) {
            return Ok(server);
        }
        let package = Package {
            manager,
            name: name.to_owned(),
        };
        if !is_on(&store.db())? {
            return Err(CHECK_OFF.to_owned());
        }
        if sets_own_options(&server, manager) {
            return Err(OWN_REGISTRY.to_owned());
        }
        let found = self.latest(&package).await.map_err(unchecked)?;
        if let McpServer::Command { args, .. } = &mut server {
            args[at] = format!("{}@{}", package.name, found.0);
        }
        record(&store.db(), &package, Ok(found), now_ms())?;
        Ok(server)
    }

    pub async fn look(&self, store: &Store) -> Result<(), String> {
        let blocks = store.current()?.blocks;
        forget(&store.db(), &blocks)?;
        loop {
            let blocks = store.current()?.blocks;
            let next = due(&store.db(), &blocks, now_ms())?;
            let Some(package) = next else { return Ok(()) };
            let answer = self.latest(&package).await.map_err(unchecked);
            record(&store.db(), &package, answer, now_ms())?;
        }
    }

    async fn latest(&self, package: &Package) -> Result<(String, Option<u64>), String> {
        let _alone = LOOKUP.lock().await;
        if let Err(error) = std::fs::remove_dir_all(&self.folder)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            return Err("the folder of the last check could not be removed.".to_owned());
        }
        crate::store::create_private_dir(&self.folder)?;
        for (file, text) in [("package.json", "{}"), ("uv.toml", "")] {
            crate::store::write_private(&self.folder.join(file), text)?;
        }
        let program = package.manager.program();
        let mut command = self.checker.command(program)?;
        command.current_dir(&self.folder);
        let requirement = match package.manager {
            Manager::Npm => {
                command.args(NPM).args([&package.name, "version", "time"]);
                ""
            }
            Manager::Uv => {
                command.args(UV);
                &package.name
            }
        };
        let what = format!("{program} did not answer");
        let ran = crate::asked(command, &what, requirement, self.checker.timeout, OUTPUT).await?;
        if !ran.success {
            return Err(format!("{program} reported an error."));
        }
        let (version, released) = match package.manager {
            Manager::Npm => from_npm(&ran.stdout),
            Manager::Uv => (from_uv(&ran.stdout, &package.name), None),
        };
        version
            .filter(|version| package.manager.fixes(version))
            .map(|version| (version, released))
            .ok_or_else(|| format!("{program} named no usable version."))
    }
}

fn unchecked(reason: String) -> String {
    format!("Couldn't check: {reason}")
}

fn from_npm(output: &str) -> (Option<String>, Option<u64>) {
    let answer: Value = serde_json::from_str(output).unwrap_or_default();
    let version = answer.as_str().or_else(|| answer["version"].as_str());
    let released = version
        .and_then(|version| answer["time"][version].as_str())
        .and_then(crate::util::rfc3339_millis)
        .and_then(|at| u64::try_from(at).ok());
    (version.map(str::to_owned), released)
}

fn from_uv(output: &str, package: &str) -> Option<String> {
    let plain = |name: &str| {
        let parts: Vec<&str> = name
            .split(['-', '_', '.'])
            .filter(|p| !p.is_empty())
            .collect();
        parts.join("-").to_ascii_lowercase()
    };
    output.lines().find_map(|line| {
        let (name, rest) = line.split_once("==")?;
        let version = rest.split([' ', ';', '\\']).next()?;
        (plain(name) == plain(package)).then(|| version.to_owned())
    })
}
