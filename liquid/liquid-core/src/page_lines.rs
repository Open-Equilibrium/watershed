use std::collections::{HashMap, HashSet};
use std::ops::Range;

use crate::markdown::{self, Item, Line, Placed};
use crate::page_edit::{Newer, PassageError, inexact, inserted, named, refused, width};
use crate::page_sheet::{Kept, Sheet};
use crate::section::{SectionEdit, VALUE, shown_text};
use crate::section_value::MAX_VALUES;
use crate::{Error, TextMark, TextStyle};

const VALUE_STAYS: &str = "A calculated value in the text stays as it is. Give a passage without \
     it, or move its whole paragraph without changing it.";

#[derive(Clone)]
struct Landing {
    text: Range<usize>,
    from: Option<usize>,
    mark: TextMark,
}

struct Held {
    paragraph: usize,
    text: Range<usize>,
    mark: TextMark,
    lands: bool,
}

#[derive(PartialEq)]
struct Token {
    ch: char,
    value: Option<TextMark>,
    marks: Vec<TextMark>,
    from: Option<usize>,
}

struct Stored {
    token: Token,
    at: usize,
    width: usize,
    text: Range<usize>,
}

pub(crate) struct Laid<'a> {
    pub(crate) sheet: &'a Sheet,
    pub(crate) starts: Vec<usize>,
    pub(crate) total: usize,
    pub(crate) filled: Vec<usize>,
    pub(crate) sources: Vec<Option<usize>>,
    read: Vec<Placed>,
    after: Vec<Placed>,
    kept: Kept,
    outside: Vec<bool>,
    values: Vec<Held>,
    landings: Vec<Vec<Landing>>,
    moved: HashSet<usize>,
}

fn calculated(marks: &[TextMark]) -> Option<&TextMark> {
    let value = |mark: &&TextMark| matches!(mark, TextMark::Value { .. });
    marks.iter().find(value)
}

fn listed(style: TextStyle) -> bool {
    matches!(
        style,
        TextStyle::Bullet | TextStyle::Numbered | TextStyle::Todo { .. } | TextStyle::Toggle { .. }
    )
}

fn line(placed: &Placed) -> Option<&Line> {
    match &placed.item {
        Item::Line(line) => Some(line),
        _ => None,
    }
}

fn line_start(text: &str, at: usize) -> usize {
    text[..at].rfind('\n').map_or(0, |found| found + 1)
}

fn lines_of(text: &str, at: &Range<usize>) -> Range<usize> {
    let end = at.start + text[at.clone()].trim_end_matches('\n').len();
    let rest = text[end..].find('\n');
    line_start(text, at.start)..rest.map_or(text.len(), |rest| end + rest)
}

fn marks_by_byte(line: &Line) -> Vec<(usize, Vec<TextMark>)> {
    let mut end = 0;
    let runs = line.runs.iter().map(|(text, marks)| {
        end += text.len();
        let mut marks = marks.clone();
        marks.sort_by_key(TextMark::name);
        (end, marks)
    });
    runs.collect()
}

fn marks_at(runs: &[(usize, Vec<TextMark>)], at: usize) -> Vec<TextMark> {
    let next = runs.partition_point(|(end, _)| *end <= at);
    runs.get(next)
        .map(|(_, marks)| marks.clone())
        .unwrap_or_default()
}

#[derive(PartialEq, Eq, Hash)]
struct Seen<'a> {
    text: &'a str,
    before: Option<char>,
    after: Option<char>,
}

impl<'a> Seen<'a> {
    fn at(line: &'a str, at: &Range<usize>) -> Self {
        Self {
            text: &line[at.clone()],
            before: line[..at.start].chars().next_back(),
            after: line[at.end..].chars().next(),
        }
    }

