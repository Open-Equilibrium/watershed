use std::ops::Range;

use crate::markdown::Line;
use crate::page_edit::{PassageError, named, refused};
use crate::text_diff::{Op, ops};
use crate::{BlockKind, Error, Paragraph, View};

pub(crate) const MANY: usize = 10;

pub(crate) struct Change {
    pub(crate) was: Range<usize>,
    pub(crate) now: Range<usize>,
    pub(crate) passage: usize,
}

#[derive(Clone)]
pub(crate) struct Given {
    pub(crate) was: Range<usize>,
    pub(crate) now: Range<usize>,
}

pub(crate) struct Sheet {
    pub(crate) view: Option<View>,
    pub(crate) paragraphs: Vec<Paragraph>,
    pub(crate) lines: Vec<Line>,
    pub(crate) read: Option<String>,
    pub(crate) text: String,
    pub(crate) changes: Vec<Change>,
    pub(crate) passages: Vec<String>,
    pub(crate) given: Vec<Given>,
}

pub(crate) struct Kept(Vec<(Range<usize>, usize)>);

impl Kept {
    pub(crate) fn back(&self, at: usize) -> Option<usize> {
        let next = self.0.partition_point(|(_, now)| *now <= at);
        let (was, now) = &self.0[next.checked_sub(1)?];
        (at - now < was.len()).then(|| at - now + was.start)
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &(Range<usize>, usize)> {
        self.0.iter()
    }
}

fn beyond(places: &[Range<usize>], part: &Range<usize>) -> (usize, usize) {
    let around = |at: usize| {
        let next = places.partition_point(|place| place.end <= at);
        places.get(next).filter(|place| place.start < at)
    };
    (
        around(part.start).map_or(0, |place| part.start - place.start),
        around(part.end).map_or(0, |place| place.end - part.end),
    )
}

pub(crate) fn whole(given: &[Given], old: &[Range<usize>], new: &[Range<usize>]) -> Vec<Given> {
    let mut whole: Vec<Given> = Vec::new();
    let mut rest = given.iter().cloned().rev().collect::<Vec<_>>();
    while let Some(mut part) = rest.pop() {
        loop {
            let (was, now) = (beyond(old, &part.was), beyond(new, &part.now));
            let (above, below) = (was.0.max(now.0), was.1.max(now.1));
            if (above, below) == (0, 0) {
                break;
            }
            if let Some(last) = whole.pop_if(|last| last.now.end + above > part.now.start) {
                part = Given {
                    was: last.was.start..part.was.end,
                    now: last.now.start..part.now.end,
                };
            } else if let Some(next) = rest.pop_if(|next| part.now.end + below > next.now.start) {
                part = Given {
                    was: part.was.start..next.was.end,
                    now: part.now.start..next.now.end,
                };
            } else {
                part = Given {
                    was: part.was.start - above..part.was.end + below,
                    now: part.now.start - above..part.now.end + below,
                };
            }
        }
        whole.push(part);
    }
    whole
}

impl Sheet {
    pub(crate) fn added() -> Self {
        Self {
            view: None,
            paragraphs: Vec::new(),
            lines: Vec::new(),
            read: Some(String::new()),
            text: String::new(),
            changes: Vec::new(),
            passages: Vec::new(),
            given: Vec::new(),
        }
    }

    pub(crate) fn holds_lines(&self) -> bool {
        let kind = self.view.as_ref().map(|view| &view.kind);
        kind.is_none_or(|kind| *kind == BlockKind::Section)
    }

    pub(crate) fn append(&mut self, new: &str) {
        let lead = match &self.text {
            text if text.is_empty() || text.ends_with("\n\n") => "",
            text if text.ends_with('\n') => "\n",
            _ => "\n\n",
        };
        let at = self.text.len();
        self.replace(at..at, &format!("{lead}{new}\n\n"));
    }

