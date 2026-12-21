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
    save_in(downloads, name, &file.text)
}

pub(crate) fn save_in(downloads: &Path, name: &str, text: &str) -> Result<PathBuf, String> {
    let (stem, extension) = match name.rfind('.') {
        Some(dot) if dot > 0 => name.split_at(dot),
        _ => (name, ""),
    };
    let (path, mut file) = first_free(downloads, stem, extension, |path| {
        std::fs::File::create_new(path)
    })?;
    file.write_all(text.as_bytes())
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

#[cfg(test)]
mod tests {
    use super::{save_contents, save_in};

    #[test]
    fn a_truncated_file_is_refused_and_nothing_is_written() {
        let dir = std::env::temp_dir().join(format!("liquid-truncated-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cut = super::BridgeFileContents {
            path: "big.log".to_owned(),
            text: "first part".to_owned(),
            truncated: true,
            read_only: false,
        };
        let error = save_contents(&dir, "big.log", &cut).unwrap_err();
        assert!(error.contains("big.log"), "{error}");
        assert!(error.contains("nothing was saved"), "{error}");
        assert!(!dir.join("big.log").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_saved_file_keeps_its_name_and_the_next_one_takes_a_free_name() {
        let dir = std::env::temp_dir().join(format!("liquid-save-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let first = save_in(&dir, "notes.md", "one").unwrap();
        let second = save_in(&dir, "notes.md", "two").unwrap();
        assert_eq!(first.file_name().unwrap(), "notes.md");
        assert_eq!(second.file_name().unwrap(), "notes 2.md");
        assert_eq!(std::fs::read_to_string(&first).unwrap(), "one");
        assert_eq!(std::fs::read_to_string(&second).unwrap(), "two");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
