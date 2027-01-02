use std::ops::Range;

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use pulldown_cmark::{
    BlockQuoteKind, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd,
};

use crate::address_kind::on_the_web;
use crate::markdown_escape::{destination, escape};
use crate::markdown_limits::{MAX_DEPTH, Tables};
use crate::section::{MAX_INDENT, VALUE};
use crate::value_link::{VALUE_LINK, id_in};
use crate::{Callout, CalloutId, CalloutKind, TextMark, TextStyle};

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub style: TextStyle,
    pub indent: u8,
    pub callout: Option<Callout>,
    pub runs: Vec<(String, Vec<TextMark>)>,
}

impl Line {
    pub(crate) fn plain(text: &str) -> Self {
        Self {
            style: TextStyle::Paragraph,
            indent: 0,
            callout: None,
            runs: vec![(text.to_string(), Vec::new())],
        }
    }

    pub fn text(&self) -> String {
        self.runs.iter().map(|(text, _)| text.as_str()).collect()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Line(Line),
    Break,
    Code {
        language: String,
        text: String,
        closed: bool,
    },
    Math(String),
    Table(Vec<Vec<String>>),
    Image {
        path: String,
        alt: String,
    },
}

pub(crate) fn options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_MATH
}

fn local(url: &str) -> bool {
    !url.is_empty()
        && !url.starts_with('/')
        && !url.starts_with('#')
        && !url.contains("://")
        && !url.starts_with("mailto:")
        && !url.starts_with("data:")
}

pub(crate) fn front_matter(text: &str) -> Option<usize> {
    let opened = ["---\n", "---\r\n"];
    let mut at = opened.iter().find(|open| text.starts_with(*open))?.len();
    for line in text[at..].split_inclusive('\n') {
        at += line.len();
        if line.trim_end() == "---" {
            return Some(at);
        }
    }
    None
}

fn raw_lines(source: &str) -> Line {
    Line::plain(source.replace("\r\n", "\n").trim_end_matches('\n'))
}

pub fn images(text: &str) -> Vec<String> {
    parse(text)
        .into_iter()
        .filter_map(|item| match item {
            Item::Image { path, .. } => Some(path),
            _ => None,
        })
        .collect()
}

#[derive(Default)]
struct Named {
    marks: Vec<TextMark>,
    url: String,
    inside: usize,
    seen: bool,
}

impl Named {
    fn take(&mut self, event: &Event) -> bool {
        match event {
            Event::Start(tag) => {
                self.inside += 1;
                if let Some(mark) = mark_of(tag)
                    && !self.seen
                    && !self.marks.contains(&mark)
                {
                    self.marks.push(mark);
                }
            }
            Event::End(_) if self.inside == 0 => return true,
            Event::End(_) => self.inside -= 1,
            Event::Code(_) if !self.seen => {
                self.marks.push(TextMark::Code);
                self.seen = true;
            }
            _ => self.seen = true,
        }
        false
    }
}

fn mark_of(tag: &Tag) -> Option<TextMark> {
    match tag {
        Tag::Emphasis => Some(TextMark::Italic),
        Tag::Strong => Some(TextMark::Bold),
        Tag::Strikethrough => Some(TextMark::Strike),
        _ => None,
    }
}

#[derive(Default)]
pub(crate) struct Reader {
    cells_as_lines: bool,
    pub(crate) tables: Tables,
    pub(crate) plain: Vec<usize>,
    pasted: bool,
    literal: bool,
    chat: bool,
    marked: bool,
    skipping: usize,
    placed: bool,
    at: Range<usize>,
    pub(crate) items: Vec<Item>,
    spans: Vec<(Range<usize>, Vec<Part>)>,
    parts: Vec<Part>,
    line: Option<Line>,
    span: Option<Range<usize>>,
    marks: Vec<TextMark>,
    emphasis: usize,
    opened: Vec<usize>,
    lists: Vec<Option<u64>>,
    quotes: Vec<Option<Callout>>,
    callouts: usize,
    item_style: Option<TextStyle>,
    table: Option<Vec<Vec<String>>>,
    cell: Option<String>,
    code: Option<(String, String)>,
    code_end: Option<usize>,
    image: Option<(String, String, Range<usize>)>,
    named: Option<Named>,
    links: Vec<ValueLink>,
    tasks: Vec<usize>,
}

pub(crate) struct ValueLink {
    pub(crate) at: Range<usize>,
    pub(crate) id: String,
    pub(crate) in_text: bool,
    pub(crate) marks: Vec<TextMark>,
}

impl Reader {
    pub(crate) fn chat() -> Self {
        Self {
            chat: true,
            pasted: true,
            tables: Tables::chat(),
            ..Self::default()
        }
    }

