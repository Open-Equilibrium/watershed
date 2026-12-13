use std::collections::HashSet;
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};

use liquid_channel::{
    Failure, MAX_IMPORT_FILES, MAX_IMPORT_IMAGE, MAX_IMPORT_IMAGES, MAX_IMPORT_TEXT,
};
use liquid_core::{
    Actor, AreaId, AttachmentId, MarkdownFile, MarkdownImage, MarkdownItem, MarkdownLine, Media,
    Mutation, Origin, PageId, ViewId, chat_task_markers, markdown_images, markdown_of as copied,
    pasted_blocks, pasted_markdown as pasted, resolve_markdown_path,
};
use serde_json::{Value, json};

use super::replica::LiquidWorkspace;
use super::section::{BridgeParagraph, BridgeRun};
use super::workspace::{BridgeApplied, BridgeBlockKind, BridgeTextStyle, message};
use crate::channel::read_line;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeMarkdownFile {
    pub path: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeLeftOut {
    pub kind: BridgeBlockKind,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeExport {
    pub files: Vec<BridgeMarkdownFile>,
    pub left_out: Vec<BridgeLeftOut>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgePastedKind {
    Paragraph,
    Code,
    Math,
    Table,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgePasted {
    pub kind: BridgePastedKind,
    pub paragraph: BridgeParagraph,
    pub language: String,
    pub text: String,
}

fn line(paragraph: &BridgeParagraph) -> Result<MarkdownLine, String> {
    Ok(MarkdownLine {
        style: paragraph.style.to_core(),
        indent: paragraph.indent,
        runs: paragraph
            .runs
            .iter()
            .map(|run| {
                let marks = run
                    .marks
                    .iter()
                    .map(super::section::BridgeMark::to_core)
                    .collect::<Result<_, _>>()?;
                Ok((run.text.clone(), marks))
            })
            .collect::<Result<_, String>>()?,
    })
}

#[flutter_rust_bridge::frb(sync)]
pub fn markdown_of(paragraphs: Vec<BridgeParagraph>) -> Result<String, String> {
    let lines = paragraphs.iter().map(line).collect::<Result<Vec<_>, _>>()?;
    Ok(copied(&lines))
}

#[flutter_rust_bridge::frb(sync)]
pub fn pasted_markdown(text: String, ours: bool) -> Vec<BridgePasted> {
    pasted_items(pasted(&text, ours))
}

#[flutter_rust_bridge::frb(sync)]
pub fn chat_markdown(text: String) -> Vec<BridgePasted> {
    pasted_items(pasted_blocks(&text, true))
}

#[flutter_rust_bridge::frb(sync)]
pub fn chat_markdown_tasks(text: String) -> Vec<u32> {
    chat_task_markers(&text)
        .into_iter()
        .filter_map(|at| u32::try_from(at).ok())
        .collect()
}

fn pasted_items(items: Vec<MarkdownItem>) -> Vec<BridgePasted> {
    let empty = |style| BridgeParagraph {
        id: String::new(),
        style,
        indent: 0,
        runs: Vec::new(),
    };
    items
        .into_iter()
        .filter_map(|item| match item {
            MarkdownItem::Table(rows) => Some(BridgePasted {
                kind: BridgePastedKind::Table,
                paragraph: empty(BridgeTextStyle::Paragraph),
                language: String::new(),
                text: rows
                    .iter()
                    .map(|row| row.join("\t"))
                    .collect::<Vec<_>>()
                    .join("\n"),
            }),
            MarkdownItem::Line(line) => Some(BridgePasted {
                kind: BridgePastedKind::Paragraph,
                paragraph: BridgeParagraph {
                    id: String::new(),
                    style: BridgeTextStyle::of(line.style),
                    indent: line.indent,
                    runs: line
                        .runs
                        .iter()
                        .map(|(text, marks)| BridgeRun {
                            text: text.clone(),
                            marks: marks.iter().map(super::section::BridgeMark::of).collect(),
                        })
                        .collect(),
                },
                language: String::new(),
                text: String::new(),
            }),
            MarkdownItem::Code { language, text } => Some(BridgePasted {
                kind: BridgePastedKind::Code,
                paragraph: empty(BridgeTextStyle::Paragraph),
                language,
                text,
            }),
            MarkdownItem::Math(text) => Some(BridgePasted {
                kind: BridgePastedKind::Math,
                paragraph: empty(BridgeTextStyle::Paragraph),
                language: String::new(),
                text,
            }),
            _ => None,
        })
        .collect()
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
                return Err(files_over_cap());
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

fn files_over_cap() -> String {
    format!("Liquid imports at most {MAX_IMPORT_FILES} Markdown files at once (MAX_IMPORT_FILES).")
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
                return Err(files_over_cap());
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
        return Err("Liquid found no Markdown file there.".into());
    }
    Ok(found)
}

struct Image {
    path: PathBuf,
    media_type: &'static str,
    size: u64,
}

fn inside(disk: &Path, root: &Path) -> Option<Image> {
    let real = disk.canonicalize().ok()?;
    let media_type = image_type(&real)?;
    let meta = real.metadata().ok()?;
    if !meta.is_file() || meta.len() > MAX_IMPORT_IMAGE || !real.starts_with(root) {
        return None;
    }
    Some(Image {
        path: real,
        media_type,
        size: meta.len(),
    })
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
    let mut left = MAX_IMPORT_TEXT;
    loop {
        let record = read_record(reader)?;
        match record.kind.as_str() {
            "end" => break,
            "markdown" => {
                if files.len() >= MAX_IMPORT_FILES {
                    return Err(Failure::limit(
                        "limit",
                        format!(
                            "Liquid imports at most {MAX_IMPORT_FILES} Markdown files at once (MAX_IMPORT_FILES)."
                        ),
                        MAX_IMPORT_FILES,
                        Some("page import"),
                    ));
                }
                if record.bytes > left {
                    return Err(Failure::limit(
                        "limit",
                        format!(
                            "Liquid imports at most {MAX_IMPORT_TEXT} bytes of Markdown at once (MAX_IMPORT_TEXT)."
                        ),
                        MAX_IMPORT_TEXT as usize,
                        Some("page import"),
                    ));
                }
                left -= record.bytes;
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
            _ => {
                return Err(Failure::new(
                    "usage",
                    "The Markdown files come before the images.",
                ));
            }
        }
    }
    if files.is_empty() {
        return Err(Failure::new(
            "refused",
            "Liquid found no Markdown file there.",
        ));
    }
    Ok(files)
}

fn wanted_images(files: &[MarkdownFile]) -> Vec<(String, String)> {
    let mut wanted: Vec<(String, String)> = Vec::new();
    for file in files {
        for target in markdown_images(&file.text) {
            if let Some(path) = resolve_markdown_path(&file.path, &target)
                && image_type(Path::new(&path)).is_some()
                && !wanted
                    .iter()
                    .any(|(from, known)| *from == file.path && *known == path)
            {
                wanted.push((file.path.clone(), path));
            }
        }
    }
    wanted
}

impl LiquidWorkspace {
    pub fn import_markdown(
        &self,
        area: String,
        parent: Option<String>,
        paths: Vec<String>,
    ) -> Result<String, String> {
        let area = AreaId::parse(&area).ok_or("area is no area id")?;
        let parent = parent
            .map(|parent| PageId::parse(&parent).ok_or("parent is no page id"))
            .transpose()?;
        let actor = Actor::Person(self.state()?.workspace.owner().clone());
        self.import_markdown_paths(actor, Origin::Ui, area, parent, &paths)?
            .page
            .ok_or_else(|| "the import made no Page".into())
    }

    pub(crate) fn import_for(
        &self,
        actor: Actor,
        args: &Value,
        reader: &mut dyn BufRead,
        out: &mut dyn Write,
    ) -> Result<Value, Failure> {
        let under = args.get("under").and_then(Value::as_str);
        let mut changed = Vec::new();
        let (area, parent) = {
            let mut inner = self
                .state()
                .map_err(|error| Failure::new("stopped", error))?;
            let target = inner.workspace.import_target(&actor, under, &mut changed);
            inner.notify(&changed);
            target?
        };
        let files = receive_files(reader)?;
        let wanted = wanted_images(&files);
        let asked = json!({"wants": wanted.iter().map(|(from, path)| json!({"from": from, "path": path})).collect::<Vec<_>>()});
        writeln!(out, "{asked}")
            .and_then(|()| out.flush())
            .map_err(|error| Failure::new("failed", error.to_string()))?;
        let mut images = Vec::new();
        if let Err(error) = self.receive_images(reader, &wanted, &mut images) {
            self.forget_images(&images);
            return Err(error);
        }
        let applied = self
            .apply_import(actor, Origin::Cli, area, parent, files, images)
            .map_err(|error| Failure::new("refused", error))?;
        Ok(json!({"action": applied.action, "page": applied.page}))
    }

    fn receive_images(
        &self,
        reader: &mut dyn BufRead,
        wanted: &[(String, String)],
        images: &mut Vec<MarkdownImage>,
    ) -> Result<(), Failure> {
        let mut room = MAX_IMPORT_IMAGES;
        let mut seen = HashSet::new();
        loop {
            let record = read_record(reader)?;
            if record.kind == "end" {
                return Ok(());
            }
            if record.kind != "image"
                || !wanted
                    .iter()
                    .any(|(from, path)| *from == record.from && *path == record.path)
                || !seen.insert(record.path.clone())
            {
                return Err(Failure::new("usage", "Liquid asked for other images."));
            }
            if record.bytes > MAX_IMPORT_IMAGE {
                return Err(Failure::limit(
                    "limit",
                    format!("An image is at most {MAX_IMPORT_IMAGE} bytes (MAX_IMPORT_IMAGE)."),
                    MAX_IMPORT_IMAGE as usize,
                    Some("page import"),
                ));
            }
            if record.bytes > room {
                return Err(Failure::limit(
                    "limit",
                    format!(
                        "Liquid copies at most {MAX_IMPORT_IMAGES} bytes of images in one import (MAX_IMPORT_IMAGES)."
                    ),
                    MAX_IMPORT_IMAGES as usize,
                    Some("page import"),
                ));
            }
            room -= record.bytes;
            let media = self.image_from(reader, &record)?;
            images.push(MarkdownImage {
                path: record.path,
                media,
            });
        }
    }

    fn forget_images(&self, images: &[MarkdownImage]) {
        let copied: Vec<AttachmentId> = images
            .iter()
            .map(|image| image.media.attachment.clone())
            .collect();
        if !copied.is_empty()
            && let Ok(mut inner) = self.state()
        {
            let _ = inner.workspace.forget_unused(copied);
        }
    }

    fn image_from(&self, reader: &mut dyn BufRead, record: &Record) -> Result<Media, Failure> {
        let mut attachment = None;
        self.upload_with(
            &record.path,
            record.bytes,
            &mut Read::take(reader, record.bytes),
            |upload| {
                if upload.attachment.is_some() {
                    attachment = upload.attachment;
                }
                true
            },
        )
        .map_err(|error| Failure::new("refused", error))?;
        let Some(attachment) = attachment.as_deref().and_then(AttachmentId::parse) else {
            return Err(Failure::new(
                "refused",
                format!("Liquid could not keep {}", record.path),
            ));
        };
        let disk = Path::new(&record.path);
        let media_type = image_type(disk)
            .ok_or_else(|| Failure::new("usage", "Liquid asked for other images."))?;
        Ok(Media {
            name: name_of(disk).map_err(|error| Failure::new("usage", error))?,
            media_type: media_type.into(),
            attachment,
            size: record.bytes,
        })
    }

    pub(crate) fn import_markdown_paths(
        &self,
        actor: Actor,
        origin: Origin,
        area: AreaId,
        parent: Option<PageId>,
        paths: &[String],
    ) -> Result<BridgeApplied, String> {
        if self.read_only {
            return Err("a version is read-only".into());
        }
        let found = chosen(paths)?;
        let mut left = MAX_IMPORT_TEXT;
        let mut files = Vec::new();
        let mut wanted: Vec<(String, PathBuf, &Path)> = Vec::new();
        let mut seen = HashSet::new();
        for file in &found {
            let failed = |error: std::io::Error| format!("{}: {error}", file.disk.display());
            let size = std::fs::metadata(&file.disk).map_err(failed)?.len();
            if size > left {
                return Err(
                    "Liquid imports at most 64 MiB of Markdown at once (MAX_IMPORT_TEXT).".into(),
                );
            }
            left -= size;
            let mut bytes = Vec::new();
            std::fs::File::open(&file.disk)
                .and_then(|opened| opened.take(size).read_to_end(&mut bytes))
                .map_err(failed)?;
            let text = String::from_utf8_lossy(&bytes).into_owned();
            for target in markdown_images(&text) {
                if let Some(path) = resolve_markdown_path(&file.path, &target)
                    && seen.insert(path.clone())
                {
                    let disk = file.base.join(&path);
                    wanted.push((path, disk, &file.root));
                }
            }
            files.push(MarkdownFile {
                path: file.path.clone(),
                text,
            });
        }
        let mut sized = Vec::new();
        let mut room = MAX_IMPORT_IMAGES;
        for (path, disk, root) in wanted {
            let Some(real) = inside(&disk, root) else {
                continue;
            };
            if real.size > room {
                return Err(
                    "Liquid copies at most 1 GiB of images in one import (MAX_IMPORT_IMAGES)."
                        .into(),
                );
            }
            room -= real.size;
            sized.push((path, real));
        }
        let images = self.copy_images(sized)?;
        self.apply_import(actor, origin, area, parent, files, images)
    }

    fn copy_images(&self, wanted: Vec<(String, Image)>) -> Result<Vec<MarkdownImage>, String> {
        let mut images = Vec::new();
        for (path, real) in wanted {
            match self.image(&real) {
                Ok(Some(media)) => images.push(MarkdownImage { path, media }),
                Ok(None) => {}
                Err(error) => {
                    self.forget_images(&images);
                    return Err(error);
                }
            }
        }
        Ok(images)
    }

    fn apply_import(
        &self,
        actor: Actor,
        origin: Origin,
        area: AreaId,
        parent: Option<PageId>,
        files: Vec<MarkdownFile>,
        images: Vec<MarkdownImage>,
    ) -> Result<BridgeApplied, String> {
        let copied: Vec<AttachmentId> = images
            .iter()
            .map(|image| image.media.attachment.clone())
            .collect();
        let applied = self.apply_as(
            actor,
            origin,
            Mutation::ImportMarkdown {
                area,
                parent,
                files,
                images,
            },
        );
        if applied.is_err()
            && !copied.is_empty()
            && let Ok(mut inner) = self.state()
        {
            let _ = inner.workspace.forget_unused(copied);
        }
        applied
    }

    fn image(&self, image: &Image) -> Result<Option<Media>, String> {
        let mut attachment = None;
        self.add_file_with(image.path.to_string_lossy().into_owned(), |upload| {
            if upload.attachment.is_some() {
                attachment = upload.attachment;
            }
            true
        })?;
        let Some(attachment) = attachment.as_deref().and_then(AttachmentId::parse) else {
            return Ok(None);
        };
        Ok(Some(Media {
            name: name_of(&image.path)?,
            media_type: image.media_type.into(),
            attachment,
            size: image.size,
        }))
    }

    pub fn markdown_of_views(
        &self,
        page: String,
        first: String,
        last: String,
    ) -> Result<String, String> {
        let page = PageId::parse(&page).ok_or("page is no page id")?;
        let first = ViewId::parse(&first).ok_or("first is no Block id")?;
        let last = ViewId::parse(&last).ok_or("last is no Block id")?;
        self.state()?
            .workspace
            .markdown_of_views(&page, &first, &last)
            .map_err(message)
    }

    pub fn export_markdown(&self, page: String, subpages: bool) -> Result<BridgeExport, String> {
        let page = PageId::parse(&page).ok_or("page is no page id")?;
        let export = self
            .state()?
            .workspace
            .export_markdown(&page, subpages)
            .map_err(message)?;
        Ok(BridgeExport {
            files: export
                .files
                .into_iter()
                .map(|file| BridgeMarkdownFile {
                    path: file.path,
                    text: file.text,
                })
                .collect(),
            left_out: export
                .left_out
                .into_iter()
                .map(|left| BridgeLeftOut {
                    kind: BridgeBlockKind::of(left.kind),
                    name: left.name,
                })
                .collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{image_type, is_markdown};

    #[test]
    fn image_and_markdown_files_are_recognised_by_their_extension() {
        for (name, kind) in [
            ("shot.PNG", Some("image/png")),
            ("photo.jpeg", Some("image/jpeg")),
            ("logo.svg", Some("image/svg+xml")),
            ("scan.tiff", Some("image/tiff")),
            ("notes.txt", None),
            ("no-extension", None),
        ] {
            assert_eq!(image_type(Path::new(name)), kind, "{name}");
        }
        assert!(is_markdown(Path::new("README.MD")));
        assert!(!is_markdown(Path::new("README.txt")));
    }
}