    fn stands_in(&self, text: &str, at: &Range<usize>) -> bool {
        let one_word = |a: Option<char>, b: Option<char>| match (a, b) {
            (Some(a), Some(b)) => {
                a.is_numeric() && b.is_numeric() || a.is_alphabetic() && b.is_alphabetic()
            }
            _ => false,
        };
        let there = Seen::at(text, at);
        let first = self.text.chars().next();
        let last = self.text.chars().next_back();
        (there.before == self.before || !one_word(there.before, first))
            && (there.after == self.after || !one_word(last, there.after))
    }
}

impl<'a> Laid<'a> {
    pub(crate) fn new(sheet: &'a Sheet) -> Result<Self, Error> {
        let paragraphs = &sheet.paragraphs;
        let mut starts = Vec::with_capacity(paragraphs.len());
        let mut total = 0;
        for paragraph in paragraphs {
            starts.push(total);
            let runs = paragraph.runs.iter();
            total += 1 + runs.map(|run| width(&run.text)).sum::<usize>();
        }
        let filled: Vec<usize> = (0..paragraphs.len())
            .filter(|&at| !paragraphs[at].text().trim().is_empty())
            .collect();
        let read = markdown::text_items(sheet.read.as_deref().unwrap_or_default());
        if read.len() != filled.len() || !read.iter().all(|placed| line(placed).is_some()) {
            return inexact();
        }
        let after = markdown::text_items(&sheet.text);
        let mut laid = Self {
            sheet,
            starts,
            total,
            filled,
            sources: vec![None; after.len()],
            outside: vec![false; read.len()],
            landings: vec![Vec::new(); after.len()],
            read,
            after,
            kept: sheet.kept(),
            values: Vec::new(),
            moved: HashSet::new(),
        };
        laid.keep_outside()?;
        laid.land_values()?;
        laid.follow_text();
        Ok(laid)
    }

    fn source(&self) -> &str {
        self.sheet.read.as_deref().unwrap_or_default()
    }

    fn keep_outside(&mut self) -> Result<(), Error> {
        for old in 0..self.read.len() {
            let lines = lines_of(self.source(), &self.read[old].at);
            let Some(now) = self.sheet.lines_outside(&lines) else {
                continue;
            };
            let first = self
                .after
                .partition_point(|placed| placed.at.end <= now.start);
            let met = self.after[first..].iter();
            let met = met.take_while(|placed| placed.at.start < now.end).count();
            let stands = met == 1 && {
                let (was, placed) = (&self.read[old], &self.after[first]);
                let whole = now.start <= placed.at.start && placed.at.end <= now.end + 1;
                let same = line(was).zip(line(placed)).is_some_and(|(was, line)| {
                    let style = was.style == line.style || listed(was.style) && listed(line.style);
                    was.runs == line.runs && style
                });
                whole && same
            };
            let taken = self.after.get(first).is_some_and(|placed| {
                let text = &self.read[old].at;
                self.sheet.takes_in(text, placed.at.start)
            });
            if !stands && taken {
                continue;
            }
            if !stands {
                let text = line(&self.read[old]).map(Line::text).unwrap_or_default();
                return refused(&format!(
                    "After this edit “{}” would no longer be a paragraph of its own. Close what a \
                     passage opens, or give that text in the passage too.",
                    named(&text)
                ));
            }
            self.outside[old] = true;
            self.sources[first] = Some(old);
        }
        Ok(())
    }

    fn stored(&self, old: usize) -> Result<Vec<Stored>, Error> {
        let index = self.filled[old];
        let (legible, stored) = (&self.sheet.paragraphs[index], &self.sheet.stored[index]);
        let Some(line) = line(&self.read[old]) else {
            return inexact();
        };
        let (full, read) = (legible.text(), line.text());
        if full.trim() != read.trim_end() {
            return inexact();
        }
        let lead = full.len() - full.trim_start().len();
        let marks = marks_by_byte(line);
        let (mut found, mut at, mut place) = (Vec::new(), 0, 0);
        for (run, real) in legible.runs.iter().zip(&stored.runs) {
            let value = calculated(&real.marks);
            for ch in run.text.chars() {
                let value = value.filter(|_| VALUE.starts_with(ch));
                let length = match value {
                    Some(_) => shown_text(VALUE, &run.marks).len(),
                    None => ch.len_utf8(),
                };
                let inside = at >= lead && at + length <= lead + read.len();
                if inside && length > 0 {
                    let text = at - lead..at - lead + length;
                    found.push(Stored {
                        token: Token {
                            ch,
                            value: value.cloned(),
                            marks: marks_at(&marks, text.start),
                            from: self.read[old].source_of(text.start),
                        },
                        at: place,
                        width: ch.len_utf16(),
                        text,
                    });
                } else if value.is_some() {
                    return inexact();
                }
                at += length;
                place += ch.len_utf16();
            }
        }
        Ok(found)
    }