    pub(crate) fn take(&mut self, body: &str, event: Event, range: std::ops::Range<usize>) {
        if self.skipping > 0 {
            match event {
                Event::Start(_) => self.skipping += 1,
                Event::End(_) => self.skipping -= 1,
                _ => {}
            }
            return;
        }
        if matches!(event, Event::Start(_)) && self.plain.binary_search(&range.start).is_ok() {
            self.raw(&body[range]);
            self.skipping = 1;
            return;
        }
        if self.pasted
            && !self.chat
            && !self.literal
            && let Event::Start(Tag::Link { dest_url, .. }) = &event
            && let Some(target) = dest_url.strip_prefix(MENTION).and_then(pasted_mention)
        {
            self.push(VALUE, Some(TextMark::mention(target)));
            self.skipping = 1;
            return;
        }
        if let Some(named) = &mut self.named {
            if named.take(&event)
                && let Some(Named { mut marks, url, .. }) = self.named.take()
            {
                if let Some(link) = self.links.last_mut() {
                    link.marks = marks[self.marks.len()..].to_vec();
                }
                marks.push(TextMark::Link(url));
                let outside = std::mem::replace(&mut self.marks, marks);
                self.push(VALUE, None);
                self.marks = outside;
            }
            return;
        }
        if let Event::Start(Tag::Link { dest_url, .. }) = &event
            && self.placed
            && let Some(id) = dest_url.strip_prefix(VALUE_LINK)
        {
            let in_text = self.cell.is_none() && self.image.is_none();
            self.links.push(ValueLink {
                at: self.at.clone(),
                id: id.to_owned(),
                in_text,
                marks: Vec::new(),
            });
            if in_text {
                self.named = Some(Named {
                    marks: self.marks.clone(),
                    url: dest_url.to_string(),
                    ..Named::default()
                });
                return;
            }
        }
        read(self, body, event, range);
    }

    fn style(&self) -> TextStyle {
        if let Some(style) = self.item_style {
            return style;
        }
        match self.quotes.last() {
            Some(None) => TextStyle::Quote,
            _ => TextStyle::Paragraph,
        }
    }

    fn callout(&self) -> Option<Callout> {
        self.quotes.iter().rev().flatten().next().cloned()
    }

    fn quote(&mut self, kind: Option<BlockQuoteKind>) {
        self.close();
        let kind = kind.map(|kind| match kind {
            BlockQuoteKind::Note => CalloutKind::Note,
            BlockQuoteKind::Tip => CalloutKind::Tip,
            BlockQuoteKind::Important => CalloutKind::Important,
            BlockQuoteKind::Warning => CalloutKind::Warning,
            BlockQuoteKind::Caution => CalloutKind::Caution,
        });
        self.callouts += 1;
        let id = CalloutId::stored(&self.callouts.to_string());
        self.quotes.push(kind.map(|kind| Callout { kind, id }));
    }

    fn depth(&self) -> u8 {
        let deepest = if self.placed { u8::MAX } else { MAX_INDENT };
        let nested = self.lists.len().saturating_sub(1);
        u8::try_from(nested).map_or(deepest, |level| level.min(deepest))
    }

    fn open(&mut self) {
        if self.line.is_none() {
            self.line = Some(Line {
                style: self.style(),
                indent: self.depth(),
                callout: self.callout(),
                runs: Vec::new(),
            });
        }
    }

    fn add(&mut self, item: Item) {
        if self.placed {
            let span = self.span.take().unwrap_or_else(|| self.at.clone());
            let parts = std::mem::take(&mut self.parts);
            self.spans.push((span, parts));
        }
        self.items.push(item);
    }

    pub(crate) fn close(&mut self) {
        if let Some(mut line) = self.line.take() {
            if self.chat && listed(line.style) {
                if self.marked {
                    line.style = TextStyle::Paragraph;
                    line.indent = (line.indent + 1).min(MAX_INDENT);
                }
                self.marked = true;
            }
            self.add(Item::Line(line));
        }
        self.span = None;
    }

    fn drop_blank(&mut self) {
        let task = matches!(
            self.line,
            Some(Line {
                style: TextStyle::Todo { .. },
                ..
            })
        );
        if self.chat && task && !self.marked {
            self.close();
        }
        self.line = None;
        self.span = None;
        self.parts.clear();
    }

    fn push(&mut self, text: &str, extra: Option<TextMark>) {
        if let Some(cell) = &mut self.cell {
            cell.push_str(text);
            return;
        }
        if let Some((_, alt, _)) = &mut self.image {
            alt.push_str(text);
            return;
        }
        self.open();
        if self.placed {
            let start = self.span.as_ref().map_or(self.at.start, |span| span.start);
            self.span = Some(start..self.at.end);
            let end = self.parts.last().map_or(0, |part| part.text.end);
            self.parts.push(Part {
                text: end..end + text.len(),
                at: self.at.clone(),
            });
        }
        let mut marks = self.marks.clone();
        if let Some(mark) = extra
            && !marks.contains(&mark)
        {
            marks.push(mark);
        }
        marks.retain(|mark| self.placed || id_in(mark).is_none());
        let line = self.line.as_mut().expect("an open line");
        match line.runs.last_mut() {
            Some((last, same)) if *same == marks => last.push_str(text),
            _ => line.runs.push((text.to_string(), marks)),
        }
    }

