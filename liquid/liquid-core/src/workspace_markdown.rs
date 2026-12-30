use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::markdown::{self, Item, Line};
use crate::role::Scope;
use crate::store::Store;
use crate::value_link::linked;
use crate::workspace::{Loaded, Workspace, Written};
use crate::{
    Actor, AreaId, BlockId, BlockKind, Cell, Changed, Created, Document, Error, FieldKind, Layout,
    Media, Mutation, PageEntry, PageId, Permission, Place, RowId, SourceId, SourceList,
    SourceTabId, TextMark, View, ViewId, comment, conversation,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeftOut {
    pub kind: BlockKind,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Export {
    pub files: Vec<MarkdownFile>,
    pub left_out: Vec<LeftOut>,
}

#[derive(Clone, Copy)]
struct Reader<'a> {
    by: &'a Permission,
    held: bool,
}

impl<'a> From<&'a Permission> for Reader<'a> {
    fn from(by: &'a Permission) -> Self {
        Self { by, held: false }
    }
}

fn file_name(title: &str) -> String {
    let name: String = title
        .chars()
        .map(|ch| {
            if "/\\:*?\"<>|".contains(ch) || ch.is_control() {
                '-'
            } else {
                ch
            }
        })
        .collect();
    let name = name.trim().trim_start_matches('.');
    if name.is_empty() {
        "Untitled".into()
    } else {
        name.into()
    }
}

#[derive(Default)]
struct Names {
    files: HashSet<String>,
    folders: HashSet<String>,
}

struct TableText {
    names: Vec<String>,
    at: HashMap<RowId, usize>,
    rows: Vec<Vec<String>>,
}

impl TableText {
    fn lines(self) -> Vec<Vec<String>> {
        std::iter::once(self.names).chain(self.rows).collect()
    }
}

impl Names {
    fn free(base: String, taken: impl Fn(&str) -> bool) -> String {
        let mut path = base.clone();
        let mut count = 1;
        while taken(&path.to_lowercase()) {
            count += 1;
            path = format!("{base} {count}");
        }
        path
    }

    fn file(&mut self, folder: &str, title: &str) -> String {
        let path = Self::free(format!("{folder}{}", file_name(title)), |path| {
            let file = format!("{path}.md");
            self.files.contains(&file) || self.folders.contains(&file) || self.files.contains(path)
        });
        self.files.insert(format!("{}.md", path.to_lowercase()));
        self.folders.insert(path.to_lowercase());
        path
    }

    fn folder(&mut self, folder: &str, name: &str) -> String {
        let path = Self::free(format!("{folder}{}", file_name(name)), |path| {
            self.files.contains(path)
        });
        self.folders.insert(path.to_lowercase());
        format!("{path}/")
    }
}

pub(crate) fn linked_page(url: &str) -> Option<&str> {
    url.strip_prefix(PAGE_LINK)?.split('/').next()
}

fn linked_pages(items: &[Item]) -> impl Iterator<Item = &str> {
    items
        .iter()
        .filter_map(|item| match item {
            Item::Line(line) => Some(&line.runs),
            _ => None,
        })
        .flatten()
        .flat_map(|(_, marks)| marks)
        .filter_map(|mark| match mark {
            TextMark::Link(url) => linked_page(url),
            _ => None,
        })
}

fn relative(from: &str, to: &str) -> String {
    let from: Vec<&str> = from.split('/').collect();
    let to: Vec<&str> = to.split('/').collect();
    let dirs = &from[..from.len() - 1];
    let same = dirs.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let mut parts = vec![".."; dirs.len() - same];
    parts.extend(&to[same..]);
    parts.join("/")
}

fn value_text(value: &crate::Value) -> String {
    match value {
        crate::Value::Blank | crate::Value::Error(_) => String::new(),
        crate::Value::Number(number) => crate::formula::round15(*number).to_string(),
        crate::Value::Text(text) => text.clone(),
        crate::Value::Bool(done) => {
            if *done {
                "x".into()
            } else {
                String::new()
            }
        }
    }
}

