use std::collections::{BTreeMap, BTreeSet, HashMap};
use unicode_segmentation::UnicodeSegmentation;

use crate::database::LinkedRow;
use crate::role::Scope;
use crate::store::Store;
use crate::workspace_index::Linking;
use crate::{
    Actor, Area, BlockId, Changed, CommentId, Document, Error, Found, IndexEntry, IndexWrite,
    PageId, Permission, RowId, TextMark, Workspace, block_of, markdown, section,
    workspace_markdown,
};

const SENTENCE: usize = 200;
const BEFORE: usize = 80;
const EXAMPLES: usize = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum LinkKind {
    #[default]
    Field,
    Page,
    Row,
    Comment,
}

impl LinkKind {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Field => "field",
            Self::Page => "page",
            Self::Row => "row",
            Self::Comment => "comment",
        }
    }
}

#[derive(Default)]
pub struct LinkSource {
    pub id: String,
    pub title: String,
    pub kind: LinkKind,
    pub context: String,
    pub icon: String,
    pub sentence: String,
    pub start: usize,
    pub end: usize,
    pub block: String,
    pub offset: usize,
    pub author: Option<Actor>,
    pub count: usize,
    pub rows: Vec<RowId>,
}

#[derive(Default)]
pub struct LinkedFrom {
    pub count: usize,
    pub links: Vec<LinkSource>,
    pub(crate) more: bool,
}

pub(crate) struct Place {
    page: PageId,
    table: Option<BlockId>,
    comment: Option<CommentId>,
    blocks: Vec<String>,
    link: LinkSource,
}

impl Place {
    fn new(page: &PageId, kind: LinkKind, context: String) -> Self {
        Self {
            page: page.clone(),
            table: None,
            comment: None,
            blocks: Vec::new(),
            link: LinkSource {
                id: page.to_string(),
                kind,
                context,
                count: 1,
                ..LinkSource::default()
            },
        }
    }

    fn document(&self) -> Document {
        let page = self.page.clone();
        match self.comment {
            Some(_) => Document::Comments(page),
            None => Document::Page(page),
        }
    }
}

pub(crate) fn target(mark: &TextMark) -> Option<PageId> {
    match mark {
        TextMark::Link(url) => PageId::parse(workspace_markdown::linked_page(url)?),
        TextMark::Mention { target, .. } => crate::text_mention::page(target),
        _ => None,
    }
}

fn comment_lines(text: &str) -> impl Iterator<Item = markdown::Line> {
    markdown::comment(text).into_iter().filter_map(|item| {
        let markdown::Item::Line(mut line) = item else {
            return None;
        };
        for (text, marks) in std::mem::take(&mut line.runs) {
            if marks
                .iter()
                .any(|m| matches!(m, TextMark::Code | TextMark::Link(_)))
            {
                line.runs.push((text, marks));
                continue;
            }
            let mut start = 0;
            for (at, prefix) in text.match_indices(crate::PAGE_LINK) {
                let from = at + prefix.len();
                let id = text[from..]
                    .split(|c: char| !c.is_alphanumeric() && !matches!(c, '-' | '_'))
                    .next()?;
                let Some(page) = PageId::parse(id) else {
                    continue;
                };
                if start < at {
                    line.runs.push((text[start..at].into(), vec![]));
                }
                line.runs.push((
                    section::VALUE.into(),
                    vec![TextMark::mention(format!("page:{page}"))],
                ));
                start = from + id.len();
            }
            if start == 0 {
                line.runs.push((text, marks));
            } else if start < text.len() {
                line.runs.push((text[start..].into(), vec![]));
            }
        }
        Some(line)
    })
}

pub(crate) fn targets_in(text: &str) -> BTreeSet<PageId> {
    comment_lines(text)
        .flat_map(|line| line.runs)
        .flat_map(|(_, marks)| marks)
        .filter_map(|mark| target(&mark))
        .collect()
}

