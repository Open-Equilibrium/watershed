use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};

use liquid_channel::Failure;
use liquid_core::{
    Actor, AreaId, AttachmentId, MarkdownFile, MarkdownImage, MarkdownItem, MarkdownLine, Media,
    Mutation, Origin, PageId, ViewId, markdown_images, markdown_of as copied,
    pasted_markdown as pasted, resolve_markdown_path,
};
use serde_json::{Value, json};

use super::replica::LiquidWorkspace;
use super::section::{BridgeParagraph, BridgeRun};
use super::workspace::{BridgeApplied, BridgeBlockKind, BridgeTextStyle, message};

const MAX_FILES: usize = 10_000;
const MAX_TEXT: u64 = 64 << 20;
const MAX_IMAGE: u64 = 256 << 20;
const MAX_IMAGES: u64 = 1 << 30;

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
    let empty = |style| BridgeParagraph {
        id: String::new(),
        style,
        indent: 0,
        runs: Vec::new(),
    };
    pasted(&text, ours)
        .into_iter()
        .filter_map(|item| match item {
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
            if found.len() >= MAX_FILES {
                return Err(format!(
                    "Liquid imports at most {MAX_FILES} Markdown files at once."
                ));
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
        } else if is_markdown(&real) {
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
    if !meta.is_file() || meta.len() > MAX_IMAGE || !real.starts_with(root) {
        return None;
    }
    Some(Image {
        path: real,
        media_type,
        size: meta.len(),
    })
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
        self.import(actor, Origin::Ui, area, parent, &paths)?
            .page
            .ok_or_else(|| "the import made no Page".into())
    }

    pub(crate) fn import_for(&self, actor: Actor, args: &Value) -> Result<Value, Failure> {
        let paths = args
            .get("paths")
            .and_then(Value::as_array)
            .ok_or_else(|| Failure::new("usage", "The argument paths is missing."))?
            .iter()
            .map(|path| {
                path.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| Failure::new("usage", "paths takes file paths"))
            })
            .collect::<Result<Vec<String>, Failure>>()?;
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
        let applied = self
            .import(actor, Origin::Cli, area, parent, &paths)
            .map_err(|error| Failure::new("refused", error))?;
        Ok(json!({"action": applied.action, "page": applied.page}))
    }

    fn import(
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
        let mut left = MAX_TEXT;
        let mut files = Vec::new();
        let mut wanted: Vec<(String, PathBuf, &Path)> = Vec::new();
        let mut seen = HashSet::new();
        for file in &found {
            let failed = |error: std::io::Error| format!("{}: {error}", file.disk.display());
            let size = std::fs::metadata(&file.disk).map_err(failed)?.len();
            if size > left {
                return Err("Liquid imports at most 64 MiB of Markdown at once.".into());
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
        let mut images = Vec::new();
        let mut room = MAX_IMAGES;
        for (path, disk, root) in wanted {
            let Some(real) = inside(&disk, root) else {
                continue;
            };
            if real.size > room {
                return Err("Liquid copies at most 1 GiB of images in one import.".into());
            }
            room -= real.size;
            if let Some(media) = self.image(&real)? {
                images.push(MarkdownImage { path, media });
            }
        }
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
