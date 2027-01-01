use std::collections::{BTreeMap, HashSet};
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};

use liquid_channel::{
    Failure, MAX_IMPORT_FILES, MAX_IMPORT_IMAGE, MAX_IMPORT_IMAGES, MAX_IMPORT_PAGES,
    MAX_IMPORT_PATH, MAX_IMPORT_TEXT, MAX_RESPONSE_BYTES, MAX_TABLE_FILE_BYTES,
};
use liquid_core::{
    Applied, AreaId, AttachmentId, Created, ImportedFile, MAX_SOURCE_FILE, MarkdownFile,
    MarkdownImage, Media, Mutation, Origin, PageId, Request, TableImport, markdown_images,
    resolve_markdown_path,
};
use serde_json::{Value, json};

use crate::api::replica::LiquidWorkspace;
use crate::channel::{Who, read_line};
use crate::given::given;
use crate::message::message;
use crate::mirror::Mirror;
use crate::state::{Door, Inner, READ_ONLY};

const NO_MARKDOWN: &str = "Liquid found no Markdown file there.";
const OTHER_IMAGES: &str = "Liquid asked for other images.";

fn over(limit: u64, refusal: String) -> Failure {
    let limit = usize::try_from(limit).unwrap_or(usize::MAX);
    Failure::limit("limit", refusal, limit, Some("page import"))
}

fn over_files() -> Failure {
    let files = format!("Liquid imports at most {MAX_IMPORT_FILES} Markdown files");
    over(
        MAX_IMPORT_FILES as u64,
        format!("{files} at once (MAX_IMPORT_FILES)."),
    )
}

fn over_text() -> Failure {
    let text = MAX_IMPORT_TEXT >> 20;
    over(
        MAX_IMPORT_TEXT,
        format!("Liquid imports at most {text} MiB of Markdown at once (MAX_IMPORT_TEXT)."),
    )
}

fn over_images() -> Failure {
    let images = MAX_IMPORT_IMAGES >> 30;
    over(
        MAX_IMPORT_IMAGES,
        format!("Liquid copies at most {images} GiB of images in one import (MAX_IMPORT_IMAGES)."),
    )
}

fn over_pages() -> Failure {
    let pages = format!("Liquid imports at most {MAX_IMPORT_PAGES} Pages at once");
    over(
        MAX_IMPORT_PAGES as u64,
        format!("{pages}, folders included (MAX_IMPORT_PAGES)."),
    )
}

fn over_path() -> Failure {
    over(
        MAX_IMPORT_PATH as u64,
        format!("A path in an import has at most {MAX_IMPORT_PATH} bytes (MAX_IMPORT_PATH)."),
    )
}

fn over_tables() -> Failure {
    let most = MAX_TABLE_FILE_BYTES;
    let told = format!(
        "Liquid imports at most {} MiB of tables at once (MAX_TABLE_FILE_BYTES).",
        most >> 20
    );
    Failure::limit("limit", told, most, Some("table import"))
}

fn over_wanted() -> Failure {
    let files = "These Markdown files name more images than Liquid can ask for at once";
    over(
        MAX_RESPONSE_BYTES as u64,
        format!("{files} (MAX_RESPONSE_BYTES)."),
    )
}

fn spend(left: &mut u64, size: u64, refusal: fn() -> Failure) -> Result<(), Failure> {
    *left = left.checked_sub(size).ok_or_else(refusal)?;
    Ok(())
}

fn is_markdown(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            extension.eq_ignore_ascii_case("md") || extension.eq_ignore_ascii_case("markdown")
        })
}

fn image_type(path: &Path) -> Option<&'static str> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match extension.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "heic" => "image/heic",
        "bmp" => "image/bmp",
        "tif" | "tiff" => "image/tiff",
        _ => return None,
    })
}

struct Found {
    disk: PathBuf,
    path: String,
    base: PathBuf,
    root: PathBuf,
}

