use std::collections::{HashMap, HashSet};
use std::ops::Range;

use automerge::{AutoCommit, ChangeHash, ObjId, ObjType, ScalarValue, Value};

use crate::copies::{Heads, Held, Unit, Units};
use crate::model::{BLOCKS, TEXT};
use crate::review_stand::{Path, deletions, value_in};
use crate::revision_changes::written_paths;

const STEPS_PER_WORD: usize = 64;

pub(crate) struct Moved {
    pub(crate) cuts: Vec<Vec<ObjId>>,
    pub(crate) puts: Vec<Vec<ObjId>>,
    pub(crate) in_doubt: bool,
}

pub(crate) struct Moves {
    pub(crate) before: Vec<(String, Units)>,
    pub(crate) moved: Vec<Moved>,
}

struct Word {
    name: u32,
    letters: Range<usize>,
    is_told: bool,
}

struct Run {
    words: Range<usize>,
    told: usize,
    is_line: bool,
}

#[derive(Default)]
struct Side<'a> {
    letters: Vec<&'a ObjId>,
    words: Vec<Word>,
    runs: Vec<Run>,
}

type Names = HashMap<String, u32>;
type Found = HashMap<usize, Vec<Range<usize>>>;

#[derive(Default)]
struct Tree {
    next: HashMap<(usize, u32), usize>,
    ends: HashMap<usize, Vec<usize>>,
}

fn char_of(unit: &Unit) -> Option<char> {
    match &unit.value {
        Held::Scalar(ScalarValue::Str(text)) => text.chars().next().filter(|sign| *sign != '\n'),
        _ => None,
    }
}

impl<'a> Side<'a> {
    fn read(&mut self, units: &'a [Unit], known: &[Unit], names: &mut Names) {
        let known: HashSet<&ObjId> = known.iter().map(|unit| &unit.id).collect();
        for line in units.split(|unit| char_of(unit).is_none()) {
            let first = self.words.len();
            let mut touched = Vec::new();
            let mut at = 0;
            while at < line.len() {
                let is_told = char_of(&line[at]).is_some_and(char::is_alphanumeric);
                let is_same = |unit: &&Unit| char_of(unit).is_some_and(char::is_alphanumeric);
                let more = line[at + 1..].iter().take_while(is_same).count();
                let end = at + 1 + if is_told { more } else { 0 };
                let word: String = line[at..end].iter().filter_map(char_of).collect();
                if !word.trim().is_empty() {
                    let next = u32::try_from(names.len()).unwrap_or(u32::MAX);
                    let start = self.letters.len();
                    self.letters
                        .extend(line[at..end].iter().map(|unit| &unit.id));
                    self.words.push(Word {
                        name: *names.entry(word).or_insert(next),
                        letters: start..self.letters.len(),
                        is_told,
                    });
                    touched.push(line[at..end].iter().any(|unit| !known.contains(&unit.id)));
                }
                at = end;
            }
            self.runs_in(first, &touched);
        }
    }

    fn runs_in(&mut self, first: usize, touched: &[bool]) {
        let mut at = 0;
        while at < touched.len() {
            let end = at + touched[at..].iter().take_while(|touched| **touched).count();
            if end > at {
                let words = first + at..first + end;
                let told = self.words[words.clone()].iter();
                self.runs.push(Run {
                    told: told.filter(|word| word.is_told).count(),
                    is_line: at == 0 && end == touched.len(),
                    words,
                });
            }
            at = end + 1;
        }
    }

    fn tree(&self) -> Tree {
        let mut tree = Tree::default();
        for (at, run) in self.runs.iter().enumerate() {
            let mut node = 0;
            for word in &self.words[run.words.clone()] {
                let next = tree.next.len() + 1;
                node = *tree.next.entry((node, word.name)).or_insert(next);
            }
            tree.ends.entry(node).or_default().push(at);
        }
        tree
    }

    fn ids(&self, words: Range<usize>) -> Vec<ObjId> {
        let letters = self.words[words].iter();
        let letters = letters.flat_map(|word| &self.letters[word.letters.clone()]);
        letters.map(|id| (*id).clone()).collect()
    }

    fn all_ids(&self) -> Vec<ObjId> {
        let runs = self.runs.iter();
        runs.flat_map(|run| self.ids(run.words.clone())).collect()
    }
}

impl Tree {
    fn found_in(
        &self,
        side: &Side,
        mut left: usize,
        counts: impl Fn(&[usize], bool) -> bool,
    ) -> Option<Found> {
        let mut found = Found::new();
        for run in &side.runs {
            for first in run.words.clone() {
                let mut node = 0;
                for at in first..run.words.end {
                    let Some(next) = self.next.get(&(node, side.words[at].name)) else {
                        break;
                    };
                    #[cfg(test)]
                    crate::tests::worked(1);
                    left = left.checked_sub(1)?;
                    node = *next;
                    let within = first..at + 1;
                    let ends = self.ends.get(&node);
                    if ends.is_some_and(|ends| counts(ends, within == run.words)) {
                        found.entry(node).or_default().push(within);
                    }
                }
            }
        }
        Some(found)
    }
}

