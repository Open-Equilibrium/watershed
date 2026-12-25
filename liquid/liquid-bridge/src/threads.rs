use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use liquid_channel::MAX_REMEMBERED_THREADS;
use liquid_core::AgentProfileId;

const FILE: &str = "threads.json";

static LISTING: Mutex<Option<Listing>> = Mutex::new(None);
static HOST: Mutex<Option<String>> = Mutex::new(None);

#[derive(Clone)]
pub(crate) struct Listing {
    pub(crate) at: i64,
    pub(crate) host: String,
    pub(crate) live: Vec<String>,
}

pub(crate) fn set_host(host: String) {
    if let Ok(mut known) = HOST.lock() {
        *known = Some(host);
    }
}

#[cfg(feature = "test-harness")]
pub(crate) fn forget_host() {
    if let Ok(mut known) = HOST.lock() {
        *known = None;
    }
}

pub(crate) fn host() -> Option<String> {
    HOST.lock().ok()?.clone()
}

pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

fn stored(folder: &Path) -> Result<Vec<(String, String)>, String> {
    let path = folder.join(FILE);
    let failed = |error: String| format!("could not read {}: {error}", path.display());
    match std::fs::read(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|error| failed(error.to_string())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(failed(error.to_string())),
    }
}

static REMEMBERING: Mutex<()> = Mutex::new(());

pub(crate) fn remember(folder: &Path, thread: &str, profile: &str) -> Result<(), String> {
    rewrite(folder, |known| {
        known.retain(|(stored, _)| stored != thread);
        known.push((thread.to_owned(), profile.to_owned()));
        let excess = known.len().saturating_sub(MAX_REMEMBERED_THREADS);
        known.drain(..excess);
    })
}

pub(crate) fn forget_thread(folder: &Path, thread: &str) -> Result<(), String> {
    rewrite(folder, |known| known.retain(|(stored, _)| stored != thread))
}

fn rewrite(folder: &Path, change: impl FnOnce(&mut Vec<(String, String)>)) -> Result<(), String> {
    let _writing = REMEMBERING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut known = stored(folder)?;
    change(&mut known);
    std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    let temp = folder.join(format!("{FILE}.{}.tmp", std::process::id()));
    let bytes = serde_json::to_vec(&known).map_err(|error| error.to_string())?;
    std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&temp)
        .and_then(|mut file| file.write_all(&bytes).and_then(|()| file.sync_all()))
        .and_then(|()| std::fs::rename(&temp, folder.join(FILE)))
        .map_err(|error| error.to_string())
}

pub(crate) fn folder() -> Result<PathBuf, String> {
    Ok(folder_of(&liquid_channel::socket_path()?))
}

pub(crate) fn folder_of(socket: &Path) -> PathBuf {
    socket.parent().map_or_else(PathBuf::new, Path::to_path_buf)
}

pub(crate) fn profile_of(folder: &Path, thread: &str) -> Option<AgentProfileId> {
    stored(folder)
        .unwrap_or_default()
        .into_iter()
        .rev()
        .find(|(known, _)| known == thread)
        .map(|(_, profile)| AgentProfileId::new(profile))
}

pub(crate) fn profile_on(folder: &Path, on: &str, thread: &str) -> Option<AgentProfileId> {
    let local = host().is_some_and(|host| host == on);
    local.then(|| profile_of(folder, thread)).flatten()
}

pub(crate) fn threads_of(folder: &Path, profile: &str) -> Vec<String> {
    let of = stored(folder).unwrap_or_default().into_iter();
    of.filter(|(_, known)| known == profile)
        .map(|(thread, _)| thread)
        .collect()
}

pub(crate) fn observe(listed: Listing) {
    if let Ok(mut listing) = LISTING.lock() {
        *listing = Some(listed);
    }
}

pub(crate) fn listing() -> Option<Listing> {
    LISTING.lock().ok()?.clone()
}

#[cfg(test)]
pub(crate) fn forget() {
    if let Ok(mut listing) = LISTING.lock() {
        *listing = None;
    }
}