    fn land_values(&mut self) -> Result<(), Error> {
        for old in 0..self.read.len() {
            let runs = &self.sheet.paragraphs[self.filled[old]].runs;
            if self.outside[old] || !runs.iter().any(|run| calculated(&run.marks).is_some()) {
                continue;
            }
            let shown = line(&self.read[old]).map(Line::text).unwrap_or_default();
            for Stored { token, text, .. } in self.stored(old)? {
                let Some(mark) = token.value else {
                    continue;
                };
                let last = shown[text.clone()].char_indices().next_back();
                let Some((last, ch)) = last else {
                    return inexact();
                };
                let placed = &self.read[old];
                let ends = placed.source_of(text.start + last);
                let Some((start, end)) = token.from.zip(ends) else {
                    return inexact();
                };
                let source = start..end + ch.len_utf8();
                let now = self.kept.forward(&source);
                if now.is_none() && self.kept.meets(&source) {
                    return refused(VALUE_STAYS);
                }
                if let Some(now) = &now {
                    let (item, text) = self.landing(now, &shown[text.clone()])?;
                    self.landings[item].push(Landing {
                        text,
                        from: Some(source.start),
                        mark: mark.clone(),
                    });
                }
                self.values.push(Held {
                    paragraph: old,
                    text,
                    mark,
                    lands: now.is_some(),
                });
            }
        }
        Ok(())
    }

    fn landing(&self, at: &Range<usize>, shown: &str) -> Result<(usize, Range<usize>), Error> {
        let next = self
            .after
            .partition_point(|placed| placed.at.end <= at.start);
        let placed = self.after.get(next);
        let found = placed.and_then(|placed| {
            let text = line(placed)?.text();
            let start = placed.text_from(at.start)?;
            let whole = start..start + shown.len();
            (text.get(whole.clone()) == Some(shown)).then_some((next, whole))
        });
        match found {
            Some(found) => Ok(found),
            None => refused(
                "A calculated value stays one only in plain text, not in a code block, a formula \
                 or a table.",
            ),
        }
    }

    fn shared(&self) -> Vec<(usize, usize, usize)> {
        let source = self.source();
        let count = |text: &str| {
            let letters = text.chars().filter(|ch| ch.is_alphanumeric()).count();
            let signs = text.chars().filter(|ch| !ch.is_whitespace()).count();
            (letters, signs)
        };
        let mut shared: Vec<(usize, usize, (usize, usize))> = Vec::new();
        let (mut old, mut new) = (0, 0);
        for (was, now) in self.kept.iter() {
            let within = |span: &Range<usize>, start: usize| {
                let place = |at: usize| at.saturating_sub(start).min(was.len());
                place(span.start)..place(span.end)
            };
            while let (Some(from), Some(to)) = (self.read.get(old), self.after.get(new)) {
                let is_line = line(to).is_some();
                let (from, to) = (within(&from.at, was.start), within(&to.at, *now));
                let both = from.start.max(to.start)..from.end.min(to.end);
                if !both.is_empty() && is_line {
                    let (letters, signs) =
                        count(&source[was.start + both.start..was.start + both.end]);
                    match shared.last_mut() {
                        Some((a, b, known)) if (*a, *b) == (old, new) => {
                            *known = (known.0 + letters, known.1 + signs);
                        }
                        _ => shared.push((old, new, (letters, signs))),
                    }
                }
                if from.end.min(to.end) == was.len() {
                    break;
                }
                if from.end <= to.end {
                    old += 1;
                } else {
                    new += 1;
                }
            }
        }
        let whole = |old: usize| count(&source[self.read[old].at.clone()]).1;
        let kept = shared
            .into_iter()
            .filter(|(old, _, (letters, signs))| *letters > 0 || *signs == whole(*old));
        kept.map(|(old, new, (_, signs))| (old, new, signs))
            .collect()
    }

