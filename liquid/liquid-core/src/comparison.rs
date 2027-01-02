use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use crate::revision_changes::{ChangePlace, ObjectChange, Target};
use crate::text_diff::paired;
use crate::{Cell, Document, FieldId, Paragraph, ParagraphId, TextStyle};

pub const TEXT_LIMIT: usize = 5_000;
const NAME_LIMIT: usize = 60;

#[derive(Debug)]
pub(crate) struct ShownCell {
    pub(crate) field: FieldId,
    pub(crate) name: String,
    pub(crate) cell: Cell,
    pub(crate) text: String,
}

impl PartialEq for ShownCell {
    fn eq(&self, other: &Self) -> bool {
        self.field == other.field && self.cell == other.cell && self.text == other.text
    }
}

impl ShownCell {
    fn ticks(&self) -> bool {
        matches!(self.cell, Cell::Checkbox(_))
    }

    fn words(&self) -> &str {
        if self.ticks() { &self.name } else { &self.text }
    }

    fn since(&self, before: Option<&Self>) -> String {
        match before.filter(|was| was.text == self.text && was.cell != self.cell) {
            Some(was) => {
                let note = self.cell.told_apart_from(&was.cell);
                format!("{} ({note})", self.text).trim_start().to_owned()
            }
            None => self.words().to_owned(),
        }
    }
}

#[derive(Debug, PartialEq)]
pub(crate) enum Content {
    Text(String),
    Drawing(usize),
    Cells(Vec<ShownCell>),
    Paragraphs(Vec<Paragraph>),
}

#[derive(Debug, PartialEq)]
pub(crate) struct Shown {
    pub(crate) kind: &'static str,
    pub(crate) content: Content,
    pub(crate) ending: &'static str,
}

impl Shown {
    fn cells(&self) -> &[ShownCell] {
        match &self.content {
            Content::Cells(cells) => cells,
            _ => &[],
        }
    }

    fn words(&self) -> String {
        match &self.content {
            Content::Text(text) => text.clone(),
            Content::Drawing(1) => "1 element".into(),
            Content::Drawing(count) => format!("{count} elements"),
            Content::Cells(cells) => joined(cells.iter().map(|cell| cell.words().to_owned())),
            Content::Paragraphs(paragraphs) => {
                let texts: Vec<String> = paragraphs.iter().map(Paragraph::text).collect();
                texts.join(" / ")
            }
        }
    }

    fn since(&self, before: &Self) -> String {
        let cells = self.cells();
        let text = match cells.is_empty() {
            true => self.words(),
            false => joined(
                cells
                    .iter()
                    .map(|cell| cell.since(held(before, &cell.field))),
            ),
        };
        if text == before.words() && self.ending == before.ending {
            format!("{text} (changed)").trim_start().to_owned()
        } else {
            text
        }
    }
}

fn held<'a>(shown: &'a Shown, field: &FieldId) -> Option<&'a ShownCell> {
    shown.cells().iter().find(|cell| cell.field == *field)
}

fn joined(texts: impl Iterator<Item = String>) -> String {
    let shown: Vec<String> = texts.filter(|text| !text.is_empty()).collect();
    shown.join(", ")
}

fn clip(text: &str, limit: usize) -> String {
    let text = text.trim();
    match text.char_indices().nth(limit) {
        Some((cut, _)) => format!("{}…", &text[..cut]),
        None => text.to_owned(),
    }
}

fn change(
    place: ChangePlace,
    (kind, name): (&str, &str),
    [before, after]: [Option<String>; 2],
) -> ObjectChange {
    ObjectChange {
        kind: kind.into(),
        name: name.trim().chars().take(NAME_LIMIT).collect(),
        before,
        after,
        values_before: Vec::new(),
        values_after: Vec::new(),
        place,
    }
}

fn style_kind(style: TextStyle) -> &'static str {
    match style {
        TextStyle::Heading(_) => "Heading",
        TextStyle::Paragraph => "Paragraph",
        TextStyle::Bullet | TextStyle::Numbered => "List item",
        TextStyle::Todo { .. } => "To-do",
        TextStyle::Quote => "Quote",
        TextStyle::Toggle { .. } => "Toggle",
    }
}

