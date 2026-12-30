use std::collections::HashMap;
use std::ops::Range;

use automerge::{AutoCommit, ObjId, ReadDoc, ScalarValue};
use sha2::{Digest, Sha256};

use crate::markdown::{self, Line, ValueLink};
use crate::page_edit::refused;
use crate::page_sheet::{Given, Sheet, whole};
use crate::section::{self, VALUE, ValueRun, shown_text};
use crate::section_value::{EMPTY, MAX_VALUES};
use crate::{BlockId, Error, Paragraph, TextMark, model};

pub(crate) const VALUE_LINK: &str = "liquid://value/";

const LETTERS: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";
const LENGTH: usize = 10;

struct Named {
    run: ValueRun,
    own: String,
}

fn short(text: &str) -> String {
    let hash = Sha256::digest(text);
    let letters = hash.iter().take(LENGTH);
    let letters = letters.map(|byte| char::from(LETTERS[usize::from(byte % 32)]));
    letters.collect()
}

pub(crate) fn opaque(id: &crate::ParagraphId, index: usize) -> String {
    format!("{VALUE_LINK}{}", short(&format!("{}:{index}", id.as_str())))
}

fn own_id(doc: &AutoCommit, text: &ObjId, at: usize) -> Result<String, Error> {
    let (_, element) = doc.get(text, at)?.ok_or(Error::OutOfRange)?;
    Ok(short(&element.to_string()))
}

fn values_from(doc: &AutoCommit, text: &ObjId, from: usize) -> Result<Vec<Named>, Error> {
    let runs = section::value_runs(doc, text)?;
    if runs.is_empty() {
        return Ok(Vec::new());
    }
    let units: Vec<u16> = doc.text(text)?.encode_utf16().collect();
    let sign = VALUE.encode_utf16().next();
    let is_value =
        |at: &usize| units.get(*at).copied() == sign && section::marker(doc, text, *at).is_none();
    let mut found = Vec::new();
    for run in runs {
        for at in (run.start.max(from)..run.end).filter(is_value) {
            found.push(Named {
                own: own_id(doc, text, at)?,
                run: ValueRun {
                    start: at,
                    end: at + 1,
                    ..run.clone()
                },
            });
        }
    }
    Ok(found)
}

pub(crate) fn ids_of(doc: &AutoCommit, sections: &[BlockId]) -> Result<Vec<String>, Error> {
    let mut found = Vec::new();
    let mut claims: HashMap<String, usize> = HashMap::new();
    for block in sections {
        let Some(text) = model::section_object(doc, block.as_str()) else {
            continue;
        };
        let mut units = 0..doc.length(&text);
        let Some(first) = units.find(|at| section::marker(doc, &text, *at).is_some()) else {
            continue;
        };
        for Named { run, own } in values_from(doc, &text, first)? {
            let claim = run.id.unwrap_or_else(|| own.clone());
            *claims.entry(claim.clone()).or_default() += 1;
            found.push((claim, own));
        }
    }
    let ids = found.into_iter().map(|(claim, own)| match claims[&claim] {
        1 => claim,
        _ => short(&own),
    });
    Ok(ids.collect())
}

pub(crate) fn carry(doc: &mut AutoCommit, text: &ObjId, from: usize) -> Result<(), Error> {
    for Named { mut run, own } in values_from(doc, text, from)? {
        if run.id.is_none() {
            run.id = Some(own);
            let shown = run.stored.clone();
            section::set_value(doc, text, &run, &shown)?;
        }
    }
    Ok(())
}

type Runs = Vec<(String, Vec<TextMark>)>;

pub(crate) fn id_in(mark: &TextMark) -> Option<&str> {
    match mark {
        TextMark::Link(url) => url.strip_prefix(VALUE_LINK),
        _ => None,
    }
}

fn is_value(mark: &TextMark) -> bool {
    matches!(mark, TextMark::Value { .. })
}

fn is_link(mark: &TextMark) -> bool {
    matches!(mark, TextMark::Link(_))
}

