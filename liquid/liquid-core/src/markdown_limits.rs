use std::borrow::Cow;
use std::ops::Range;

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

use crate::markdown::Reader;
use crate::{MAX_IMPORTED_CELLS, MAX_IMPORTED_ROWS};

const MAX_CHAT_CELLS: usize = 4096;
pub(crate) const MAX_DEPTH: usize = 64;

#[derive(Clone, Copy, Default)]
pub(crate) struct Tables {
    pub(crate) cells: usize,
    rows: usize,
    chat: bool,
}

impl Tables {
    pub(crate) fn chat() -> Self {
        Self {
            chat: true,
            ..Self::default()
        }
    }

    pub(crate) fn accept(&mut self, rows: usize, width: usize) -> bool {
        let (rows, max_cells) = if self.chat {
            (rows, MAX_CHAT_CELLS)
        } else {
            let body = rows.saturating_sub(1);
            if body > MAX_IMPORTED_ROWS - self.rows {
                return false;
            }
            (body, MAX_IMPORTED_CELLS)
        };
        let cells = rows.saturating_mul(width);
        if cells > max_cells - self.cells {
            return false;
        }
        self.rows += rows;
        self.cells += cells;
        true
    }
}

fn table_size(body: &str, range: Range<usize>, chat: bool) -> Option<(usize, usize, usize)> {
    let mut lines = body[range.clone()].split_inclusive('\n');
    let head = lines
        .next()
        .filter(|line| line.contains('|') && line.ends_with('\n'))?;
    let start = range.start + head.len();
    let line = body[start..].lines().next()?;
    let rule = line.trim_start_matches([' ', '\t', '>']).trim_end();
    let dash = line.find('-')?;
    if !rule.contains('|') || !rule.bytes().all(|c| matches!(c, b'|' | b':' | b'-' | b' ')) {
        return None;
    }
    let width = rule.trim_matches('|').split('|').count();
    let rows = if lines.next().is_some() {
        1 + lines.count()
    } else {
        body[start..]
            .lines()
            .take(if chat {
                MAX_CHAT_CELLS / width + 1
            } else {
                MAX_IMPORTED_ROWS.min(MAX_IMPORTED_CELLS / width) + 2
            })
            .take_while(|line| !line.trim().is_empty())
            .count()
    };
    Some((start + dash, rows, width))
}

impl Reader {
    pub(crate) fn prepare<'a>(&mut self, body: &'a str, options: Options) -> Cow<'a, str> {
        let mut input = Cow::Borrowed(body);
        if !body.contains('|')
            && body
                .matches(['>', '-', '*', '+', '.', ')'])
                .nth(MAX_DEPTH)
                .is_none()
        {
            return input;
        }
        let mut tables = self.tables;
        let mut blocks = Parser::new_ext(body, options - Options::ENABLE_TABLES)
            .into_offset_iter()
            .peekable();
        let mut depth = 0;
        let mut outer = 0;
        while let Some((event, range)) = blocks.next() {
            match event {
                Event::Start(Tag::BlockQuote(_) | Tag::List(_)) => {
                    if depth == 0 {
                        outer = range.start;
                    }
                    depth += 1;
                    if depth == MAX_DEPTH + 1 {
                        self.plain.push(outer);
                    }
                }
                Event::End(TagEnd::BlockQuote(_) | TagEnd::List(_)) => depth -= 1,
                _ => {}
            }
            match event {
                Event::Start(Tag::Paragraph) => {}
                Event::Start(Tag::Heading { .. }) if !body[range.clone()].starts_with('#') => {}
                Event::Start(Tag::Item) => {
                    if let Some((Event::Start(tag), _)) = blocks.peek()
                        && matches!(
                            tag,
                            Tag::Paragraph
                                | Tag::List(_)
                                | Tag::BlockQuote(_)
                                | Tag::CodeBlock(_)
                                | Tag::HtmlBlock
                                | Tag::Heading { .. }
                        )
                    {
                        continue;
                    }
                }
                _ => continue,
            }
            let Some((at, rows, width)) = table_size(body, range.clone(), self.tables.chat) else {
                continue;
            };
            if !tables.accept(rows, width) {
                input.to_mut().replace_range(at..at + 1, "x");
                self.plain.push(range.start);
            }
        }
        self.plain.sort_unstable();
        input
    }
}
