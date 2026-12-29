use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use crate::files::{
    Step, entries, is_placed, real_place, remove_tree, rename_durably, there, unless_missing,
};

pub const COPIES: &str = "before-update";
pub const DATABASES: [&str; 3] = [
    "meta-harness.sqlite",
    "t3/userdata/statev2.sqlite",
    "t3/userdata/server-owner.sqlite",
];
const SIDECARS: [&str; 4] = ["", "-wal", "-shm", "-journal"];
const MARK: &str = "copied-by-meta-harness";
const CHECKING: &str = "checking";
const VERIFIED: &str = "verified";
const CANCELLED: &str = "cancelled";

fn database_entry(entry: &fs::DirEntry) -> bool {
    entry
        .file_name()
        .to_string_lossy()
        .to_ascii_lowercase()
        .contains(".sqlite")
}

pub(crate) fn covered(folder: &Path, copied: &[PathBuf]) -> bool {
    let copies = folder.join(COPIES);
    if !matches!(there(&copies), Ok(Some(kind)) if kind.is_dir())
        || !is_file(&copies.join(MARK)).unwrap_or(false)
    {
        return false;
    }
    entries(folder).is_ok_and(|entries| {
        entries
            .iter()
            .filter(|entry| database_entry(entry))
            .all(|entry| {
                let path = entry.path();
                entry.file_type().is_ok_and(|kind| kind.is_file())
                    && copied.contains(&path)
                    && is_file(&copy_of(&path)).unwrap_or(false)
            })
    })
}

pub(crate) fn databases(folder: &Path) -> Result<Vec<PathBuf>, String> {
    let failed = |e: io::Error| format!("Could not read {}: {e}", folder.display());
    let mut files = Vec::new();
    for entry in entries(folder).map_err(failed)? {
        if database_entry(&entry) && entry.file_type().map_err(failed)?.is_file() {
            let path = entry.path();
            if path.to_str().is_none() {
                return Err(format!(
                    "{} has a name that is not UTF-8. Move it elsewhere and update again.",
                    path.display()
                ));
            }
            files.push(path);
        }
    }
    Ok(files)
}

pub(crate) fn once_each(mut folders: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut places = Vec::new();
    folders.retain(|folder| {
        let place = real_place(folder);
        let new = !places.contains(&place);
        places.push(place);
        new
    });
    folders
}

pub(crate) fn check(folder: &Path) -> Result<(), String> {
    if !folder.is_absolute() {
        return Err(format!("{} is not an absolute folder.", folder.display()));
    }
    let copies = folder.join(COPIES);
    match is_ours(&copies) {
        Ok(true) => databases(folder).map(drop),
        Ok(false) => Err(not_ours(&copies)),
        Err(e) => Err(format!("Could not read {}: {e}", copies.display())),
    }
}

fn is_ours(copies: &Path) -> io::Result<bool> {
    match there(copies)? {
        None => Ok(true),
        Some(there) => Ok(there.is_dir() && is_placed(copies, MARK)?),
    }
}

fn not_ours(copies: &Path) -> String {
    format!(
        "Meta-Harness did not write {}, so it stays and nothing was updated. Move it elsewhere and \
         update again.",
        copies.display()
    )
}

pub(crate) fn copy(home: &Path, folders: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    let mut copied = Vec::new();
    for folder in folders {
        let files = databases(folder)?;
        copy_files(folder, &files, folder == home)
            .map_err(|e| format!("Could not copy the databases in {}: {e}", folder.display()))?;
        copied.extend(files);
    }
    Ok(copied)
}

fn copy_files(folder: &Path, files: &[PathBuf], home: bool) -> io::Result<()> {
    discard(folder)?;
    let copies = folder.join(COPIES);
    Step::CreateFolder(&copies).take()?;
    fs::set_permissions(&copies, fs::metadata(folder)?.permissions())?;
    let mark = copies.join(MARK);
    Step::Write {
        file: &mark,
        bytes: b"",
    }
    .take()?;
    Step::Flush(&mark).take()?;
    Step::Flush(&copies).take()?;
    for file in files {
        let copy = copy_of(file);
        Step::Copy {
            from: file,
            to: &copy,
        }
        .take()?;
        Step::Flush(&copy).take()?;
    }
    if home {
        Step::CreateFolder(&copies.join(CHECKING)).take()?;
    }
    Step::Flush(&copies).take()?;
    Step::Flush(folder).take()
}

#[derive(PartialEq)]
struct Stamp {
    len: u64,
    modified: std::time::SystemTime,
    #[cfg(unix)]
    identity: (u64, u64),
    #[cfg(unix)]
    changed: (i64, i64),
}

fn stamp(path: &Path) -> io::Result<Stamp> {
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    let file = path.symlink_metadata()?;
    if !file.is_file() {
        return Err(io::Error::other("Expected a regular database file."));
    }
    Ok(Stamp {
        len: file.len(),
        modified: file.modified()?,
        #[cfg(unix)]
        identity: (file.dev(), file.ino()),
        #[cfg(unix)]
        changed: (file.ctime(), file.ctime_nsec()),
    })
}