pub(crate) fn linked(line: Line, ids: &mut impl Iterator<Item = String>) -> Line {
    let mut runs: Runs = Vec::new();
    for (text, mut marks) in line.runs {
        if crate::text_mention::in_marks(&marks).is_none() {
            marks.retain(|mark| id_in(mark).is_none());
        }
        let Some(value) = marks.iter().position(is_value) else {
            runs.push((text, marks));
            continue;
        };
        let value = marks.remove(value);
        for ch in text.chars() {
            let id = ids.by_ref().take(usize::from(VALUE.starts_with(ch))).next();
            let mut marks = marks.clone();
            if let (Some(id), TextMark::Value { formula, .. }) = (id, &value) {
                let shown = shown_text(VALUE, std::slice::from_ref(&value));
                let shown = shown.replace(['\n', '\r'], " ");
                let shown = Some(shown).filter(|shown| !shown.trim().is_empty());
                marks.retain(|mark| !is_link(mark));
                marks.push(TextMark::Link(format!("{VALUE_LINK}{id}")));
                marks.push(TextMark::Value {
                    formula: formula.clone(),
                    shown: shown.unwrap_or_else(|| EMPTY.into()),
                    id: None,
                });
            }
            match runs.last_mut() {
                Some((text, same)) if *same == marks => text.push(ch),
                _ => runs.push((ch.into(), marks)),
            }
        }
    }
    Line { runs, ..line }
}

fn ids_in(line: &Line) -> impl Iterator<Item = &str> {
    let marks = line.runs.iter().flat_map(|(_, marks)| marks);
    marks.filter_map(id_in)
}

pub(crate) struct Place {
    pub(crate) at: Range<usize>,
    pub(crate) shown: String,
    pub(crate) signs: String,
}

#[derive(Default)]
pub(crate) struct Values {
    kept: HashMap<String, Vec<TextMark>>,
    pub(crate) titles: HashMap<String, String>,
}

impl Values {
    pub(crate) fn add(
        &mut self,
        paragraphs: &[Paragraph],
        ids: &mut impl Iterator<Item = String>,
    ) -> Vec<String> {
        let runs = paragraphs.iter().flat_map(|paragraph| &paragraph.runs);
        let runs = runs.filter(|run| run.marks.iter().any(is_value));
        let values = runs.flat_map(|run| run.text.matches(VALUE).map(|_| &run.marks));
        let known = values.zip(ids).map(|(marks, id)| {
            let kept = marks.iter().filter(|mark| is_value(mark) || is_link(mark));
            let mut kept: Vec<TextMark> = kept.cloned().collect();
            for mark in &mut kept {
                if let TextMark::Value { id: named, .. } = mark {
                    *named = Some(id.clone());
                }
            }
            self.kept.insert(id.clone(), kept);
            id
        });
        known.collect()
    }

    pub(crate) fn remember(&mut self, line: &Line) {
        for (_, marks) in &line.runs {
            if let Some(id) = marks.iter().find_map(id_in)
                && let Some(mark) = marks.iter().find(|m| matches!(m, TextMark::Mention { .. }))
            {
                self.kept.insert(id.into(), vec![mark.clone()]);
            }
        }
    }

    pub(crate) fn stored(&self, runs: Runs) -> Runs {
        let runs = runs.into_iter().map(|(text, mut marks)| {
            if let Some(kept) = marks
                .iter()
                .find_map(id_in)
                .and_then(|id| self.kept.get(id))
            {
                let kept = kept.clone();
                marks.retain(|mark| !is_link(mark));
                marks.extend(kept);
            }
            (text, marks)
        });
        runs.collect()
    }

    pub(crate) fn places(&self, text: &str) -> Vec<Place> {
        let links = markdown::value_links(text).into_iter();
        let links = links.filter(|link| link.in_text);
        let shown = links.filter_map(|link| {
            let marks = self.kept.get(&link.id)?;
            Some(Place {
                at: link.at,
                shown: shown_text(VALUE, marks),
                signs: markdown::signs(&link.marks),
            })
        });
        shown.collect()
    }

    fn standing<'a>(&self, sheets: &'a [Sheet], links: &'a [Links]) -> HashMap<&'a str, usize> {
        let still = sheets.iter().filter(|sheet| sheet.given.is_empty());
        let still = still.flat_map(|sheet| &sheet.lines).flat_map(ids_in);
        let links = links.iter().flat_map(|links| &links.now);
        let named = links.filter(|link| link.in_text);
        let mut standing = HashMap::new();
        for id in still.chain(named.map(|link| link.id.as_str())) {
            *standing.entry(id).or_default() += 1;
        }
        standing
    }

