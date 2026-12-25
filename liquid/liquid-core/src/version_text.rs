use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

use crate::section::VALUE;
use crate::text_diff::{Op, ops};
use crate::{Run, TextMark};

const JOINING_WORDS: usize = 2;
const SHORT: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PieceChange {
    Same,
    Removed,
    Added,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    pub change: PieceChange,
    pub text: String,
    pub marks: Vec<TextMark>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ComparedText {
    pub(crate) pieces: Vec<Piece>,
    pub(crate) formatting: Vec<&'static str>,
    pub(crate) formulas: Vec<(String, String)>,
    pub(crate) rewritten: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Key<'a> {
    Word(&'a str),
    Value(&'a str),
}

struct Token<'a> {
    key: Key<'a>,
    at: Range<usize>,
}

struct Side<'a> {
    tokens: Vec<Token<'a>>,
    runs: Vec<(Range<usize>, &'a Run)>,
}

struct Stretch {
    old: Range<usize>,
    new: Range<usize>,
    same: bool,
}

fn formula(run: &Run) -> Option<&str> {
    run.marks.iter().find_map(|mark| match mark {
        TextMark::Value { formula, .. } => Some(formula.as_str()),
        _ => None,
    })
}

fn formats(run: &Run) -> impl Iterator<Item = &TextMark> {
    let marks = run.marks.iter();
    marks.filter(|mark| !matches!(mark, TextMark::Value { .. }))
}

pub(crate) fn whole(runs: &[Run]) -> String {
    runs.iter().map(|run| run.text.as_str()).collect()
}

impl<'a> Side<'a> {
    fn of(whole: &'a str, read: &'a [Run]) -> Self {
        let mut runs = Vec::new();
        let mut from = 0;
        for run in read.iter().filter(|run| !run.text.is_empty()) {
            runs.push((from..from + run.text.len(), run));
            from += run.text.len();
        }
        let mut side = Self {
            tokens: Vec::new(),
            runs,
        };
        let mut from = 0;
        for (at, value) in whole.match_indices(VALUE) {
            side.words(whole, from..at);
            from = at + value.len();
            let held = side.runs_at(&(at..from)).next();
            let held = held.and_then(|(_, run)| formula(run));
            side.tokens.push(Token {
                key: Key::Value(held.unwrap_or_default()),
                at: at..from,
            });
        }
        side.words(whole, from..whole.len());
        side
    }

    fn words(&mut self, whole: &'a str, within: Range<usize>) {
        let words = whole[within.clone()].split_word_bound_indices();
        self.tokens.extend(words.map(|(at, word)| Token {
            key: Key::Word(word),
            at: within.start + at..within.start + at + word.len(),
        }));
    }

    fn runs_at(&self, at: &Range<usize>) -> impl Iterator<Item = (Range<usize>, &'a Run)> {
        let first = self.runs.partition_point(|(run, _)| run.end <= at.start);
        let (start, end) = (at.start, at.end);
        let runs = self.runs[first..].iter();
        let runs = runs.take_while(move |(run, _)| run.start < end);
        runs.map(move |(run, held)| {
            let from = start.max(run.start) - run.start;
            (from..end.min(run.end) - run.start, *held)
        })
    }

    fn keys(&self) -> Vec<Key<'a>> {
        self.tokens.iter().map(|token| token.key).collect()
    }

    fn count(&self, tokens: &Range<usize>) -> usize {
        let tokens = self.tokens[tokens.clone()].iter();
        tokens
            .filter(|token| match token.key {
                Key::Word(word) => word.chars().any(char::is_alphanumeric),
                Key::Value(_) => true,
            })
            .count()
    }

    fn put(&self, tokens: &Range<usize>, change: PieceChange, pieces: &mut Vec<Piece>) {
        for token in &self.tokens[tokens.clone()] {
            for (at, run) in self.runs_at(&token.at) {
                let text = &run.text[at];
                match pieces.last_mut() {
                    Some(last)
                        if last.change == change
                            && last.marks == run.marks
                            && formula(run).is_none() =>
                    {
                        last.text.push_str(text);
                    }
                    _ => pieces.push(Piece {
                        change,
                        text: text.to_owned(),
                        marks: run.marks.clone(),
                    }),
                }
            }
        }
    }

    fn formulas(&self, tokens: &Range<usize>) -> impl Iterator<Item = &'a str> {
        let tokens = self.tokens[tokens.clone()].iter();
        tokens.filter_map(|token| match token.key {
            Key::Value(formula) => Some(formula),
            Key::Word(_) => None,
        })
    }

    fn formats(&self, token: usize) -> Vec<(usize, &'a TextMark)> {
        let at = &self.tokens[token].at;
        let mut found = Vec::new();
        let mut letter = 0;
        for (within, run) in self.runs_at(at) {
            for _ in run.text[within].chars() {
                found.extend(formats(run).map(|mark| (letter, mark)));
                letter += 1;
            }
        }
        found
    }
}