fn unchanged(folders: &[PathBuf], copied: &[PathBuf]) -> io::Result<bool> {
    let mut checked = Vec::new();
    let mut live = vec![0; 64 * 1024];
    let mut saved = vec![0; live.len()];
    for path in copied {
        if !folders.iter().any(|folder| path.parent() == Some(folder)) {
            return Ok(false);
        }
        let backup = copy_of(path);
        let before = stamp(path)?;
        let copy = stamp(&backup)?;
        if before.len != copy.len {
            return Ok(false);
        }
        let mut file = fs::File::open(path)?.take(before.len);
        let mut other = fs::File::open(&backup)?;
        while file.limit() != 0 {
            let count = file.read(&mut live)?;
            if count == 0 {
                return Ok(false);
            }
            other.read_exact(&mut saved[..count])?;
            if live[..count] != saved[..count] {
                return Ok(false);
            }
        }
        checked.push((path, before, backup, copy));
    }
    if !folders.iter().all(|folder| covered(folder, copied)) {
        return Ok(false);
    }
    for (path, before, backup, copy) in checked {
        if stamp(path)? != before || stamp(&backup)? != copy {
            return Ok(false);
        }
    }
    Ok(true)
}

pub(crate) fn verify(home: &Path, folders: &[PathBuf], copied: &[PathBuf]) -> Result<(), String> {
    if !unchanged(folders, copied)
        .map_err(|e| format!("Could not compare the database backup: {e}"))?
    {
        return Err("The databases changed during backup, so the trial was refused.".to_owned());
    }
    let copies = home.join(COPIES);
    rename_durably(&copies.join(CHECKING), &copies.join(VERIFIED), || {})
        .map_err(|e| format!("Could not confirm the database backup: {e}"))
}

pub(crate) fn cancel_unverified(home: &Path) -> Result<bool, String> {
    let copies = home.join(COPIES);
    let cancel = || {
        if !there(&copies)?.is_some_and(|kind| kind.is_dir()) || !is_file(&copies.join(MARK))? {
            return Err(io::Error::other(not_ours(&copies)));
        }
        let checking = copies.join(CHECKING);
        let cancelled = copies.join(CANCELLED);
        if there(&checking)?.is_some() {
            unless_missing(rename_durably(&checking, &cancelled, || {}))?;
        }
        let marked = |path: &Path| -> io::Result<bool> {
            Ok(there(path)?.is_some_and(|kind| kind.is_dir()))
        };
        match (marked(&cancelled)?, marked(&copies.join(VERIFIED))?) {
            (true, false) => Ok(true),
            (false, true) => Ok(false),
            _ => Err(io::Error::other("The backup check is inconclusive.")),
        }
    };
    cancel().map_err(|e| format!("Could not check the database backup: {e}"))
}

pub(crate) fn is_made(home: &Path, file: &Path, makes: &[String]) -> bool {
    let same = |made: PathBuf| {
        let mut names = file.file_name().zip(made.file_name()).into_iter();
        file.parent() == made.parent()
            && names.any(|(a, b)| a == b || !cfg!(target_os = "linux") && a.eq_ignore_ascii_case(b))
    };
    let named = |made: &String| SIDECARS.map(|suffix| home.join(format!("{made}{suffix}")));
    makes.iter().flat_map(named).any(same)
}

pub(crate) fn check_whole(copied: &[PathBuf], returning: usize) -> Result<(), String> {
    for (index, file) in copied.iter().enumerate() {
        let failed = |e: io::Error| format!("Could not read {}: {e}", file.display());
        let copy = copy_of(file);
        let is_back = index < returning && is_file(file).map_err(failed)?;
        if !is_back && !is_file(&copy).map_err(failed)? {
            return Err(format!(
                "The copy {} from before the update is missing, so nothing was started.",
                copy.display()
            ));
        }
    }
    Ok(())
}

pub(crate) fn put_back(
    home: &Path,
    folders: &[PathBuf],
    copied: &[PathBuf],
    makes: &[String],
    returning: usize,
    mut note: impl FnMut(usize) -> Result<(), String>,
) -> Result<(), String> {
    let failed = |file: &Path| {
        let file = file.display().to_string();
        move |e: io::Error| format!("Could not put back {file}: {e}")
    };
    check_whole(copied, returning)?;
    for folder in folders {
        for file in databases(folder)? {
            if !copied.contains(&file) && is_made(home, &file, makes) {
                Step::RemoveFile(&file).take().map_err(failed(&file))?;
            }
        }
    }
    for (index, file) in copied.iter().enumerate() {
        let copy = copy_of(file);
        if !is_file(&copy).map_err(failed(file))? {
            continue;
        }
        if index >= returning {
            note(index + 1)?;
        }
        Step::Rename {
            from: &copy,
            to: file,
        }
        .take()
        .map_err(failed(file))?;
    }
    for folder in folders {
        Step::Flush(folder)
            .take()
            .and_then(|()| discard(folder))
            .map_err(failed(folder))?;
    }
    Ok(())
}

fn is_file(path: &Path) -> io::Result<bool> {
    Ok(there(path)?.is_some_and(|there| there.is_file()))
}

pub(crate) fn discard(folder: &Path) -> io::Result<()> {
    let copies = folder.join(COPIES);
    if !is_ours(&copies)? {
        return Err(io::Error::other(not_ours(&copies)));
    }
    unless_missing(remove_tree(&copies, MARK))
}

fn copy_of(file: &Path) -> PathBuf {
    let folder = file.parent().unwrap_or(file);
    folder
        .join(COPIES)
        .join(file.file_name().unwrap_or_default())
}
