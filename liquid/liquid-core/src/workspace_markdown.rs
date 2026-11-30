use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use crate::markdown::{self, Item, Line};
use crate::store::Store;
use crate::workspace::{Loaded, Workspace, Written};
use crate::{
    AreaId, BlockId, BlockKind, Cell, Changed, Created, Document, Error, FieldKind, Layout, Media,
    Mutation, PageId, Place, TextMark, ViewId, section,
};

pub const PAGE_LINK: &str = "liquid://page/";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkdownFile {
    pub path: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkdownImage {
    pub path: String,
    pub media: Media,
}

pub fn resolve(file: &str, target: &str) -> Option<String> {
    let target = target.split(['#', '?']).next()?.replace("%20", " ");
    if target.is_empty() || target.contains("://") || target.starts_with('/') {
        return None;
    }
    let mut parts: Vec<&str> = file.split('/').collect();
    parts.pop();
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

fn stem(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.strip_suffix(".md")
        .or_else(|| name.strip_suffix(".markdown"))
        .unwrap_or(name)
}

fn key(path: &str) -> String {
    match path.rsplit_once('/') {
        Some((dir, _)) => format!("{dir}/{}", stem(path)),
        None => stem(path).to_string(),
    }
}

struct Node {
    title: String,
    file: Option<usize>,
}

fn tree(files: &[MarkdownFile]) -> BTreeMap<String, Node> {
    let mut nodes = BTreeMap::new();
    for (index, file) in files.iter().enumerate() {
        let key = key(&file.path);
        let mut parts: Vec<&str> = key.split('/').collect();
        parts.pop();
        let mut folder = String::new();
        for part in parts {
            if !folder.is_empty() {
                folder.push('/');
            }
            folder.push_str(part);
            nodes.entry(folder.clone()).or_insert_with(|| Node {
                title: part.to_string(),
                file: None,
            });
        }
        let node = nodes.entry(key.clone()).or_insert_with(|| Node {
            title: stem(&file.path).to_string(),
            file: None,
        });
        node.file = Some(index);
    }
    nodes
}

fn titled(items: &mut Vec<Item>) -> Option<String> {
    if let Some(Item::Line(line)) = items.first()
        && line.style == crate::TextStyle::Heading(1)
    {
        let title = line.text();
        items.remove(0);
        return Some(title);
    }
    None
}

struct Import<'a> {
    written: Written,
    pages: HashMap<String, PageId>,
    images: HashMap<&'a str, &'a Media>,
}

impl<S: Store> Workspace<S> {
    fn step(
        &mut self,
        mutation: &Mutation,
        written: &mut Written,
    ) -> Result<Option<Created>, Error> {
        let mut done = self.write(mutation)?;
        for (document, doc) in done.new.drain(..) {
            self.docs.insert(document, Loaded::new(doc, 0));
        }
        written.touched.append(&mut done.touched);
        written.changed.append(&mut done.changed);
        Ok(done.created)
    }

    pub(crate) fn write_import_markdown(
        &mut self,
        area: &AreaId,
        parent: Option<&PageId>,
        files: &[MarkdownFile],
        images: &[MarkdownImage],
    ) -> Result<Written, Error> {
        if files.is_empty() {
            return Err(Error::NotFound);
        }
        let mut import = Import {
            written: Written::new(Document::Area(area.clone()), Changed::Pages(area.clone())),
            pages: HashMap::new(),
            images: images
                .iter()
                .map(|image| (image.path.as_str(), &image.media))
                .collect(),
        };
        let nodes = tree(files);
        let mut contents: Vec<(PageId, usize, Vec<Item>)> = Vec::new();
        for (key, node) in &nodes {
            let mut items = node
                .file
                .map(|index| markdown::parse(&files[index].text))
                .unwrap_or_default();
            let title = titled(&mut items).unwrap_or_else(|| node.title.clone());
            let above = match key.rsplit_once('/') {
                Some((folder, _)) => import.pages.get(folder).cloned(),
                None => parent.cloned(),
            };
            let Some(Created::Page(page)) = self.step(
                &Mutation::CreatePage {
                    area: area.clone(),
                    parent: above,
                    title,
                },
                &mut import.written,
            )?
            else {
                return Err(Error::NotFound);
            };
            import
                .written
                .created
                .get_or_insert(Created::Page(page.clone()));
            import.pages.insert(key.clone(), page.clone());
            if let Some(index) = node.file {
                contents.push((page, index, items));
            }
        }
        for (page, index, items) in contents {
            self.fill_page(&page, &files[index].path, items, &mut import)?;
        }
        let mut written = import.written;
        written.touched.sort_by_key(Document::key);
        written.touched.dedup();
        Ok(written)
    }

    fn fill_page(
        &mut self,
        page: &PageId,
        path: &str,
        items: Vec<Item>,
        import: &mut Import,
    ) -> Result<(), Error> {
        let mut after: Option<ViewId> = None;
        let mut open: Option<BlockId> = None;
        for item in items {
            let line = match item {
                Item::Line(line) => Some(line),
                Item::Image { path: image, alt } => {
                    match resolve(path, &image).and_then(|at| import.images.get(at.as_str())) {
                        Some(media) => {
                            let (_, view) = self.created(
                                &Mutation::AddMediaBlock {
                                    page: page.clone(),
                                    after: after.clone(),
                                    name: if alt.is_empty() {
                                        media.name.clone()
                                    } else {
                                        alt
                                    },
                                    media_type: media.media_type.clone(),
                                    attachment: media.attachment.clone(),
                                },
                                &mut import.written,
                            )?;
                            (after, open) = (Some(view), None);
                            None
                        }
                        None => Some(Line {
                            style: crate::TextStyle::Paragraph,
                            runs: vec![(format!("![{alt}]({image})"), Vec::new())],
                        }),
                    }
                }
                Item::Break => {
                    open = None;
                    None
                }
                Item::Code { language, text } => {
                    let (block, view) =
                        self.text_block(page, after.as_ref(), BlockKind::Code, &text)?;
                    if !language.is_empty() {
                        self.step(
                            &Mutation::SetCodeLanguage {
                                page: page.clone(),
                                block: block.clone(),
                                language,
                            },
                            &mut import.written,
                        )?;
                    }
                    import
                        .written
                        .changed
                        .push(Changed::Block(page.clone(), block));
                    (after, open) = (Some(view), None);
                    None
                }
                Item::Math(text) => {
                    let (block, view) =
                        self.text_block(page, after.as_ref(), BlockKind::Math, &text)?;
                    import
                        .written
                        .changed
                        .push(Changed::Block(page.clone(), block));
                    (after, open) = (Some(view), None);
                    None
                }
                Item::Table(rows) => {
                    let view = self.table(page, after.as_ref(), rows, &mut import.written)?;
                    (after, open) = (Some(view), None);
                    None
                }
            };
            let Some(mut line) = line else { continue };
            for (_, marks) in &mut line.runs {
                for mark in marks.iter_mut() {
                    if let TextMark::Link(url) = mark
                        && let Some(target) = resolve(path, url)
                        && let Some(linked) = import.pages.get(&key(&target))
                    {
                        *url = format!("{PAGE_LINK}{linked}");
                    }
                }
            }
            let first = open.is_none();
            let block = match &open {
                Some(block) => block.clone(),
                None => {
                    let (block, view) = self.created(
                        &Mutation::AddSection {
                            page: page.clone(),
                            after: after.clone(),
                            text: String::new(),
                        },
                        &mut import.written,
                    )?;
                    import
                        .written
                        .changed
                        .push(Changed::Block(page.clone(), block.clone()));
                    after = Some(view);
                    open = Some(block.clone());
                    block
                }
            };
            let doc = self.page_doc(page)?;
            let text = crate::model::section_object(doc, block.as_str()).ok_or(Error::NotFound)?;
            section::append(doc, &text, &line, first)?;
        }
        Ok(())
    }

    fn created(
        &mut self,
        mutation: &Mutation,
        written: &mut Written,
    ) -> Result<(BlockId, ViewId), Error> {
        match self.step(mutation, written)? {
            Some(Created::Block { block, view }) => Ok((block, view)),
            _ => Err(Error::NotFound),
        }
    }

    fn table(
        &mut self,
        page: &PageId,
        after: Option<&ViewId>,
        rows: Vec<Vec<String>>,
        written: &mut Written,
    ) -> Result<ViewId, Error> {
        let (table, view) = self.created(
            &Mutation::AddDatabaseBlock {
                page: page.clone(),
                after: after.cloned(),
                name: "Table".into(),
                layout: Layout::Table,
            },
            written,
        )?;
        let mut rows = rows.into_iter();
        let header = rows.next().unwrap_or_default();
        let first = self
            .database(&table)?
            .and_then(|database| database.fields.first().map(|field| field.id.clone()))
            .ok_or(Error::NotFound)?;
        let mut fields = vec![first.clone()];
        for (index, name) in header.iter().enumerate() {
            if index == 0 {
                if !name.is_empty() {
                    self.step(
                        &Mutation::RenameField {
                            block: table.clone(),
                            field: first.clone(),
                            name: name.clone(),
                        },
                        written,
                    )?;
                }
                continue;
            }
            let Some(Created::Field(field)) = self.step(
                &Mutation::AddField {
                    block: table.clone(),
                    place: Place::Last,
                    name: name.clone(),
                    kind: FieldKind::Text,
                },
                written,
            )?
            else {
                return Err(Error::NotFound);
            };
            fields.push(field);
        }
        for cells in rows {
            let Some(Created::Row(row)) = self.step(
                &Mutation::AddRow {
                    block: table.clone(),
                    place: Place::Last,
                },
                written,
            )?
            else {
                return Err(Error::NotFound);
            };
            for (field, text) in fields.iter().zip(cells) {
                if text.is_empty() {
                    continue;
                }
                self.step(
                    &Mutation::SetCell {
                        block: table.clone(),
                        row: row.clone(),
                        field: field.clone(),
                        value: Cell::Text(text),
                    },
                    written,
                )?;
            }
        }
        Ok(view)
    }
}