pub(crate) fn link_entry(
    id: &str,
    page: &PageId,
    table: Option<&BlockId>,
    targets: &BTreeSet<PageId>,
) -> IndexWrite {
    let others = targets.iter().filter(|target| *target != page);
    let text = others.map(PageId::as_str).collect::<Vec<_>>().join(" ");
    IndexWrite {
        found: Found::Link,
        id: id.to_owned(),
        entry: (!text.is_empty()).then(|| IndexEntry {
            page: Some(page.clone()),
            table: table.cloned(),
            text,
        }),
    }
}

fn utf16(text: &str) -> usize {
    text.encode_utf16().count()
}

impl LinkSource {
    fn line<'a>(
        &mut self,
        to: &PageId,
        runs: impl Iterator<Item = (&'a str, &'a [TextMark])>,
    ) -> bool {
        let mut text = String::new();
        let mut span = None;
        for (part, marks) in runs {
            let at = text.len();
            text.push_str(&section::shown_text(part, marks));
            if marks.iter().any(|mark| target(mark).as_ref() == Some(to)) {
                match &mut span {
                    None => span = Some((at, text.len())),
                    Some((_, end)) if *end == at => *end = text.len(),
                    _ => {}
                }
            }
            if span.is_none() {
                self.offset += utf16(part);
            }
        }
        let Some((start, end)) = span else {
            self.offset += 1;
            return false;
        };
        let Some((first, sentence)) = text
            .split_sentence_bound_indices()
            .find(|(i, s)| i + s.len() > start)
        else {
            return false;
        };
        let last = end.max(first + sentence.trim_end().len());
        let mut before = text[first..start].grapheme_indices(true).rev();
        let from = before.nth(BEFORE - 1).map_or(first, |(at, _)| first + at);
        let mut shown = text[from..last].grapheme_indices(true);
        let to = shown.nth(SENTENCE).map_or(last, |(at, _)| from + at);
        let cut = |cut: bool| if cut { "…" } else { "" };
        self.start = usize::from(from > first) + utf16(&text[from..start]);
        self.end = self.start + utf16(&text[start..end.min(to)]);
        self.sentence = format!("{}{}{}", cut(from > first), &text[from..to], cut(to < last));
        true
    }
}

impl<S: Store> Workspace<S> {
    pub fn linked_from(
        &mut self,
        reader: &Permission,
        to: &PageId,
        start: usize,
        limit: usize,
    ) -> Result<LinkedFrom, Error> {
        let mut found = LinkedFrom::default();
        let own = Scope::Page(to.clone());
        if !self.page_lives(to)? || !self.permission_allows(reader, &own)?.read {
            return Ok(found);
        }
        let fields = match self.row_of(to)? {
            Some((table, row)) => self.link_fields(reader, &table, &row, limit > 0)?,
            None => Vec::new(),
        };
        let mut places = self.linking_places(reader, to)?;
        found.count = fields.iter().map(|link| link.count).sum();
        found.more = fields.len() + places.len() > start.saturating_add(limit);
        if limit > 0 {
            self.title_rows(reader, &mut places);
            places.sort_by_cached_key(|place| {
                let (link, page) = (&place.link, place.page.clone());
                let title = link.title.to_lowercase();
                (link.kind, title, page, place.comment.clone())
            });
            let skipped = start.saturating_sub(fields.len());
            found.links = fields.into_iter().skip(start).take(limit).collect();
            let left = limit - found.links.len();
            for place in places.iter_mut().skip(skipped).take(left) {
                let read = self.visiting(place.document(), |w| w.find_link(reader, to, place));
                if read == Ok(true) {
                    found.links.push(std::mem::take(&mut place.link));
                }
            }
        }
        found.count += places.iter().filter(|place| self.reads(place)).count();
        Ok(found)
    }

