use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use liquid_app_runtime::Confinement;
use liquid_core::{AppRuntime, Document, Error, MemoryStore, PersonId, Unopened, Workspace};
use liquid_storage::Sqlite;

use crate::api::replica::{BridgeUnopened, BridgeUnopenedWhy, LiquidWorkspace};
use crate::keys::{
    DATABASE_FILE, KEY_STORE, Keys, end_creation, held_key, random_hex, replica_key,
};
use crate::message::message;
use crate::pieces::Pieces;
use crate::replica_store::Replica;
use crate::state::Inner;

const LOCK_PATIENCE: Duration = Duration::from_millis(500);
const CHOSEN: &str = ".chosen-";

pub(crate) struct SessionLock(File);

impl SessionLock {
    pub(crate) fn take(path: &Path) -> Result<Option<Self>, String> {
        let lock = open_lock(path)?;
        let since = Instant::now();
        loop {
            match lock.try_lock() {
                Ok(()) => return Ok(Some(Self(lock))),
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
    let mut options = std::fs::OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(
        &mut options,
        rustix::fs::OFlags::NOFOLLOW.bits() as i32,
    );
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::custom_flags(&mut options, 0x0020_0000);
    let lock = options
        .open(path)
        .map_err(|error| format!("the lock {}: {error}", path.display()))?;
    let plain = lock
        .metadata()
        .map_err(|error| error.to_string())?
        .is_file();
    if !plain {
        return Err(format!("the lock {} is no plain file", path.display()));
    }
    Ok(lock)
}

fn has_data(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|metadata| metadata.len() > 0)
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
    let executable = std::env::current_exe().map_err(|error| Error::App(error.to_string()))?;
    app_runtime_beside(&executable)
}

pub(crate) fn app_runtime_beside(executable: &Path) -> Result<AppRuntime, Error> {
    if !cfg!(target_os = "macos") {
        return Err(Error::App("Apps need macOS for now".into()));
    }
    let program = liquid_app_runtime::worker_program(executable)
        .ok()
        .filter(|program| program.is_file())
        .ok_or_else(|| Error::App("the App worker is missing from the app".into()))?;
    Ok(AppRuntime {
        program,
        confinement: Confinement::Seatbelt,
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
        .and_then(|disk| Workspace::open(Replica::Disk(disk)).map(drop))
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
        let mut refused = Self::from(error);
        if refused.why == BridgeUnopenedWhy::Older {
            refused.text = format!("{}\n{}", refused.text, dir.display());
        }
        refused
    }
}

impl LiquidWorkspace {
    pub(crate) fn adopt_with(dir: &Path, file: &Path, keys: &dyn Keys) -> Result<(), String> {
        let _lock = SessionLock::take(&dir.join("replica.lock"))?
            .ok_or_else(|| Unopened::Held.to_string())?;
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

    pub(crate) fn open_with(
        dir: &Path,
        keys: &dyn Keys,
    ) -> Result<LiquidWorkspace, BridgeUnopened> {
        let file = dir.join(DATABASE_FILE);
        Self::open_at(dir, keys, installed_app_runtime).map_err(|unopened| BridgeUnopened {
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
        runtime: impl Fn() -> Result<AppRuntime, Error> + Send + Sync + 'static,
    ) -> Result<LiquidWorkspace, BridgeUnopened> {
        std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
        let lock =
            SessionLock::take(&dir.join("replica.lock"))?.ok_or(Error::Unopened(Unopened::Held))?;
        sweep_staging(dir, None);
        let path = dir.join(DATABASE_FILE);
        let key = replica_key(dir, keys, has_data(&path))?;
        let opened = Self::open_replica(|| Sqlite::open(&path, &key), lock, runtime);
        if matches!(opened, Ok(_) | Err(Error::Unopened(Unopened::WrongKey))) {
            end_creation(dir).map_err(Error::Storage)?;
        }
        opened.map_err(|error| BridgeUnopened::at(dir, error))
    }

    pub(crate) fn open_replica(
        store: impl Fn() -> Result<Sqlite, Error>,
        lock: SessionLock,
        runtime: impl Fn() -> Result<AppRuntime, Error> + Send + Sync + 'static,
    ) -> Result<LiquidWorkspace, Error> {
        let disk = || store().map(Replica::Disk);
        let opened = match disk().and_then(Workspace::open) {
            Err(Error::NotFound) => {
                let owner = PersonId::new(random_hex().map_err(Error::Storage)?);
                disk().and_then(|disk| Workspace::create(owner, disk))
            }
            opened => opened,
        };
        let mut workspace = opened?;
        workspace.set_app_runtime_source(runtime);
        let opened = Self::around(Inner::new(workspace, Some(lock)), false);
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
        let mut workspace = Self::shared(Arc::new(Mutex::new(inner)));
        workspace.read_only = read_only;
        workspace.owns_threads = true;
        workspace
    }

    pub(crate) fn shared(inner: Arc<Mutex<Inner>>) -> Self {
        Self {
            inner,
            read_only: false,
            channel: None,
            channel_notice: None,
            liq_notice: None,
            registry: None,
            owns_threads: false,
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