fn name_of(path: &Path) -> Result<String, String> {
    path.file_name()
        .and_then(|name| name.to_str())
        .map(str::to_string)
        .ok_or_else(|| format!("{}: no usable name", path.display()))
}

fn walk(
    dir: &Path,
    path: &str,
    base: &Path,
    root: &Path,
    found: &mut Vec<Found>,
) -> Result<(), String> {
    let failed = |error: std::io::Error| format!("{}: {error}", dir.display());
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .map_err(failed)?
        .collect::<Result<_, _>>()
        .map_err(failed)?;
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        let disk = entry.path();
        let name = name_of(&disk)?;
        if name.starts_with('.') {
            continue;
        }
        let kind = entry.file_type().map_err(failed)?;
        let inner = format!("{path}/{name}");
        if kind.is_dir() {
            walk(&disk, &inner, base, root, found)?;
        } else if kind.is_file() && is_markdown(&disk) {
            if found.len() >= MAX_IMPORT_FILES {
                return Err(over_files().error);
            }
            found.push(Found {
                disk,
                path: inner,
                base: base.to_path_buf(),
                root: root.to_path_buf(),
            });
        }
    }
    Ok(())
}

fn chosen(paths: &[String]) -> Result<Vec<Found>, String> {
    let mut found = Vec::new();
    for chosen in paths {
        let disk = PathBuf::from(chosen);
        let failed = |error: std::io::Error| format!("{chosen}: {error}");
        let real = disk.canonicalize().map_err(failed)?;
        let base = real
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| real.clone());
        let name = name_of(&real)?;
        if real.is_dir() {
            walk(&real, &name, &base, &real, &mut found)?;
        } else if !real.is_file() {
            return Err(format!("{chosen} is not a regular file"));
        } else if is_markdown(&real) {
            if found.len() >= MAX_IMPORT_FILES {
                return Err(over_files().error);
            }
            found.push(Found {
                disk: real.clone(),
                path: name,
                base: base.clone(),
                root: base,
            });
        }
    }
    if found.is_empty() {
        return Err(NO_MARKDOWN.into());
    }
    Ok(found)
}

pub(crate) fn table_files(paths: &[String]) -> Result<TableImport, String> {
    let mut left = MAX_SOURCE_FILE;
    let mut files = Vec::with_capacity(paths.len());
    for path in paths {
        let failed = |error: std::io::Error| format!("{path}: {error}");
        let over = || {
            format!(
                "Liquid imports at most {} MiB at once.",
                MAX_SOURCE_FILE >> 20
            )
        };
        let disk = PathBuf::from(path).canonicalize().map_err(failed)?;
        if !disk.is_file() {
            return Err(format!("{path} is not a regular file"));
        }
        let mut bytes = Vec::new();
        std::fs::File::open(&disk)
            .and_then(|file| file.take(left + 1).read_to_end(&mut bytes))
            .map_err(failed)?;
        left = left.checked_sub(bytes.len() as u64).ok_or_else(over)?;
        files.push(ImportedFile {
            name: name_of(&disk)?,
            bytes,
        });
    }
    TableImport::of(files).map_err(message)
}

fn inside(disk: &Path, root: &Path) -> Option<(PathBuf, u64)> {
    let real = disk.canonicalize().ok()?;
    image_type(&real)?;
    let meta = real.metadata().ok()?;
    let copied = meta.is_file() && meta.len() <= MAX_IMPORT_IMAGE && real.starts_with(root);
    copied.then_some((real, meta.len()))
}

struct Record {
    kind: String,
    from: String,
    path: String,
    bytes: u64,
}

fn read_record(reader: &mut dyn BufRead) -> Result<Record, Failure> {
    let line = read_line(reader)?;
    let header: Value = serde_json::from_slice(&line)
        .map_err(|error| Failure::new("bad_request", format!("A record is no JSON: {error}.")))?;
    let text = |key: &str| header[key].as_str().unwrap_or_default().to_owned();
    Ok(Record {
        kind: text("kind"),
        from: text("from"),
        path: text("path"),
        bytes: header["bytes"].as_u64().unwrap_or_default(),
    })
}

