use std::collections::BTreeMap;

use automerge::marks::{Mark, MarkSet};
use automerge::{AutoCommit, AutomergeError, ObjId, ObjType, ReadDoc, ScalarValue, Span};

use crate::copies::Heads;

const MOST_STEPS: usize = 2_000_000;

type Laid = Vec<(String, ScalarValue)>;

fn shown(marks: &MarkSet) -> Laid {
    let marks = marks.iter().filter(|(_, value)| !value.is_null());
    let marks = marks.map(|(name, value)| (name.to_owned(), value.clone()));
    marks.collect()
}

fn parts(
    doc: &AutoCommit,
    sequence: &ObjId,
    heads: Heads,
) -> Result<Vec<(usize, Option<Laid>)>, AutomergeError> {
    if doc.object_type(sequence)? != ObjType::Text {
        return Ok(Vec::new());
    }
    let spans = match heads {
        Some(heads) => doc.spans_at(sequence, heads)?,
        None => doc.spans(sequence)?,
    };
    let parts = spans.map(|span| match span {
        Span::Block(_) => (1, None),
        Span::Text { text, marks } => {
            let laid = marks.map_or_else(Vec::new, |marks| shown(&marks));
            (text.encode_utf16().count(), Some(laid))
        }
    });
    Ok(parts.collect())
}

fn joined(
    parts: Vec<(usize, Option<Laid>)>,
    mut beside: impl FnMut(usize) -> Result<Laid, AutomergeError>,
) -> Result<Vec<Mark>, AutomergeError> {
    let mut done = Vec::new();
    let mut open: BTreeMap<String, Mark> = BTreeMap::new();
    let mut at = 0;
    for (width, laid) in parts {
        let laid = laid.map_or_else(|| beside(at), Ok)?;
        let mut next = BTreeMap::new();
        for (name, value) in laid {
            let mark = match open.remove(&name) {
                Some(mut mark) if *mark.value() == value => {
                    mark.end = at + width;
                    mark
                }
                before => {
                    done.extend(before);
                    Mark::new(name.clone(), value, at, at + width)
                }
            };
            next.insert(name, mark);
        }
        done.extend(std::mem::replace(&mut open, next).into_values());
        at += width;
    }
    done.extend(open.into_values());
    done.sort_by_key(|mark| mark.start);
    Ok(done)
}

pub(crate) fn of_text(doc: &AutoCommit, sequence: &ObjId) -> Result<Vec<Mark>, AutomergeError> {
    joined(parts(doc, sequence, None)?, |_| Ok(Vec::new()))
}

#[expect(
    clippy::disallowed_methods,
    reason = "Asked paragraph by paragraph, a long text of earlier is walked again for each"
)]
pub(crate) fn of(
    doc: &AutoCommit,
    sequence: &ObjId,
    heads: Heads,
) -> Result<Vec<Mark>, AutomergeError> {
    let parts = parts(doc, sequence, heads)?;
    if let Some(heads) = heads {
        let markers = parts.iter().filter(|(_, laid)| laid.is_none()).count();
        let length: usize = parts.iter().map(|(width, _)| width).sum();
        if markers * length > MOST_STEPS {
            return doc.marks_at(sequence, heads);
        }
    }
    joined(parts, |at| {
        let laid = doc.get_marks(sequence, at, heads.map(Into::into))?;
        Ok(shown(&laid))
    })
}
