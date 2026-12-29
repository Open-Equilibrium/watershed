use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::files::{Step, entries, is_placed, real_place, remove_tree, there, unless_missing};

pub const COPIES: &str = "before-update";
pub const DATABASES: [&str; 3] = [
    "meta-harness.sqlite",
    "t3/userdata/statev2.sqlite",
    "t3/userdata/server-owner.sqlite",
];
const SIDECARS: [&str; 4] = ["", "-wal", "-shm", "-journal"];
const MARK: &str = "copied-by-meta-harness";

fn database_entry(entry: &fs::DirEntry) -> bool {
    entry
        .file_name()
        .to_string_lossy()
        .to_ascii_lowercase()
        .contains(".sqlite")
}

pub(crate) fn databases(folder: &Path) -> Result<Vec<PathBuf>, String> {
    let failed = |e: io::Error| format!("Could not read {}: {e}", folder.display());
    let mut files = Vec::new();
    for entry in entries(folder).map_err(failed)? {
        let kind = entry.file_type().map_err(failed)?;
        if database_entry(&entry) && !kind.is_dir() {
            let path = entry.path();
            if !kind.is_file() {
                return Err(format!(
                    "{} is not a plain file, so an update cannot copy it. Put the database itself \
                     there and update again.",
                    path.display()
                ));
            }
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

fn owner(installation: &Path) -> Vec<u8> {
    real_place(installation)
        .into_os_string()
        .into_encoded_bytes()
}

pub(crate) fn check_owner(folders: &[PathBuf], installation: &Path) -> Result<(), String> {
    for folder in folders {
        let copies = folder.join(COPIES);
        let marked = || fs::read(copies.join(MARK)).is_ok_and(|mark| mark == owner(installation));
        if !is_ours(&copies).unwrap_or(false) || !marked() {
            return Err(format!(
                "{} is no longer the folder with the copies this installation made. Another update \
                 of this data, or somebody, replaced it. If you moved it, put the folder itself \
                 back.",
                copies.display()
            ));
        }
    }
    Ok(())
}

pub(crate) fn copy(folders: &[PathBuf], installation: &Path) -> Result<Vec<PathBuf>, String> {
    let mut copied = Vec::new();
    for folder in folders {
        let files = databases(folder)?;
        copy_files(folder, &files, &owner(installation))
            .map_err(|e| format!("Could not copy the databases in {}: {e}", folder.display()))?;
        copied.extend(files);
    }
    Ok(copied)
}

fn copy_files(folder: &Path, files: &[PathBuf], owner: &[u8]) -> io::Result<()> {
    discard(folder)?;
    let copies = folder.join(COPIES);
    Step::CreateFolder(&copies).take()?;
    fs::set_permissions(&copies, fs::metadata(folder)?.permissions())?;
    let mark = copies.join(MARK);
    Step::Write {
        file: &mark,
        bytes: owner,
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
    Step::Flush(&copies).take()?;
    Step::Flush(folder).take()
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
                "The copy {} from before the update is missing.",
                copy.display()
            ));
        }
        if there(file)
            .map_err(failed)?
            .is_some_and(|there| there.is_dir())
        {
            return Err(format!(
                "{} is a folder now, so the database cannot go back there. Move it elsewhere.",
                file.display()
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
        for entry in entries(folder).map_err(failed(folder))? {
            let file = entry.path();
            let is_folder = entry.file_type().map_err(failed(&file))?.is_dir();
            if !is_folder && !copied.contains(&file) && is_made(home, &file, makes) {
                Step::RemoveFile(&file).take().map_err(failed(&file))?;
            }
        }
        Step::Flush(folder).take().map_err(failed(folder))?;
        let _ = discard(folder);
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