fn receive_files(reader: &mut dyn BufRead) -> Result<Vec<MarkdownFile>, Failure> {
    let mut files: Vec<MarkdownFile> = Vec::new();
    let mut folders: HashSet<String> = HashSet::new();
    let mut left = MAX_IMPORT_TEXT;
    loop {
        let record = read_record(reader)?;
        match record.kind.as_str() {
            "end" => break,
            "markdown" => {}
            _ => {
                let order = "The Markdown files come before the images.";
                return Err(Failure::new("usage", order));
            }
        }
        if files.len() >= MAX_IMPORT_FILES {
            return Err(over_files());
        }
        if record.path.len() > MAX_IMPORT_PATH {
            return Err(over_path());
        }
        for (end, _) in record.path.match_indices('/') {
            folders.insert(record.path[..end].to_owned());
            if folders.len() + files.len() >= MAX_IMPORT_PAGES {
                return Err(over_pages());
            }
        }
        spend(&mut left, record.bytes, over_text)?;
        let mut body = Vec::new();
        Read::take(&mut *reader, record.bytes)
            .read_to_end(&mut body)
            .map_err(|error| Failure::new("bad_request", error.to_string()))?;
        if body.len() as u64 != record.bytes {
            return Err(Failure::new("bad_request", "The import ended early."));
        }
        files.push(MarkdownFile {
            path: record.path,
            text: String::from_utf8_lossy(&body).into_owned(),
        });
    }
    if files.is_empty() {
        return Err(Failure::new("refused", NO_MARKDOWN));
    }
    Ok(files)
}

fn wanted_images(files: &[MarkdownFile]) -> Result<Vec<(String, String)>, Failure> {
    let mut wanted = Vec::new();
    let mut left = MAX_RESPONSE_BYTES as u64;
    let mut asked = HashSet::new();
    for file in files {
        for target in markdown_images(&file.text) {
            if let Some(path) = resolve_markdown_path(&file.path, &target)
                && image_type(Path::new(&path)).is_some()
                && asked.insert(path.clone())
            {
                let bytes = json!({"from": file.path, "path": path}).to_string().len();
                spend(&mut left, bytes as u64 + 1, over_wanted)?;
                wanted.push((file.path.clone(), path));
            }
        }
    }
    Ok(wanted)
}

type Under = (AreaId, Option<PageId>);

impl Door {
    pub(crate) fn import_for(
        &self,
        who: &Who<'_>,
        args: &Value,
        reader: &mut dyn BufRead,
        out: &mut dyn Write,
    ) -> Result<Value, Failure> {
        self.import_within(who, args, reader, out, MAX_IMPORT_IMAGES)
    }

    pub(crate) fn import_within(
        &self,
        who: &Who<'_>,
        args: &Value,
        reader: &mut dyn BufRead,
        out: &mut dyn Write,
        room: u64,
    ) -> Result<Value, Failure> {
        let under = self.target(who, args)?;
        let files = receive_files(reader)?;
        let wanted = wanted_images(&files)?;
        let asked = json!({"wants": wanted.iter().map(|(from, path)| json!({"from": from, "path": path})).collect::<Vec<_>>()});
        writeln!(out, "{asked}")
            .and_then(|()| out.flush())
            .map_err(|error| Failure::new("failed", error.to_string()))?;
        let images = self.gathered(|images| self.receive_images(reader, &wanted, room, images))?;
        let applied = self.import(who, Origin::Cli, under, files, images, Vec::new())?;
        Ok(json!({"page": imported(&applied), "action": applied.action.mirror()}))
    }

