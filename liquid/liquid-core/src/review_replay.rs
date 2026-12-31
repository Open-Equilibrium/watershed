use std::collections::HashMap;

use automerge::legacy::{ElementId, Key, Op, OpId, OpType};
use automerge::{AutoCommit, Change, ChangeHash, ObjId, ObjType, ReadDoc, ScalarValue, ValueRef};

use crate::callout::{CALLOUT, Callout};
use crate::model::{self, STYLE};
use crate::patch;
use crate::section::{ID, INDENT, VALUE};
use crate::{Paragraph, ParagraphId, Run};

const NEAR: usize = 200;

enum Piece {
    Sign(String),
    Paragraph(HashMap<String, ScalarValue>),
    Unseen,
}

struct Element {
    id: OpId,
    piece: Piece,
    gone: bool,
}

#[derive(Default)]
struct Elements {
    left: Vec<Element>,
    right: Vec<Element>,
}

impl Elements {
    fn len(&self) -> usize {
        self.left.len() + self.right.len()
    }

    fn iter(&self) -> impl Iterator<Item = &Element> {
        self.left.iter().chain(self.right.iter().rev())
    }

    fn get(&self, at: usize) -> Option<&Element> {
        let right = || self.right.get(self.len().checked_sub(at + 1)?);
        self.left.get(at).or_else(right)
    }

    fn get_mut(&mut self, at: usize) -> Option<&mut Element> {
        let last = self.len().checked_sub(at + 1)?;
        let right = self.right.get_mut(last);
        self.left.get_mut(at).or(right)
    }

    fn insert(&mut self, at: usize, element: Element) {
        while self.left.len() < at
            && let Some(next) = self.right.pop()
        {
            #[cfg(test)]
            crate::tests::worked(1);
            self.left.push(next);
        }
        let moved = self.left.split_off(at.min(self.left.len()));
        #[cfg(test)]
        crate::tests::worked(moved.len() + 1);
        self.right.extend(moved.into_iter().rev());
        self.left.push(element);
    }
}

pub(crate) struct Replay {
    text: ObjId,
    heads: Vec<ChangeHash>,
    elements: Elements,
}

pub(crate) struct Replayed {
    pub(crate) before: Vec<Paragraph>,
    pub(crate) after: Vec<Paragraph>,
    written: Vec<ParagraphId>,
}

impl Replayed {
    pub(crate) fn is_told_by(&self, told: &[&Paragraph]) -> bool {
        let is_told = |id: &ParagraphId| told.iter().any(|paragraph| paragraph.id == *id);
        let has_value = |paragraph: &&Paragraph| paragraph.text().contains(VALUE);
        self.written.iter().all(is_told) && !told.iter().any(has_value)
    }
}

fn op_id(id: &ObjId) -> Option<OpId> {
    match id {
        ObjId::Id(counter, actor, _) => Some(OpId(*counter, actor.clone())),
        ObjId::Root => None,
    }
}

fn ids(fields: &HashMap<String, ScalarValue>) -> ParagraphId {
    let id = fields.get(ID).and_then(ScalarValue::as_str);
    let id = id.and_then(ParagraphId::parse);
    id.unwrap_or_else(|| ParagraphId::stored(""))
}

impl Replay {
    fn start(doc: &AutoCommit, block: &str, heads: &[ChangeHash]) -> Option<Self> {
        let text = model::section_text_at(doc, block, heads)?;
        let mut elements = Elements::default();
        for item in doc.list_range_at(&text, .., heads) {
            let object = item.id();
            let piece = match item.value {
                ValueRef::Object(ObjType::Map) => {
                    let mut fields = HashMap::new();
                    for key in [ID, STYLE, INDENT, CALLOUT] {
                        if let Some((value, _)) = doc.get_at(&object, key, heads).ok()? {
                            let value = value.as_scalar()?.clone();
                            fields.insert(key.to_owned(), value);
                        }
                    }
                    Piece::Paragraph(fields)
                }
                value => Piece::Sign(value.into_value().as_str()?.to_owned()),
            };
            elements.left.push(Element {
                id: op_id(&object)?,
                piece,
                gone: false,
            });
        }
        Some(Self {
            text,
            heads: heads.to_vec(),
            elements,
        })
    }

    fn place(&self, id: &OpId, near: usize) -> Option<usize> {
        let is = |at: &usize| self.elements.get(*at).is_some_and(|known| known.id == *id);
        let next = [near, near + 1].into_iter().find(is);
        next.or_else(|| self.elements.iter().position(|known| known.id == *id))
    }

    fn write(&mut self, id: OpId, op: &Op, near: &mut usize) -> Option<()> {
        if patch::object(&op.obj) != self.text {
            let automerge::legacy::ObjectId::Id(object) = &op.obj else {
                return Some(());
            };
            if let Key::Map(key) = &op.key
                && let Some(at) = self.place(object, *near)
                && let Some(element) = self.elements.get_mut(at)
                && let Piece::Paragraph(fields) = &mut element.piece
            {
                match &op.action {
                    OpType::Put(value) => fields.insert(key.to_string(), value.clone()),
                    OpType::Delete => fields.remove(key.as_str()),
                    _ => return None,
                };
                *near = at;
            }
            return Some(());
        }
        let Key::Seq(place) = &op.key else {
            return None;
        };
        let place = match place {
            ElementId::Head => None,
            ElementId::Id(id) => Some(self.place(id, *near)?),
        };
        if !op.insert {
            let element = self.elements.get_mut(place?)?;
            element.gone = matches!(op.action, OpType::Delete).then_some(true)?;
            *near = place?;
            return Some(());
        }
        let piece = match &op.action {
            OpType::Put(ScalarValue::Str(sign)) => Piece::Sign(sign.to_string()),
            OpType::Make(ObjType::Map) => Piece::Paragraph(HashMap::new()),
            OpType::MarkBegin(_) | OpType::MarkEnd(_) => Piece::Unseen,
            _ => return None,
        };
        let gone = matches!(piece, Piece::Unseen);
        let at = place.map_or(0, |place| place + 1);
        self.elements.insert(at, Element { id, piece, gone });
        *near = at;
        Some(())
    }

