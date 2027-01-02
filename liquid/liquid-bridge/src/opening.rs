use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use liquid_app_runtime::Confinement;
use liquid_core::{AppRuntime, Document, Error, MemoryStore, PersonId, Unopened, Workspace};
use liquid_storage::Sqlite;
use plain_files::Link;

use crate::api::replica::{BridgeCleanup, BridgeUnopened, BridgeUnopenedWhy, LiquidWorkspace};
use crate::keys::{
    DATABASE_FILE, DELETING_FILE, KEY_NAME_FILE, KEY_STORE, Keys, end_creation, forget_key,
    held_key, random_hex, read_key_name, read_name, replica_key, write_whole,
};
use crate::life::Life;
use crate::message::message;
use crate::pieces::Pieces;
use crate::replica_store::Replica;
use crate::state::Inner;

#[path = "opening_trash.rs"]
mod trash;
#[path = "opening_web.rs"]
mod web;

const LOCK_PATIENCE: Duration = Duration::from_millis(500);
const CHOSEN: &str = ".chosen-";
const LOCK_FILE: &str = "replica.lock";

pub(crate) struct SessionLock(File, PathBuf);

impl SessionLock {
    pub(crate) fn take(path: &Path) -> Result<Option<Self>, String> {
        let lock = open_lock(path)?;
        let since = Instant::now();
        loop {
            match lock.try_lock() {
                Ok(()) => return Ok(Some(Self(lock, path.to_owned()))),
                Err(TryLockError::WouldBlock) if since.elapsed() < LOCK_PATIENCE => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(TryLockError::WouldBlock) => return Ok(None),
                Err(TryLockError::Error(error)) => return Err(error.to_string()),
            }
        }
    }
}

impl Drop for SessionLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

fn open_lock(path: &Path) -> Result<File, String> {
    let mut options = File::options();
    options.read(true).write(true).create(true).truncate(false);
    plain_files::open(&mut options, path, Link::Refuse)
        .map_err(|error| format!("the lock {}: {error}", path.display()))?
        .ok_or_else(|| format!("the lock {} is no plain file", path.display()))
}

pub(crate) fn require_database(dir: &Path) -> Result<(), BridgeUnopened> {
    let path = dir.join(DATABASE_FILE);
    if !has_data(&path) && !is_half_deleted(dir)? {
        return Err(BridgeUnopened {
            why: BridgeUnopenedWhy::Missing,
            text: path.display().to_string(),
            untouched: false,
        });
    }
    Ok(())
}

pub(crate) fn local_id(dir: &Path) -> Result<String, String> {
    let name = match read_key_name(dir)? {
        Some(name) => name,
        None => read_name(&dir.join(DELETING_FILE))?.ok_or("Missing Workspace key name")?,
    };
    let folder = std::fs::metadata(dir).map_err(|error| error.to_string())?;
    #[cfg(unix)]
    let identity = std::os::unix::fs::MetadataExt::ino(&folder);
    #[cfg(not(unix))]
    let identity = folder
        .created()
        .and_then(|at| {
            at.duration_since(std::time::UNIX_EPOCH)
                .map_err(std::io::Error::other)
        })
        .map_err(|error| error.to_string())?
        .as_nanos();
    Ok(format!("{name}-{identity}"))
}

fn has_data(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|metadata| metadata.is_file() && metadata.len() > 0)
}

