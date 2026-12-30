use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::ops::Range;

use crate::callout::Callout;
use crate::markdown::{self, Item, Line, Placed};
use crate::page_edit::{Newer, PassageError, inexact, inserted, named, refused, width};
use crate::page_sheet::{Kept, Sheet};
use crate::section::{MAX_INDENT, SectionEdit};
use crate::value_link::Values;
use crate::{CalloutId, Error, TextMark, TextStyle};

#[derive(PartialEq)]
struct Token {
    ch: char,
    marks: Vec<TextMark>,
    from: Option<usize>,
}

struct Stored {
    token: Token,
    at: usize,
}

pub(crate) struct Laid<'a> {
    pub(crate) sheet: &'a Sheet,
    values: &'a Values,
    pub(crate) starts: Vec<usize>,
    pub(crate) total: usize,
    pub(crate) filled: Vec<usize>,
    pub(crate) sources: Vec<Option<usize>>,
    read: Vec<Placed>,
    pub(crate) after: Vec<Placed>,
    kept: Kept,
    outside: Vec<bool>,
    moved: HashSet<usize>,
    levels: Vec<u8>,
    callouts: Vec<Option<Callout>>,
}

fn parted(lines: &[Placed], at: usize) -> bool {
    let callout = |placed: &'_ Placed| Some(line(placed)?.callout.as_ref()?.id.clone());
    at > 0 && callout(&lines[at - 1]) != callout(&lines[at])
}

fn listed(style: TextStyle) -> bool {
    matches!(
        style,
        TextStyle::Bullet | TextStyle::Numbered | TextStyle::Todo { .. } | TextStyle::Toggle { .. }
    )
}

