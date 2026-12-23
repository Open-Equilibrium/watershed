use std::collections::{BTreeSet, HashMap};
use std::ops::Range;

use pulldown_cmark::{BrokenLink, CowStr, Event, LinkType, Parser, Tag};

use crate::markdown::{Item, Reader, options};

const APART: &str = "\n\n<!-- -->\n\n";

#[derive(Clone, Debug, PartialEq)]
pub struct MarkdownPatch {
    pub at: usize,
    pub removed: usize,
    pub items: Vec<Item>,
}

struct Part {
    at: usize,
    items: usize,
}

struct Definition {
    to: String,
    at: usize,
}

#[derive(Default)]
pub struct GrowingMarkdown {
    text: String,
    body: usize,
    whole: bool,
    unread: usize,
    parts: Vec<Part>,
    cut: usize,
    tail: Vec<Item>,
    closed: HashMap<String, Definition>,
    open: HashMap<String, String>,
    uses: HashMap<String, BTreeSet<usize>>,
    #[cfg(test)]
    pub(crate) parsed: usize,
}

#[derive(Default)]
struct Parsed {
    items: Vec<Item>,
    blocks: Vec<(usize, usize)>,
    labels: Vec<(usize, String)>,
    definitions: Vec<(String, Definition)>,
}

fn folded(label: &str) -> String {
    let words: Vec<&str> = label.split_whitespace().collect();
    words.join(" ").to_lowercase().to_uppercase().to_lowercase()
}