    fn apply(&mut self, change: &Change) -> Option<Vec<(OpId, OpId)>> {
        let mut written = Vec::new();
        let mut marked: Vec<OpId> = Vec::new();
        let mut near = 0;
        for (at, op) in (change.start_op().get()..).zip(&change.decode().operations) {
            let id = OpId(at, change.actor_id().clone());
            self.write(id.clone(), op, &mut near)?;
            if patch::object(&op.obj) != self.text {
                continue;
            }
            let here = self.elements.get(near)?.id.clone();
            match op.action {
                OpType::MarkBegin(_) => marked.push(here),
                OpType::MarkEnd(_) => written.push((marked.pop()?, here)),
                _ => written.push((here.clone(), here)),
            }
        }
        self.heads = vec![change.hash()];
        marked.is_empty().then_some(written)
    }

    fn paragraphs(&self) -> Vec<Paragraph> {
        let mut found: Vec<Paragraph> = Vec::new();
        for element in self.elements.iter().filter(|element| !element.gone) {
            match (&element.piece, found.last_mut()) {
                (Piece::Paragraph(fields), _) => {
                    let style = fields.get(STYLE).and_then(ScalarValue::as_str);
                    let callout = fields.get(CALLOUT).and_then(ScalarValue::as_str);
                    let indent = match fields.get(INDENT) {
                        Some(ScalarValue::Uint(level)) => u8::try_from(*level).unwrap_or(0),
                        _ => 0,
                    };
                    found.push(Paragraph {
                        id: ids(fields),
                        style: model::style(style),
                        indent,
                        callout: Callout::below(found.last(), callout),
                        runs: Vec::new(),
                    });
                }
                (Piece::Sign(sign), Some(paragraph)) => match paragraph.runs.last_mut() {
                    Some(run) => run.text.push_str(sign),
                    None => paragraph.runs.push(Run {
                        text: sign.clone(),
                        marks: Vec::new(),
                    }),
                },
                _ => {}
            }
        }
        found
    }

    fn owners(&self, written: &[(OpId, OpId)]) -> Vec<ParagraphId> {
        let mut above = Vec::with_capacity(self.elements.len());
        let (mut live, mut any) = (None, None);
        for (at, element) in self.elements.iter().enumerate() {
            if matches!(element.piece, Piece::Paragraph(_)) {
                any = Some(at);
                live = if element.gone { live } else { any };
            }
            above.push((live, any));
        }
        let mut near = 0;
        let mut found: Vec<usize> = Vec::new();
        for (from, to) in written {
            near = self.place(from, near).unwrap_or(near);
            let end = self.place(to, near).unwrap_or(near);
            let gone = near == end && self.elements.get(near).is_some_and(|here| here.gone);
            let (live, any) = above[near];
            let first = if gone { any } else { live };
            let inside = (near + 1..=end).filter(|&at| above[at].0 == Some(at));
            for owner in first.into_iter().chain(inside) {
                if found.last() != Some(&owner) {
                    found.push(owner);
                }
            }
        }
        let owners = found
            .into_iter()
            .filter_map(|at| match &self.elements.get(at)?.piece {
                Piece::Paragraph(fields) => Some(ids(fields)),
                _ => None,
            });
        owners.collect()
    }

    fn follow(&mut self, doc: &mut AutoCommit, heads: &[ChangeHash]) -> Option<()> {
        let mut between = Vec::new();
        let mut at = heads.to_vec();
        while at != self.heads {
            let [hash] = at[..] else {
                return None;
            };
            let change = doc.get_change_by_hash(&hash)?;
            at = change.deps().to_vec();
            between.push(change);
            if between.len() > NEAR {
                return None;
            }
        }
        between
            .iter()
            .rev()
            .try_for_each(|change| self.apply(change).map(drop))
    }
}

pub(crate) fn replayed(
    doc: &mut AutoCommit,
    block: &str,
    hash: &ChangeHash,
    known: &mut Option<Replay>,
) -> Option<Replayed> {
    let change = doc.get_change_by_hash(hash)?;
    let deps = change.deps().to_vec();
    let text = model::section_text_at(doc, block, &[*hash])?;
    let followed = known.take().filter(|replay| replay.text == text);
    let followed = followed.and_then(|mut replay| {
        replay.follow(doc, &deps)?;
        Some(replay)
    });
    let mut replay = match followed {
        Some(replay) => replay,
        None if patch::made_by(&change, &text) => Replay {
            text,
            heads: deps,
            elements: Elements::default(),
        },
        None => Replay::start(doc, block, &deps)?,
    };
    let before = replay.paragraphs();
    let written = replay.apply(&change)?;
    let after = replay.paragraphs();
    let written = replay.owners(&written);
    *known = Some(replay);
    Some(Replayed {
        before,
        after,
        written,
    })
}