    pub(crate) fn replace(&mut self, at: Range<usize>, new: &str) {
        let old = self.text[at.clone()].to_owned();
        self.passages.push(named(&old));
        self.give(&at, new.len());
        let mut hunks = Vec::new();
        for (was, now) in between_equal_lines(&old, new) {
            for hunk in changed_words(&old[was.clone()], &new[now]) {
                let start = at.start + was.start;
                let place = start + hunk.old.start..start + hunk.old.end;
                hunks.push((place, hunk.new.len()));
            }
        }
        self.change(&hunks);
        self.text.replace_range(at, new);
    }

    fn give(&mut self, at: &Range<usize>, length: usize) {
        let first = self
            .given
            .partition_point(|given| given.now.end <= at.start);
        let met = self.given[first..].iter();
        let met = met.take_while(|given| given.now.start < at.end).count();
        let last = first + met;
        let above = first.checked_sub(1).map(|above| &self.given[above]);
        let (now, was) = above.map_or((0, 0), |above| (above.now.end, above.was.end));
        let start = at.start - now + was;
        let mut given = Given {
            was: start..start + at.len(),
            now: at.clone(),
        };
        if let [open, ..] = &self.given[first..last]
            && open.now.start <= at.start
        {
            (given.was.start, given.now.start) = (open.was.start, open.now.start);
        }
        if let [.., close] = &self.given[first..last] {
            let beyond = at.end.saturating_sub(close.now.end);
            given.was.end = close.was.end + beyond;
            given.now.end = close.now.end + beyond;
        }
        let moved = |place: usize| place - at.len() + length;
        given.now.end = moved(given.now.end);
        for given in &mut self.given[last..] {
            given.now = moved(given.now.start)..moved(given.now.end);
        }
        self.given.splice(first..last, [given]);
    }

    pub(crate) fn takes_in(&self, text: &Range<usize>, start: usize) -> bool {
        let whole = |given: &Given| {
            given.was.start <= text.start && text.end <= given.was.end && given.now.start <= start
        };
        self.given.iter().any(whole)
    }

    fn change(&mut self, hunks: &[(Range<usize>, usize)]) {
        let passage = self.passages.len() - 1;
        let known = std::mem::take(&mut self.changes);
        let (mut known, mut hunks) = (known.into_iter().peekable(), hunks.iter().peekable());
        let (mut read, mut gone, mut added) = ((0, 0), 0, 0);
        while known.peek().is_some() || hunks.peek().is_some() {
            let starts = |hunk: &&(Range<usize>, usize)| hunk.0.start;
            let next = (
                known.peek().map(|known| known.now.start),
                hunks.peek().map(starts),
            );
            let start = match next {
                (Some(known), Some(hunk)) => known.min(hunk),
                (known, hunk) => known.or(hunk).unwrap_or_default(),
            };
            let was = match known.peek().filter(|known| known.now.start == start) {
                Some(known) => known.was.start,
                None => start - read.0 + read.1,
            };
            let (now, mut end, mut named) = (start + added - gone, start, None);
            loop {
                if let Some(change) = known.next_if(|known| known.now.start <= end) {
                    end = end.max(change.now.end);
                    read = (change.now.end, change.was.end);
                    named = named.or(Some(change.passage));
                } else if let Some((at, length)) = hunks.next_if(|hunk| hunk.0.start <= end) {
                    end = end.max(at.end);
                    (gone, added) = (gone + at.len(), added + length);
                    named = Some(passage);
                } else {
                    break;
                }
            }
            self.changes.push(Change {
                was: was..end - read.0 + read.1,
                now: now..end + added - gone,
                passage: named.unwrap_or(passage),
            });
        }
    }

    pub(crate) fn kept(&self) -> Kept {
        let read = self.read.as_ref().map_or(0, String::len);
        let starts = self
            .changes
            .iter()
            .map(|known| (known.was.end, known.now.end));
        let starts = std::iter::once((0, 0)).chain(starts);
        let ends = self.changes.iter().map(|known| known.was.start);
        let ends = ends.chain([read]);
        let kept = starts.zip(ends).map(|((was, now), end)| (was..end, now));
        Kept(kept.filter(|(was, _)| !was.is_empty()).collect())
    }