    pub(crate) fn raw(&mut self, source: &str) {
        self.close();
        let mut line = raw_lines(source);
        line.style = self.style();
        line.callout = self.callout();
        if self.placed {
            self.parts = vec![Part {
                text: 0..line.text().len(),
                at: self.at.clone(),
            }];
            self.span = Some(self.at.clone());
        }
        self.line = Some(line);
        self.close();
    }
}

pub(crate) fn comment(text: &str) -> Vec<Item> {
    let mut protected = String::new();
    let mut at = 0;
    for (range, url, _) in crate::mention::comment_ranges(text) {
        if !text[range.clone()].starts_with(['h', 'H']) {
            continue;
        }
        protected.push_str(&text[at..range.start]);
        protected.push('<');
        protected.push_str(&url.replace('|', "%7C"));
        protected.push('>');
        at = range.end;
    }
    protected.push_str(&text[at..]);
    read_all(
        &protected,
        Reader {
            cells_as_lines: true,
            ..Reader::default()
        },
    )
    .items
}

pub fn parse(text: &str) -> Vec<Item> {
    read_all(text, Reader::default()).items
}

#[derive(Clone, Debug)]
struct Part {
    text: Range<usize>,
    at: Range<usize>,
}

pub(crate) struct Placed {
    pub(crate) item: Item,
    pub(crate) at: Range<usize>,
    parts: Vec<Part>,
}

impl Placed {
    pub(crate) fn source_of(&self, text: usize) -> Option<usize> {
        let next = self.parts.partition_point(|part| part.text.end <= text);
        let part = self.parts.get(next)?;
        let inside = text.checked_sub(part.text.start)?;
        (part.at.len() == part.text.len()).then_some(part.at.start + inside)
    }
}

type TakeMention<'a> = dyn FnMut(usize, &mut String, &str) -> bool + 'a;

fn read_placed(text: &str, take: Option<&mut TakeMention>) -> Reader {
    let reader = Reader {
        placed: true,
        ..Reader::default()
    };
    read_from(text, 0, reader, take)
}

pub(crate) fn value_links(text: &str) -> Vec<ValueLink> {
    read_placed(text, None).links
}

#[cfg(test)]
pub(crate) fn text_items(text: &str) -> Vec<Placed> {
    text_with_mentions(text, |_, _, _| false)
}

pub(crate) fn text_with_mentions(
    text: &str,
    mut take: impl FnMut(usize, &mut String, &str) -> bool,
) -> Vec<Placed> {
    let reader = read_placed(text, Some(&mut take));
    let Reader { items, spans, .. } = reader;
    let items = items.into_iter().zip(spans);
    let items = items.map(|(item, (at, mut parts))| {
        let item = without_image(item);
        if let Item::Line(line) = &item {
            let shown = line.text();
            for part in &mut parts {
                let shown = &shown[part.text.clone()];
                let source = &text[part.at.clone()];
                if shown == VALUE && source.len() > VALUE.len() {
                    part.at.end = part.at.start + VALUE.len();
                    continue;
                }
                let inside = source.find(shown).or_else(|| code_inside(source, shown));
                if let Some(start) = inside.map(|start| part.at.start + start) {
                    part.at = start..start + shown.len();
                }
            }
        }
        Placed { item, at, parts }
    });
    items.collect()
}

fn code_inside(source: &str, shown: &str) -> Option<usize> {
    let fence = source.len() - source.trim_start_matches('`').len();
    let inside = source.get(fence..source.len().checked_sub(fence)?)?;
    let pad = (inside.len().checked_sub(shown.len())?) / 2;
    let same = |(a, b): (u8, u8)| a == b || a == b'\n' && b == b' ';
    let shows =
        |inside: &str| inside.len() == shown.len() && inside.bytes().zip(shown.bytes()).all(same);
    let inside = inside.get(pad..inside.len() - pad)?;
    (fence > 0 && pad < 2 && shows(inside)).then_some(fence + pad)
}

fn without_image(item: Item) -> Item {
    match item {
        Item::Image { path, alt } => Item::Line(Line::plain(&format!("![{alt}]({path})"))),
        item => item,
    }
}

const MENTION: &str = "liquid://mention/";

fn pasted_mention(target: &str) -> Option<String> {
    if let Some(raw) = target.strip_prefix("agent:") {
        let target = String::from_utf8(URL_SAFE_NO_PAD.decode(raw).ok()?).ok()?;
        let (path, name) = crate::text_mention::agent(&target)?;
        return crate::text_mention::named(path, name);
    }
    crate::text_mention::valid(target).then(|| target.into())
}

