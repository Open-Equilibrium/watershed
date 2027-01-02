use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use pulldown_cmark::{BrokenLink, CowStr, Event, LinkType, Parser, Tag};

use crate::markdown::{Item, Reader, options};

#[derive(Clone, Debug, PartialEq)]
pub struct MarkdownPatch {
    pub at: usize,
    pub removed: usize,
    pub items: Vec<Item>,
}

struct Part {
    cells: usize,
    at: usize,
    items: usize,
}

#[derive(Default)]
struct Label {
    to: Option<String>,
    parts: BTreeSet<usize>,
}

#[derive(Default)]
pub(crate) struct Labels {
    all: Vec<Label>,
    numbers: HashMap<String, Option<usize>>,
    numbered: HashMap<String, String>,
    open: Vec<(usize, usize)>,
}

#[derive(Default)]
pub struct GrowingMarkdown {
    text: String,
    body: usize,
    whole: bool,
    unread: usize,
    parts: Vec<Part>,
    items: usize,
    cut: usize,
    tail: Vec<Item>,
    pub(crate) labels: Labels,
}

struct Definition {
    at: usize,
    label: usize,
    to: String,
}

#[derive(Default)]
struct Parsed {
    items: Vec<Item>,
    blocks: Vec<(usize, usize, usize)>,
    named: Vec<(usize, usize)>,
}

pub(crate) fn coarse(label: &str) -> String {
    label
        .chars()
        .flat_map(char::to_lowercase)
        .flat_map(char::to_uppercase)
        .flat_map(char::to_lowercase)
        .collect()
}

impl Labels {
    fn number(&mut self, label: &str) -> Option<usize> {
        if let Some(number) = self.numbers.get(label) {
            return *number;
        }
        let next = self.all.len();
        let numbered = self.numbered.entry(coarse(label)).or_default();
        let end = numbered.len();
        numbered.push_str(&format!("[{label}]: <{next}>\n\n"));
        let number = Parser::new_ext(numbered, options())
            .reference_definitions()
            .get(label)
            .and_then(|first| first.dest.parse().ok());
        if number == Some(next) {
            self.all.push(Label::default());
        } else {
            numbered.truncate(end);
        }
        self.numbers.insert(label.to_string(), number);
        number
    }

    fn define(&mut self, tail: Vec<Definition>) -> Vec<usize> {
        let mut before = BTreeMap::new();
        for (_, label) in std::mem::take(&mut self.open) {
            before.insert(label, self.all[label].to.take());
        }
        for Definition { at, label, to } in tail {
            let first = &mut self.all[label].to;
            if first.is_none() {
                *first = Some(to);
                self.open.push((at, label));
                before.entry(label).or_default();
            }
        }
        before
            .into_iter()
            .filter(|(label, to)| self.all[*label].to != *to)
            .map(|(label, _)| label)
            .collect()
    }
}

fn parse(
    text: &str,
    cells: usize,
    labels: &mut Labels,
    define: impl FnOnce(&mut Labels, Vec<Definition>),
) -> Parsed {
    let mut parsed = Parsed::default();
    let mut reader = Reader::chat();
    reader.tables.cells = cells;
    let input = reader.prepare(text, options());
    let mut missing = Vec::new();
    let labels = RefCell::new(labels);
    let mut answer = |link: BrokenLink<'_>| {
        let mut labels = labels.borrow_mut();
        let label = labels.number(&link.reference)?;
        let known = labels.all[label].to.is_some();
        missing.push((link.span.start, label));
        known.then(|| (CowStr::from(""), CowStr::from("")))
    };
    let events = Parser::new_with_broken_link_callback(&input, options(), Some(&mut answer))
        .into_offset_iter();
    let found = events.reference_definitions().iter();
    let found = found
        .filter_map(|(label, found)| {
            Some(Definition {
                at: found.span.start,
                label: labels.borrow_mut().number(label)?,
                to: found.dest.to_string(),
            })
        })
        .collect();
    define(&mut labels.borrow_mut(), found);
    let mut depth = 0;
    for (mut event, range) in events {
        if let Event::End(_) = event {
            depth -= 1;
        } else if depth == 0 {
            parsed
                .blocks
                .push((range.start, reader.items.len(), reader.tables.cells));
        }
        if let Event::Start(_) = event {
            depth += 1;
        }
        if let Event::Start(
            Tag::Link {
                link_type,
                dest_url,
                id,
                ..
            }
            | Tag::Image {
                link_type,
                dest_url,
                id,
                ..
            },
        ) = &mut event
            && !matches!(
                link_type,
                LinkType::Inline | LinkType::Autolink | LinkType::Email
            )
        {
            let mut labels = labels.borrow_mut();
            if let Some(label) = labels.number(id) {
                parsed.named.push((range.start, label));
                if let Some(to) = &labels.all[label].to {
                    *dest_url = to.clone().into();
                }
            }
        }
        reader.take(text, event, range);
        reader.items.pop_if(|item| *item == Item::Break);
    }
    reader.close();
    parsed.named.extend(missing);
    parsed.items = reader.items;
    parsed
}