fn style_name(style: TextStyle) -> Cow<'static, str> {
    match style {
        TextStyle::Heading(level) => format!("Heading {level}").into(),
        TextStyle::Bullet => "Bulleted list".into(),
        TextStyle::Numbered => "Numbered list".into(),
        _ => style_kind(style).into(),
    }
}

fn tick(done: bool) -> &'static str {
    match done {
        true => "checked",
        false => "not checked",
    }
}

pub(crate) fn restyled(was: &Paragraph, now: &Paragraph) -> Option<[Cow<'static, str>; 2]> {
    let framed = |line: &Paragraph| match &line.callout {
        Some(callout) => format!("In a {} callout", callout.kind.word()).into(),
        None => "Outside a callout".into(),
    };
    let names = match (was.style, now.style) {
        (TextStyle::Todo { done }, TextStyle::Todo { done: ticked }) if done != ticked => {
            [done, ticked].map(|done| tick(done).into())
        }
        (before, after) if before == after => [was, now].map(framed),
        styles => <[_; 2]>::from(styles).map(style_name),
    };
    (names[0] != names[1]).then_some(names)
}

pub(crate) type Line<'a> = (Option<&'a Paragraph>, Option<&'a Paragraph>);

pub(crate) fn lines<'a>(before: &'a [Paragraph], after: &'a [Paragraph]) -> Vec<Line<'a>> {
    let all = |side: &'a [Paragraph]| -> Vec<&'a Paragraph> { side.iter().collect() };
    let pairs = paired(all(before), all(after), |line| line.id.clone()).into_iter();
    pairs.map(|(_, was, now)| (was, now)).collect()
}

#[derive(Default)]
pub(crate) struct Moved(HashSet<(ParagraphId, String)>);

impl Moved {
    fn key(line: &Paragraph) -> (ParagraphId, String) {
        let words = format!("{}{:?}{:?}", line.text(), line.style, line.callout);
        (line.id.clone(), words)
    }

    pub(crate) fn has(&self, line: &Paragraph) -> bool {
        !self.0.is_empty() && self.0.contains(&Self::key(line))
    }
}

fn paragraphs(shown: &Option<Shown>) -> Option<&[Paragraph]> {
    match shown.as_ref().map(|shown| &shown.content) {
        None => Some(&[]),
        Some(Content::Paragraphs(paragraphs)) => Some(paragraphs),
        _ => None,
    }
}

#[derive(Debug)]
pub(crate) struct Seen {
    pub(crate) target: Target,
    pub(crate) document: Document,
    pub(crate) before: Option<Shown>,
    pub(crate) after: Option<Shown>,
}

impl Seen {
    pub(crate) fn stays(&self) -> bool {
        self.before.is_some() == self.after.is_some()
    }

    pub(crate) fn paragraphs(&self) -> Option<[&[Paragraph]; 2]> {
        Some([paragraphs(&self.before)?, paragraphs(&self.after)?])
    }

    pub(crate) fn whole(&self, limit: usize) -> Option<ObjectChange> {
        let shown = self.after.as_ref().or(self.before.as_ref())?;
        let words = |shown: &Option<Shown>| shown.as_ref().map(Shown::words);
        let (before, after) = (words(&self.before), words(&self.after));
        if self.before == self.after && !matches!(shown.content, Content::Drawing(_))
            || self.paragraphs().is_some() && before == after
        {
            return None;
        }
        let name = after.as_ref().or(before.as_ref()).cloned();
        let since = match (&self.before, &self.after) {
            (Some(before), Some(after)) => Some(after.since(before)),
            _ => after,
        };
        let clipped = |text: Option<String>, shown: &Option<Shown>| {
            Some(clip(&text?, limit) + shown.as_ref()?.ending)
        };
        Some(change(
            self.target.place(),
            (shown.kind, &name.unwrap_or_default()),
            [clipped(before, &self.before), clipped(since, &self.after)],
        ))
    }