pub fn clipboard(mut items: Vec<Item>) -> (String, String) {
    let mut found = false;
    for item in &mut items {
        let Item::Line(line) = item else { continue };
        for (text, mut marks) in std::mem::take(&mut line.runs) {
            if let Some((target, _)) = crate::text_mention::in_marks(&marks) {
                let link = TextMark::Link(if target.starts_with("agent:") {
                    format!("{MENTION}agent:{}", URL_SAFE_NO_PAD.encode(target))
                } else {
                    format!("{MENTION}{target}")
                });
                marks.retain(|m| !matches!(m, TextMark::Link(_)));
                marks.push(link);
                line.runs
                    .extend(text.chars().map(|ch| (ch.into(), marks.clone())));
                found = true;
            } else {
                line.runs.push((text, marks));
            }
        }
    }
    let own = write(None, &items, &str::to_owned);
    if !found {
        return (own.clone(), own);
    }
    let public = write(None, &items, &|url| {
        if url.starts_with(MENTION) {
            String::new()
        } else {
            url.into()
        }
    });
    (public, own)
}

pub fn paste(text: &str, ours: bool) -> Vec<Item> {
    let reader = Reader {
        literal: !ours,
        pasted: true,
        ..Reader::default()
    };
    blocks(text, reader)
        .flat_map(|item| match item {
            Item::Table(rows) => table(&rows)
                .lines()
                .map(|row| Item::Line(Line::plain(row)))
                .collect(),
            item => vec![without_image(item)],
        })
        .collect()
}

pub fn chat_blocks(text: &str) -> Vec<Item> {
    blocks(text, Reader::chat()).collect()
}

fn blocks(text: &str, reader: Reader) -> impl Iterator<Item = Item> {
    read_all(text, reader)
        .items
        .into_iter()
        .filter(|item| !matches!(item, Item::Break))
}

pub fn copy(lines: &[Line]) -> String {
    let items: Vec<Item> = lines.iter().cloned().map(Item::Line).collect();
    write(None, &items, &|url| url.to_string())
}

pub fn chat_task_markers(text: &str) -> Vec<usize> {
    let reader = Reader {
        pasted: true,
        tables: Tables::chat(),
        ..Reader::default()
    };
    let mut normal = read_all(text, reader).tasks.into_iter().peekable();
    let mut markers = Vec::new();
    let (mut at, mut utf16) = (0, 0);
    let mut chars = text.chars().peekable();
    while let Some(next) = chars.next() {
        if next == '\r' && chars.peek() == Some(&'\n') {
            utf16 += 1;
            continue;
        }
        while normal.next_if_eq(&at).is_some() {
            markers.push(utf16);
        }
        at += next.len_utf8();
        utf16 += next.len_utf16();
    }
    markers
}

fn read_all(text: &str, mut reader: Reader) -> Reader {
    let text = text.replace("\r\n", "\n");
    let start = front_matter(&text).unwrap_or(0);
    if start > 0 {
        reader.raw(&text[..start]);
    }
    read_from(&text, start, reader, None)
}

fn read_from(
    text: &str,
    start: usize,
    mut reader: Reader,
    mut take: Option<&mut TakeMention>,
) -> Reader {
    let body = &text[start..];
    let options = match reader.chat {
        true => options(),
        false => options() | Options::ENABLE_GFM,
    };
    let input = reader.prepare(body, options);
    for (event, range) in Parser::new_ext(&input, options).into_offset_iter() {
        reader.at = start + range.start..start + range.end;
        if reader.skipping == 0 && matches!(event, Event::TaskListMarker(_)) {
            reader.tasks.push(start + range.start);
        }
        if let Some(take) = &mut take
            && reader.skipping == 0
            && reader.named.is_none()
            && reader.cell.is_none()
            && reader.image.is_none()
            && let Event::Start(Tag::Link { dest_url, .. }) = &event
            && let Some(mut target) = crate::text_mention::from_url(dest_url)
            && let [Item::Line(line)] = parse(&text[range.clone()]).as_slice()
            && let [(label, marks)] = line.runs.as_slice()
            && take(range.start, &mut target, label)
        {
            let from = reader.marks.len();
            for mark in marks {
                if !matches!(mark, TextMark::Link(_)) && !reader.marks.contains(mark) {
                    reader.marks.push(mark.clone());
                }
            }
            reader.push(VALUE, Some(TextMark::mention(target)));
            reader.marks.truncate(from);
            reader.skipping = 1;
        } else {
            reader.take(body, event, range);
        }
    }
    reader.close();
    reader
}

fn level(level: HeadingLevel) -> Option<u8> {
    match level {
        HeadingLevel::H1 => Some(1),
        HeadingLevel::H2 => Some(2),
        HeadingLevel::H3 => Some(3),
        _ => None,
    }
}