    pub(crate) fn check(&self, sheets: &[Sheet]) -> Result<(), Error> {
        let links: Vec<Links> = sheets.iter().filter_map(Links::of).collect();
        let standing = self.standing(sheets, &links);
        if let Some(id) = standing.keys().find(|id| !self.kept.contains_key(**id)) {
            return refused(&format!(
                "This Page holds no calculated value “{id}”. Read the Page again."
            ));
        }
        if standing.values().any(|count| *count > 1) {
            return refused(
                "The link of a calculated value stands for that one value, so it can stand in \
                 the Page only once.",
            );
        }
        let gone = |id: &str| self.kept.contains_key(id) && !standing.contains_key(id);
        for links in &links {
            if links.now.iter().any(|link| !link.in_text) || links.freezes(gone) {
                return refused(
                    "A calculated value stands only in plain text, not in code, a formula, an \
                     image or a table.",
                );
            }
            let count = |links: &[ValueLink]| links.iter().filter(|link| link.in_text).count();
            if count(&links.now) > MAX_VALUES.max(count(&links.was)) {
                return Err(Error::TooLarge);
            }
        }
        Ok(())
    }

    pub(crate) fn removed(&self, sheets: &[Sheet]) -> usize {
        let links: Vec<Links> = sheets.iter().filter_map(Links::of).collect();
        let standing = self.standing(sheets, &links);
        let gone = |id: &&String| !standing.contains_key(id.as_str());
        self.kept.keys().filter(gone).count()
    }
}

struct Links<'a> {
    sheet: &'a Sheet,
    was: Vec<ValueLink>,
    now: Vec<ValueLink>,
}

fn spelled<'a>(text: &'a str, part: &Range<usize>, links: &[ValueLink]) -> HashMap<&'a str, usize> {
    let mut found = HashMap::new();
    for (at, _) in text[part.clone()].match_indices(VALUE_LINK) {
        let at = part.start + at;
        let next = links.partition_point(|link| link.at.end <= at);
        if links.get(next).is_some_and(|link| link.at.start <= at) {
            continue;
        }
        let id = &text[at + VALUE_LINK.len()..];
        let mut letters = id.bytes().take(LENGTH);
        let end = letters.position(|byte| !byte.is_ascii_alphanumeric());
        *found
            .entry(&id[..end.unwrap_or(LENGTH.min(id.len()))])
            .or_default() += 1;
    }
    found
}

fn standing_in(links: &[ValueLink], part: Range<usize>) -> impl Iterator<Item = (usize, &str)> {
    let first = links.partition_point(|link| link.at.start < part.start);
    let inside = links[first..].iter();
    let inside = inside.take_while(move |link| link.at.start < part.end);
    let inside = inside.filter(|link| link.in_text);
    inside.map(move |link| (link.at.start - part.start, link.id.as_str()))
}

impl<'a> Links<'a> {
    fn of(sheet: &'a Sheet) -> Option<Self> {
        let links = |text: &str| match sheet.holds_lines() {
            true => markdown::value_links(text),
            false => Vec::new(),
        };
        (!sheet.given.is_empty()).then(|| Self {
            sheet,
            was: links(sheet.read.as_deref().unwrap_or_default()),
            now: links(&sheet.text),
        })
    }

    fn freezes(&self, gone: impl Fn(&str) -> bool) -> bool {
        let read = self.sheet.read.as_deref().unwrap_or_default();
        let text = &self.sheet.text;
        let freezes = |part: &Given| {
            let was = spelled(read, &part.was, &self.was);
            let mut now = spelled(text, &part.now, &self.now).into_iter();
            now.any(|(id, count)| gone(id) && count > was.get(id).copied().unwrap_or(0))
        };
        let same = |was: Range<usize>, now: Range<usize>| {
            standing_in(&self.was, was).eq(standing_in(&self.now, now))
        };
        let at = |links: &[ValueLink]| links.iter().map(|link| link.at.clone()).collect::<Vec<_>>();
        let mut end = (0, 0);
        for part in whole(&self.sheet.given, &at(&self.was), &at(&self.now)) {
            let kept = same(end.0..part.was.start, end.1..part.now.start);
            if !kept || freezes(&part) {
                return true;
            }
            end = (part.was.end, part.now.end);
        }
        !same(end.0..read.len(), end.1..text.len())
    }
}

pub(crate) fn mark_kept(mark: &str, value: &ScalarValue, element: &ObjId) -> Option<ScalarValue> {
    match TextMark::of(mark, value)? {
        TextMark::Value {
            formula,
            shown,
            id: None,
        } => {
            let id = Some(short(&element.to_string()));
            Some(TextMark::Value { formula, shown, id }.value())
        }
        _ => None,
    }
}