pub(crate) fn line(placed: &Placed) -> Option<&Line> {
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

impl<'a> Laid<'a> {
    pub(crate) fn new(sheet: &'a Sheet, values: &'a Values) -> Result<Self, Error> {
        let lines = &sheet.lines;
        let mut starts = Vec::with_capacity(lines.len());
        let mut total = 0;
        for line in lines {
            starts.push(total);
            total += 1 + width(&line.text());
        }
        let filled: Vec<usize> = (0..lines.len())
            .filter(|&at| !lines[at].text().trim().is_empty())
            .collect();
        let mut links = lines
            .iter()
            .flat_map(|l| &l.runs)
            .filter_map(|(text, marks)| {
                let target = marks.iter().find_map(crate::text_mention::target)?;
                Some((target, text == crate::section::VALUE, marks))
            });
        let mut custom = std::collections::HashMap::new();
        let mut agents = std::collections::HashMap::new();
        let original = sheet.read.as_deref().unwrap_or_default();
        let read = markdown::text_with_mentions(original, |at, target, label| {
            let follows = links.next().is_some_and(|(id, mention, marks)| {
                if id != *target || !mention {
                    return false;
                }
                if target.starts_with("agent:")
                    && let Some((stored, _)) = crate::text_mention::in_marks(marks)
                {
                    agents.insert(at, stored);
                    *target = stored.into();
                }
                true
            });
            if !follows {
                custom.insert(at, label.to_owned());
            }
            follows
        });
        if read.len() != filled.len() || !read.iter().all(|placed| line(placed).is_some()) {
            return inexact();
        }
        let kept = sheet.kept();
        let after =
            markdown::text_with_mentions(sheet.text.trim_end_matches('\n'), |at, target, label| {
                if let Some(path) = target.strip_prefix("agent:") {
                    let old = kept
                        .back(at)
                        .and_then(|pos| agents.get(&pos))
                        .filter(|given| crate::text_mention::agent(given) == Some((path, label)));
                    let Some(name) = old
                        .map(|t| (*t).to_string())
                        .or_else(|| crate::text_mention::named(path, label))
                    else {
                        return false;
                    };
                    *target = name;
                    return true;
                }
                kept.back(at)
                    .and_then(|pos| custom.get(&pos))
                    .is_none_or(|old| old != label)
                    && values
                        .titles
                        .get(target)
                        .is_some_and(|title| title == label)
            });
        let mut laid = Self {
            sheet,
            values,
            starts,
            total,
            filled,
            sources: vec![None; after.len()],
            outside: vec![false; read.len()],
            read,
            after,
            kept,
            moved: HashSet::new(),
            levels: Vec::new(),
            callouts: Vec::new(),
        };
        laid.keep_outside()?;
        laid.follow_text();
        laid.follow_place();
        laid.settle_levels()?;
        laid.settle_callouts()?;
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
        let placed = &self.read[old];
        let Some(line) = line(placed) else {
            return inexact();
        };
        let (full, read) = (self.sheet.lines[self.filled[old]].text(), line.text());
        if full.trim() != read.trim_end() {
            return inexact();
        }
        let lead = full.len() - full.trim_start().len();
        let marks = marks_by_byte(line);
        let mut place = width(&full[..lead]);
        let shown = full[lead..].char_indices();
        let shown = shown
            .take_while(|(at, _)| *at < read.len())
            .map(|(at, ch)| {
                let start = place;
                place += ch.len_utf16();
                Stored {
                    token: Token {
                        ch,
                        marks: marks_at(&marks, at),
                        from: placed.source_of(at),
                    },
                    at: start,
                }
            });
        Ok(shown.collect())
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
        shared.sort_by_key(|(_, _, count)| std::cmp::Reverse(*count));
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

    pub(crate) fn newer(&self, newer: &Newer) -> Option<PassageError> {
        let mut same = vec![false; self.read.len()];
        for (new, source) in self.sources.iter().enumerate() {
            if let Some(old) = *source {
                let stays = self.outside[old] || self.stays(old, new);
                same[old] = stays
                    && self.levels[new] == self.level_of(old)
                    && self.callouts[new].as_ref() == self.callout_of(old);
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
        let text = line.text();
        let tokens = text.char_indices().map(|(at, ch)| Token {
            ch,
            marks: marks_at(&marks, at),
            from: placed.source_of(at).and_then(|at| self.kept.back(at)),
        });
        tokens.collect()
    }

    pub(crate) fn items(&self) -> usize {
        self.after.len()
    }

    pub(crate) fn item(&self, new: usize) -> Item {
        match self.after[new].item.clone() {
            Item::Line(mut line) => {
                line.runs = self.values.stored(line.runs);
                line.indent = self.levels[new];
                line.callout = self.callouts[new].clone();
                Item::Line(line)
            }
            item => item,
        }
    }

    pub(crate) fn rewritten(&self, old: usize, new: usize) -> Result<Vec<SectionEdit>, Error> {
        let at = self.starts[self.filled[old]];
        let level = self.levels[new];
        let level = (level != self.level_of(old)).then_some(SectionEdit::Indent { at, level });
        if self.outside[old] {
            return Ok(level.into_iter().collect());
        }
        let mut edits = Vec::new();
        let runs = |placed: &'_ Placed| line(placed).map(|line| line.runs.clone());
        if runs(&self.read[old]) != runs(&self.after[new]) {
            edits = self.typed(old, new)?;
        }
        let style = self.reshaped(old, new).0;
        edits.extend(style.map(|style| SectionEdit::Style { at, style }));
        edits.extend(level);
        Ok(edits)
    }

    fn typed(&self, old: usize, new: usize) -> Result<Vec<SectionEdit>, Error> {
        let (stored, written) = (self.stored(old)?, self.written(new));
        let mut hunks: Vec<(Range<usize>, Range<usize>)> = Vec::new();
        let (mut was, mut now, mut next) = (0, 0, 0);
        for (index, token) in written.iter().enumerate() {
            let Some(from) = token.from else {
                continue;
            };
            let above = |known: &Stored| known.token.from.is_none_or(|at| at < from);
            while stored.get(next).is_some_and(above) {
                next += 1;
            }
            let mut same = stored[next..].iter();
            let mut same = same
                .by_ref()
                .take_while(|known| known.token.from == Some(from));
            let Some(found) = same.position(|known| known.token == *token) else {
                continue;
            };
            next += found;
            if next > was || index > now {
                hunks.push((was..next, now..index));
            }
            next += 1;
            (was, now) = (next, index + 1);
        }
        hunks.push((was..stored.len(), now..written.len()));
        let start = self.starts[self.filled[old]] + 1;
        let place = |known: &Stored| known.at + known.token.ch.len_utf16();
        let end = stored.last().map_or(0, place);
        let mut edits = Vec::new();
        for (gone, added) in hunks.into_iter().rev() {
            let at = start + stored.get(gone.start).map_or(end, |known| known.at);
            let delete = stored[gone]
                .iter()
                .map(|known| known.token.ch.len_utf16())
                .sum();
            if delete > 0 {
                edits.push(SectionEdit::Splice {
                    at,
                    delete,
                    insert: String::new(),
                });
            }
            edits.extend(inserted(at, &self.values.stored(runs_of(&written[added]))));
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

    pub(crate) fn blank_end(&self, newer: &Newer) -> Option<usize> {
        let last = self.filled.last().map_or(0, |last| last + 1);
        let blank = self.sheet.paragraphs.get(last)?;
        let same = !newer.paragraphs.contains(blank.id.as_str());
        (same && last + 1 == self.starts.len()).then(|| self.starts[last])
    }

    fn level_of(&self, old: usize) -> u8 {
        self.sheet.paragraphs[self.filled[old]].indent
    }

    fn kept_level(&self, new: usize) -> Option<u8> {
        let old = self.sources[new]?;
        let (was, now) = (line(&self.read[old])?, line(&self.after[new])?);
        let same = listed(was.style) == listed(now.style) && was.indent == now.indent;
        let marked = listed(was.style) && listed(now.style) && self.same_marker(old, new);
        (self.outside[old] || same || marked).then(|| self.level_of(old))
    }

    fn parents(&self) -> Vec<Option<usize>> {
        let mut open: Vec<usize> = Vec::new();
        let parents = self.read.iter().enumerate().map(|(old, placed)| {
            if parted(&self.read, old) {
                open.clear();
            }
            if !line(placed).is_some_and(|line| listed(line.style)) {
                open.clear();
                return None;
            }
            while open
                .pop_if(|above| self.level_of(*above) >= self.level_of(old))
                .is_some()
            {}
            let parent = open.last().copied();
            open.push(old);
            parent
        });
        parents.collect()
    }

    fn settle_levels(&mut self) -> Result<(), Error> {
        let parents = self.parents();
        let mut open: Vec<(u8, Option<usize>)> = Vec::new();
        let mut levels = Vec::with_capacity(self.after.len());
        for (new, placed) in self.after.iter().enumerate() {
            let kept = self.kept_level(new);
            if parted(&self.after, new) {
                open.clear();
            }
            let Some(line) = line(placed).filter(|line| listed(line.style)) else {
                open.clear();
                let level = line(placed).map_or(0, |line| line.indent);
                levels.push(kept.unwrap_or(level));
                continue;
            };
            let depth = usize::from(line.indent);
            let old = self.sources[new];
            let fits = |level: &u8| {
                let above = open.partition_point(|(open, _)| open < level);
                let parent = above.checked_sub(1).and_then(|parent| open[parent].1);
                open.is_empty()
                    || above == depth
                    || parent.is_some() && old.is_some_and(|old| parents[old] == parent)
            };
            let level = kept.filter(fits).unwrap_or_else(|| {
                let sibling = open.get(depth).map(|(level, _)| *level);
                sibling.unwrap_or_else(|| match open.last() {
                    Some((parent, _)) => parent + 1,
                    None => self.level_above(new, line.indent),
                })
            });
            if level > MAX_INDENT {
                return refused(&format!(
                    "“{}” would stand deeper than the {} levels a list can have.",
                    named(&line.text()),
                    MAX_INDENT + 1
                ));
            }
            open.retain(|(open, _)| *open < level);
            open.push((level, old.filter(|old| self.begins(new, *old))));
            levels.push(level);
        }
        self.levels = levels;
        Ok(())
    }

    fn callout_of(&self, old: usize) -> Option<&Callout> {
        self.sheet.paragraphs[self.filled[old]].callout.as_ref()
    }

    fn settle_callouts(&mut self) -> Result<(), Error> {
        let mut settled: Vec<Option<Callout>> = Vec::with_capacity(self.after.len());
        let mut known: HashMap<&CalloutId, CalloutId> = HashMap::new();
        let written: Vec<Option<&Callout>> = self
            .after
            .iter()
            .map(|placed| line(placed)?.callout.as_ref())
            .collect();
        for (new, callout) in written.iter().enumerate() {
            let Some(Callout { kind, id }) = callout else {
                settled.push(None);
                continue;
            };
            let id = match known.entry(id) {
                Entry::Occupied(id) => id.into_mut(),
                Entry::Vacant(place) => {
                    let above = settled.last().and_then(|above| Some(&above.as_ref()?.id));
                    let own = (new..written.len())
                        .take_while(|&new| written[new].is_some_and(|callout| callout.id == *id));
                    let mut stood =
                        own.filter_map(|new| Some(&self.callout_of(self.sources[new]?)?.id));
                    let stood = stood.find(|stood| above != Some(*stood)).cloned();
                    place.insert(stood.map_or_else(CalloutId::new, Ok)?)
                }
            };
            let (kind, id) = (*kind, id.clone());
            settled.push(Some(Callout { kind, id }));
        }
        self.callouts = settled;
        Ok(())
    }

    fn callout_beside(&self, stood: Option<&Callout>, next: usize) -> Option<Callout> {
        let side = |new: usize| self.callouts.get(new)?.as_ref();
        let (above, below) = (next.checked_sub(1).and_then(side), side(next));
        let sides = [above, below].into_iter().flatten();
        let mut own =
            sides.filter(|side| above == below || stood.is_some_and(|stood| stood.id == side.id));
        own.next().cloned()
    }

    pub(crate) fn callout_edits(&self, marked: &mut [bool]) -> Vec<SectionEdit> {
        let read: HashSet<&CalloutId> = (0..self.filled.len())
            .filter_map(|old| Some(&self.callout_of(old)?.id))
            .collect();
        let mut edits = Vec::new();
        for (index, paragraph) in self.sheet.paragraphs.iter().enumerate() {
            let stood = paragraph.callout.as_ref();
            let old = self.filled.partition_point(|&filled| filled < index);
            let next = self.sources.iter();
            let next = next
                .enumerate()
                .find_map(|(new, source)| Some((new, (*source).filter(|source| *source >= old)?)));
            let callout = match next {
                Some((new, source)) if source == old && self.filled[old] == index => {
                    self.callouts[new].clone()
                }
                _ if self.filled.get(old) == Some(&index)
                    || stood.is_some_and(|stood| !read.contains(&stood.id)) =>
                {
                    continue;
                }
                next => {
                    self.callout_beside(stood, next.map_or(self.callouts.len(), |(new, _)| new))
                }
            };
            if callout.as_ref() != stood {
                marked[index] = callout.is_some();
                let at = self.starts[index];
                edits.push(SectionEdit::Callout { at, callout });
            }
        }
        edits
    }

    fn begins(&self, new: usize, old: usize) -> bool {
        let first = self.first_kept(new);
        first.is_none_or(|first| self.read[old].at.contains(&first))
    }

    fn first_kept(&self, new: usize) -> Option<usize> {
        let placed = &self.after[new];
        let text = line(placed)?.text();
        let mut places = text.char_indices();
        places.find_map(|(at, _)| self.kept.back(placed.source_of(at)?))
    }

    fn level_above(&self, new: usize, shown: u8) -> u8 {
        let below = self.after.iter().enumerate().skip(new + 1);
        let below = below.take_while(|(next, _)| !parted(&self.after, *next));
        let below = below.map_while(|(next, placed)| {
            let line = line(placed).filter(|line| listed(line.style))?;
            Some((line.indent, self.kept_level(next)))
        });
        let kept = below
            .filter_map(|(shown, level)| Some((shown, level?)))
            .next();
        kept.map_or(shown, |(below, level)| {
            (level + shown).saturating_sub(below)
        })
    }
}

fn runs_of(tokens: &[Token]) -> Vec<(String, Vec<TextMark>)> {
    let mut runs: Vec<(String, Vec<TextMark>)> = Vec::new();
    for token in tokens {
        match runs.last_mut() {
            Some((text, same)) if *same == token.marks => text.push(token.ch),
            _ => runs.push((token.ch.to_string(), token.marks.clone())),
        }
    }
    runs
}