    pub(crate) fn linked_anew(&mut self, writes: &[IndexWrite]) -> Result<Vec<Changed>, Error> {
        let mut linked = BTreeSet::new();
        for write in writes {
            if matches!(write.found, Found::Link | Found::Text) {
                let held = self.store.indexed(Found::Link, block_of(&write.id))?;
                let entry = write.entry.as_ref().filter(|_| write.found == Found::Link);
                let texts = held.iter().map(|(_, text)| text);
                let targets = texts.chain(entry.map(|entry| &entry.text));
                linked.extend(targets.flat_map(|text| text.split(' ')).map(PageId::stored));
            }
        }
        Ok(linked.into_iter().map(Changed::LinkedFrom).collect())
    }

    fn reads(&self, place: &Place) -> bool {
        let table = place.table.clone().map(Document::Table);
        !self.damaged.contains(&place.document())
            && table.is_none_or(|table| !self.damaged.contains(&table))
    }

    pub(crate) fn linking_places(
        &mut self,
        reader: &Permission,
        to: &PageId,
    ) -> Result<Vec<Place>, Error> {
        let mut places: BTreeMap<(PageId, Option<CommentId>), Place> = BTreeMap::new();
        let mut tables: HashMap<BlockId, Option<String>> = HashMap::new();
        let areas = self.areas()?;
        for hit in self.store.every_match(&[to.to_string()], Found::Link)? {
            let Some(page) = hit.page else { continue };
            let comment = self.commented()?.comment_at(&hit.id);
            let key = (page, comment);
            if let Some(place) = places.get_mut(&key) {
                place.blocks.push(hit.id);
                continue;
            }
            let Ok(holder) = self.live_row_page(&key.0) else {
                continue;
            };
            let shown = match &holder {
                Some(table) => {
                    if !tables.contains_key(table) {
                        let name = self.shown_table(reader, table).ok().flatten();
                        tables.insert(table.clone(), name);
                    }
                    let name = tables[table].clone();
                    name.map(|name| Place::new(&key.0, LinkKind::Row, name))
                }
                None => self.page_place(reader, &key.0, &areas).ok().flatten(),
            };
            let Some(mut place) = shown else { continue };
            if key.1.is_some() {
                place.link.kind = LinkKind::Comment;
            }
            place.table = holder;
            place.comment = key.1.clone();
            place.blocks.push(hit.id);
            places.insert(key, place);
        }
        Ok(places.into_values().collect())
    }

    fn shown_table(
        &mut self,
        reader: &Permission,
        table: &BlockId,
    ) -> Result<Option<String>, Error> {
        if self.table_template(table)?.is_some() || !self.shows_table(reader, table)? {
            return Ok(None);
        }
        self.table_name(table)
    }

    fn page_place(
        &mut self,
        reader: &Permission,
        page: &PageId,
        areas: &[Area],
    ) -> Result<Option<Place>, Error> {
        let scope = Scope::Page(page.clone());
        if !self.permission_allows(reader, &scope)?.read {
            return Ok(None);
        }
        for area in areas {
            if let Ok(Some(entry)) = self.page_entry(&area.id, page) {
                let mut place = Place::new(page, LinkKind::Page, area.name.clone());
                (place.link.title, place.link.icon) = (entry.title, entry.icon);
                return Ok(Some(place));
            }
        }
        Ok(None)
    }

    fn title_rows(&mut self, reader: &Permission, places: &mut [Place]) {
        let mut tables: HashMap<BlockId, HashMap<PageId, String>> = HashMap::new();
        for place in places {
            let Some(table) = &place.table else { continue };
            let names = tables
                .entry(table.clone())
                .or_insert_with(|| self.page_names(reader, table).unwrap_or_default());
            place.link.title = names.get(&place.page).cloned().unwrap_or_default();
        }
    }

    fn page_names(
        &mut self,
        reader: &Permission,
        table: &BlockId,
    ) -> Result<HashMap<PageId, String>, Error> {
        let index = self.table_index(table)?.1;
        let rows = index
            .rows
            .iter()
            .map(|row| (row.id.clone(), row.page_in(table)));
        let mut rows: HashMap<RowId, PageId> = rows.collect();
        let names = self.row_names(reader, table, None)?.into_iter();
        let names = names.filter_map(|(id, row)| Some((rows.remove(&id)?, called(&row))));
        Ok(names.collect())
    }

