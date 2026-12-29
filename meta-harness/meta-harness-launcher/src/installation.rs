use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::ErrorKind::{PermissionDenied, ReadOnlyFilesystem};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::copies;
use crate::files::{BUNDLE_INFO, create_folders, entries, is_missing, real_place, write_record};

pub const LAUNCH: &str = "launch";

const VERSIONS: &str = "versions";
pub(crate) const LOCK: &str = ".lock";
pub(crate) const STATE: &str = "state.json";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Installation {
    prefix: PathBuf,
}

pub struct Held {
    pub(crate) installation: Installation,
    pub(crate) lock: Locked,
}

pub struct Locked(pub(crate) File);

impl Drop for Locked {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

impl Locked {
    pub(crate) fn exclusive(file: File) -> Result<Self, TryLockError> {
        file.try_lock()?;
        Ok(Self(file))
    }
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct State {
    pub current: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) update: Option<Update>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<Outcome>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) before: Option<Before>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Before {
    pub(crate) home: PathBuf,
    pub(crate) databases: Vec<PathBuf>,
    pub(crate) copied: Vec<PathBuf>,
    pub(crate) makes: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct Update {
    pub to: String,
    pub home: PathBuf,
    pub databases: Vec<PathBuf>,
    pub phase: Phase,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub copied: Vec<PathBuf>,
    #[serde(default)]
    pub returning: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stuck: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Phase {
    Copying,
    Trying,
    Begun,
    GoingBack,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Outcome {
    pub to: String,
    pub kept: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<String>,
}

impl State {
    pub fn is_updating(&self) -> bool {
        self.update.is_some()
    }

    pub fn version(&self) -> &str {
        version_of(&self.current)
    }

    pub fn stuck(&self) -> Option<&str> {
        self.update.as_ref()?.stuck.as_deref()
    }

    pub fn has_way_back(&self) -> bool {
        self.before.is_some()
    }

    fn check_settled(&self) -> Result<(), String> {
        if self.update.is_none() {
            return Ok(());
        }
        Err(self.stuck().map_or_else(
            || {
                "An update was interrupted, so nothing was changed. Start the login service or run \
                 `meta serve` once to finish it, then try again."
                    .to_owned()
            },
            |stuck| format!("Nothing was changed: an update has not ended. {stuck}"),
        ))
    }

    pub fn way_back(&self, home: &Path) -> Result<(&Before, &str), String> {
        self.check_settled()?;
        let (Some(before), Some(previous)) = (&self.before, &self.previous) else {
            return Err(format!(
                "Nothing was changed: Meta-Harness {} has no update to go back from. An \
                 installation by hand and a return end that way.",
                self.version()
            ));
        };
        if real_place(&before.home) != real_place(home) {
            return Err(format!(
                "Nothing was changed: the last update backed up the data in {}, but this is about \
                 {}. Set META_HARNESS_HOME to the first to go back there.",
                before.home.display(),
                home.display()
            ));
        }
        Ok((before, previous))
    }
}

impl Installation {
    pub fn at(prefix: impl Into<PathBuf>) -> Self {
        Self {
            prefix: prefix.into(),
        }
    }

    pub fn of_launcher(program: &Path) -> Result<Self, String> {
        program
            .parent()
            .and_then(Path::parent)
            .filter(|prefix| prefix.join(VERSIONS).is_dir())
            .map(Self::at)
            .ok_or_else(|| not_installed(program))
    }

    pub fn of_version(program: &Path) -> Result<Self, String> {
        program
            .ancestors()
            .nth(3)
            .filter(|versions| versions.ends_with(VERSIONS))
            .and_then(Path::parent)
            .map(Self::at)
            .ok_or_else(|| not_installed(program))
    }

    pub fn prefix(&self) -> &Path {
        &self.prefix
    }

    pub fn versions(&self) -> PathBuf {
        self.prefix.join(VERSIONS)
    }

    pub fn launcher(&self) -> PathBuf {
        self.beside_launcher("meta")
    }

    pub fn beside_launcher(&self, name: &str) -> PathBuf {
        program_in(&self.prefix, name)
    }

    pub fn program(&self, folder: &str, name: &str) -> Result<PathBuf, String> {
        let versions = self.versions();
        entries(&versions)
            .ok()
            .filter(|_| crate::versions::is_folder_name(folder))
            .filter(|entries| entries.iter().any(|entry| entry.file_name() == folder))
            .map(|_| program_in(&versions.join(folder), name))
            .filter(|program| program.is_file())
            .ok_or_else(|| format!("Meta-Harness {} is not installed.", version_of(folder)))
    }

    pub fn hold(&self) -> Result<Held, String> {
        let path = self.versions().join(LOCK);
        let failed = |e: std::io::Error| match e.kind() {
            PermissionDenied | ReadOnlyFilesystem => format!(
                "Nothing was changed: you cannot write to {}, so whoever manages this \
                 installation, such as your organization, updates it.",
                self.prefix.display()
            ),
            _ => format!("Could not lock {}: {e}", path.display()),
        };
        create_folders(&self.versions()).map_err(failed)?;
        let mut options = OpenOptions::new();
        options.create(true).truncate(false).write(true);
        #[cfg(windows)]
        std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, 3);
        let lock = options.open(&path).map_err(failed)?;
        match Locked::exclusive(lock) {
            Ok(lock) if is_at(&lock.0, &path) => Ok(Held {
                installation: self.clone(),
                lock,
            }),
            Ok(_) | Err(TryLockError::WouldBlock) => Err(format!(
                "Another installation or update runs in {}.",
                self.prefix.display()
            )),
            Err(TryLockError::Error(error)) => Err(failed(error)),
        }
    }

    pub fn state(&self) -> Result<Option<State>, String> {
        Ok(self.state_file()?.map(|(state, _)| state))
    }

    fn state_file(&self) -> Result<Option<(State, Vec<u8>)>, String> {
        let path = self.versions().join(STATE);
        let text = match fs::read(&path) {
            Ok(text) => text,
            Err(e) if is_missing(&e) => return Ok(None),
            Err(e) => return Err(format!("Could not read {}: {e}", path.display())),
        };
        serde_json::from_slice(&text)
            .map(|state| Some((state, text)))
            .map_err(|e| format!("{} is damaged: {e}", path.display()))
    }

    pub(crate) fn settled(&self) -> Result<State, String> {
        Ok(self.settled_file()?.0)
    }

    pub(crate) fn removable(&self) -> Result<State, String> {
        if let Some(state) = self.state()?
            && let Some(update) = &state.update
            && update.stuck.is_some()
            && self.reserved(&update.home)?.is_none()
        {
            return Ok(state);
        }
        self.settled()
    }

    pub(crate) fn settled_file(&self) -> Result<(State, Option<Vec<u8>>), String> {
        let (state, bytes) = self.state_file()?.unzip();
        let state = state.unwrap_or_default();
        state.check_settled()?;
        Ok((state, bytes))
    }

    pub fn check_trial(
        &self,
        program: &Path,
        home: &Path,
        databases: &[&Path],
        makes: &[&str],
    ) -> Result<(), String> {
        let refused = "A database change needs a backup and trial by the running launcher.";
        let lock = File::open(self.versions().join(LOCK)).map_err(|_| refused)?;
        if !matches!(Locked::exclusive(lock), Err(TryLockError::WouldBlock)) {
            return Err(refused.to_owned());
        }
        let update = self
            .state()?
            .and_then(|state| state.update)
            .ok_or(refused)?;
        if update.phase != Phase::Trying
            || update.home != home
            || !databases.contains(&home)
            || update.databases.len() != databases.len()
            || !update
                .databases
                .iter()
                .all(|folder| databases.contains(&&**folder))
            || self.program(&update.to, "meta")? != program
        {
            return Err(refused.to_owned());
        }
        self.reserve(home, makes)
    }

    pub fn may_serve(&self, program: &Path) -> Result<(), String> {
        let current = self.settled()?.current;
        let folder = program.ancestors().nth(2).and_then(Path::file_name);
        if folder != Some(current.as_ref()) {
            return Err(format!(
                "Meta-Harness {} is the installed version. Run {} serve.",
                version_of(&current),
                self.launcher().display()
            ));
        }
        Ok(())
    }

    pub fn go_back_at_the_next_start(&self, home: &Path) -> Result<(), String> {
        let _alone = crate::home::hold(home)?.ok_or_else(|| {
            format!(
                "Nothing was changed: a Meta-Harness service runs on {}, but it does not answer. \
                 Try again in a minute, or stop it first.",
                home.display()
            )
        })?;
        self.hold()?.begin_back(home).map(drop)
    }

    pub(crate) fn running(&self, folder: &str) -> Result<Locked, String> {
        let info = self.versions().join(folder).join(BUNDLE_INFO);
        let failed = |e: String| format!("Could not hold {}: {e}", info.display());
        let lock = File::open(&info).map_err(|e| failed(e.to_string()))?;
        lock.lock_shared().map_err(|e| failed(e.to_string()))?;
        Ok(Locked(lock))
    }
}

impl Held {
    pub(crate) fn begin_back(&self, home: &Path) -> Result<State, String> {
        let mut state = self.installation.settled()?;
        let (before, previous) = state.way_back(home)?;
        let (before, previous) = (before.clone(), previous.to_owned());
        self.check_version(&previous)?;
        copies::check_owner(&before.databases, self.installation.prefix())
            .and_then(|()| copies::check_whole(&before.copied, 0))
            .map_err(|reason| format!("Nothing was changed: {reason}"))?;
        crate::home::check_home(&before.home)?;
        let makes: Vec<&str> = before.makes.iter().map(String::as_str).collect();
        self.installation.reserve(&before.home, &makes)?;
        state.update = Some(Update {
            to: std::mem::replace(&mut state.current, previous),
            home: before.home,
            databases: before.databases,
            phase: Phase::GoingBack,
            copied: before.copied,
            returning: 0,
            failed: Some("A person went back.".to_owned()),
            stuck: None,
        });
        (state.previous, state.before, state.last) = (None, None, None);
        self.record(&state)?;
        Ok(state)
    }

    pub(crate) fn record(&self, state: &State) -> Result<(), String> {
        let path = self.installation.versions().join(STATE);
        let failed = |e: String| format!("Could not write {}: {e}", path.display());
        let text = serde_json::to_vec(state).map_err(|e| failed(e.to_string()))?;
        write_record(&path, &text).map_err(|e| failed(e.to_string()))
    }
}

pub(crate) fn program_in(folder: &Path, name: &str) -> PathBuf {
    folder
        .join("bin")
        .join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
}

pub fn version_of(folder: &str) -> &str {
    folder
        .split_once('_')
        .map_or(folder, |(version, _)| version)
}

fn not_installed(program: &Path) -> String {
    format!("{} is not an installed Meta-Harness.", program.display())
}

#[cfg(unix)]
fn is_at(lock: &File, path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let place = |there: fs::Metadata| (there.dev(), there.ino());
    match (lock.metadata(), fs::metadata(path)) {
        (Ok(held), Ok(there)) => place(held) == place(there),
        _ => false,
    }
}

#[cfg(not(unix))]
fn is_at(_lock: &File, _path: &Path) -> bool {
    true
}