fn sidecar(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

fn sweep_staging(dir: &Path, keep: Option<&Path>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let keep = keep.and_then(|file| std::fs::canonicalize(file).ok());
    let prefix = format!("{DATABASE_FILE}{CHOSEN}");
    for entry in entries.flatten() {
        let name = entry.file_name();
        let staged = name
            .to_str()
            .and_then(|name| name.strip_prefix(prefix.as_str()))
            .is_some_and(|hex| {
                hex.len() == 32 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            });
        let kept = keep.as_deref().is_some_and(|file| {
            std::fs::canonicalize(entry.path()).is_ok_and(|folder| file.starts_with(folder))
        });
        if staged && !kept && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

pub(crate) fn installed_app_runtime() -> Result<AppRuntime, Error> {
    let executable = std::env::current_exe()
        .map_err(|_| Error::App("Liquid cannot find its App worker.".into()))?;
    #[cfg(test)]
    if let Some(deps) = executable.parent().filter(|dir| dir.ends_with("deps")) {
        return app_runtime_beside(deps);
    }
    app_runtime_beside(&executable)
}

pub(crate) fn app_runtime_beside(executable: &Path) -> Result<AppRuntime, Error> {
    if !cfg!(any(
        target_os = "macos",
        all(target_os = "linux", target_arch = "x86_64")
    )) {
        return Err(Error::App(
            "Apps run only on macOS and x86-64 Linux.".into(),
        ));
    }
    let program = liquid_app_runtime::worker_program(executable)
        .map_err(|error| Error::App(error.to_string()))?;
    Ok(AppRuntime {
        program,
        confinement: Confinement::SYSTEM,
    })
}

fn set_aside(path: &Path) -> std::io::Result<()> {
    let mut left = Vec::new();
    for suffix in ["-wal", "-shm", "-journal"] {
        match std::fs::symlink_metadata(sidecar(path, suffix)) {
            Ok(_) => left.push(suffix),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    if left.is_empty() {
        return Ok(());
    }
    let unique = random_hex().map_err(std::io::Error::other)?;
    let aside = sidecar(path, &format!(".set-aside-{unique}"));
    std::fs::create_dir(&aside)?;
    for suffix in left {
        let name = format!("{DATABASE_FILE}{suffix}");
        std::fs::rename(sidecar(path, suffix), aside.join(name))?;
    }
    Ok(())
}

fn stage(staging: &Path, file: &Path, key: &[u8; 32], path: &Path) -> Result<(), String> {
    let staged = staging.join(DATABASE_FILE);
    Sqlite::snapshot(file, key, &staged)
        .map_err(|error| format!("the chosen file {}: {}", file.display(), message(error)))?;
    Sqlite::open(&staged, key)
        .and_then(|disk| Workspace::open(Replica::Disk(Box::new(disk))).map(drop))
        .map_err(|error| match error {
            Error::Unopened(Unopened::Older) => message(error),
            error => format!(
                "the chosen file is not this Workspace's: {}",
                message(error)
            ),
        })?;
    set_aside(path).map_err(|error| format!("a file beside {}: {error}", path.display()))?;
    std::fs::rename(&staged, path).map_err(|error| error.to_string())
}

fn is_half_deleted(dir: &Path) -> Result<bool, String> {
    let path = dir.join(DATABASE_FILE);
    match std::fs::symlink_metadata(&path) {
        Ok(found) if !found.is_file() || found.len() > 0 => return Ok(false),
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            return Err(format!("{}: {error}", path.display()));
        }
        _ => {}
    }
    let Ok(Some(begun)) = read_name(&dir.join(DELETING_FILE)) else {
        return Ok(false);
    };
    Ok(read_key_name(dir)?.is_none_or(|name| name == begun))
}

pub(crate) fn refuse_half_deleted(dir: &Path) -> Result<(), BridgeUnopened> {
    if !is_half_deleted(dir)? {
        let _ = std::fs::remove_file(dir.join(DELETING_FILE));
        return Ok(());
    }
    Err(BridgeUnopened {
        why: BridgeUnopenedWhy::Deleting,
        text: "Liquid began to delete this Workspace and did not finish".into(),
        untouched: false,
    })
}

fn check_own(path: &Path, expected: fn(&std::fs::Metadata) -> bool) -> Result<(), String> {
    match std::fs::symlink_metadata(path) {
        Ok(found) if expected(&found) => Ok(()),
        Ok(_) => Err(format!("{} is not what Liquid put there", path.display())),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

fn check_same(file: &File, path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let place = |found: std::fs::Metadata| (found.dev(), found.ino());
        let held = file.metadata().map(place);
        let found = std::fs::symlink_metadata(path).map(place);
        if !matches!((held, found), (Ok(held), Ok(found)) if held == found) {
            return Err(format!("{} was replaced meanwhile", path.display()));
        }
    }
    #[cfg(not(unix))]
    let _ = (file, path);
    Ok(())
}

fn empty_folder(dir: &Path, own: impl Fn() -> Result<(), String>) -> Result<(), String> {
    let failed = |error: std::io::Error| format!("{}: {error}", dir.display());
    for entry in std::fs::read_dir(dir).map_err(failed)? {
        let entry = entry.map_err(failed)?;
        let name = entry.file_name();
        let of_liquid = name
            .to_str()
            .is_some_and(|name| name.starts_with("replica.") || name.starts_with("sidebar.json"));
        if !of_liquid || name == LOCK_FILE || name == DELETING_FILE {
            continue;
        }
        own()?;
        if entry.file_type().map_err(failed)?.is_dir() {
            std::fs::remove_dir_all(entry.path()).map_err(failed)?;
        } else {
            std::fs::remove_file(entry.path()).map_err(failed)?;
        }
    }
    plain_files::sync_folder(dir).map_err(failed)
}

impl From<String> for BridgeUnopened {
    fn from(text: String) -> Self {
        Self {
            why: BridgeUnopenedWhy::Other,
            text,
            untouched: true,
        }
    }
}

impl From<Error> for BridgeUnopened {
    fn from(error: Error) -> Self {
        let (why, untouched) = match &error {
            Error::Unopened(Unopened::Newer { .. }) => (BridgeUnopenedWhy::Newer, true),
            Error::Unopened(Unopened::Older) => (BridgeUnopenedWhy::Older, true),
            Error::Unopened(Unopened::Held) => (BridgeUnopenedWhy::Held, false),
            Error::Unopened(Unopened::WrongKey) => (BridgeUnopenedWhy::WrongKey, true),
            Error::Document(_) | Error::Unopened(Unopened::Damaged) => {
                (BridgeUnopenedWhy::WrongKey, false)
            }
            _ => (BridgeUnopenedWhy::Other, false),
        };
        Self {
            why,
            text: message(error),
            untouched,
        }
    }
}

impl BridgeUnopened {
    pub(crate) fn at(dir: &Path, error: Error) -> Self {
        if matches!(error, Error::NotFound) || !has_data(&dir.join(DATABASE_FILE)) {
            return Self {
                why: BridgeUnopenedWhy::Missing,
                text: dir.join(DATABASE_FILE).display().to_string(),
                untouched: false,
            };
        }
        let mut refused = Self::from(error);
        if refused.why == BridgeUnopenedWhy::Older {
            refused.text = format!("{}\n{}", refused.text, dir.display());
        }
        refused
    }
}

impl LiquidWorkspace {
    pub(crate) fn adopt_with(dir: &Path, file: &Path, keys: &dyn Keys) -> Result<(), String> {
        let _lock =
            SessionLock::take(&dir.join(LOCK_FILE))?.ok_or_else(|| Unopened::Held.to_string())?;
        sweep_staging(dir, Some(file));
        let path = dir.join(DATABASE_FILE);
        if has_data(&path) {
            return Err(format!("the Workspace file {} is present", path.display()));
        }
        let key = held_key(dir, keys)?
            .ok_or_else(|| format!("the {KEY_STORE} holds no key for this Workspace"))?;
        let staging = dir.join(format!("{DATABASE_FILE}{CHOSEN}{}", random_hex()?));
        std::fs::create_dir(&staging).map_err(|error| error.to_string())?;
        let adopted = stage(&staging, file, &key, &path);
        let _ = std::fs::remove_dir_all(&staging);
        adopted
    }

    pub(crate) fn delete_older_with(
        dir: &Path,
        keys: &dyn Keys,
        removed: Option<&BridgeCleanup>,
    ) -> Result<Option<BridgeCleanup>, String> {
        check_own(dir, std::fs::Metadata::is_dir)?;
        let place = dir.join(LOCK_FILE);
        let lock = SessionLock::take(&place)?.ok_or_else(|| Unopened::Held.to_string())?;
        let own = || check_same(&lock.0, &place);
        let name = read_key_name(dir)?;
        if !is_half_deleted(dir)? {
            if removed.is_some() {
                return Err("The Workspace changed".into());
            }
            let path = dir.join(DATABASE_FILE);
            check_own(&path, |file| file.is_file() && file.len() > 0)?;
            check_own(&dir.join(KEY_NAME_FILE), std::fs::Metadata::is_file)?;
            let no_key = || format!("the {KEY_STORE} holds no key for this Workspace");
            let name = name.as_deref().ok_or_else(no_key)?;
            let key = keys.read(name)?.ok_or_else(no_key)?;
            let file = File::open(&path).map_err(|error| error.to_string())?;
            match Sqlite::open_at(&path, &key, false) {
                Err(Error::Unopened(Unopened::Older)) => {}
                Err(error) => return Err(message(error)),
                Ok(_) => return Err("this version of Liquid can open it".into()),
            }
            own()?;
            write_whole(dir, DELETING_FILE, name)?;
            own()?;
            check_same(&file, &path)?;
            std::fs::remove_file(&path)
                .and_then(|()| plain_files::sync_folder(dir))
                .map_err(|error| format!("{}: {error}", path.display()))?;
        }
        own()?;
        if let Some(pending) = web::cleanup(dir, removed)? {
            return Ok(Some(pending));
        }
        if let Some(name) = name {
            forget_key(dir, &name, keys)?;
        }
        empty_folder(dir, own)?;
        Ok(None)
    }

    #[cfg(test)]
    pub(crate) fn open_with(
        dir: &Path,
        keys: &dyn Keys,
    ) -> Result<LiquidWorkspace, BridgeUnopened> {
        Self::open_local(dir, keys, true)
    }

    pub(crate) fn open_local(
        dir: &Path,
        keys: &dyn Keys,
        create: bool,
    ) -> Result<LiquidWorkspace, BridgeUnopened> {
        let file = dir.join(DATABASE_FILE);
        Self::open_at(dir, keys, create, installed_app_runtime).map_err(|unopened| BridgeUnopened {
            untouched: unopened.untouched && has_data(&file),
            text: match unopened.why {
                BridgeUnopenedWhy::WrongKey => file.display().to_string(),
                _ => unopened.text,
            },
            why: unopened.why,
        })
    }

    pub(crate) fn open_at(
        dir: &Path,
        keys: &dyn Keys,
        create: bool,
        runtime: impl Fn() -> Result<AppRuntime, Error> + Send + Sync + 'static,
    ) -> Result<LiquidWorkspace, BridgeUnopened> {
        if !create {
            require_database(dir)?;
        }
        trash::prepare(dir, create)?;
        let lock =
            SessionLock::take(&dir.join(LOCK_FILE))?.ok_or(Error::Unopened(Unopened::Held))?;
        check_same(&lock.0, &dir.join(LOCK_FILE))?;
        refuse_half_deleted(dir)?;
        sweep_staging(dir, None);
        let path = dir.join(DATABASE_FILE);
        let key = replica_key(dir, keys, !create || has_data(&path))?;
        let opened = Self::open_replica(
            || Sqlite::open_at(&path, &key, create),
            (lock, local_id(dir)?),
            create,
            runtime,
        );
        if matches!(opened, Ok(_) | Err(Error::Unopened(Unopened::WrongKey))) {
            end_creation(dir).map_err(Error::Storage)?;
        }
        opened.map_err(|error| BridgeUnopened::at(dir, error))
    }

    pub(crate) fn open_replica(
        store: impl Fn() -> Result<Sqlite, Error>,
        (lock, id): (SessionLock, String),
        create: bool,
        runtime: impl Fn() -> Result<AppRuntime, Error> + Send + Sync + 'static,
    ) -> Result<LiquidWorkspace, Error> {
        let disk = || store().map(Box::new).map(Replica::Disk);
        let (mut workspace, created) = match disk().and_then(Workspace::open) {
            Err(Error::NotFound) if create => {
                let owner = PersonId::new(random_hex().map_err(Error::Storage)?);
                (Workspace::create(owner, disk()?)?, true)
            }
            opened => (opened?, false),
        };
        check_same(&lock.0, &lock.1).map_err(Error::Storage)?;
        workspace.set_app_runtime_source(runtime);
        let mut opened = Self::around(Inner::new(workspace, Some((lock, id))), false);
        opened.created = created;
        let _ = crate::tidy::start(&opened.inner);
        let _ = crate::typing::start(&opened.inner);
        Ok(opened)
    }

    pub(crate) fn version(
        documents: Vec<(Document, Vec<u8>)>,
        week_begins: i64,
    ) -> Result<LiquidWorkspace, String> {
        let store = Replica::Version(Box::new(MemoryStore::holding(documents)));
        let mut workspace = Workspace::open_unsearched(store).map_err(message)?;
        workspace.begin_weeks(week_begins);
        workspace.set_app_runtime_source(installed_app_runtime);
        Ok(Self::around(Inner::new(workspace, None), true))
    }

    pub(crate) fn around(inner: Inner, read_only: bool) -> Self {
        let life = inner.life.clone();
        let mut workspace = Self::shared(Arc::new(Mutex::new(inner)), life);
        workspace.read_only = read_only;
        workspace.owns_threads = true;
        workspace
    }

    pub(crate) fn shared(inner: Arc<Mutex<Inner>>, life: Life) -> Self {
        Self {
            inner,
            created: false,
            read_only: false,
            channel: None,
            channel_notice: None,
            liq_notice: None,
            registry: None,
            owns_threads: false,
            window: {
                use std::sync::atomic::{AtomicU32, Ordering};
                static NEXT: AtomicU32 = AtomicU32::new(1);
                NEXT.fetch_add(1, Ordering::Relaxed)
            },
            life,
            model: None,
            pieces: Pieces::default(),
        }
    }

    pub(crate) fn serve_or_note(&mut self, places: Result<(PathBuf, PathBuf), String>) {
        let reason = match places {
            Ok((path, registry)) => match self.serve_in(&path, registry) {
                Ok(()) => return,
                Err(reason) => {
                    let _ = std::fs::write(liquid_channel::off_path(&path), &reason);
                    reason
                }
            },
            Err(reason) => reason,
        };
        self.channel_notice = Some(reason);
    }

    pub(crate) fn point_liq(&mut self) {
        self.liq_notice = match liquid_channel::liq_link() {
            Ok(link) => match std::env::current_exe() {
                Ok(executable) => {
                    crate::channel::link_liq(&link, &executable.with_file_name("liq"))
                }
                Err(error) => Some(format!("Liquid could not link liq: {error}")),
            },
            Err(reason) => Some(format!("Liquid could not link liq: {reason}")),
        };
    }
}
