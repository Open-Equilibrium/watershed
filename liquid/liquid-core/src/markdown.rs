use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

use crate::{TextMark, TextStyle};

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub style: TextStyle,
    pub runs: Vec<(String, Vec<TextMark>)>,
}

impl Line {
    fn plain(text: &str) -> Self {
        Self {
            style: TextStyle::Paragraph,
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

fn options() -> Options {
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

fn front_matter(text: &str) -> Option<usize> {
    let rest = text.strip_prefix("---\n")?;
    let mut at = 4;
    for line in rest.split_inclusive('\n') {
        at += line.len();
        if line.trim_end() == "---" {
            return Some(at);
        }
    }
    None
}

fn raw_lines(source: &str) -> Line {
    Line::plain(source.trim_end_matches('\n'))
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
struct Reader {
    items: Vec<Item>,
    line: Option<Line>,
    marks: Vec<TextMark>,
    lists: Vec<Option<u64>>,
    quotes: usize,
    item_style: Option<TextStyle>,
    raw_until: Option<usize>,
    table: Option<Vec<Vec<String>>>,
    cell: Option<String>,
    code: Option<(String, String)>,
    image: Option<(String, String, std::ops::Range<usize>)>,
}

impl Reader {
    fn style(&self) -> TextStyle {
        if let Some(style) = self.item_style {
            return style;
        }
        if self.quotes > 0 {
            return TextStyle::Quote;
        }
        TextStyle::Paragraph
    }

    fn open(&mut self) {
        if self.line.is_none() {
            self.line = Some(Line {
                style: self.style(),
                runs: Vec::new(),
            });
        }
    }

    fn close(&mut self) {
        if let Some(line) = self.line.take() {
            self.items.push(Item::Line(line));
        }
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
        let mut marks = self.marks.clone();
        marks.extend(extra);
        let line = self.line.as_mut().expect("an open line");
        match line.runs.last_mut() {
            Some((last, same)) if *same == marks => last.push_str(text),
            _ => line.runs.push((text.to_string(), marks)),
        }
    }

    fn raw(&mut self, source: &str) {
        self.close();
        self.items.push(Item::Line(raw_lines(source)));
    }
}

pub fn parse(text: &str) -> Vec<Item> {
    let mut reader = Reader::default();
    let start = match front_matter(text) {
        Some(end) => {
            reader.raw(&text[..end]);
            end
        }
        None => 0,
    };
    let body = &text[start..];
    for (event, range) in Parser::new_ext(body, options()).into_offset_iter() {
        if let Some(until) = reader.raw_until {
            if range.start < until {
                continue;
            }
            reader.raw_until = None;
        }
        read(&mut reader, body, event, range);
    }
    reader.close();
    reader.items
}

fn level(level: HeadingLevel) -> Option<u8> {
    match level {
        HeadingLevel::H1 => Some(1),
        HeadingLevel::H2 => Some(2),
        HeadingLevel::H3 => Some(3),
        _ => None,
    }
}

fn read(reader: &mut Reader, body: &str, event: Event, range: std::ops::Range<usize>) {
    match event {
        Event::Start(tag) => start(reader, body, tag, range),
        Event::End(tag) => end(reader, tag),
        Event::Text(text) => {
            if let Some((_, code)) = &mut reader.code {
                code.push_str(&text);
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
                reader.line = None;
                reader.items.push(Item::Math(math.trim().to_string()));
            } else {
                reader.push(&format!("$${math}$$"), None);
            }
        }
        Event::SoftBreak => reader.push(" ", None),
        Event::HardBreak => reader.push("\n", None),
        Event::Rule => {
            reader.close();
            reader.items.push(Item::Break);
        }
        Event::TaskListMarker(done) => {
            reader.item_style = Some(TextStyle::Todo { done });
            if let Some(line) = &mut reader.line {
                line.style = TextStyle::Todo { done };
            }
        }
        Event::Html(html) | Event::InlineHtml(html) => reader.push(&html, None),
        Event::FootnoteReference(_) => reader.push(&body[range], None),
    }
}

fn start(reader: &mut Reader, body: &str, tag: Tag, range: std::ops::Range<usize>) {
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
                        runs: Vec::new(),
                    });
                }
                None => {
                    reader.raw(&body[range.clone()]);
                    reader.raw_until = Some(range.end);
                }
            }
        }
        Tag::BlockQuote(_) => {
            reader.close();
            reader.quotes += 1;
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
            reader.raw(&body[range.clone()]);
            reader.raw_until = Some(range.end);
        }
        Tag::List(first) => {
            reader.close();
            reader.lists.push(first);
        }
        Tag::Item => {
            reader.close();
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
        Tag::Emphasis => reader.marks.push(TextMark::Italic),
        Tag::Strong => reader.marks.push(TextMark::Bold),
        Tag::Strikethrough => reader.marks.push(TextMark::Strike),
        Tag::Link { dest_url, .. } => reader.marks.push(TextMark::Link(dest_url.to_string())),
        Tag::Image { dest_url, .. } => {
            reader.image = Some((dest_url.to_string(), String::new(), range));
        }
        _ => {
            reader.raw(&body[range.clone()]);
            reader.raw_until = Some(range.end);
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
                reader.items.push(Item::Code { language, text });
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
                reader.items.push(Item::Table(table));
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
                if local(&url) && alone && reader.cell.is_none() {
                    reader.line = None;
                    reader.items.push(Item::Image { path: url, alt });
                } else {
                    reader.push(&format!("![{alt}]({url})"), None);
                }
            }
        }
        _ => {}
    }
}