fn read(reader: &mut Reader, body: &str, event: Event, range: Range<usize>) {
    match event {
        Event::Start(tag) => start(reader, body, tag, range),
        Event::End(tag) => end(reader, body, tag, range),
        Event::Text(text) => {
            if let Some((_, code)) = &mut reader.code {
                code.push_str(&text);
                reader.code_end = reader.code_end.map(|_| range.end);
            } else if reader.literal {
                let start = match range.start.checked_sub(1) {
                    Some(before) if body.as_bytes()[before] == b'\\' => before,
                    _ => range.start,
                };
                reader.push(&body[start..range.end], None);
            } else {
                reader.push(&text, None);
            }
        }
        Event::Code(code) => reader.push(&code, Some(TextMark::Code)),
        Event::InlineMath(math) => reader.push(&format!("${math}$"), None),
        Event::DisplayMath(math) => {
            let alone = reader
                .line
                .as_ref()
                .is_none_or(|line| line.text().trim().is_empty());
            if alone && reader.cell.is_none() {
                reader.drop_blank();
                reader.add(Item::Math(math.trim().to_string()));
            } else {
                reader.push(&format!("$${math}$$"), None);
            }
        }
        Event::SoftBreak if reader.pasted && reader.cell.is_none() => {
            let kept = reader.line.as_ref().map(|line| Line {
                runs: Vec::new(),
                ..line.clone()
            });
            reader.close();
            reader.line = kept;
        }
        Event::SoftBreak => reader.push(" ", None),
        Event::HardBreak => reader.push("\n", None),
        Event::Rule => {
            reader.close();
            reader.add(Item::Break);
        }
        Event::TaskListMarker(done) => {
            reader.item_style = Some(TextStyle::Todo { done });
            if reader.chat {
                reader.open();
            }
            if let Some(line) = &mut reader.line {
                line.style = TextStyle::Todo { done };
            }
        }
        Event::Html(html) | Event::InlineHtml(html) => reader.push(&html, None),
        Event::FootnoteReference(_) => reader.push(&body[range], None),
    }
}

fn start(reader: &mut Reader, body: &str, tag: Tag, range: Range<usize>) {
    match tag {
        Tag::Paragraph => {
            if reader
                .line
                .as_ref()
                .is_some_and(|line| !line.runs.is_empty())
            {
                reader.close();
            }
            reader.open();
        }
        Tag::Heading { level: found, .. } => {
            reader.close();
            match level(found) {
                Some(level) => {
                    reader.line = Some(Line {
                        style: TextStyle::Heading(level),
                        indent: 0,
                        callout: reader.callout(),
                        runs: Vec::new(),
                    });
                }
                None => {
                    reader.raw(&body[range]);
                    reader.skipping = 1;
                }
            }
        }
        Tag::BlockQuote(_) | Tag::List(_)
            if reader.lists.len() + reader.quotes.len() >= MAX_DEPTH =>
        {
            reader.raw(&body[range]);
            reader.skipping = 1;
        }
        Tag::BlockQuote(kind) => reader.quote(kind),
        Tag::CodeBlock(CodeBlockKind::Indented) if reader.literal => {
            let start = body[..range.start].rfind('\n').map_or(0, |at| at + 1);
            reader.raw(&body[start..range.end]);
            reader.skipping = 1;
        }
        Tag::CodeBlock(kind) => {
            reader.close();
            reader.code_end = match kind {
                CodeBlockKind::Fenced(_) => Some(first_line_end(body, &range)),
                CodeBlockKind::Indented => None,
            };
            let language = match kind {
                CodeBlockKind::Fenced(info) => {
                    info.split_whitespace().next().unwrap_or("").to_string()
                }
                CodeBlockKind::Indented => String::new(),
            };
            reader.code = Some((language, String::new()));
        }
        Tag::HtmlBlock => {
            reader.raw(&body[range]);
            reader.skipping = 1;
        }
        Tag::List(first) => {
            reader.close();
            reader.lists.push(first);
        }
        Tag::Item => {
            reader.close();
            reader.marked = false;
            reader.item_style = Some(match reader.lists.last() {
                Some(Some(_)) => TextStyle::Numbered,
                _ => TextStyle::Bullet,
            });
        }
        Tag::Table(columns) => {
            let rows = body[range.clone()].lines().count().saturating_sub(1);
            if !reader.tables.accept(rows, columns.len()) {
                reader.raw(&body[range]);
                reader.skipping = 1;
                return;
            }
            reader.close();
            reader.table = (!reader.cells_as_lines).then(Vec::new);
        }
        Tag::TableHead | Tag::TableRow => {
            if let Some(table) = &mut reader.table {
                table.push(Vec::new());
            }
        }
        Tag::TableCell => reader.cell = reader.table.as_ref().map(|_| String::new()),
        Tag::Emphasis | Tag::Strong | Tag::Strikethrough => {
            reader.emphasis += 1;
            if let Some(mark) = mark_of(&tag)
                && !reader.marks.contains(&mark)
            {
                reader.opened.push(reader.emphasis);
                reader.marks.push(mark);
            }
        }
        Tag::Link { dest_url, .. } => reader.marks.push(TextMark::Link(dest_url.to_string())),
        Tag::Image { dest_url, .. } => {
            reader.image = Some((dest_url.to_string(), String::new(), range));
        }
        _ => {
            reader.raw(&body[range]);
            reader.skipping = 1;
        }
    }
}