    pub(crate) fn import_tables_for(
        &self,
        who: &Who<'_>,
        args: &Value,
        reader: &mut dyn BufRead,
    ) -> Result<Value, Failure> {
        self.step(who, |_, _| Ok(()))?;
        let refused = |error| Failure::new("refused", error);
        let wrong = |error: String| Failure::new("bad_request", error);
        let mut left = MAX_TABLE_FILE_BYTES as u64;
        let mut files = Vec::new();
        for file in args["files"].as_array().into_iter().flatten() {
            let (Some(name), Some(size)) = (file["name"].as_str(), file["bytes"].as_u64()) else {
                return Err(wrong("A file takes a name and its bytes.".into()));
            };
            spend(&mut left, size, over_tables)?;
            let mut bytes = Vec::new();
            Read::take(&mut *reader, size)
                .read_to_end(&mut bytes)
                .map_err(|error| wrong(error.to_string()))?;
            if bytes.len() as u64 != size {
                return Err(wrong("The import ended early.".into()));
            }
            let name = name_of(Path::new(name)).map_err(refused)?;
            files.push(ImportedFile { name, bytes });
        }
        if files.is_empty() {
            return Err(Failure::new("usage", "table import takes a .csv file."));
        }
        let import = TableImport::of(files)?;
        self.step(who, |inner, actor| {
            let mut changed = Vec::new();
            let told = (inner.workspace).agent_import(&actor, args, &import, &mut changed);
            inner.notify(&changed);
            told
        })
    }

    fn target(&self, who: &Who<'_>, args: &Value) -> Result<Under, Failure> {
        self.step(who, |inner, actor| {
            let mut changed = Vec::new();
            let target = inner.workspace.import_target(&actor, args, &mut changed);
            inner.notify(&changed);
            target
        })
    }

    fn receive_images(
        &self,
        reader: &mut dyn BufRead,
        wanted: &[(String, String)],
        mut room: u64,
        images: &mut Vec<MarkdownImage>,
    ) -> Result<(), Failure> {
        let asked: HashSet<(&str, &str)> = wanted
            .iter()
            .map(|(from, path)| (from.as_str(), path.as_str()))
            .collect();
        let mut seen = HashSet::new();
        loop {
            let Record {
                kind,
                from,
                path,
                bytes,
            } = read_record(reader)?;
            if kind == "end" {
                return Ok(());
            }
            let asked = asked.contains(&(from.as_str(), path.as_str()));
            if kind != "image" || !asked || !seen.insert(path.clone()) {
                return Err(Failure::new("usage", OTHER_IMAGES));
            }
            if bytes > MAX_IMPORT_IMAGE {
                let refusal =
                    format!("An image is at most {MAX_IMPORT_IMAGE} bytes (MAX_IMPORT_IMAGE).");
                return Err(over(MAX_IMPORT_IMAGE, refusal));
            }
            spend(&mut room, bytes, over_images)?;
            let mut source = Read::take(&mut *reader, bytes);
            let media = self
                .image(Path::new(&path), bytes, &mut source)
                .map_err(|error| Failure::new("refused", error))?;
            images.push(MarkdownImage { path, media });
        }
    }

    fn image(&self, path: &Path, size: u64, source: &mut dyn Read) -> Result<Media, String> {
        let name = name_of(path)?;
        let media_type = image_type(path).ok_or(OTHER_IMAGES)?.to_owned();
        let mut attachment = None;
        self.upload_with(&path.to_string_lossy(), size, source, |upload| {
            attachment = upload.attachment;
            true
        })?;
        Ok(Media {
            name,
            media_type,
            attachment: given(&attachment, "attachment")?,
            size,
        })
    }

    fn gathered<E>(
        &self,
        gather: impl FnOnce(&mut Vec<MarkdownImage>) -> Result<(), E>,
    ) -> Result<Vec<MarkdownImage>, E> {
        let mut images = Vec::new();
        match gather(&mut images) {
            Ok(()) => Ok(images),
            Err(error) => {
                self.forget(copies(&images));
                Err(error)
            }
        }
    }