    fn follow_text(&mut self) {
        let mut shared = self.shared();
        let first = |old: usize| self.values.partition_point(|held| held.paragraph < old);
        let rank = |&(old, new, count): &(usize, usize, usize)| {
            let values = &self.values[first(old)..first(old + 1)];
            let from = self.read[old].at.clone();
            let landed = self.landings[new].iter();
            let landed = landed.filter(|landed| landed.from.is_some_and(|at| from.contains(&at)));
            let kept = match landed.count() {
                _ if values.is_empty() => 1,
                0 => 0,
                count => 1 + count,
            };
            std::cmp::Reverse((kept, count))
        };
        shared.sort_by_cached_key(rank);
        for (old, new, _) in shared {
            if !self.used(old) && self.sources[new].is_none() {
                self.sources[new] = Some(old);
                self.moved.insert(old);
            }
        }
    }

    fn used(&self, old: usize) -> bool {
        self.outside[old] || self.moved.contains(&old)
    }

    fn follow_place(&mut self) {
        let mut free = 0;
        for new in 0..self.after.len() {
            if let Some(old) = self.sources[new] {
                free = old + 1;
            } else if line(&self.after[new]).is_some() && free < self.read.len() && !self.used(free)
            {
                self.moved.insert(free);
                self.sources[new] = Some(free);
                free += 1;
            }
        }
    }

    fn is_fresh(&self, new: usize, at: &Range<usize>) -> bool {
        let placed = &self.after[new];
        let source = |at| placed.source_of(at).and_then(|at| self.kept.back(at));
        let lands = |landed: &Landing| landed.text.start < at.end && at.start < landed.text.end;
        at.clone().any(|at| source(at).is_none()) && !self.landings[new].iter().any(lands)
    }

    fn freezes(&self, seen: &Seen) -> bool {
        (0..self.after.len()).any(|new| {
            let placed = &self.after[new];
            if !self.sheet.is_new(&placed.at) {
                return false;
            }
            match line(placed) {
                Some(line) => {
                    let text = line.text();
                    let mut found = text.match_indices(seen.text);
                    found.any(|(at, _)| {
                        let at = at..at + seen.text.len();
                        seen.stands_in(&text, &at) && self.is_fresh(new, &at)
                    })
                }
                None => writes(self.sheet, &placed.at, seen),
            }
        })
    }

    pub(crate) fn newer(&self, newer: &Newer) -> Option<PassageError> {
        let mut same = self.outside.clone();
        for (new, source) in self.sources.iter().enumerate() {
            if let Some(old) = *source
                && self.stays(old, new)
            {
                same[old] = true;
            }
        }
        let id = |old: usize| self.sheet.paragraphs[self.filled[old]].id.as_str();
        let mut changed = (0..self.read.len()).filter(|&old| !same[old]);
        let old = changed.find(|&old| newer.paragraphs.contains(id(old)))?;
        let typed = &self.read[old].at;
        let mut changes = self.sheet.changes.iter();
        let met =
            changes.find(|change| change.was.start <= typed.end && typed.start <= change.was.end);
        let passage = met.map_or(0, |change| change.passage);
        Some(PassageError::Newer(self.sheet.passages[passage].clone()))
    }