pub const PAGE_LINK: &str = "liquid://page/";

pub fn block_link(page: &crate::PageId, block: &crate::BlockId) -> String {
    format!("{PAGE_LINK}{page}/{block}")
}

pub const SOURCE_LINK: &str = "liquid://source/";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceLink {
    pub source: SourceId,
    pub list: SourceList,
    pub tab: SourceTabId,
}

pub fn source_link(source: &SourceId, list: SourceList, tab: &SourceTabId) -> String {
    format!("{SOURCE_LINK}{source}/{}/{tab}", list.key())
}

pub fn source_reference(url: &str) -> Option<SourceLink> {
    let parts: Vec<&str> = url.strip_prefix(SOURCE_LINK)?.split('/').collect();
    let [source, list, tab] = parts[..] else {
        return None;
    };
    Some(SourceLink {
        source: SourceId::parse(source)?,
        list: SourceList::parse(list)?,
        tab: SourceTabId::parse(tab)?,
    })
}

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
    let lower = name.to_ascii_lowercase();
    [".md", ".markdown"]
        .into_iter()
        .find(|suffix| lower.ends_with(suffix))
        .map_or(name, |suffix| &name[..name.len() - suffix.len()])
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
    let mut counts: HashMap<String, usize> = HashMap::new();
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
        let mut free = key.clone();
        let count = counts.entry(key.clone()).or_insert(1);
        while nodes
            .get(&free)
            .is_some_and(|node: &Node| node.file.is_some())
        {
            *count += 1;
            free = format!("{key} {count}");
        }
        let node = nodes.entry(free).or_insert_with(|| Node {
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
    pub(crate) fn step(
        &mut self,
        mutation: &Mutation,
        written: &mut Written,
    ) -> Result<Option<Created>, Error> {
        let mut done = self.write(mutation, false)?;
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
        let mut last = crate::model::LastKeys::new();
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
            let (page, doc, mut made) =
                self.new_last_page(area, above.as_ref(), &title, &mut last)?;
            let document = Document::Page(page.clone());
            self.docs.insert(document, Loaded::new(doc, 0));
            import.written.touched.append(&mut made.touched);
            import.written.changed.append(&mut made.changed);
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
            self.fill_page(&page, &files[index].path, None, items, &mut import)?;
        }
        Ok(import.written)
    }

    pub(crate) fn fill_after(
        &mut self,
        page: &PageId,
        after: Option<ViewId>,
        items: Vec<Item>,
        written: &mut Written,
    ) -> Result<(), Error> {
        let mut import = Import {
            written: std::mem::take(written),
            pages: HashMap::new(),
            images: HashMap::new(),
        };
        self.fill_page(page, "", after, items, &mut import)?;
        *written = import.written;
        Ok(())
    }

    pub(crate) fn fill_before(
        &mut self,
        page: &PageId,
        place: (&ViewId, usize),
        items: Vec<Item>,
        written: &mut Written,
    ) -> Result<(), Error> {
        let (view, at) = place;
        let order = self.page(page)?.1;
        let block = order.view(view).ok_or(Error::NotFound)?.block.clone();
        if at == 0 {
            let after = order.above(view).map(|above| above.id.clone());
            written.changed.push(Changed::Block(page.clone(), block));
            return self.fill_after(page, after, items, written);
        }
        let split = Mutation::EditSection {
            page: page.clone(),
            block,
            edits: vec![crate::SectionEdit::Split {
                at,
                style: crate::TextStyle::Paragraph,
            }],
        };
        self.step(&split, written)?;
        let below = Mutation::BreakSection {
            page: page.clone(),
            view: view.clone(),
            at,
            id: None,
        };
        let (block, _) = self.created(&below, written)?;
        written.changed.push(Changed::Block(page.clone(), block));
        self.fill_after(page, Some(view.clone()), items, written)
    }

    pub(crate) fn title_as_read(&mut self, page: &PageId) -> Result<String, Error> {
        let area = self.area_of(page)?;
        match self.page_entry(&area, page)? {
            Some(entry) => Ok(entry.title),
            None => self.row_page_title(page)?.ok_or(Error::NotFound),
        }
    }

    pub(crate) fn page_markdown(
        &mut self,
        by: &Permission,
        page: &PageId,
    ) -> Result<(String, Vec<LeftOut>), Error> {
        let title = self.title_as_read(page)?;
        self.scanning(|w| {
            let mut left_out = Vec::new();
            let mut items = w.row_items(page, by.into(), &mut None)?;
            items.extend(w.page_items(page, by, &mut left_out)?);
            let mut ids = w.value_ids(page)?.into_iter();
            let items = items.into_iter().map(|item| match item {
                Item::Line(line) => Item::Line(linked(line, &mut ids)),
                item => item,
            });
            let items: Vec<Item> = items.collect();
            let text = markdown::write(Some(&title), &items, &|url| url.to_string());
            Ok((text, left_out))
        })
    }

    fn fill_page(
        &mut self,
        page: &PageId,
        path: &str,
        mut after: Option<ViewId>,
        items: Vec<Item>,
        import: &mut Import,
    ) -> Result<(), Error> {
        let mut lines: Vec<Line> = Vec::new();
        for item in items {
            let mut line = match item {
                Item::Line(line) => line,
                Item::Image { path: image, alt } => {
                    match resolve(path, &image).and_then(|at| import.images.get(at.as_str())) {
                        Some(media) => {
                            let media = (*media).clone();
                            self.write_lines(page, &mut after, &mut lines, &mut import.written)?;
                            let (_, view) = self.created(
                                &Mutation::AddMediaBlock {
                                    id: None,
                                    page: page.clone(),
                                    after: after.clone(),
                                    name: if alt.is_empty() { media.name } else { alt },
                                    media_type: media.media_type,
                                    attachment: media.attachment,
                                },
                                &mut import.written,
                            )?;
                            after = Some(view);
                            continue;
                        }
                        None => Line {
                            style: crate::TextStyle::Paragraph,
                            indent: 0,
                            runs: vec![(format!("![{alt}]({image})"), Vec::new())],
                        },
                    }
                }
                Item::Break => {
                    self.write_lines(page, &mut after, &mut lines, &mut import.written)?;
                    continue;
                }
                Item::Code { language, text, .. } => {
                    self.write_lines(page, &mut after, &mut lines, &mut import.written)?;
                    let (block, view) =
                        self.text_block(page, after.as_ref(), Some(&language), &text)?;
                    import
                        .written
                        .changed
                        .push(Changed::Block(page.clone(), block));
                    after = Some(view);
                    continue;
                }
                Item::Math(text) => {
                    self.write_lines(page, &mut after, &mut lines, &mut import.written)?;
                    let (block, view) = self.text_block(page, after.as_ref(), None, &text)?;
                    import
                        .written
                        .changed
                        .push(Changed::Block(page.clone(), block));
                    after = Some(view);
                    continue;
                }
                Item::Table(rows) => {
                    self.write_lines(page, &mut after, &mut lines, &mut import.written)?;
                    after = Some(self.table(page, after.as_ref(), rows, &mut import.written)?);
                    continue;
                }
            };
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
            lines.push(line);
        }
        self.write_lines(page, &mut after, &mut lines, &mut import.written)
    }

    pub(crate) fn write_lines(
        &mut self,
        page: &PageId,
        after: &mut Option<ViewId>,
        lines: &mut Vec<Line>,
        written: &mut Written,
    ) -> Result<(), Error> {
        if lines.is_empty() {
            return Ok(());
        }
        let (block, view) = self.lines_section(page, after.as_ref(), &std::mem::take(lines))?;
        written.changed.push(Changed::Block(page.clone(), block));
        *after = Some(view);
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
                id: None,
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
                    cells: Vec::new(),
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

impl<S: Store> Workspace<S> {
    pub(crate) fn write_markdown_body(
        &mut self,
        page: &PageId,
        text: &str,
    ) -> Result<Written, Error> {
        let mut import = Import {
            written: Written::views(page),
            pages: HashMap::new(),
            images: HashMap::new(),
        };
        let views = self.views(page, 0, usize::MAX)?;
        if let (Some(first), Some(last)) = (views.first(), views.last()) {
            self.step(
                &Mutation::RemoveViews {
                    page: page.clone(),
                    first: first.id.clone(),
                    last: last.id.clone(),
                },
                &mut import.written,
            )?;
        }
        self.fill_page(page, "", None, markdown::parse(text), &mut import)?;
        Ok(import.written)
    }

    pub fn export_markdown(&mut self, page: &PageId, subpages: bool) -> Result<Export, Error> {
        let reader = Reader {
            by: &Permission::Owner,
            held: true,
        };
        self.export_for(reader, page, subpages)
    }

    pub fn export_markdown_as(
        &mut self,
        by: &Permission,
        page: &PageId,
        subpages: bool,
    ) -> Result<Export, Error> {
        self.export_for(by.into(), page, subpages)
    }

    fn export_for(
        &mut self,
        reader: Reader,
        page: &PageId,
        subpages: bool,
    ) -> Result<Export, Error> {
        self.scanning(|w| w.export_of(reader, page, subpages))
    }

    fn export_of(
        &mut self,
        reader: Reader,
        page: &PageId,
        subpages: bool,
    ) -> Result<Export, Error> {
        let area = self.area_of(page)?;
        let all = self.pages(&area)?;
        let title = match all.iter().find(|entry| &entry.id == page) {
            Some(root) => root.title.clone(),
            None => self.row_page_title(page)?.ok_or(Error::NotFound)?,
        };
        let mut names = Names::default();
        let root = names.file("", &title);
        let mut paths = vec![(page.clone(), title, root)];
        let mut scheduled = HashSet::from([page.clone()]);
        let mut expanded: HashSet<BlockId> = HashSet::new();
        let mut children: HashMap<&PageId, Vec<&PageEntry>> = HashMap::new();
        for entry in &all {
            if let Some(parent) = &entry.parent {
                children.entry(parent).or_default().push(entry);
            }
        }
        let mut at = 0;
        while subpages && at < paths.len() {
            let (parent, _, path) = paths[at].clone();
            let folder = format!("{path}/");
            for child in children.get(&parent).into_iter().flatten() {
                if scheduled.insert(child.id.clone()) {
                    let path = names.file(&folder, &child.title);
                    paths.push((child.id.clone(), child.title.clone(), path));
                }
            }
            let shown = Document::Page(parent.clone());
            for (table, name) in self.visiting(shown, |w| w.shown_tables(&parent, reader.by))? {
                if !expanded.insert(table.clone()) {
                    continue;
                }
                let folder = names.folder(&folder, &name);
                for (row_page, title) in self.titled_row_pages(&table)? {
                    if scheduled.insert(row_page.clone()) {
                        let path = names.file(&folder, &title);
                        paths.push((row_page, title, path));
                    }
                }
            }
            at += 1;
        }
        let mut places: HashMap<String, String> = all
            .iter()
            .map(|entry| (entry.id.to_string(), file_name(&entry.title)))
            .collect();
        let exported: HashMap<String, String> = paths
            .iter()
            .map(|(id, _, path)| (id.to_string(), format!("{path}.md")))
            .collect();
        let mut export = Export {
            files: Vec::new(),
            left_out: Vec::new(),
        };
        let mut fields = None;
        for (id, title, path) in &paths {
            let left_out = &mut export.left_out;
            let mut items = self.visiting(Document::Page(id.clone()), |w| {
                let mut items = w.row_items(id, reader, &mut fields)?;
                items.extend(w.items_for(id, reader, left_out)?);
                Ok::<_, Error>(items)
            })?;
            if matches!(reader.by, Permission::Owner) {
                items.extend(comment::items(&self.comments(id)?));
            }
            for target in linked_pages(&items) {
                if !exported.contains_key(target)
                    && !places.contains_key(target)
                    && let Some(page) = PageId::parse(target)
                    && let Some(title) = self.readable_row_title(&page, reader.by)?
                {
                    places.insert(target.to_owned(), file_name(&title));
                }
            }
            let link = |url: &str| -> String {
                let Some(target) = linked_page(url) else {
                    return url.to_string();
                };
                match exported.get(target) {
                    Some(to) => relative(path, to),
                    None => format!(
                        "{}.md",
                        places.get(target).map_or("Untitled", String::as_str)
                    ),
                }
            };
            export.files.push(MarkdownFile {
                path: format!("{path}.md"),
                text: markdown::write(Some(title), &items, &link),
            });
        }
        Ok(export)
    }

    pub(crate) fn readable_row_title(
        &mut self,
        page: &PageId,
        by: &Permission,
    ) -> Result<Option<String>, Error> {
        let Some(table) = self.live_row_page(page)? else {
            return Ok(None);
        };
        if !self.permission_allows(by, &Scope::Table(table))?.read {
            return Ok(None);
        }
        self.row_page_title(page)
    }

    fn shown_tables(
        &mut self,
        page: &PageId,
        by: &Permission,
    ) -> Result<Vec<(BlockId, String)>, Error> {
        let mut tables: Vec<(BlockId, String)> = Vec::new();
        for view in self.views(page, 0, usize::MAX)? {
            if view.kind != BlockKind::Database {
                continue;
            }
            for table in view.tables() {
                if !tables.iter().any(|(known, _)| known == table)
                    && let Some(name) = self.table_name(table)?
                    && self
                        .permission_allows(by, &Scope::Table(table.clone()))?
                        .read
                {
                    tables.push((table.clone(), name));
                }
            }
        }
        Ok(tables)
    }

    fn row_items(
        &mut self,
        page: &PageId,
        reader: Reader,
        known: &mut Option<(BlockId, TableText)>,
    ) -> Result<Vec<Item>, Error> {
        let Some((table, row)) = self.row_of(page)? else {
            return Ok(Vec::new());
        };
        if known.as_ref().is_none_or(|(known, _)| *known != table) {
            *known = Some((table.clone(), self.table_text(&table, reader)?));
        }
        let Some((_, text)) = known else {
            return Ok(Vec::new());
        };
        Ok(match (text.names.get(1..), text.at.get(&row)) {
            (Some(names), Some(&at)) if !names.is_empty() => {
                vec![Item::Table(vec![
                    names.to_vec(),
                    text.rows[at][1..].to_vec(),
                ])]
            }
            _ => Vec::new(),
        })
    }

    pub fn markdown_of_views(
        &mut self,
        page: &PageId,
        first: &ViewId,
        last: &ViewId,
    ) -> Result<String, Error> {
        let views = self.views(page, 0, usize::MAX)?;
        let from = views
            .iter()
            .position(|view| &view.id == first)
            .ok_or(Error::NotFound)?;
        let to = views
            .iter()
            .position(|view| &view.id == last)
            .ok_or(Error::NotFound)?;
        if from > to {
            return Err(Error::OutOfRange);
        }
        let items = self.views_items(
            page,
            &views[from..=to],
            (&Permission::Owner).into(),
            &mut Vec::new(),
        )?;
        Ok(markdown::write(None, &items, &|url| url.to_string()))
    }

    pub(crate) fn page_items(
        &mut self,
        page: &PageId,
        by: &Permission,
        left_out: &mut Vec<LeftOut>,
    ) -> Result<Vec<Item>, Error> {
        self.items_for(page, by.into(), left_out)
    }

    fn items_for(
        &mut self,
        page: &PageId,
        reader: Reader,
        left_out: &mut Vec<LeftOut>,
    ) -> Result<Vec<Item>, Error> {
        let views = self.views(page, 0, usize::MAX)?;
        self.views_items(page, &views, reader, left_out)
    }

    fn views_items(
        &mut self,
        page: &PageId,
        views: &[View],
        reader: Reader,
        left_out: &mut Vec<LeftOut>,
    ) -> Result<Vec<Item>, Error> {
        let mut items = Vec::new();
        let mut previous = None;
        for view in views {
            if view.kind == BlockKind::Section && previous == Some(BlockKind::Section) {
                items.push(Item::Break);
            }
            items.extend(self.view_items(page, view, reader, left_out)?);
            previous = Some(view.kind.clone());
        }
        Ok(items)
    }

    fn view_items(
        &mut self,
        page: &PageId,
        view: &View,
        reader: Reader,
        left_out: &mut Vec<LeftOut>,
    ) -> Result<Vec<Item>, Error> {
        let mut items = Vec::new();
        match view.kind.clone() {
            BlockKind::Section => {
                let hidden = self.hidden_values(reader.by, page, &view.block)?;
                for paragraph in self.legible_section(page, &view.block, &hidden)? {
                    items.push(Item::Line(Line {
                        style: paragraph.style,
                        indent: paragraph.indent,
                        runs: paragraph
                            .runs
                            .into_iter()
                            .map(|run| (run.text, run.marks))
                            .collect(),
                    }));
                }
            }
            BlockKind::Code => {
                if let Some(code) = self.code(page, &view.block)? {
                    items.push(Item::Code {
                        language: code.language,
                        text: code.text,
                        closed: true,
                    });
                }
            }
            BlockKind::Math => {
                if let Some(text) = self.math(page, &view.block)? {
                    items.push(Item::Math(text));
                }
            }
            BlockKind::Embed => {
                if let Some((embed, _)) = self.embed(page, &view.block)? {
                    items.push(Item::Line(Line {
                        style: crate::TextStyle::Paragraph,
                        indent: 0,
                        runs: vec![(embed.name, vec![TextMark::Link(embed.address)])],
                    }));
                }
            }
            BlockKind::Database if view.joined.is_some() => {
                let (rows, incomplete) = self.joined_table_rows(page, view, reader.by)?;
                if !rows.is_empty() {
                    items.push(Item::Table(rows));
                }
                if incomplete {
                    left_out.push(LeftOut {
                        kind: BlockKind::Database,
                        name: view.title.clone(),
                    });
                }
            }
            BlockKind::Database => {
                if self
                    .permission_allows(reader.by, &Scope::Table(view.block.clone()))?
                    .read
                {
                    items.push(Item::Table(self.table_text(&view.block, reader)?.lines()));
                } else {
                    left_out.push(LeftOut {
                        kind: BlockKind::Database,
                        name: view.title.clone(),
                    });
                }
            }
            kind => {
                let name = match kind {
                    BlockKind::Media => self
                        .media(page, &view.block)?
                        .map(|media| media.name)
                        .unwrap_or_default(),
                    BlockKind::Conversation => {
                        conversation::title(self.page_doc(page)?, &view.block)
                    }
                    _ => view.title.clone(),
                };
                left_out.push(LeftOut { kind, name });
            }
        }
        Ok(items)
    }

    pub fn block_markdown(&mut self, page: &PageId, block: &BlockId) -> Result<String, Error> {
        let shown = self
            .views(page, 0, usize::MAX)?
            .into_iter()
            .find(|view| &view.block == block)
            .ok_or(Error::NotFound)?;
        let mut left_out = Vec::new();
        let items = self.view_items(page, &shown, (&Permission::Owner).into(), &mut left_out)?;
        if items.is_empty() {
            return Ok(left_out
                .into_iter()
                .next()
                .map(|left| left.name)
                .unwrap_or_default());
        }
        Ok(markdown::write(None, &items, &|url: &str| url.to_string()))
    }

    fn joined_table_rows(
        &mut self,
        page: &PageId,
        view: &View,
        by: &Permission,
    ) -> Result<(Vec<Vec<String>>, bool), Error> {
        let plan = self.joined_plan(by, page, &view.id)?;
        if plan.members.is_empty() {
            return Ok((Vec::new(), plan.shown.incomplete));
        }
        let columns: Vec<&crate::JoinedColumn> = plan
            .shown
            .columns
            .iter()
            .filter(|column| column.shown)
            .collect();
        let all = crate::RowQuery {
            sorts: Vec::new(),
            filters: Vec::new(),
            unit: crate::GroupUnit::default(),
            within: Vec::new(),
            start: 0,
            limit: usize::MAX,
            search: None,
            totals: Vec::new(),
            empty_groups: None,
        };
        let read = self.planned_rows(&plan, page, &all)?;
        let mut rows = vec![
            columns
                .iter()
                .map(|column| column.field.name.clone())
                .collect(),
        ];
        for shown in read.rows {
            let Some(member) = plan.members.iter().find(|member| member.id == shown.table) else {
                continue;
            };
            let text = |column: &&crate::JoinedColumn| {
                if column.field.id == crate::joined::table_column() {
                    let named = plan.shown.tables.iter().find(|table| table.id == member.id);
                    return named.map(|table| table.name.clone()).unwrap_or_default();
                }
                member
                    .native(&column.field.id)
                    .and_then(|native| member.database.field(native).ok())
                    .map(|field| shown_text(field, &shown.row, &shown.hidden))
                    .unwrap_or_default()
            };
            rows.push(columns.iter().map(text).collect());
        }
        Ok((rows, plan.shown.incomplete))
    }

    fn table_text(&mut self, table: &BlockId, reader: Reader) -> Result<TableText, Error> {
        let database = self.database(table)?;
        let hidden = match &database {
            Some(database) => self.hidden_fields(reader.by, table, database, &[])?,
            None => Vec::new(),
        };
        let fields = database.map(|database| database.fields).unwrap_or_default();
        let query = crate::RowQuery {
            sorts: Vec::new(),
            filters: Vec::new(),
            unit: crate::GroupUnit::default(),
            within: Vec::new(),
            start: 0,
            limit: usize::MAX,
            search: None,
            totals: Vec::new(),
            empty_groups: None,
        };
        let held = match reader.held {
            true => self.held_rows(&Actor::Person(self.owner().clone()), table)?,
            false => Vec::new(),
        };
        let mut at = HashMap::new();
        let mut rows = Vec::new();
        let read = self.rows_for(reader.by, table, &query)?.rows;
        for mut row in read {
            at.insert(row.id.clone(), rows.len());
            let kept = held.iter().find(|held| held.row == row.id);
            for (field, cell) in kept.into_iter().flat_map(|held| &held.cells) {
                if row.cell(field).is_none() {
                    row.cells.push((field.clone(), cell.clone()));
                }
            }
            rows.push(
                fields
                    .iter()
                    .map(|field| shown_text(field, &row, &hidden))
                    .collect(),
            );
            let first = rows
                .last_mut()
                .and_then(|row: &mut Vec<String>| row.first_mut());
            if let (Some(_), Some(first)) = (kept, first) {
                first.push_str(" (held back)");
            }
        }
        Ok(TableText {
            names: fields.into_iter().map(|field| field.name).collect(),
            at,
            rows,
        })
    }
}

fn shown_text(field: &crate::Field, row: &crate::Row, hidden: &[crate::FieldId]) -> String {
    if hidden.contains(&field.id) {
        return crate::section_value::HIDDEN.to_owned();
    }
    if let Some(value) = row.computed(&field.id) {
        return value_text(value);
    }
    if let Some((_, linked)) = row.links.iter().find(|(id, _)| *id == field.id) {
        return crate::database::joined(linked);
    }
    row.cell(&field.id)
        .map(|cell| cell.text(field))
        .unwrap_or_default()
}