fn stretches(old: &Side, new: &Side) -> Vec<Stretch> {
    let mut found: Vec<Stretch> = Vec::new();
    let (mut was, mut now) = (0, 0);
    for (op, _) in ops(&old.keys(), &new.keys()) {
        let same = op == Op::Same;
        let from = (was, now);
        was += usize::from(op != Op::Add);
        now += usize::from(op != Op::Remove);
        match found.last_mut().filter(|last| last.same == same) {
            Some(last) => (last.old.end, last.new.end) = (was, now),
            None => found.push(Stretch {
                old: from.0..was,
                new: from.1..now,
                same,
            }),
        }
    }
    found
}

fn is_joining(kept: usize, around: [&Stretch; 2], (old, new): (&Side, &Side)) -> bool {
    let weight = |change: &Stretch| old.count(&change.old).max(new.count(&change.new));
    kept == 0 || kept <= JOINING_WORDS && around.into_iter().all(|change| weight(change) >= kept)
}

fn joined(found: Vec<Stretch>, sides: (&Side, &Side)) -> Vec<Stretch> {
    let mut joined: Vec<Stretch> = Vec::new();
    for next in found {
        if let [.., before, kept] = &mut joined[..]
            && !next.same
            && kept.same
            && is_joining(sides.1.count(&kept.new), [before, &next], sides)
        {
            (before.old.end, before.new.end) = (next.old.end, next.new.end);
            joined.pop();
        } else {
            joined.push(next);
        }
    }
    joined
}

pub(crate) fn compare(before: &[Run], after: &[Run]) -> ComparedText {
    let (was, now) = (whole(before), whole(after));
    let (old, new) = (Side::of(&was, before), Side::of(&now, after));
    let mut found = joined(stretches(&old, &new), (&old, &new));
    let all = (0..old.tokens.len(), 0..new.tokens.len());
    let kept = found.iter().filter(|stretch| stretch.same);
    let kept: usize = kept.map(|stretch| new.count(&stretch.new)).sum();
    let (least, most) = {
        let (old, new) = (old.count(&all.0), new.count(&all.1));
        (old.min(new), old.max(new))
    };
    let rewritten = least > 0 && most > SHORT && kept * 3 < most;
    if rewritten {
        found = vec![Stretch {
            old: all.0,
            new: all.1,
            same: false,
        }];
    }
    let mut told = ComparedText {
        rewritten,
        ..ComparedText::default()
    };
    for stretch in &found {
        if stretch.same {
            new.put(&stretch.new, PieceChange::Same, &mut told.pieces);
            for (was, now) in stretch.old.clone().zip(stretch.new.clone()) {
                let (was, now) = (old.formats(was), new.formats(now));
                let lost = was.iter().filter(|mark| !now.contains(mark));
                let come = now.iter().filter(|mark| !was.contains(mark));
                told.formatting
                    .extend(lost.chain(come).map(|(_, mark)| mark.name()));
            }
        } else {
            old.put(&stretch.old, PieceChange::Removed, &mut told.pieces);
            new.put(&stretch.new, PieceChange::Added, &mut told.pieces);
            let pairs = old
                .formulas(&stretch.old)
                .zip(new.formulas(&stretch.new))
                .filter(|(was, now)| was != now);
            told.formulas
                .extend(pairs.map(|(was, now)| (was.to_owned(), now.to_owned())));
        }
    }
    told.formatting.sort_unstable();
    told.formatting.dedup();
    told
}