    fn same_marker(&self, old: usize, new: usize) -> bool {
        let marker = |text: &'_ str, at: usize| {
            let lead = &text[line_start(text, at)..at];
            lead.trim_end_matches(['*', '_', '~', '`', '[', '\\'])
                .to_owned()
        };
        marker(self.source(), self.read[old].at.start)
            == marker(&self.sheet.text, self.after[new].at.start)
    }

    fn stays(&self, old: usize, new: usize) -> bool {
        match (line(&self.read[old]), line(&self.after[new])) {
            (Some(was), Some(now)) => {
                was.runs == now.runs && self.reshaped(old, new) == (None, None)
            }
            _ => false,
        }
    }

    fn reshaped(&self, old: usize, new: usize) -> (Option<TextStyle>, Option<u8>) {
        let (Some(was), Some(now)) = (line(&self.read[old]), line(&self.after[new])) else {
            return (None, None);
        };
        if listed(was.style) && listed(now.style) && self.same_marker(old, new) {
            return (None, None);
        }
        (
            (was.style != now.style).then_some(now.style),
            (was.indent != now.indent).then_some(now.indent),
        )
    }

    fn written(&self, new: usize) -> Vec<Token> {
        let placed = &self.after[new];
        let Some(line) = line(placed) else {
            return Vec::new();
        };
        let marks = marks_by_byte(line);
        let mut landings = self.landings[new].iter().peekable();
        let mut found = Vec::new();
        let mut until = 0;
        for (at, ch) in line.text().char_indices() {
            if at < until {
                continue;
            }
            let landed = landings.next_if(|landed| landed.text.start == at);
            if let Some(landed) = landed {
                until = landed.text.end;
            }
            let from = placed.source_of(at).and_then(|at| self.kept.back(at));
            found.push(Token {
                ch: match landed {
                    Some(_) => VALUE.chars().next().unwrap_or(ch),
                    None => ch,
                },
                value: landed.map(|landed| landed.mark.clone()),
                marks: marks_at(&marks, at),
                from: landed.map_or(from, |landed| landed.from),
            });
        }
        found
    }

    pub(crate) fn items(&self) -> usize {
        self.after.len()
    }

    pub(crate) fn item(&self, new: usize) -> Item {
        let item = self.after[new].item.clone();
        match item {
            Item::Line(line) if !self.landings[new].is_empty() => {
                let runs = runs_of(&self.written(new));
                Item::Line(Line { runs, ..line })
            }
            item => item,
        }
    }

    pub(crate) fn rewritten(&self, old: usize, new: usize) -> Result<Vec<SectionEdit>, Error> {
        if self.outside[old] {
            return Ok(Vec::new());
        }
        let at = self.starts[self.filled[old]];
        let mut edits = Vec::new();
        let runs = |placed: &'_ Placed| line(placed).map(|line| line.runs.clone());
        let landed = &self.landings[new];
        if runs(&self.read[old]) != runs(&self.after[new]) || !landed.is_empty() {
            edits = self.typed(old, new)?;
        }
        let (style, level) = self.reshaped(old, new);
        edits.extend(style.map(|style| SectionEdit::Style { at, style }));
        edits.extend(level.map(|level| SectionEdit::Indent { at, level }));
        Ok(edits)
    }

    fn typed(&self, old: usize, new: usize) -> Result<Vec<SectionEdit>, Error> {
        let (stored, written) = (self.stored(old)?, self.written(new));
        let mut hunks: Vec<(Range<usize>, Range<usize>)> = Vec::new();
        let (mut was, mut now) = (0, 0);
        for (index, token) in written.iter().enumerate() {
            let Some(from) = token.from else {
                continue;
            };
            let next = stored[was..].iter();
            let mut next = next.take_while(|known| known.token.from.is_none_or(|at| at <= from));
            let Some(skipped) = next.position(|known| known.token == *token) else {
                continue;
            };
            if skipped > 0 || index > now {
                hunks.push((was..was + skipped, now..index));
            }
            (was, now) = (was + skipped + 1, index + 1);
        }
        hunks.push((was..stored.len(), now..written.len()));
        let start = self.starts[self.filled[old]] + 1;
        let end = stored.last().map_or(0, |last| last.at + last.width);
        let mut edits = Vec::new();
        for (gone, added) in hunks.into_iter().rev() {
            let at = start + stored.get(gone.start).map_or(end, |known| known.at);
            let delete = stored[gone].iter().map(|known| known.width).sum();
            if delete > 0 {
                edits.push(SectionEdit::Splice {
                    at,
                    delete,
                    insert: String::new(),
                });
            }
            edits.extend(inserted(at, &runs_of(&written[added])));
        }
        Ok(edits)
    }

    pub(crate) fn end_of(&self, count: usize) -> usize {
        match count.checked_sub(1) {
            None => 0,
            Some(last) => {
                let next = self.filled[last] + 1;
                self.starts.get(next).copied().unwrap_or(self.total)
            }
        }
    }

    pub(crate) fn blank_end(&self) -> Option<usize> {
        let last = self.filled.last().map_or(0, |last| last + 1);
        (last + 1 == self.starts.len()).then(|| self.starts[last])
    }

    fn check_count(&self) -> Result<(), Error> {
        let count = |index: usize| {
            let runs = self.sheet.stored[index].runs.iter();
            let values = runs.filter(|run| calculated(&run.marks).is_some());
            values
                .map(|run| run.text.matches(VALUE).count())
                .sum::<usize>()
        };
        let before: usize = (0..self.sheet.stored.len()).map(count).sum();
        let landed: usize = self.landings.iter().map(Vec::len).sum();
        let after = before - self.values.len() + landed;
        if after > MAX_VALUES.max(before) {
            return Err(Error::TooLarge);
        }
        Ok(())
    }
}

