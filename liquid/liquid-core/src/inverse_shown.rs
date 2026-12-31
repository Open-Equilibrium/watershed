use std::collections::HashMap;
use std::ops::RangeInclusive;

use automerge::{ActorId, Change, ChangeHash, ObjId};

use crate::copies::Held;
use crate::inverse_moment::Moment;
use crate::model;
use crate::review_stand::is_later;

pub(crate) type Stood = (Held, ObjId);

pub(crate) struct Chosen<'a> {
    made: HashMap<&'a ActorId, Vec<RangeInclusive<u64>>>,
    pub(crate) start: Option<Vec<ChangeHash>>,
}

impl<'a> Chosen<'a> {
    pub(crate) fn of(changes: &'a [Change], start: Option<Vec<ChangeHash>>) -> Self {
        let mut made: HashMap<&ActorId, Vec<RangeInclusive<u64>>> = HashMap::new();
        for change in changes {
            let known = made.entry(change.actor_id()).or_default();
            known.push(change.start_op().get()..=change.max_op());
        }
        Self { made, start }
    }

    pub(crate) fn made(&self, id: &ObjId) -> bool {
        let ObjId::Id(counter, by, _) = id else {
            return false;
        };
        let known = self.made.get(by).into_iter().flatten();
        known.into_iter().any(|made| made.contains(counter))
    }
}

pub(crate) fn hidden(
    then: &Moment,
    chosen: &Chosen,
    (was, here): (&ObjId, &ObjId),
    key: &str,
) -> Option<Held> {
    let start = chosen.start.as_deref().filter(|_| key != model::DELETED)?;
    let (_, over) = Moment::of(then.doc, Some(start))
        .standing(here, key)
        .pop()?;
    if !chosen.made(&over) {
        return None;
    }
    let left = Moment::before(then.doc, start, chosen);
    let (hidden, by) = left.standing(here, key).pop()?;
    let was = then.standing(was, key).pop();
    let was = was.filter(|(_, was)| !chosen.made(was));
    let is_older = was.is_none_or(|(_, was)| !is_later(&was, &by));
    (!chosen.made(&by) && is_older).then_some(hidden)
}