    fn find_link(
        &mut self,
        reader: &Permission,
        to: &PageId,
        place: &mut Place,
    ) -> Result<bool, Error> {
        let (page, link) = (&place.page, &mut place.link);
        if let Some(comment) = &place.comment {
            let Some(comment) = self.comment(page, comment)? else {
                return Ok(false);
            };
            link.author = Some(comment.author);
            link.block = comment.id.to_string();
            for mut line in comment_lines(&comment.text) {
                for mark in line.runs.iter_mut().flat_map(|(_, marks)| marks) {
                    if let TextMark::Mention { target, shown } = mark {
                        let mut hidden = Vec::new();
                        self.hide_mention(reader, target, &mut hidden)?;
                        *shown = self
                            .mention_title(target, &hidden)?
                            .unwrap_or_else(|| crate::section_value::HIDDEN.into());
                    }
                }
                if link.line(
                    to,
                    line.runs.iter().map(|(text, marks)| (&**text, &**marks)),
                ) {
                    return Ok(true);
                }
            }
            return Ok(false);
        }
        for block in self.text_blocks(page)? {
            if !place.blocks.iter().any(|known| known == block.as_str()) {
                continue;
            }
            link.block = block.to_string();
            link.offset = 0;
            let hidden = match self.hidden_values(reader, page, &block) {
                Ok(hidden) => hidden,
                Err(_) => {
                    let (formulas, targets) = self.section_references(page, &block)?;
                    formulas.into_iter().chain(targets).collect()
                }
            };
            let shown = self.legible_section(page, &block, &hidden)?;
            if shown.iter().any(|line| {
                let runs = line.runs.iter();
                link.line(to, runs.map(|run| (&*run.text, &*run.marks)))
            }) {
                return Ok(self.reads(place));
            }
        }
        Ok(false)
    }

    fn link_fields(
        &mut self,
        reader: &Permission,
        table: &BlockId,
        row: &RowId,
        named: bool,
    ) -> Result<Vec<LinkSource>, Error> {
        let mut links = Vec::new();
        let only = BTreeSet::from([row.clone()]);
        for source in self.link_dependents(table)? {
            let Ok(Some(title)) = self.shown_table(reader, &source) else {
                continue;
            };
            let Ok(Linking { cells, mut targets }) =
                self.linking_cells(&source, table, Some(&only))
            else {
                continue;
            };
            targets
                .entry(table.clone())
                .or_default()
                .insert(row.clone());
            let fields = self.database(&source)?.map(|database| database.fields);
            for field in fields.into_iter().flatten() {
                let own = |id: &RowId| source == *table && id == row;
                let rows = cells.iter().filter(|(of, id)| *of == field.id && !own(id));
                let rows: Vec<RowId> = rows.map(|(_, id)| id.clone()).collect();
                let Some(dest) = field.link.filter(|_| !rows.is_empty()) else {
                    continue;
                };
                if self.shown_table(reader, &dest)?.is_none() {
                    continue;
                }
                let mut link = LinkSource {
                    id: source.to_string(),
                    title: title.clone(),
                    context: field.name,
                    block: field.id.to_string(),
                    rows: targets.get(&dest).into_iter().flatten().cloned().collect(),
                    count: rows.len(),
                    ..LinkSource::default()
                };
                if named {
                    let shown = &rows[..rows.len().min(EXAMPLES)];
                    let names = self.row_names(reader, &source, Some(shown));
                    let names = names.unwrap_or_default();
                    let names = shown.iter().filter_map(|row| Some(called(names.get(row)?)));
                    link.sentence = names.collect::<Vec<_>>().join(", ");
                    if rows.len() > EXAMPLES {
                        let more = format!(", and {} more", rows.len() - EXAMPLES);
                        link.sentence.push_str(&more);
                    }
                }
                links.push(link);
            }
        }
        Ok(links)
    }
}

fn called(row: &LinkedRow) -> String {
    match &row.shown_id {
        Some(id) => format!("{id} {}", row.name),
        None => row.name.clone(),
    }
}
