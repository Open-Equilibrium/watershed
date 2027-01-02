use std::fs;
use std::path::Path;

use liquid_core::Unopened;
use liquid_storage::Sqlite;
use plain_files::sync_folder;

use super::{LOCK_FILE, SessionLock, check_own, check_same, web};
use crate::api::replica::{BridgeCleanup, LiquidWorkspace};
use crate::keys::{
    DATABASE_FILE, DELETING_FILE, KEY_NAME_FILE, Keys, forget_key, read_key_name, read_name,
    write_whole,
};

fn generated(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn sidebar(name: &str) -> bool {
    let number = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    if let Some(serial) = name.strip_prefix("sidebar.json.unread-") {
        return number(serial);
    }
    matches!(name, "sidebar.json" | "sidebar.json.unread")
        || name
            .strip_prefix("sidebar.json.")
            .and_then(|s| s.strip_suffix(".pending"))
            .and_then(|s| s.split_once('.'))
            .is_some_and(|(pid, n)| number(pid) && number(n))
}

fn sidecar(name: &str) -> bool {
    matches!(
        name,
        "replica.db-wal"
            | "replica.db-shm"
            | "replica.db-journal"
            | "replica.db-room"
            | ".DS_Store"
    )
}

fn leftovers(dir: &Path) -> Result<Vec<std::path::PathBuf>, String> {
    let failed = |e: std::io::Error| e.to_string();
    let mut files = Vec::new();
    for entry in fs::read_dir(dir).map_err(failed)? {
        let entry = entry.map_err(failed)?;
        let file = entry.file_name();
        let name = file.to_str().unwrap_or_default();
        let kind = entry.file_type().map_err(failed)?;
        let path = entry.path();
        let staging = name
            .strip_prefix("replica.db.chosen-")
            .is_some_and(generated);
        let aside = name
            .strip_prefix("replica.db.set-aside-")
            .is_some_and(generated);
        if kind.is_dir() && (staging || aside) {
            for inner in fs::read_dir(&path).map_err(failed)? {
                let inner = inner.map_err(failed)?;
                let file = inner.file_name();
                let known = file.to_str().is_some_and(sidecar) || staging && file == DATABASE_FILE;
                if !known || !inner.file_type().map_err(failed)?.is_file() {
                    return Err(format!(
                        "Unknown file in Workspace: {}",
                        inner.path().display()
                    ));
                }
                files.push(inner.path());
            }
        } else if kind.is_file()
            && matches!(
                name,
                LOCK_FILE | KEY_NAME_FILE | DELETING_FILE | DATABASE_FILE
            )
        {
            continue;
        } else if !kind.is_file()
            || !(sidecar(name)
                || sidebar(name)
                || matches!(
                    name,
                    web::FILE
                        | "replica.web.tmp"
                        | "replica.deleting.tmp"
                        | "replica.creating"
                        | "replica.creating.tmp"
                        | "replica.keyname.tmp"
                ))
        {
            return Err(format!("Unknown file in Workspace: {}", path.display()));
        }
        files.push(path);
    }
    Ok(files)
}

fn workspace(name: &str) -> bool {
    name == "Workspace" || name.strip_prefix("Workspace-").is_some_and(generated)
}

fn trashed(dir: &Path) -> Option<&str> {
    let (at, name) = dir
        .file_name()?
        .to_str()?
        .strip_prefix("Trash-")?
        .split_once('-')?;
    at.parse::<u64>().ok()?;
    workspace(name).then_some(name)
}

fn lock(dir: &Path) -> Result<SessionLock, String> {
    check_own(dir, fs::Metadata::is_dir)?;
    let path = dir.join(LOCK_FILE);
    let lock = SessionLock::take(&path)?.ok_or_else(|| Unopened::Held.to_string())?;
    check_same(&lock.0, &path)?;
    Ok(lock)
}

pub(super) fn prepare(dir: &Path, create: bool) -> Result<(), String> {
    if trashed(dir).is_some() {
        return Err("Restore this Workspace before opening it".into());
    }
    if !create {
        return check_own(dir, fs::Metadata::is_dir);
    }
    let failed = |e: std::io::Error| e.to_string();
    if let Some(name) = dir
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|name| workspace(name))
        && let Some(root) = dir.parent()
    {
        if dir.try_exists().map_err(failed)? {
            return check_own(dir, fs::Metadata::is_dir);
        }
        fs::create_dir_all(root).map_err(failed)?;
        for entry in fs::read_dir(root).map_err(failed)? {
            if trashed(&entry.map_err(failed)?.path()) == Some(name) {
                return Err("This Workspace is in Trash".into());
            }
        }
    }
    fs::create_dir_all(dir).map_err(failed)
}

impl LiquidWorkspace {
    pub(crate) fn move_open(&self, from: &Path, to: &Path) -> Result<(), String> {
        if trashed(to).is_none() {
            return Err("Choose a destination in Trash".into());
        }
        let mut inner = self.writable().map_err(crate::message::message)?;
        inner.finish_typing().map_err(crate::message::message)?;
        let (lock, _) = inner.session.as_ref().ok_or("No open Workspace")?;
        check_same(&lock.0, &from.join(LOCK_FILE))?;
        inner.closing = true;
        drop(
            inner
                .workspace
                .replace_store(crate::replica_store::Replica::Closed),
        );
        Self::move_folder(from, to)
    }

    pub(crate) fn restore_folder(from: &Path, to: &Path) -> Result<(), String> {
        trashed(from).ok_or("Choose a Workspace in Trash")?;
        let _lock = lock(from)?;
        Self::move_folder(from, to)
    }