    fn import(
        &self,
        who: &Who<'_>,
        origin: Origin,
        (area, parent): Under,
        files: Vec<MarkdownFile>,
        images: Vec<MarkdownImage>,
        roots: Vec<usize>,
    ) -> Result<Applied, Failure> {
        let copied = copies(&images);
        let import = Mutation::ImportMarkdown {
            area,
            parent,
            files,
            images,
            roots,
        };
        self.apply(who, origin, import)
            .inspect_err(|_| self.forget(copied))
    }

    fn apply(&self, who: &Who<'_>, origin: Origin, import: Mutation) -> Result<Applied, Failure> {
        self.step(who, |inner, actor| {
            let applied = inner.workspace.apply(Request {
                actor,
                origin,
                mutation: import,
            });
            let settled = inner.settle(applied);
            settled.map_err(|error| Failure::new("refused", message(error)))
        })
    }

    fn forget(&self, copied: Vec<AttachmentId>) {
        if !copied.is_empty()
            && let Ok(workspace) = self.open()
            && let Ok(mut inner) = workspace.state()
        {
            let _ = inner.workspace.forget_unused(copied);
            inner.wake_tidy();
        }
    }
}

impl LiquidWorkspace {
    pub(crate) fn import_paths(&self, under: Under, paths: &[String]) -> Result<Applied, String> {
        if self.read_only {
            return Err(READ_ONLY.into());
        }
        let found = chosen(paths)?;
        let mut left = MAX_IMPORT_TEXT;
        let mut files = Vec::new();
        let mut wanted = BTreeMap::new();
        let mut bases = BTreeMap::new();
        let mut roots = Vec::new();
        for file in found {
            let failed = |error: std::io::Error| format!("{}: {error}", file.disk.display());
            let size = std::fs::metadata(&file.disk).map_err(failed)?.len();
            spend(&mut left, size, over_text).map_err(|over| over.error)?;
            let mut bytes = Vec::new();
            std::fs::File::open(&file.disk)
                .and_then(|opened| opened.take(size).read_to_end(&mut bytes))
                .map_err(failed)?;
            let text = String::from_utf8_lossy(&bytes).into_owned();
            let mut seen = HashSet::new();
            for target in markdown_images(&text) {
                if let Some(path) = resolve_markdown_path(&file.path, &target)
                    && seen.insert(path.clone())
                    && let Some((disk, size)) = inside(&file.base.join(&path), &file.root)
                {
                    let (_, paths) = wanted.entry(disk).or_insert_with(|| (size, Vec::new()));
                    paths.push(MarkdownImage::in_file(files.len(), &path));
                }
            }
            roots.push(*bases.entry(file.base).or_insert(files.len()));
            files.push(MarkdownFile {
                path: file.path,
                text,
            });
        }
        let mut room = MAX_IMPORT_IMAGES;
        for (size, _) in wanted.values() {
            spend(&mut room, *size, over_images).map_err(|over| over.error)?;
        }
        let door = self.door();
        let images = door.gathered(|images| {
            for (disk, (size, paths)) in wanted {
                let failed = |error: std::io::Error| format!("{}: {error}", disk.display());
                let mut source = std::fs::File::open(&disk).map_err(failed)?;
                let media = door.image(&disk, size, &mut source)?;
                images.extend(paths.into_iter().map(|path| MarkdownImage {
                    path,
                    media: media.clone(),
                }));
            }
            Ok::<_, String>(())
        })?;
        let owner = |inner: &mut Inner| Ok(inner.owner());
        door.import(&owner, Origin::Ui, under, files, images, roots)
            .map_err(|failure| failure.error)
    }
}

fn copies(images: &[MarkdownImage]) -> Vec<AttachmentId> {
    let copies = images.iter().map(|image| image.media.attachment.clone());
    copies.collect()
}

pub(crate) fn imported(applied: &Applied) -> Option<String> {
    match &applied.created {
        Some(Created::Page(page)) => Some(page.to_string()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{Path, image_type};

    #[test]
    fn a_long_tiff_extension_is_a_picture_too() {
        assert_eq!(image_type(Path::new("scan.tiff")), Some("image/tiff"));
    }
}
