use std::io::Write;
use std::path::{Path, PathBuf};

use crate::api::git::BridgePathEntry;

pub(crate) fn save_contents(
    downloads: &Path,
    name: &str,
    file: &BridgeFileContents,
) -> Result<PathBuf, String> {
    if file.truncated {
        return Err(format!(
            "Could not save {name}: the file is too large to save in full, so nothing was saved."
        ));
    }
    save_in(downloads, name, file.text.as_bytes())
}

pub(crate) fn save_in(downloads: &Path, name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let (stem, extension) = match name.rfind('.') {
        Some(dot) if dot > 0 => name.split_at(dot),
        _ => (name, ""),
    };
    let (path, mut file) = first_free(downloads, stem, extension, |path| {
        std::fs::File::create_new(path)
    })?;
    file.write_all(bytes)
        .map_err(|error| format!("could not write {}: {error}", path.display()))?;
    Ok(path)
}

pub(crate) fn first_free<T>(
    folder: &Path,
    stem: &str,
    extension: &str,
    create: impl Fn(&Path) -> std::io::Result<T>,
) -> Result<(PathBuf, T), String> {
    let mut path = folder.join(format!("{stem}{extension}"));
    let mut number = 1;
    loop {
        match create(&path) {
            Ok(made) => return Ok((path, made)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => number += 1,
            Err(error) => return Err(format!("could not create {}: {error}", path.display())),
        }
        path = folder.join(format!("{stem} {number}{extension}"));
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeFileListing {
    pub entries: Vec<BridgePathEntry>,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeFileContents {
    pub path: String,
    pub text: String,
    pub truncated: bool,
    pub read_only: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeFileShell {
    pub folder: String,
    pub reveal: Option<String>,
    pub remote_targets: Vec<BridgeRemoteOpenTarget>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeRemoteOpenTarget {
    pub kind: String,
    pub host: String,
    pub username: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeFileAsset {
    pub mime_type: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BridgeTextSpan {
    pub start: i64,
    pub end: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeContentMatch {
    pub path: String,
    pub line: i64,
    pub text: String,
    pub spans: Vec<BridgeTextSpan>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeContentSearch {
    pub matches: Vec<BridgeContentMatch>,
    pub truncated: bool,
    pub regex_error: Option<String>,
}