fn runs_of(tokens: &[Token]) -> Vec<(String, Vec<TextMark>)> {
    let mut runs: Vec<(String, Vec<TextMark>)> = Vec::new();
    for token in tokens {
        let mut marks = token.marks.clone();
        marks.extend(token.value.clone());
        match runs.last_mut() {
            Some((text, same)) if *same == marks => text.push(token.ch),
            _ => runs.push((token.ch.to_string(), marks)),
        }
    }
    runs
}

fn writes(sheet: &Sheet, at: &Range<usize>, seen: &Seen) -> bool {
    let text = &sheet.text[at.clone()];
    text.match_indices(seen.text).any(|(start, _)| {
        let found = at.start + start..at.start + start + seen.text.len();
        seen.stands_in(&sheet.text, &found) && sheet.is_new(&found)
    })
}

struct Gone {
    sheet: usize,
    paragraph: usize,
}

fn gone_with_values(laid: &[Laid]) -> Vec<(String, Vec<Gone>)> {
    let mut found: Vec<(String, Vec<Gone>)> = Vec::new();
    let mut places: HashMap<String, usize> = HashMap::new();
    for (sheet, laid) in laid.iter().enumerate() {
        let open = laid.values.iter().filter(|held| !held.lands);
        let mut open: Vec<usize> = open.map(|held| held.paragraph).collect();
        open.dedup();
        for paragraph in open {
            if laid.used(paragraph) {
                continue;
            }
            let text = line(&laid.read[paragraph]).map(Line::text);
            let text = text.unwrap_or_default().trim_end().to_owned();
            let place = *places.entry(text.clone()).or_insert_with(|| {
                found.push((text, Vec::new()));
                found.len() - 1
            });
            found[place].1.push(Gone { sheet, paragraph });
        }
    }
    found
}

fn values_of<'a>(laid: &'a [Laid], gone: &'a Gone) -> impl Iterator<Item = &'a Held> {
    let values = &laid[gone.sheet].values;
    let first = values.partition_point(|held| held.paragraph < gone.paragraph);
    let same = |held: &&Held| held.paragraph == gone.paragraph;
    values[first..].iter().take_while(same)
}

