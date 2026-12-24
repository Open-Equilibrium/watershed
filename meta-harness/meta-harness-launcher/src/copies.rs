use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::files::{Step, entries, is_placed, real_place, remove_tree, there, unless_missing};

pub const COPIES: &str = "before-update";
const MARK: &str = "copied-by-meta-harness";

pub(crate) fn databases(folder: &Path) -> Result<Vec<PathBuf>, String> {
    let failed = |e: io::Error| format!("Could not read {}: {e}", folder.display());
    let mut files = Vec::new();
    for entry in entries(folder).map_err(failed)? {
        if entry.file_name().to_string_lossy().contains(".sqlite")
            && entry.file_type().map_err(failed)?.is_file()
        {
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

pub(crate) fn copy(folders: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    let mut copied = Vec::new();
    for folder in folders {
        let files = databases(folder)?;
        copy_files(folder, &files)
            .map_err(|e| format!("Could not copy the databases in {}: {e}", folder.display()))?;
        copied.extend(files);
    }
    Ok(copied)
}

fn copy_files(folder: &Path, files: &[PathBuf]) -> io::Result<()> {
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
    Step::Flush(&copies).take()?;
    Step::Flush(folder).take()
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
    folders: &[PathBuf],
    copied: &[PathBuf],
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
            if !copied.contains(&file) {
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