fn moved(cut: &Side, put: &Side, is_sought: impl Fn(&ObjId) -> bool) -> Vec<Moved> {
    let most = STEPS_PER_WORD * (cut.words.len() + put.words.len());
    let (cuts, puts) = (cut.tree(), put.tree());
    let whole_cut = cuts.found_in(put, most, |ends, is_whole| {
        ends.iter().any(|run| {
            let run = &cut.runs[*run];
            run.is_line || run.told > 1 || is_whole && run.told > 0
        })
    });
    let whole_put = puts.found_in(cut, most, |ends, is_whole| {
        !is_whole && put.runs[ends[0]].told > 1
    });
    let (Some(whole_cut), Some(whole_put)) = (whole_cut, whole_put) else {
        return vec![Moved {
            cuts: vec![cut.all_ids()],
            puts: vec![put.all_ids()],
            in_doubt: true,
        }];
    };
    let of = |side: &Side, tree: &Tree, node: usize| -> Vec<Range<usize>> {
        let runs = tree.ends[&node].iter();
        runs.map(|run| side.runs[*run].words.clone()).collect()
    };
    let whole_cut = whole_cut.into_iter();
    let whole_cut = whole_cut.map(|(node, found)| (of(cut, &cuts, node), found));
    let whole_put = whole_put.into_iter();
    let whole_put = whole_put.map(|(node, found)| (found, of(put, &puts, node)));
    let mut moved = Vec::new();
    for (cuts, puts) in whole_cut.chain(whole_put) {
        let puts = puts.into_iter().map(|words| put.ids(words));
        let puts: Vec<_> = puts.filter(|ids| ids.iter().any(&is_sought)).collect();
        if !puts.is_empty() {
            moved.push(Moved {
                cuts: cuts.into_iter().map(|words| cut.ids(words)).collect(),
                puts,
                in_doubt: false,
            });
        }
    }
    moved
}

pub(crate) fn text_in(doc: &AutoCommit, block: &str, heads: Heads) -> Units {
    let entry = [BLOCKS, block].map(str::to_owned);
    if !deletions(doc, &entry, heads).is_empty() {
        return Units::default();
    }
    let path = [BLOCKS, block, TEXT].map(str::to_owned);
    match value_in(doc, &path, heads) {
        Some((Value::Object(ObjType::Text), text)) => {
            Units::read(doc, &text, heads).unwrap_or_default()
        }
        _ => Units::default(),
    }
}

pub(crate) fn blocks_written<'a>(paths: impl IntoIterator<Item = &'a Path>) -> HashSet<&'a str> {
    let blocks = paths.into_iter().filter_map(|path| match path.as_slice() {
        [blocks, block, ..] if blocks == BLOCKS => Some(block.as_str()),
        _ => None,
    });
    blocks.collect()
}

pub(crate) fn texts_written<'a>(paths: impl IntoIterator<Item = &'a Path>) -> HashSet<&'a str> {
    let is_text = |path: &&Path| matches!(path.as_slice(), [_, _, text] if text == TEXT);
    blocks_written(paths.into_iter().filter(is_text))
}

pub(crate) fn moves_of(
    doc: &mut AutoCommit,
    hash: &ChangeHash,
    is_sought: impl Fn(&ObjId) -> bool,
) -> Moves {
    #[cfg(test)]
    crate::tests::worked(1);
    let written = written_paths(doc, hash);
    let before = doc.get_change_meta_by_hash(hash);
    let before = before.map_or_else(Vec::new, |change| change.deps.to_vec());
    let after = [*hash];
    let mut blocks: Vec<&str> = blocks_written(&written).into_iter().collect();
    blocks.sort_unstable();
    let read = |heads: &[ChangeHash]| -> Vec<(String, Units)> {
        let read = |block: &&str| ((*block).to_owned(), text_in(doc, block, Some(heads)));
        blocks.iter().map(read).collect()
    };
    let (then, now) = (read(&before), read(&after));
    let mut names = Names::new();
    let (mut cut, mut put) = (Side::default(), Side::default());
    for ((_, then), (_, now)) in then.iter().zip(&now) {
        cut.read(&then.items, &now.items, &mut names);
        put.read(&now.items, &then.items, &mut names);
    }
    let moved = moved(&cut, &put, is_sought);
    Moves {
        before: then,
        moved,
    }
}
