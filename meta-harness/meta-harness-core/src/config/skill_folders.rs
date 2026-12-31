use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

use super::homes::{failed, holds_text, is_link, remove, remove_link, write};
use super::kept::keep;

const SKILL: &str = "SKILL.md";

const MOST_FOLDERS: usize = 2000;

type Files = BTreeMap<String, String>;

pub(super) fn put_right(
    home: &Path,
    name: &str,
    files: &Files,
    written: &BTreeSet<String>,
) -> Result<(), String> {
    let folder = home.join("skills").join(name);
    if is_link(&folder) {
        remove_link(&folder)?;
    } else if !folder.is_dir() {
        keep(home, &folder)?;
    }
    std::fs::create_dir_all(&folder).map_err(|e| failed(&folder, &e))?;
    for path in written.iter().filter(|path| !files.contains_key(*path)) {
        remove_own(&folder, path)?;
    }
    for other in other_skills(&folder, files) {
        keep(home, &other)?;
    }
    for (path, text) in files {
        let parents = path.match_indices('/').map(|(at, _)| &path[..at]);
        for parent in parents.filter(|parent| !files.contains_key(*parent)) {
            let parent = folder.join(parent);
            if !is_folder(&parent) {
                keep(home, &parent)?;
            }
        }
        let file = folder.join(path);
        if is_folder(&file) {
            keep(home, &file)?;
        }
        write(&file, text)?;
    }
    Ok(())
}

pub(super) fn take_away(home: &Path, name: &str, written: &BTreeSet<String>) -> Result<(), String> {
    let folder = home.join("skills").join(name);
    if is_link(&folder) {
        return remove_link(&folder);
    }
    for path in written {
        remove_own(&folder, path)?;
    }
    remove_empty(&folder);
    keep(home, &folder)
}

pub(super) fn stands(folder: &Path, files: &Files) -> bool {
    match std::fs::symlink_metadata(folder) {
        Err(error) => error.kind() == std::io::ErrorKind::NotFound,
        Ok(meta) => {
            meta.is_dir()
                && files
                    .iter()
                    .all(|(path, text)| holds_text(&folder.join(path), text))
        }
    }
}

fn is_folder(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir())
}

fn remove_own(folder: &Path, path: &str) -> Result<(), String> {
    let mut parts = Path::new(path).components();
    let file = folder.join(path);
    let parents: Vec<&Path> = file
        .ancestors()
        .skip(1)
        .take_while(|parent| *parent != folder)
        .collect();
    if path.is_empty()
        || !parts.all(|part| matches!(part, Component::Normal(_)))
        || !is_folder(folder)
        || !parents.iter().all(|parent| is_folder(parent))
        || is_folder(&file)
    {
        return Ok(());
    }
    remove(&file)?;
    for parent in parents {
        if std::fs::remove_dir(parent).is_err() {
            break;
        }
    }
    Ok(())
}

fn remove_empty(folder: &Path) {
    if is_folder(folder) {
        for entry in entries(folder) {
            remove_empty(&entry.path());
        }
        let _ = std::fs::remove_dir(folder);
    }
}

fn entries(folder: &Path) -> impl Iterator<Item = std::fs::DirEntry> {
    std::fs::read_dir(folder).into_iter().flatten().flatten()
}

fn names_skill(entry: &std::fs::DirEntry) -> bool {
    entry.file_name().eq_ignore_ascii_case(SKILL)
}

fn other_skills(folder: &Path, files: &Files) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut folders = vec![folder.to_path_buf()];
    while let Some(current) = folders.pop() {
        for entry in entries(&current) {
            let path = entry.path();
            if is_folder(&path) {
                folders.push(path);
                continue;
            }
            let parts = path.strip_prefix(folder).unwrap_or(&path).iter();
            let name: Option<Vec<&str>> = parts.map(|part| part.to_str()).collect();
            let ours = name.is_some_and(|name| files.contains_key(&name.join("/")));
            if !ours && (names_skill(&entry) || is_link(&path) && leads_to_skill(folder, &path)) {
                found.push(path);
            }
        }
    }
    found
}

fn leads_to_skill(folder: &Path, link: &Path) -> bool {
    let folder = std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
    let mut seen = BTreeSet::new();
    let mut waiting = vec![link.to_path_buf()];
    while let Some(path) = waiting.pop() {
        let Ok(real) = std::fs::canonicalize(path) else {
            continue;
        };
        if !real.is_dir() || real.starts_with(&folder) || !seen.insert(real.clone()) {
            continue;
        }
        if seen.len() > MOST_FOLDERS {
            return true;
        }
        for entry in entries(&real) {
            if names_skill(&entry) {
                return true;
            }
            if entry.file_type().is_ok_and(|kind| !kind.is_file()) {
                waiting.push(entry.path());
            }
        }
    }
    false
}
