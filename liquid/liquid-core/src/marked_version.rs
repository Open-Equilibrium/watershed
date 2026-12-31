use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId};
use unicode_segmentation::UnicodeSegmentation;

use crate::comparison::{Comparison, Moved, lines, restyled};
use crate::model::{self, BLOCKS, TEXT, VIEWS};
use crate::page_edit::width;
use crate::revision_changes::Target;
use crate::section::{self, Run};
use crate::text_diff::{Op, paired};
use crate::{Document, Error, Paragraph, TextMark};

impl Comparison {
    pub(crate) fn mark(&self, page: &Document, version: &mut AutoCommit) -> Result<(), Error> {
        let moved = self.moved();
        let mut emptied = Vec::new();
        for seen in self.seen.iter().filter(|seen| seen.document == *page) {
            let Target::Block(block) = &seen.target else {
                continue;
            };
            let gone = seen.after.is_none();
            if let Some([was, _]) = seen.paragraphs().filter(|[was, now]| was != now) {
                if gone && was.iter().all(|line| moved.has(line)) {
                    emptied.push(block);
                    continue;
                }
                let blocks = model::top(version, BLOCKS)?;
                let entry = model::child(version, &blocks, block).ok_or(Error::NotFound)?;
                let text = model::child(version, &entry, TEXT).ok_or(Error::NotFound)?;
                match gone {
                    true => mark_text(version, &text, &[], (TextMark::Removed, &moved))?,
                    false => mark_text(version, &text, was, (TextMark::Added, &moved))?,
                }
            }
        }
        for seen in self.seen.iter().filter(|seen| seen.document == *page) {
            let (map, id, block) = match &seen.target {
                Target::Block(block) => (BLOCKS, block, block),
                Target::View(view, block) => (VIEWS, view, block),
                _ => continue,
            };
            if seen.after.is_none() && seen.before.is_some() && !emptied.contains(&block) {
                let map = model::top(version, map)?;
                if let Some(entry) = model::child(version, &map, id) {
                    model::revive(version, &entry)?;
                }
            }
        }
        Ok(())
    }
}

fn mark_text(
    doc: &mut AutoCommit,
    text: &ObjId,
    before: &[Paragraph],
    (new, moved): (TextMark, &Moved),
) -> Result<(), Error> {
    let after = section::paragraphs(doc, text)?;
    let mut at = 0;
    for (was, now) in lines(before, &after) {
        let Some(line) = now.or(was) else {
            continue;
        };
        let alone = was.is_none() || now.is_none();
        let stays = alone && moved.has(line);
        if now.is_none() {
            if stays {
                continue;
            }
            section::begin(doc, text, at, line)?;
        }
        at += 1;
        let mut all = [was, now].into_iter().flatten().flat_map(|line| &line.runs);
        let plain = all.all(|run| run.marks.is_empty());
        let runs = |side: Option<&Paragraph>| side.map_or_else(Vec::new, |line| line.runs.clone());
        let was_runs = runs(if stays { now } else { was });
        for (op, run) in changed(&was_runs, &runs(now)) {
            let end = at + width(&run.text);
            if op == Op::Remove {
                doc.splice_text(text, at, 0, &run.text)?;
                if !plain {
                    section::exact(doc, text, (at, end), &run.marks)?;
                }
            }
            let shown = at + width(run.text.trim_end());
            if op != Op::Same && shown > at {
                let mark = match op {
                    Op::Remove => &TextMark::Removed,
                    _ => &new,
                };
                section::mark(doc, text, at, shown, mark)?;
            }
            at = end;
        }
        let looks = was.zip(now).and_then(|(was, now)| restyled(was, now));
        if let Some([was, _]) = looks {
            let was = format!(" was {}", was.to_lowercase());
            let end = at + width(&was);
            doc.splice_text(text, at, 0, &was)?;
            if !plain {
                section::exact(doc, text, (at, end), &[])?;
            }
            section::mark(doc, text, at, end, &TextMark::Was)?;
            at = end;
        }
    }
    Ok(())
}

type Word<'a> = (&'a str, &'a [TextMark]);

fn split(runs: &[Run]) -> Vec<Word<'_>> {
    let mut words: Vec<Word> = Vec::new();
    for run in runs {
        let mut from = 0;
        for (at, word) in run.text.split_word_bound_indices() {
            let end = at + word.len();
            let more = run.text[end..]
                .chars()
                .next()
                .is_some_and(char::is_whitespace);
            if !more {
                words.push((&run.text[from..end], &run.marks));
                from = end;
            }
        }
    }
    words
}

fn changed(before: &[Run], after: &[Run]) -> Vec<(Op, Run)> {
    let mut runs: Vec<(Op, Run)> = Vec::new();
    let mut push = |op, text: &str, marks: &[TextMark]| match runs.last_mut() {
        Some((last, run)) if *last == op && run.marks == marks => run.text.push_str(text),
        _ => runs.push((
            op,
            Run {
                text: text.into(),
                marks: marks.to_vec(),
            },
        )),
    };
    if before == after {
        after
            .iter()
            .for_each(|run| push(Op::Same, &run.text, &run.marks));
        return runs;
    }
    let bare = |&(text, marks): &Word<'_>| (text.trim_end().to_owned(), marks.to_vec());
    let mut pairs = paired(split(before), split(after), bare)
        .into_iter()
        .peekable();
    while let Some((op, was, now)) = pairs.next() {
        let Some((text, marks)) = now.or(was) else {
            continue;
        };
        push(op, text, marks);
        let more = was.and_then(|(was, _)| was.strip_prefix(text));
        if let (Op::Same, Some(space)) = (op, more.filter(|space| !space.is_empty()))
            && text.trim_end() == text
            && pairs.peek().is_some_and(|(op, ..)| *op == Op::Remove)
        {
            push(Op::Remove, space, marks);
        }
    }
    runs
}