fn first_line_end(body: &str, range: &std::ops::Range<usize>) -> usize {
    body[range.clone()]
        .find('\n')
        .map_or(range.end, |at| range.start + at)
}

fn end(reader: &mut Reader, body: &str, tag: TagEnd, range: std::ops::Range<usize>) {
    match tag {
        TagEnd::Paragraph | TagEnd::Heading(_) => reader.close(),
        TagEnd::BlockQuote(_) => {
            reader.close();
            reader.quotes.pop();
        }
        TagEnd::CodeBlock => {
            if let Some((language, mut text)) = reader.code.take() {
                if text.ends_with('\n') {
                    text.pop();
                }
                let closed = reader
                    .code_end
                    .is_none_or(|from| body[from..range.end].contains(['`', '~']));
                reader.add(Item::Code {
                    language,
                    text,
                    closed,
                });
            }
        }
        TagEnd::List(_) => {
            reader.close();
            reader.lists.pop();
            reader.item_style = None;
        }
        TagEnd::Item => {
            reader.close();
            reader.item_style = reader.lists.last().map(|first| match first {
                Some(_) => TextStyle::Numbered,
                None => TextStyle::Bullet,
            });
        }
        TagEnd::Table => {
            if let Some(table) = reader.table.take() {
                if reader.chat
                    && table
                        .iter()
                        .flatten()
                        .any(|cell| cell.contains(['\t', '\n']))
                {
                    reader.raw(&body[range]);
                } else {
                    reader.add(Item::Table(table));
                }
            }
        }
        TagEnd::TableCell if reader.cells_as_lines => reader.close(),
        TagEnd::TableCell => {
            if let (Some(cell), Some(table)) = (reader.cell.take(), &mut reader.table)
                && let Some(row) = table.last_mut()
            {
                row.push(cell);
            }
        }
        TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough => {
            if reader.opened.last() == Some(&reader.emphasis) {
                reader.opened.pop();
                reader.marks.pop();
            }
            reader.emphasis -= 1;
        }
        TagEnd::Link => {
            if let Some(TextMark::Link(url)) = reader.marks.pop()
                && let Some(cell) = &mut reader.cell
                && !url.is_empty()
                && !url.starts_with(VALUE_LINK)
                && !cell.ends_with(&url)
            {
                cell.push_str(&format!(" ({url})"));
            }
        }
        TagEnd::Image => {
            if let Some((url, alt, _)) = reader.image.take() {
                let alone = reader
                    .line
                    .as_ref()
                    .is_none_or(|line| line.text().trim().is_empty());
                let separate = if reader.chat {
                    !url.is_empty()
                } else {
                    local(&url) && alone
                };
                if separate && reader.cell.is_none() {
                    let named = link_of(&reader.marks).map(|to| {
                        if alt.is_empty() {
                            to.to_owned()
                        } else {
                            alt.clone()
                        }
                    });
                    if !reader.chat || named.is_none() || on_the_web(&url).is_none() {
                        if alone {
                            reader.drop_blank();
                        }
                        reader.close();
                        reader.add(Item::Image { path: url, alt });
                    }
                    if let Some(named) = named {
                        reader.push(&named, None);
                    }
                } else {
                    reader.push(&format!("![{alt}]({url})"), None);
                }
            }
        }
        _ => {}
    }
}

fn code_span(text: &str) -> String {
    let longest = text.split(|ch| ch != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest + 1);
    let pad = if text.starts_with('`') || text.ends_with('`') {
        " "
    } else {
        ""
    };
    format!("{fence}{pad}{text}{pad}{fence}")
}

const WRAPS: [(&TextMark, &str); 3] = [
    (&TextMark::Strike, "~~"),
    (&TextMark::Bold, "**"),
    (&TextMark::Italic, "*"),
];

pub(crate) fn signs(marks: &[TextMark]) -> String {
    let wraps = WRAPS.iter().chain([&(&TextMark::Code, "`")]);
    let signs = wraps.filter(|(mark, _)| marks.contains(mark));
    signs.map(|(_, sign)| *sign).collect()
}

fn dollars(text: &str) -> usize {
    text.bytes().filter(|byte| *byte == b'$').count()
}