    pub(crate) fn lines_outside(&self, at: &Range<usize>) -> Option<Range<usize>> {
        let next = self
            .changes
            .partition_point(|change| change.was.end <= at.start);
        if self
            .changes
            .get(next)
            .is_some_and(|change| change.was.start < at.end)
        {
            return None;
        }
        let start = match next.checked_sub(1).map(|last| &self.changes[last]) {
            Some(last) => at.start - last.was.end + last.now.end,
            None => at.start,
        };
        let now = start..start + at.len();
        let above = start == 0 || self.text[..start].ends_with('\n');
        let below = now.end == self.text.len() || self.text[now.end..].starts_with('\n');
        (above && below).then_some(now)
    }
}

struct Hunk {
    old: Range<usize>,
    new: Range<usize>,
}

fn filled_lines(text: &str) -> Vec<Range<usize>> {
    let mut end = 0;
    let lines = text.split('\n').map(|line| {
        let start = end;
        end += line.len() + 1;
        start..start + line.len()
    });
    lines
        .filter(|at| !text[at.clone()].trim().is_empty())
        .collect()
}

fn same_lines<'a>(old: impl Iterator<Item = &'a str>, new: impl Iterator<Item = &'a str>) -> usize {
    let same = old.zip(new).take_while(|(old, new)| old == new);
    same.map(|(line, _)| line.len()).sum()
}

fn same_ends(old: &str, new: &str) -> (usize, usize) {
    let lines = |text: &'_ str| -> Vec<Range<usize>> {
        let mut at = 0;
        let lines = text.split_inclusive('\n').flat_map(|line| {
            let (start, end) = (at, at + line.len());
            let text = end - usize::from(line.ends_with('\n'));
            at = end;
            [start..text, text..end]
        });
        lines.filter(|line| !line.is_empty()).collect()
    };
    let (before, after) = (lines(old), lines(new));
    let head = same_lines(
        before.iter().map(|at| &old[at.clone()]),
        after.iter().map(|at| &new[at.clone()]),
    );
    let tail = same_lines(
        before
            .iter()
            .rev()
            .take_while(|at| at.start >= head)
            .map(|at| &old[at.clone()]),
        after
            .iter()
            .rev()
            .take_while(|at| at.start >= head)
            .map(|at| &new[at.clone()]),
    );
    (head, tail)
}

fn between_equal_lines(old: &str, new: &str) -> Vec<(Range<usize>, Range<usize>)> {
    let (head, tail) = same_ends(old, new);
    let (old_end, new_end) = (old.len() - tail, new.len() - tail);
    let (old, new) = (&old[head..old_end], &new[head..new_end]);
    let (before, after) = (filled_lines(old), filled_lines(new));
    let old_lines: Vec<&str> = before.iter().map(|at| &old[at.clone()]).collect();
    let new_lines: Vec<&str> = after.iter().map(|at| &new[at.clone()]).collect();
    let mut gaps = Vec::new();
    let (mut was, mut now, mut from) = (0, 0, (0, 0));
    for (op, _) in ops(&old_lines, &new_lines) {
        if op == Op::Same {
            let (left, right) = (&before[was], &after[now]);
            gaps.push((from.0..left.start, from.1..right.start));
            from = (left.end, right.end);
        }
        was += usize::from(op != Op::Add);
        now += usize::from(op != Op::Remove);
    }
    gaps.push((from.0..old.len(), from.1..new.len()));
    let moved = |at: Range<usize>| at.start + head..at.end + head;
    let gaps = gaps.into_iter();
    gaps.map(|(old, new)| (moved(old), moved(new))).collect()
}

