use std::ops::Range;

use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

use crate::section::{MAX_INDENT, VALUE};
use crate::value_link::{VALUE_LINK, id_in};
use crate::{TextMark, TextStyle};

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub style: TextStyle,
    pub indent: u8,
    pub runs: Vec<(String, Vec<TextMark>)>,
}

impl Line {
    fn plain(text: &str) -> Self {
        Self {
            style: TextStyle::Paragraph,
            indent: 0,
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
    Code { language: String, text: String },
    Math(String),
    Table(Vec<Vec<String>>),
    Image { path: String, alt: String },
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
    lists: Vec<Option<u64>>,
    quotes: usize,
    item_style: Option<TextStyle>,
    table: Option<Vec<Vec<String>>>,
    cell: Option<String>,
    code: Option<(String, String)>,
    image: Option<(String, String, Range<usize>)>,
    named: Option<Named>,
    tasks: Vec<usize>,
}

impl Reader {
    pub(crate) fn chat() -> Self {
        Self {
            pasted: true,
            chat: true,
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
        if let Some(named) = &mut self.named {
            if named.take(&event)
                && let Some(Named { mut marks, url, .. }) = self.named.take()
            {
                marks.push(TextMark::Link(url));
                let outside = std::mem::replace(&mut self.marks, marks);
                self.push(VALUE, None);
                self.marks = outside;
            }
            return;
        }
        match &event {
            Event::Start(Tag::Link { dest_url, .. })
                if self.placed
                    && dest_url.starts_with(VALUE_LINK)
                    && self.cell.is_none()
                    && self.image.is_none() =>
            {
                self.named = Some(Named {
                    marks: self.marks.clone(),
                    url: dest_url.to_string(),
                    ..Named::default()
                });
            }
            _ => read(self, body, event, range),
        }
    }

    fn style(&self) -> TextStyle {
        if let Some(style) = self.item_style {
            return style;
        }
        if self.quotes > 0 {
            return TextStyle::Quote;
        }
        TextStyle::Paragraph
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
        marks.extend(extra);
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

pub(crate) fn text_items(text: &str) -> Vec<Placed> {
    let reader = Reader {
        placed: true,
        ..Reader::default()
    };
    let Reader { items, spans, .. } = read_from(text, 0, reader);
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

pub fn paste(text: &str, ours: bool) -> Vec<Item> {
    let reader = Reader {
        pasted: true,
        literal: !ours,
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
    read_from(&text, start, reader)
}

fn read_from(text: &str, start: usize, mut reader: Reader) -> Reader {
    let body = &text[start..];
    for (event, range) in Parser::new_ext(body, options()).into_offset_iter() {
        reader.at = start + range.start..start + range.end;
        if reader.skipping == 0 && matches!(event, Event::TaskListMarker(_)) {
            reader.tasks.push(start + range.start);
        }
        reader.take(body, event, range);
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
        Event::End(tag) => end(reader, tag),
        Event::Text(text) => {
            if let Some((_, code)) = &mut reader.code {
                code.push_str(&text);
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
            let kept = reader.line.as_ref().map(|line| (line.style, line.indent));
            reader.close();
            reader.line = kept.map(|(style, indent)| Line {
                style,
                indent,
                runs: Vec::new(),
            });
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
                        runs: Vec::new(),
                    });
                }
                None => {
                    reader.raw(&body[range]);
                    reader.skipping = 1;
                }
            }
        }
        Tag::BlockQuote(_) => {
            reader.close();
            reader.quotes += 1;
        }
        Tag::CodeBlock(CodeBlockKind::Indented) if reader.literal => {
            let start = body[..range.start].rfind('\n').map_or(0, |at| at + 1);
            reader.raw(&body[start..range.end]);
            reader.skipping = 1;
        }
        Tag::CodeBlock(kind) => {
            reader.close();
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
        Tag::Table(_) => {
            reader.close();
            reader.table = Some(Vec::new());
        }
        Tag::TableHead | Tag::TableRow => {
            if let Some(table) = &mut reader.table {
                table.push(Vec::new());
            }
        }
        Tag::TableCell => reader.cell = Some(String::new()),
        Tag::Emphasis | Tag::Strong | Tag::Strikethrough => reader.marks.extend(mark_of(&tag)),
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

fn end(reader: &mut Reader, tag: TagEnd) {
    match tag {
        TagEnd::Paragraph | TagEnd::Heading(_) => reader.close(),
        TagEnd::BlockQuote(_) => {
            reader.close();
            reader.quotes = reader.quotes.saturating_sub(1);
        }
        TagEnd::CodeBlock => {
            if let Some((language, mut text)) = reader.code.take() {
                if text.ends_with('\n') {
                    text.pop();
                }
                reader.add(Item::Code { language, text });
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
                reader.add(Item::Table(table));
            }
        }
        TagEnd::TableCell => {
            if let (Some(cell), Some(table)) = (reader.cell.take(), &mut reader.table)
                && let Some(row) = table.last_mut()
            {
                row.push(cell);
            }
        }
        TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough | TagEnd::Link => {
            reader.marks.pop();
        }
        TagEnd::Image => {
            if let Some((url, alt, _)) = reader.image.take() {
                let alone = reader
                    .line
                    .as_ref()
                    .is_none_or(|line| line.text().trim().is_empty());
                let link = reader.marks.iter().rev().find_map(|mark| match mark {
                    TextMark::Link(to) => Some(to.clone()),
                    _ => None,
                });
                if reader.chat && !url.is_empty() && reader.cell.is_none() {
                    let named = link.map(|to| if alt.is_empty() { to } else { alt.clone() });
                    let web = url.starts_with("https://") || url.starts_with("http://");
                    if named.is_none() || !web {
                        if alone {
                            reader.drop_blank();
                        }
                        reader.close();
                        reader.add(Item::Image { path: url, alt });
                    }
                    if let Some(named) = named {
                        reader.push(&named, None);
                    }
                } else if local(&url) && alone && reader.cell.is_none() {
                    reader.drop_blank();
                    reader.add(Item::Image { path: url, alt });
                } else {
                    reader.push(&format!("![{alt}]({url})"), None);
                }
            }
        }
        _ => {}
    }
}

fn math_at(text: &str) -> Option<&str> {
    let sign = if text.starts_with("$$") { "$$" } else { "$" };
    let inner = text.strip_prefix(sign)?;
    let mut escaped = false;
    let end = inner.find(|ch| {
        let ends = ch == '\n' || ch == '$' && !escaped;
        escaped = ch == '\\' && !escaped;
        ends
    })?;
    let math = text.get(..sign.len() + end + sign.len())?;
    let mut events = Parser::new_ext(math, options()).skip(1);
    let whole = match events.next()? {
        Event::InlineMath(read) | Event::DisplayMath(read) => *read == inner[..end],
        _ => false,
    };
    (whole && matches!(events.next(), Some(Event::End(_)))).then_some(math)
}

fn escape(text: &str, line_start: bool, more_dollars: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let chars: Vec<char> = text.chars().collect();
    let closes = |pair: &[char]| pair[1] == '$' && !pair[0].is_ascii_whitespace();
    let last = chars.windows(2).rposition(closes);
    let (mut first, mut number) = (line_start, false);
    let (mut at, mut math_end) = (0, 0);
    for (index, &ch) in chars.iter().enumerate() {
        let here = at;
        at += ch.len_utf8();
        if here < math_end {
            out.push(ch);
            continue;
        }
        let before = index.checked_sub(1).map(|at| chars[at]);
        let after = chars.get(index + 1).copied();
        let free = |side: Option<char>| side.is_none_or(char::is_whitespace);
        let word = |side: Option<char>| side.is_some_and(char::is_alphanumeric);
        let emphasis = match ch {
            '*' | '~' => !(free(before) && free(after)),
            '_' => !(free(before) && free(after)) && !(word(before) && word(after)),
            _ => false,
        };
        let mut opens = ch == '$'
            && !after.is_some_and(|after| after.is_ascii_whitespace())
            && (more_dollars || last.is_some_and(|last| last >= index));
        if let Some(math) = opens.then(|| math_at(&text[here..])).flatten() {
            math_end = here + math.len();
            opens = false;
        }
        if emphasis
            || opens
            || matches!(ch, '\\' | '`' | '[' | ']' | '<')
            || (first && matches!(ch, '#' | '>' | '-' | '+' | '=' | '|' | '*' | '_'))
            || (number && matches!(ch, '.' | ')'))
        {
            out.push('\\');
        }
        number = (first || number) && ch.is_ascii_digit();
        first = ch == '\n' || first && ch == ' ';
        out.push(ch);
    }
    out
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

fn dollars(text: &str) -> usize {
    text.bytes().filter(|byte| *byte == b'$').count()
}

fn wrapped(runs: &[(String, Vec<TextMark>)], mut line_start: bool, left: &mut usize) -> String {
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
            out.push_str(&escape(
                core,
                line_start && out.is_empty() || out.ends_with('\n'),
                *left > 0,
            ));
        }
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

fn link_of(marks: &[TextMark]) -> Option<&str> {
    marks.iter().find_map(|mark| match mark {
        TextMark::Link(url) => Some(url.as_str()),
        _ => None,
    })
}

pub fn inline(runs: &[(String, Vec<TextMark>)], link: &dyn Fn(&str) -> String) -> String {
    let mut out = String::new();
    let mut index = 0;
    let shown = |(text, marks): &(String, Vec<TextMark>)| {
        let url = link_of(marks).map_or(0, dollars);
        dollars(&crate::section::shown_text(text, marks)) + url
    };
    let mut left: usize = runs.iter().map(shown).sum();
    while index < runs.len() {
        let url = link_of(&runs[index].1);
        let mut end = index + 1;
        while end < runs.len() && link_of(&runs[end].1) == url {
            end += 1;
        }
        let first = out.is_empty() || out.ends_with('\n');
        let inner = wrapped(&runs[index..end], first && url.is_none(), &mut left);
        left -= url.map_or(0, dollars) * (end - index);
        match url {
            Some(url) => out.push_str(&format!("[{inner}]({})", link(url).replace(' ', "%20"))),
            None => out.push_str(&inner),
        }
        index = end;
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
    numbered: bool,
    number: usize,
}

fn marker(style: TextStyle, indent: u8, levels: &mut Vec<Level>) -> (String, String) {
    while levels.last().is_some_and(|level| level.indent > indent) {
        levels.pop();
    }
    let sibling = match levels.last() {
        Some(level) if level.indent == indent => levels.pop(),
        _ => None,
    };
    let number = match (style, sibling) {
        (
            TextStyle::Numbered,
            Some(Level {
                numbered: true,
                number,
                ..
            }),
        ) => number + 1,
        _ => 1,
    };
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
        numbered: style == TextStyle::Numbered,
        number,
    });
    (
        format!("{}{prefix}", " ".repeat(pad)),
        " ".repeat(pad + width),
    )
}

fn table(rows: &[Vec<String>]) -> String {
    let cell = |text: &str| text.replace('|', "\\|").replace('\n', " ");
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

pub fn write(title: Option<&str>, items: &[Item], link: &dyn Fn(&str) -> String) -> String {
    let mut out = title.map_or_else(String::new, |title| {
        format!("# {}", escape(title, false, false))
    });
    let mut previous: Option<(TextStyle, u8)> = None;
    let mut levels: Vec<Level> = Vec::new();
    for item in items {
        let block = match item {
            Item::Line(line) => {
                let text = inline(&line.runs, link);
                if text.trim().is_empty() {
                    continue;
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
                out.push_str(gap);
                out.push_str(&prefix);
                out.push_str(&text);
                previous = Some((line.style, line.indent));
                continue;
            }
            Item::Break => "---".to_string(),
            Item::Code { language, text } => {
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
    use super::{Item, Line, Reader, TextMark, parse, read_all, write};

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

    #[test]
    fn only_placed_text_remembers_where_it_stood() {
        let Reader { spans, parts, .. } = read_all("One `two`\nthree\n\n- four", Reader::default());
        assert!(spans.is_empty() && parts.is_empty());
    }
}