fn line_of(text: &str, at: usize) -> Option<usize> {
    let line = text[..at].rfind('\n')? + 1;
    let before = text[..line - 1].rsplit('\n').next()?;
    let blank = |text: &str| text.chars().all(|ch| ch == ' ' || ch == '\t');
    (line > 1 && blank(before) && blank(&text[line..at]) && text[at..].contains('\n'))
        .then_some(line)
}

impl GrowingMarkdown {
    pub fn add(&mut self, piece: &str) -> Vec<MarkdownPatch> {
        if self.text.ends_with('\r') && piece.starts_with('\n') {
            self.text.pop();
        }
        self.text.push_str(&piece.replace("\r\n", "\n"));
        let shown = self.items + self.tail.len();
        let whole = self.whole;
        let body = self.body_start();
        if body != self.body || (body > 0 && !whole) {
            return self.restart(body, shown);
        }
        let (closed, start) = (self.parts.len(), self.items);
        let old = std::mem::take(&mut self.tail);
        let (items, changed) = self.read_tail();
        let before = self.items;
        let mut patches = self.read_again(&changed, closed);
        let same = old.iter().zip(&items).take_while(|(a, b)| a == b).count();
        if same < old.len().max(items.len()) {
            patches.push(MarkdownPatch {
                at: start + self.items - before + same,
                removed: old.len() - same,
                items: items[same..].to_vec(),
            });
        }
        patches
    }

    fn body_start(&mut self) -> usize {
        if self.whole || !self.text.starts_with("---\n") {
            return self.body;
        }
        let mut at = self.unread.max(4);
        for line in self.text[at..].split_inclusive('\n') {
            let end = at + line.len();
            if line.trim_end() == "---" {
                self.whole = line.ends_with('\n');
                return end;
            }
            if line.ends_with('\n') {
                at = end;
            }
        }
        self.unread = at;
        0
    }

    fn restart(&mut self, body: usize, shown: usize) -> Vec<MarkdownPatch> {
        self.body = body;
        self.cut = body;
        self.items = 0;
        self.parts.clear();
        self.tail.clear();
        self.labels = Labels::default();
        let mut all = Vec::new();
        if body > 0 {
            let mut reader = Reader::chat();
            reader.raw(&self.text[..body]);
            all = reader.items;
            self.items = all.len();
            self.parts.push(Part {
                at: 0,
                cells: 0,
                items: all.len(),
            });
        }
        all.extend(self.read_tail().0);
        vec![MarkdownPatch {
            at: 0,
            removed: shown,
            items: all,
        }]
    }

    fn cells_before(&self, part: usize) -> usize {
        self.parts[..part].last().map_or(0, |part| part.cells)
    }

    fn read_again(&mut self, changed: &[usize], closed: usize) -> Vec<MarkdownPatch> {
        let named = changed
            .iter()
            .flat_map(|label| &self.labels.all[*label].parts);
        let parts: BTreeSet<usize> = named.copied().filter(|part| *part < closed).collect();
        let mut patches = Vec::new();
        let (mut at, mut next) = (0, 0);
        for part in parts {
            at += self.parts[next..part]
                .iter()
                .map(|part| part.items)
                .sum::<usize>();
            next = part + 1;
            let from = self.parts[part].at;
            let to = self.parts.get(next).map_or(self.cut, |next| next.at);
            let parsed = parse(
                &self.text[from..to],
                self.cells_before(part),
                &mut self.labels,
                |_, _| {},
            );
            for (_, label) in parsed.named {
                self.labels.all[label].parts.insert(part);
            }
            let shown = parsed.items.len();
            let removed = std::mem::replace(&mut self.parts[part].items, shown);
            self.items = self.items - removed + shown;
            patches.push(MarkdownPatch {
                at,
                removed,
                items: parsed.items,
            });
            at += shown;
        }
        patches
    }

    fn read_tail(&mut self) -> (Vec<Item>, Vec<usize>) {
        let from = self.cut;
        let source = &self.text[from..];
        let mut changed = Vec::new();
        let parsed = parse(
            source,
            self.cells_before(self.parts.len()),
            &mut self.labels,
            |labels, found| {
                changed = labels.define(found);
            },
        );
        let ends: Vec<_> = parsed
            .blocks
            .iter()
            .filter_map(|(at, items, cells)| Some((line_of(source, *at)?, *items, *cells)))
            .collect();
        let first = self.parts.len();
        let (mut at, mut items) = (0, 0);
        for (end, shown, cells) in &ends {
            self.parts.push(Part {
                at: from + at,
                cells: *cells,
                items: shown - items,
            });
            (at, items) = (*end, *shown);
        }
        self.cut = from + at;
        self.items += items;
        self.tail = parsed.items[items..].to_vec();
        self.labels.open.retain(|(place, _)| *place >= at);
        for (at, label) in parsed.named {
            let part = first + ends.partition_point(|(end, _, _)| *end <= at);
            if part < self.parts.len() {
                self.labels.all[label].parts.insert(part);
            }
        }
        (parsed.items, changed)
    }
}