fn parse(lead: &str, body: &str, to: &dyn Fn(&str) -> Option<String>) -> Parsed {
    let text = &format!("{lead}{body}");
    let mut parsed = Parsed::default();
    let mut reader = Reader::chat();
    let mut asked = Vec::new();
    let mut answer = |link: BrokenLink<'_>| {
        let label = folded(&link.reference);
        let found = to(&label);
        asked.push((link.span.start, label));
        found.map(|to| (CowStr::from(to), CowStr::from("")))
    };
    let events = Parser::new_with_broken_link_callback(text, options(), Some(&mut answer))
        .into_offset_iter();
    for (label, definition) in events.reference_definitions().iter() {
        if let Some(at) = definition.span.start.checked_sub(lead.len()) {
            let to = definition.dest.to_string();
            let definition = Definition { to, at };
            parsed.definitions.push((folded(label), definition));
        }
    }
    let mut depth = 0;
    for (event, range) in events {
        let Some(at) = range.start.checked_sub(lead.len()) else {
            continue;
        };
        if let Event::End(_) = event {
            depth -= 1;
        } else if depth == 0 {
            parsed.blocks.push((at, reader.items.len()));
        }
        if let Event::Start(tag) = &event {
            depth += 1;
            if let Tag::Link { link_type, id, .. } | Tag::Image { link_type, id, .. } = tag
                && matches!(
                    link_type,
                    LinkType::Reference | LinkType::Collapsed | LinkType::Shortcut
                )
            {
                parsed.labels.push((at, folded(id)));
            }
        }
        reader.take(text, event, range);
        reader.items.pop_if(|item| *item == Item::Break);
    }
    reader.close();
    let asked = asked.into_iter();
    let asked = asked.filter_map(|(at, label)| Some((at.checked_sub(lead.len())?, label)));
    parsed.labels.extend(asked);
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
        let shown = self.items() + self.tail.len();
        let whole = self.whole;
        let body = self.body_start();
        if body != self.body || (body > 0 && !whole) {
            return self.restart(body, shown);
        }
        let mut patches = Vec::new();
        let closed = self.parts.len();
        let old = std::mem::take(&mut self.tail);
        let start = self.items();
        let (items, changed) = self.read_tail();
        let mut parts = BTreeSet::new();
        for label in &changed {
            parts.extend(self.uses.get(label).into_iter().flatten().copied());
        }
        let mut moved = 0;
        for part in parts.into_iter().filter(|part| *part < closed) {
            let before = self.parts[part].items;
            let at = self.parts[..part].iter().map(|part| part.items).sum();
            let items = self.read_part(part);
            moved += items.len().wrapping_sub(before);
            patches.push(MarkdownPatch {
                at,
                removed: before,
                items,
            });
        }
        let same = old.iter().zip(&items).take_while(|(a, b)| a == b).count();
        if same < old.len().max(items.len()) {
            patches.push(MarkdownPatch {
                at: start.wrapping_add(moved) + same,
                removed: old.len() - same,
                items: items[same..].to_vec(),
            });
        }
        patches
    }

    fn items(&self) -> usize {
        self.parts.iter().map(|part| part.items).sum()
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
        self.parts.clear();
        self.tail.clear();
        self.closed.clear();
        self.open.clear();
        self.uses.clear();
        let mut all = Vec::new();
        if body > 0 {
            let mut reader = Reader::chat();
            reader.raw(&self.text[..body]);
            all = reader.items;
            self.parts.push(Part {
                at: 0,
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

    fn end_of(&self, part: usize) -> usize {
        self.parts.get(part + 1).map_or(self.cut, |next| next.at)
    }

    fn part_at(&self, at: usize) -> usize {
        self.parts.partition_point(|part| part.at <= at) - 1
    }

    fn read(&mut self, range: Range<usize>) -> Parsed {
        let body = &self.text[range.clone()];
        let to = |label: &str| {
            let open = (range.end <= self.cut).then_some(&self.open);
            let closed = self.closed.get(label).map(|definition| &definition.to);
            closed.or_else(|| open?.get(label)).cloned()
        };
        let mut parsed = parse("", body, &to);
        let leads: BTreeSet<usize> = parsed
            .definitions
            .iter()
            .filter_map(|(label, own)| {
                let first = self.closed.get(label)?;
                (first.at < range.start && first.to != own.to).then(|| self.part_at(first.at))
            })
            .collect();
        if !leads.is_empty() {
            let leads = leads.into_iter();
            let lead: String = leads
                .map(|part| {
                    let source = &self.text[self.parts[part].at..self.end_of(part)];
                    format!("{source}{APART}")
                })
                .collect();
            let first = parse(&lead, body, &to);
            parsed.items = first.items;
            parsed.blocks = first.blocks;
        }
        #[cfg(test)]
        {
            self.parsed += range.len();
        }
        for (_, definition) in &mut parsed.definitions {
            definition.at += range.start;
        }
        parsed
    }

    fn read_part(&mut self, part: usize) -> Vec<Item> {
        let range = self.parts[part].at..self.end_of(part);
        let parsed = self.read(range);
        self.parts[part].items = parsed.items.len();
        for (_, label) in parsed.labels {
            self.uses.entry(label).or_default().insert(part);
        }
        parsed.items
    }

    fn read_tail(&mut self) -> (Vec<Item>, Vec<String>) {
        let from = self.cut;
        let parsed = self.read(from..self.text.len());
        let source = &self.text[from..];
        let ends: Vec<(usize, usize)> = parsed
            .blocks
            .iter()
            .filter_map(|(at, items)| Some((line_of(source, *at)?, *items)))
            .collect();
        let known: Vec<(String, Option<String>)> = self
            .open
            .keys()
            .chain(parsed.definitions.iter().map(|(label, _)| label))
            .map(|label| (label.clone(), self.target(label)))
            .collect();
        let first = self.parts.len();
        let (mut at, mut items) = (0, 0);
        for (end, shown) in &ends {
            self.parts.push(Part {
                at: from + at,
                items: shown - items,
            });
            (at, items) = (*end, *shown);
        }
        self.cut = from + at;
        self.tail = parsed.items[items..].to_vec();
        for (at, label) in parsed.labels {
            let part = first + ends.partition_point(|(end, _)| *end <= at);
            if part < self.parts.len() {
                self.uses.entry(label).or_default().insert(part);
            }
        }
        self.open.clear();
        for (label, definition) in parsed.definitions {
            if definition.at >= self.cut {
                self.open.insert(label, definition.to);
            } else {
                self.closed.entry(label).or_insert(definition);
            }
        }
        let changed = known
            .into_iter()
            .filter(|(label, before)| self.target(label) != *before)
            .map(|(label, _)| label)
            .collect();
        (parsed.items, changed)
    }

    fn target(&self, label: &str) -> Option<String> {
        let closed = self.closed.get(label).map(|definition| &definition.to);
        closed.or_else(|| self.open.get(label)).cloned()
    }
}