fn wrapped(
    runs: &[(String, Vec<TextMark>)],
    mut line_start: bool,
    blank: &mut bool,
    left: &mut usize,
) -> String {
    let mut out = String::new();
    let mut open: Vec<&str> = Vec::new();
    let mut pending = String::new();
    for (raw, marks) in runs {
        let shown = crate::section::shown_text(raw, marks);
        let text = shown.as_str();
        *left -= dollars(text);
        let core = text.trim_matches(' ');
        if core.is_empty() {
            pending.push_str(text);
            continue;
        }
        let lead = &text[..text.len() - text.trim_start_matches(' ').len()];
        let trail = &text[text.trim_end_matches(' ').len()..];
        let want: Vec<&str> = WRAPS
            .iter()
            .filter(|(mark, _)| marks.contains(mark))
            .map(|(_, delimiter)| *delimiter)
            .collect();
        let keep = open.iter().zip(&want).take_while(|(a, b)| a == b).count();
        for delimiter in open[keep..].iter().rev() {
            out.push_str(delimiter);
        }
        out.push_str(&pending);
        out.push_str(lead);
        for delimiter in &want[keep..] {
            out.push_str(delimiter);
        }
        if marks.contains(&TextMark::Code) {
            out.push_str(&code_span(core));
        } else {
            let line_start = line_start && out.is_empty() || out.ends_with('\n');
            out.push_str(&escape(core, line_start, *blank, *left > 0));
        }
        *blank &= core.trim().is_empty();
        line_start = false;
        open = want;
        pending = trail.to_string();
    }
    for delimiter in open.iter().rev() {
        out.push_str(delimiter);
    }
    out.push_str(&pending);
    out
}

pub(crate) fn link_of(marks: &[TextMark]) -> Option<&str> {
    marks.iter().find_map(|mark| match mark {
        TextMark::Link(url) => Some(url.as_str()),
        _ => None,
    })
}

pub fn inline(runs: &[(String, Vec<TextMark>)], link: &dyn Fn(&str) -> String) -> String {
    let mut out = String::new();
    let mut blank = true;
    let shown = |(text, marks): &(String, Vec<TextMark>)| {
        let url = link_of(marks).map_or(0, dollars);
        dollars(&crate::section::shown_text(text, marks)) + url
    };
    let mut left: usize = runs.iter().map(shown).sum();
    for group in runs.chunk_by(|a, b| {
        let url = link_of(&a.1);
        url == link_of(&b.1) && (url.is_none() || !(a.0.contains(VALUE) || b.0.contains(VALUE)))
    }) {
        let url = link_of(&group[0].1);
        let first = out.is_empty() || out.ends_with('\n');
        let inner = wrapped(group, first && url.is_none(), &mut blank, &mut left);
        left -= url.map_or(0, dollars) * group.len();
        match url {
            Some(url) => {
                if out.ends_with('!') {
                    out.insert(out.len() - 1, '\\');
                }
                let url = destination(&link(url));
                if url.is_empty() && group[0].0.contains(VALUE) {
                    out.push_str(&inner);
                } else {
                    out.push_str(&format!("[{inner}]({url})"));
                }
            }
            None => out.push_str(&inner),
        }
    }
    out
}

fn listed(style: TextStyle) -> bool {
    matches!(
        style,
        TextStyle::Bullet | TextStyle::Numbered | TextStyle::Todo { .. } | TextStyle::Toggle { .. }
    )
}

struct Level {
    indent: u8,
    width: usize,
    number: Option<usize>,
}

fn marker(style: TextStyle, indent: u8, levels: &mut Vec<Level>) -> (String, String) {
    while levels.last().is_some_and(|level| level.indent > indent) {
        levels.pop();
    }
    let sibling = levels.pop_if(|level| level.indent == indent);
    let number = sibling.and_then(|level| level.number).map_or(1, |n| n + 1);
    let prefix = match style {
        TextStyle::Numbered => format!("{number}. "),
        TextStyle::Todo { done } => format!("- [{}] ", if done { "x" } else { " " }),
        _ => "- ".to_string(),
    };
    let width = match style {
        TextStyle::Numbered => prefix.len(),
        _ => 2,
    };
    let pad: usize = levels.iter().map(|level| level.width).sum();
    levels.push(Level {
        indent,
        width,
        number: (style == TextStyle::Numbered).then_some(number),
    });
    (
        format!("{}{prefix}", " ".repeat(pad)),
        " ".repeat(pad + width),
    )
}

fn table(rows: &[Vec<String>]) -> String {
    let cell = |text: &str| {
        crate::markdown_escape::literal(text)
            .replace('|', "\\|")
            .replace('\n', " ")
    };
    let width = rows.iter().map(Vec::len).max().unwrap_or(0).max(1);
    let line = |row: &[String]| {
        let cells: Vec<String> = (0..width)
            .map(|index| cell(row.get(index).map_or("", String::as_str)))
            .collect();
        format!("| {} |", cells.join(" | "))
    };
    let mut out = vec![line(rows.first().map_or(&[][..], Vec::as_slice))];
    out.push(format!("|{}", " --- |".repeat(width)));
    out.extend(rows.iter().skip(1).map(|row| line(row)));
    out.join("\n")
}

fn quoted(text: &str) -> String {
    let lines = text.split('\n').map(|line| match line {
        "" => ">".to_string(),
        line => format!("> {line}"),
    });
    lines.collect::<Vec<_>>().join("\n")
}