fn changed_words(before: &str, after: &str) -> Vec<Hunk> {
    let (old, new) = (words(before), words(after));
    let from: Vec<&str> = old.iter().map(|at| &before[at.clone()]).collect();
    let to: Vec<&str> = new.iter().map(|at| &after[at.clone()]).collect();
    let mut changed = Vec::new();
    let (mut was, mut now, mut end) = (0, 0, (0, 0));
    let mut differs = |old: Range<usize>, new: Range<usize>| {
        let (left, right) = (&before[old.clone()], &after[new.clone()]);
        if left == right {
            return;
        }
        let space = |(a, b): &(char, char)| a == b && a.is_whitespace();
        let width = |(ch, _): (char, char)| ch.len_utf8();
        let head = left.chars().zip(right.chars()).take_while(space);
        let head: usize = head.map(width).sum();
        let ends = left[head..].chars().rev().zip(right[head..].chars().rev());
        let tail: usize = ends.take_while(space).map(width).sum();
        changed.push(Hunk {
            old: old.start + head..old.end - tail,
            new: new.start + head..new.end - tail,
        });
    };
    for (op, _) in ops(&from, &to) {
        if op == Op::Same {
            differs(end.0..old[was].start, end.1..new[now].start);
            end = (old[was].end, new[now].end);
        }
        was += usize::from(op != Op::Add);
        now += usize::from(op != Op::Remove);
    }
    differs(end.0..before.len(), end.1..after.len());
    changed
}

fn words(text: &str) -> Vec<Range<usize>> {
    let mut words: Vec<Range<usize>> = Vec::new();
    let mut open = false;
    for (at, ch) in text.char_indices() {
        let end = at + ch.len_utf8();
        match words.last_mut() {
            Some(word) if open && ch.is_alphanumeric() => word.end = end,
            _ if !ch.is_whitespace() => words.push(at..end),
            _ => {}
        }
        open = ch.is_alphanumeric();
    }
    words
}

pub(crate) fn places_of(text: &str, old: &str) -> (usize, usize) {
    let (mut count, mut from, mut last) = (0, 0, 0);
    while count <= MANY
        && let Some(at) = text[from..].find(old).map(|at| from + at)
    {
        (count, last) = (count + 1, at);
        from = at + text[at..].chars().next().map_or(1, char::len_utf8);
    }
    (count, last)
}

pub(crate) fn place_of(
    above: &str,
    sheets: &[Sheet],
    old: &str,
) -> Result<(usize, Range<usize>), Error> {
    let (text, parts) = as_read(above, sheets);
    let (count, at) = places_of(&text, old);
    let inside =
        |(_, part): &&(usize, Range<usize>)| part.start <= at && at + old.len() <= part.end;
    match count {
        0 => Err(Error::Passage(PassageError::Missing(named(old)))),
        1 => match parts.iter().find(inside) {
            Some((sheet, part)) => {
                let at = at - part.start;
                Ok((*sheet, at..at + old.len()))
            }
            None => refused(
                "A passage changes the text of one Block, not the title or several Blocks. \
                 Split it.",
            ),
        },
        _ => Err(Error::Passage(PassageError::Several(named(old), count))),
    }
}

fn as_read(above: &str, sheets: &[Sheet]) -> (String, Vec<(usize, Range<usize>)>) {
    let mut text = above.to_owned();
    let mut parts = Vec::new();
    let mut follows_lines = false;
    for (index, sheet) in sheets.iter().enumerate() {
        if sheet.holds_lines() && follows_lines {
            text.push_str("---\n\n");
        }
        follows_lines = sheet.holds_lines();
        let is_table = |view: &View| view.kind == BlockKind::Database;
        if sheet.view.as_ref().is_some_and(is_table) {
            text.push_str("\0\n\n");
        }
        if !sheet.changes.is_empty() || !sheet.text.trim().is_empty() {
            let start = text.len();
            text.push_str(&sheet.text);
            parts.push((index, start..text.len()));
        }
    }
    if text.ends_with('\n') {
        text.pop();
    }
    (text, parts)
}