pub(crate) fn move_values(laid: &mut [Laid]) -> Result<(), Error> {
    let gone = gone_with_values(laid);
    let mut new_lines: Vec<(usize, usize, String)> = Vec::new();
    if !gone.is_empty() {
        for (sheet, laid) in laid.iter().enumerate() {
            for (new, placed) in laid.after.iter().enumerate() {
                if let Some(line) = line(placed).filter(|_| laid.sheet.is_new(&placed.at)) {
                    new_lines.push((sheet, new, line.text()));
                }
            }
        }
    }
    let mut whole: HashMap<&str, Vec<(usize, usize, usize)>> = HashMap::new();
    for (sheet, new, text) in &new_lines {
        let places = whole.entry(text.trim_end()).or_default();
        places.push((*sheet, *new, 0));
    }
    for (text, gone) in &gone {
        let fresh = |laid: &[Laid], (sheet, new, start): &(usize, usize, usize)| {
            values_of(laid, &gone[0]).all(|held| {
                let at = start + held.text.start..start + held.text.end;
                laid[*sheet].is_fresh(*new, &at)
            })
        };
        let mut places = whole.get(text.as_str()).cloned().unwrap_or_default();
        places.retain(|place| fresh(laid, place));
        let values: usize = values_of(laid, &gone[0]).map(|held| held.text.len()).sum();
        if places.is_empty() && text.len() > values {
            let whole = Seen::at(text, &(0..text.len()));
            for (sheet, new, line) in &new_lines {
                let found = line.match_indices(text.as_str());
                let found = found.filter(|(at, _)| whole.stands_in(line, &(*at..at + text.len())));
                places.extend(found.map(|(at, _)| (*sheet, *new, at)));
            }
            places.retain(|place| fresh(laid, place));
        }
        if places.is_empty() {
            continue;
        }
        let marks = |gone: &Gone| -> Vec<TextMark> {
            values_of(laid, gone)
                .map(|held| held.mark.clone())
                .collect()
        };
        let first = marks(&gone[0]);
        if places.len() != gone.len() || !gone.iter().all(|gone| marks(gone) == first) {
            return refused(VALUE_STAYS);
        }
        for (gone, (sheet, new, start)) in gone.iter().zip(places) {
            let values = values_of(laid, gone).map(|held| Landing {
                text: start + held.text.start..start + held.text.end,
                from: None,
                mark: held.mark.clone(),
            });
            let values: Vec<Landing> = values.collect();
            let landings = &mut laid[sheet].landings[new];
            landings.extend(values);
            landings.sort_by_key(|landed| landed.text.start);
            let from = &mut laid[gone.sheet];
            from.moved.insert(gone.paragraph);
            for held in &mut from.values {
                held.lands |= held.paragraph == gone.paragraph;
            }
        }
    }
    laid.iter_mut().for_each(Laid::follow_place);
    Ok(())
}

pub(crate) fn check_values(laid: &[Laid], sources: &[&Sheet]) -> Result<(), Error> {
    let texts = laid.iter().map(|laid| {
        let gone = laid.values.iter().filter(|held| !held.lands);
        let mut gone: Vec<usize> = gone.map(|held| held.paragraph).collect();
        gone.dedup();
        let text = |old: usize| line(&laid.read[old]).map(Line::text).unwrap_or_default();
        gone.into_iter().map(|old| (old, text(old))).collect()
    });
    let texts: Vec<HashMap<usize, String>> = texts.collect();
    let mut gone: HashSet<Seen> = HashSet::new();
    for (laid, texts) in laid.iter().zip(&texts) {
        laid.check_count()?;
        for held in laid.values.iter().filter(|held| !held.lands) {
            if laid.used(held.paragraph) {
                return refused(VALUE_STAYS);
            }
            gone.insert(Seen::at(&texts[&held.paragraph], &held.text));
        }
    }
    let frozen = gone.iter().any(|seen| {
        let written = |sheet: &&Sheet| writes(sheet, &(0..sheet.text.len()), seen);
        laid.iter().any(|laid| laid.freezes(seen)) || sources.iter().any(written)
    });
    if frozen {
        return refused(VALUE_STAYS);
    }
    Ok(())
}