pub fn write(title: Option<&str>, items: &[Item], link: &dyn Fn(&str) -> String) -> String {
    let mut out = title.map_or_else(String::new, |title| {
        let mut heading = format!("# {}", escape(title, false, true, false));
        let end = heading.trim_end();
        if end.ends_with('#') && end.trim_end_matches('#').ends_with([' ', '\t']) {
            heading.insert(end.len() - 1, '\\');
        }
        heading
    });
    let mut previous: Option<(TextStyle, u8)> = None;
    let mut levels: Vec<Level> = Vec::new();
    let mut open: Option<&Callout> = None;
    for item in items {
        let block = match item {
            Item::Line(line) => {
                let text = inline(&line.runs, link);
                if text.trim().is_empty() {
                    continue;
                }
                let callout = line.callout.as_ref();
                if callout.map(|callout| &callout.id) != open.map(|open| &open.id) {
                    previous = None;
                    levels.clear();
                }
                let (prefix, more) = if listed(line.style) {
                    marker(line.style, line.indent, &mut levels)
                } else {
                    levels.clear();
                    match line.style {
                        TextStyle::Heading(level) => {
                            (format!("{} ", "#".repeat(level.into())), String::new())
                        }
                        TextStyle::Quote => ("> ".into(), "> ".into()),
                        _ => (String::new(), String::new()),
                    }
                };
                let text = if matches!(line.style, TextStyle::Heading(_)) {
                    text.replace('\n', " ")
                } else {
                    text.replace('\n', &format!("\\\n{more}"))
                };
                let gap = match previous {
                    Some((before, indent))
                        if listed(before)
                            && listed(line.style)
                            && (indent != line.indent
                                || (before == TextStyle::Numbered)
                                    == (line.style == TextStyle::Numbered)) =>
                    {
                        "\n"
                    }
                    Some((TextStyle::Quote, _)) if line.style == TextStyle::Quote => "\n>\n",
                    _ => "\n\n",
                };
                match callout {
                    None => out.push_str(&format!("{gap}{prefix}{text}")),
                    Some(callout) => {
                        if previous.is_none() {
                            let kind = callout.kind.word().to_uppercase();
                            out.push_str(&format!("\n\n> [!{kind}]"));
                        }
                        let gap = if previous.is_none() { "" } else { &gap[1..] };
                        out.push('\n');
                        out.push_str(&quoted(&format!("{gap}{prefix}{text}")));
                    }
                }
                open = callout;
                previous = Some((line.style, line.indent));
                continue;
            }
            Item::Break => "---".to_string(),
            Item::Code { language, text, .. } => {
                let longest = text.split(|ch| ch != '`').map(str::len).max().unwrap_or(0);
                let fence = "`".repeat(longest.max(2) + 1);
                format!("{fence}{language}\n{text}\n{fence}")
            }
            Item::Math(text) => format!("$$\n{text}\n$$"),
            Item::Table(rows) => table(rows),
            Item::Image { path, alt } => format!("![{alt}]({path})"),
        };
        out.push_str("\n\n");
        out.push_str(&block);
        previous = None;
        levels.clear();
    }
    let mut out = out.trim_start_matches('\n').to_string();
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::{Item, Line, TextMark, parse, write};

    fn written(runs: &[(&str, &[TextMark])]) -> String {
        let runs = runs
            .iter()
            .map(|(text, marks)| ((*text).into(), marks.to_vec()));
        let line = Line {
            runs: runs.collect(),
            ..Line::plain("")
        };
        let once = write(None, &[Item::Line(line.clone())], &str::to_owned);
        let read = parse(&once);
        let [Item::Line(again)] = read.as_slice() else {
            panic!("one line: {once}")
        };
        assert_eq!(again.text(), line.text(), "{once}");
        assert_eq!(write(None, &read, &str::to_owned), once);
        once
    }

    #[test]
    fn text_with_dollar_signs_reads_back_as_it_was() {
        for same in [
            r"$x_{1}$ and $\frac{a_1}{[b]}*c$",
            "It costs $5 or $6",
            "US$5 or US$6",
            "Then $$x_{1}^*$$ holds",
        ] {
            assert_eq!(written(&[(same, &[])]).trim_end(), same);
        }
        for text in [
            "$a_*b* c$ $",
            "$a{$ *b*$",
            "5$ [x] $6_ 7$",
            "${$x_[1]$}$",
            "$a\nb_[1]$",
            "$a\\$b_[1]$",
            "$$ $a_[1]$",
            "$$$a_[1]$$$",
            "$$\n$$",
            "$\n[1]$&lt;",
            "`$`a_[1]$ `",
        ] {
            written(&[(text, &[])]);
        }
        let link = TextMark::Link("https://example.com/$a$".into());
        for marks in [TextMark::Bold, TextMark::Code, link] {
            let marked = [marks];
            written(&[("$a_[1]", &[]), ("b$ c$", &marked), (" $d_[1]$", &[])]);
            written(&[("$a_[1]", &marked), (" b_$", &[])]);
        }
    }
}
