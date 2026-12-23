use std::io::Read;
use std::path::{Path, PathBuf};

use meta_harness_core::visible_name;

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

const DOWNLOAD_NAME_BYTES: usize = 200;
const DOWNLOAD_EXTENSION_BYTES: usize = 32;

fn last_part(name: &str) -> &str {
    name.rsplit(['/', '\\']).next().unwrap_or(name)
}

fn split_name(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(dot) if dot > 0 => name.split_at(dot),
        _ => (name, ""),
    }
}

pub(crate) fn download_name(name: &str) -> String {
    let edge = |c: char| c == '.' || c.is_whitespace();
    let name = visible_name(last_part(name).trim_matches(edge)).replace(':', "-");
    let (stem, extension) = match split_name(&name) {
        (_, extension) if extension.len() > DOWNLOAD_EXTENSION_BYTES => (&*name, ""),
        parts => parts,
    };
    let stem = &stem[..stem.floor_char_boundary(DOWNLOAD_NAME_BYTES - extension.len())];
    if stem.is_empty() {
        return "download".to_owned();
    }
    format!("{stem}{extension}")
}

pub(crate) fn save_download(
    downloads: &Path,
    name: &str,
    contents: impl Read,
) -> Result<PathBuf, String> {
    write_new(downloads, &download_name(name), contents, mark_from_outside)
}

#[cfg(target_os = "macos")]
fn mark_from_outside(file: &std::fs::File) -> std::io::Result<()> {
    use rustix::fs::{XattrFlags, fsetxattr};
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let mark = format!("0081;{now:08x};Liquid;");
    match fsetxattr(
        file,
        "com.apple.quarantine",
        mark.as_bytes(),
        XattrFlags::empty(),
    ) {
        Err(rustix::io::Errno::NOTSUP) => Ok(()),
        marked => Ok(marked?),
    }
}

#[cfg(not(target_os = "macos"))]
fn mark_from_outside(_: &std::fs::File) -> std::io::Result<()> {
    Ok(())
}

pub(crate) fn save_in(downloads: &Path, name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    write_new(downloads, last_part(name), bytes, |_| Ok(()))
}

fn write_new(
    downloads: &Path,
    name: &str,
    mut contents: impl Read,
    prepare: impl Fn(&std::fs::File) -> std::io::Result<()>,
) -> Result<PathBuf, String> {
    let (stem, extension) = split_name(name);
    let mut random = [0; 8];
    getrandom::fill(&mut random).map_err(|error| error.to_string())?;
    let unfinished = downloads.join(format!(".{:x}.partial", u64::from_ne_bytes(random)));
    let mut file = std::fs::File::create_new(&unfinished)
        .map_err(|error| format!("could not create {}: {error}", unfinished.display()))?;
    let saved = prepare(&file)
        .and_then(|()| std::io::copy(&mut contents, &mut file))
        .map_err(|error| format!("could not write {name}: {error}"))
        .and_then(|_| {
            first_free(downloads, stem, extension, |path| {
                publish(&unfinished, path)
            })
        });
    let _ = std::fs::remove_file(&unfinished);
    saved.map(|(path, ())| path)
}

fn publish(unfinished: &Path, path: &Path) -> std::io::Result<()> {
    use std::io::ErrorKind::{PermissionDenied, Unsupported};
    match std::fs::hard_link(unfinished, path) {
        Err(error) if matches!(error.kind(), PermissionDenied | Unsupported) => {
            std::fs::File::create_new(path)?;
            std::fs::rename(unfinished, path)
        }
        linked => linked,
    }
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeFilePart {
    pub size: i64,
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