    fn move_folder(from: &Path, to: &Path) -> Result<(), String> {
        let root = from.parent().ok_or("Missing Workspace folder")?;
        let (trash, live) = if trashed(from).is_some() {
            (from, to)
        } else {
            (to, from)
        };
        if to.parent() != Some(root) || trashed(trash).is_none_or(|name| live != root.join(name)) {
            return Err("Invalid Workspace move".into());
        }
        check_own(from, fs::Metadata::is_dir)?;
        check_own(&from.join(DATABASE_FILE), |file| {
            file.is_file() && file.len() > 0
        })?;
        check_own(&from.join(KEY_NAME_FILE), fs::Metadata::is_file)?;
        let marker = from.join(DELETING_FILE);
        if marker.try_exists().map_err(|e| e.to_string())? {
            check_own(&marker, fs::Metadata::is_file)?;
            if read_name(&marker)? != read_key_name(from)? {
                return Err("The Workspace changed".into());
            }
            fs::remove_file(marker)
                .and_then(|()| sync_folder(from))
                .map_err(|e| e.to_string())?;
        }
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        {
            use rustix::fs::{CWD, RenameFlags, renameat_with};
            renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE).map_err(|e| e.to_string())?;
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        return Err("Moving Workspaces is unavailable on this device".into());
        sync_folder(root).map_err(|e| e.to_string())
    }

    pub(crate) fn trash_key_unavailable(dir: &Path, keys: &dyn Keys) -> bool {
        if trashed(dir).is_none()
            || dir
                .parent()
                .is_none_or(|root| check_own(root, fs::Metadata::is_dir).is_err())
            || check_own(dir, fs::Metadata::is_dir).is_err()
            || check_own(&dir.join(DATABASE_FILE), fs::Metadata::is_file).is_err()
        {
            return false;
        }
        let name = crate::keys::read_name_with(&dir.join(KEY_NAME_FILE), plain_files::Link::Refuse);
        match name {
            Ok(Some(name)) => !matches!(keys.read(&name), Ok(Some(_))),
            Ok(None) | Err(_) => true,
        }
    }

    pub(crate) fn empty_trashed(
        dir: &Path,
        keys: &dyn Keys,
        resume: bool,
        removed: Option<&BridgeCleanup>,
    ) -> Result<Option<BridgeCleanup>, String> {
        trashed(dir).ok_or("Choose a Workspace in Trash")?;
        let root = dir.parent().ok_or("Missing Workspace folder")?;
        let lock = lock(dir)?;
        let place = dir.join(LOCK_FILE);
        let own = || check_same(&lock.0, &place);
        let marker = dir.join(DELETING_FILE);
        let failed = |e: std::io::Error| e.to_string();
        leftovers(dir)?;
        let name = read_key_name(dir)?;
        let begun = read_name(&marker)?;
        if begun.is_some() && name.is_some() && begun != name {
            return Err("The Workspace changed".into());
        }
        let path = dir.join(DATABASE_FILE);
        if path.try_exists().map_err(failed)? {
            if resume || removed.is_some() {
                return Err("The Workspace changed".into());
            }
            check_own(&path, |file| file.is_file() && file.len() > 0)?;
            let name = name.as_deref().ok_or("Missing Workspace key name")?;
            let key = keys.read(name)?.ok_or("Missing Workspace key")?;
            let file = fs::File::open(&path).map_err(failed)?;
            drop(Sqlite::open_at(&path, &key, false).map_err(crate::message::message)?);
            own()?;
            check_same(&file, &path)?;
            if begun.is_none() {
                write_whole(dir, DELETING_FILE, name)?;
            }
            own()?;
            check_same(&file, &path)?;
            fs::remove_file(path)
                .and_then(|()| sync_folder(dir))
                .map_err(failed)?;
        } else if begun.is_none() {
            if fs::read_dir(dir)
                .map_err(failed)?
                .any(|entry| !entry.is_ok_and(|e| e.file_name() == LOCK_FILE))
            {
                return Err("Missing Workspace database".into());
            }
            own()?;
            fs::remove_file(place)
                .and_then(|()| fs::remove_dir(dir))
                .and_then(|()| sync_folder(root))
                .map_err(failed)?;
            return Ok(None);
        }
        own()?;
        if let Some(pending) = web::cleanup(dir, removed)? {
            return Ok(Some(pending));
        }
        for file in leftovers(dir)? {
            own()?;
            check_own(
                file.parent().ok_or("Missing Workspace folder")?,
                fs::Metadata::is_dir,
            )?;
            let kind = fs::symlink_metadata(&file).map_err(failed)?;
            if kind.is_dir() {
                fs::remove_dir(file)
            } else if kind.is_file() {
                fs::remove_file(file)
            } else {
                return Err(format!("Unknown file in Workspace: {}", file.display()));
            }
            .map_err(failed)?;
        }
        sync_folder(dir).map_err(failed)?;
        for entry in fs::read_dir(dir).map_err(failed)? {
            let file = entry.map_err(failed)?.file_name();
            if file != LOCK_FILE && file != DELETING_FILE && file != KEY_NAME_FILE {
                return Err("Other files remain in the Workspace folder".into());
            }
        }
        own()?;
        if let Some(name) = name {
            forget_key(dir, &name, keys)?;
            fs::remove_file(dir.join(KEY_NAME_FILE)).map_err(failed)?;
            sync_folder(dir).map_err(failed)?;
        }
        fs::remove_file(&place).map_err(failed)?;
        fs::remove_file(marker).map_err(failed)?;
        fs::remove_dir(dir)
            .and_then(|()| sync_folder(root))
            .map_err(failed)?;
        Ok(None)
    }
}