    fn cells(&self, before: &Shown, after: &Shown) -> Vec<ObjectChange> {
        let title = after.cells().first().map_or("", ShownCell::words);
        let gone = before.cells().iter();
        let gone = gone.filter(|was| held(after, &was.field).is_none());
        let fields = after.cells().iter().chain(gone);
        let changed = fields.filter_map(|cell| {
            let (was, now) = (held(before, &cell.field), held(after, &cell.field));
            if was == now {
                return None;
            }
            let sides = [(was, None), (now, was)].map(|(held, since)| match held {
                Some(held) if held.ticks() => Some(tick(true).to_owned()),
                None if cell.ticks() => Some(tick(false).to_owned()),
                held => held.map(|held| clip(&held.since(since), TEXT_LIMIT)),
            });
            let mut place = self.target.place();
            place.field = Some(cell.field.clone());
            Some(change(place, (&cell.name, title), sides))
        });
        changed.collect()
    }

    fn text(&self, sides: [&[Paragraph]; 2], moved: &Moved) -> Vec<ObjectChange> {
        let mut changes = Vec::new();
        for (was, now) in lines(sides[0], sides[1]) {
            let Some(line) = now.or(was) else {
                continue;
            };
            let text = line.text();
            let kind = style_kind(line.style);
            if let (Some(was), Some(now)) = (was, now) {
                if let Some(names) = restyled(was, now) {
                    let label = Some(clip(&text, NAME_LIMIT)).filter(|label| !label.is_empty());
                    let label = label.as_deref().unwrap_or(kind);
                    let sides = names.map(|name| Some(name.into_owned()));
                    changes.push(change(self.target.place(), (label, &text), sides));
                }
                if was.text() == text {
                    continue;
                }
            } else if moved.has(line) {
                continue;
            }
            let sides = [was, now].map(|side| Some(clip(&side?.text(), TEXT_LIMIT)));
            changes.push(change(self.target.place(), (kind, &text), sides));
        }
        changes
    }
}

#[derive(Default)]
pub(crate) struct Comparison {
    pub(crate) seen: Vec<Seen>,
    pub(crate) position: HashMap<Target, usize>,
}

impl Comparison {
    pub(crate) fn moved(&self) -> Moved {
        let mut sides = [HashSet::new(), HashSet::new()];
        for [was, now] in self.seen.iter().filter_map(Seen::paragraphs) {
            for line in lines(was, now) {
                match line {
                    (Some(gone), None) => sides[0].insert(Moved::key(gone)),
                    (None, Some(come)) => sides[1].insert(Moved::key(come)),
                    _ => continue,
                };
            }
        }
        let [gone, come] = sides;
        Moved(gone.into_iter().filter(|key| come.contains(key)).collect())
    }

    pub(crate) fn told_alone(&self, seen: &Seen) -> bool {
        let Target::View(_, block) = &seen.target else {
            return true;
        };
        let made = Target::Table(block.clone());
        let named = |shown: &Option<Shown>| shown.as_ref().is_some_and(|it| !it.kind.is_empty());
        let made = self.seen.iter().any(|it| it.target == made && !it.stays());
        !made && (named(&seen.before) || named(&seen.after))
    }

    pub(crate) fn told(&self) -> (Vec<ObjectChange>, bool) {
        let moved = self.moved();
        let mut all = Vec::new();
        let mut arranged = false;
        for seen in &self.seen {
            let changes = match (&seen.before, &seen.after) {
                _ if !self.told_alone(seen) => Vec::new(),
                (Some(before), Some(after)) if matches!(seen.target, Target::Row(..)) => {
                    seen.cells(before, after)
                }
                _ => match seen.paragraphs() {
                    Some(sides) => seen.text(sides, &moved),
                    None => seen.whole(TEXT_LIMIT).into_iter().collect(),
                },
            };
            let within = matches!(seen.document, Document::Page(_) | Document::Table(_));
            arranged |= changes.is_empty() && seen.stays() && within;
            all.extend(changes);
        }
        (all, arranged)
    }
}
