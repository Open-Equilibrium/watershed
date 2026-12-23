use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use liquid_channel::{Failure, MAX_IMPORT_FILES, MAX_IMPORT_TEXT, Response};
use serde_json::{Value, json};

use crate::protocol::{Connection, failed, usage};

pub(super) struct Source {
    path: String,
    disk: PathBuf,
    bytes: u64,
    base: PathBuf,
    root: PathBuf,
}

pub(super) fn gather(paths: &[&str]) -> Result<Vec<Source>, Failure> {
    let mut sources = Vec::new();
    let mut left = MAX_IMPORT_TEXT;
    for &given in paths {
        let disk = fs::canonicalize(given).map_err(|error| usage(&format!("{given}: {error}")))?;
        let base = disk
            .parent()
            .ok_or_else(|| usage(&format!("{} has no usable name", disk.display())))?;
        let root = if disk.is_dir() { &disk } else { base };
        walk(&disk, base, root, &mut sources, &mut left)?;
    }
    if !paths.is_empty() && sources.is_empty() {
        return Err(usage("Liquid found no Markdown file there"));
    }
    Ok(sources)
}

fn walk(
    disk: &Path,
    base: &Path,
    root: &Path,
    sources: &mut Vec<Source>,
    left: &mut u64,
) -> Result<(), Failure> {
    let failed = |error: io::Error| usage(&format!("{}: {error}", disk.display()));
    let meta = disk.symlink_metadata().map_err(failed)?;
    let path = disk
        .strip_prefix(base)
        .ok()
        .and_then(Path::to_str)
        .ok_or_else(|| usage(&format!("{} has no usable name", disk.display())))?;
    if meta.is_dir() {
        let mut entries = fs::read_dir(disk)
            .map_err(failed)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(failed)?;
        entries.sort_by_key(fs::DirEntry::file_name);
        for entry in entries {
            if !entry.file_name().as_encoded_bytes().starts_with(b".") {
                walk(&entry.path(), base, root, sources, left)?;
            }
        }
        return Ok(());
    }
    let markdown = extension(disk, &["md", "markdown"]);
    if !meta.is_symlink() && !meta.is_file() && (markdown || root == base) {
        return Err(usage(&format!("{} is not a regular file", disk.display())));
    }
    if meta.is_file() && markdown {
        if sources.len() >= MAX_IMPORT_FILES {
            return Err(limit_failure(
                "Liquid imports at most MAX_IMPORT_FILES Markdown files at once",
                MAX_IMPORT_FILES,
            ));
        }
        if meta.len() > *left {
            return Err(limit_failure(
                "Liquid imports at most the Markdown of MAX_IMPORT_TEXT bytes at once",
                MAX_IMPORT_TEXT as usize,
            ));
        }
        *left -= meta.len();
        sources.push(Source {
            path: path.into(),
            disk: disk.into(),
            bytes: meta.len(),
            base: base.into(),
            root: root.into(),
        });
    }
    Ok(())
}

fn limit_failure(text: &str, limit: usize) -> Failure {
    Failure::limit(
        "limit",
        format!("{text}: {limit}."),
        limit,
        Some("page import"),
    )
}

fn extension(path: &Path, allowed: &[&str]) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| allowed.iter().any(|name| ext.eq_ignore_ascii_case(name)))
}

pub(super) fn exchange(
    connection: &mut Connection,
    sources: &[Source],
) -> Result<Option<Response>, Failure> {
    for source in sources {
        write_record(
            &mut connection.writer,
            None,
            &source.path,
            &source.disk,
            source.bytes,
        )?;
    }
    let end = b"{\"kind\":\"end\"}\n";
    connection.writer.write_all(end).map_err(failed)?;
    connection.writer.flush().map_err(failed)?;
    let wanted: Value = serde_json::from_str(&connection.answer()?)
        .map_err(|_| failed("Liquid's answer is no JSON."))?;
    if wanted.get("wants").is_none() {
        return serde_json::from_value(wanted)
            .map(Some)
            .map_err(|_| failed("Liquid's answer is no response."));
    }
    const IMAGES: &[&str] = &[
        "png", "jpg", "jpeg", "gif", "webp", "svg", "heic", "bmp", "tif", "tiff",
    ];
    let mut by_path = BTreeMap::new();
    for source in sources {
        by_path.entry(source.path.as_str()).or_insert(source);
    }
    for want in wanted["wants"].as_array().into_iter().flatten() {
        let (Some(from), Some(path)) = (want["from"].as_str(), want["path"].as_str()) else {
            continue;
        };
        let Some(source) = by_path.get(from) else {
            continue;
        };
        let Ok(disk) = source.base.join(path).canonicalize() else {
            continue;
        };
        if disk.starts_with(&source.root) && disk.is_file() && extension(Path::new(path), IMAGES) {
            let bytes = disk.metadata().map_err(failed)?.len();
            write_record(&mut connection.writer, Some(from), path, &disk, bytes)?;
        }
    }
    connection.writer.write_all(end).map_err(failed)?;
    connection.writer.flush().map_err(failed)?;
    Ok(None)
}

fn write_record(
    writer: &mut impl Write,
    from: Option<&str>,
    path: &str,
    disk: &Path,
    bytes: u64,
) -> Result<(), Failure> {
    let io_error = |error: io::Error| failed(format!("{}: {error}", disk.display()));
    let kind = if from.is_some() { "image" } else { "markdown" };
    let header = json!({"kind": kind, "from": from, "path": path, "bytes": bytes});
    writeln!(writer, "{header}").map_err(io_error)?;
    let file = File::open(disk).map_err(io_error)?;
    let meta = file.metadata().map_err(io_error)?;
    if !meta.is_file()
        || meta.len() != bytes
        || io::copy(&mut file.take(bytes), writer).map_err(io_error)? != bytes
    {
        return Err(failed(format!(
            "{} changed while it was read",
            disk.display()
        )));
    }
    Ok(())
}
