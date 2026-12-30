use std::collections::HashMap;
use std::ops::RangeInclusive;

use automerge::{ActorId, AutoCommit, Change, ChangeHash, ObjId, Prop, ReadDoc};

use crate::ai_mark::{AiMark, Choice, MARK, MarkState};
use crate::copies::{Heads, Held};
use crate::inverse::Step;
use crate::inverse_moment::Moment;
use crate::review_stand::is_later;
use crate::sort_key::{compare, usable};
use crate::{FieldKind, database, model};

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

pub(crate) fn path_to(doc: &AutoCommit, map: &ObjId, heads: Heads) -> Option<Vec<Step>> {
    #[cfg(test)]
    crate::tests::worked(1);
    let parents = match heads {
        Some(heads) => doc.parents_at(map, heads),
        None => doc.parents(map),
    };
    let mut path = Vec::new();
    for parent in parents.ok()? {
        let Prop::Map(key) = parent.prop else {
            return None;
        };
        path.push(Step::Key(key));
    }
    path.reverse();
    Some(path)
}

pub(crate) fn shown_in(doc: &AutoCommit, map: &ObjId, key: &str, heads: Heads) -> Option<Held> {
    let path = path_to(doc, map, heads)?;
    shown(&Moment::of(doc, heads), (map, &path), key)
}

pub(crate) fn shown(then: &Moment, (map, path): (&ObjId, &[Step]), key: &str) -> Option<Held> {
    match row_of(path) {
        Some(_) => stood(then, (map, path), key).map(|(held, _)| held),
        None => then.held(map, key),
    }
}

pub(crate) fn hidden(
    then: &Moment,
    chosen: &Chosen,
    (was, here, path): (&ObjId, &ObjId, &[Step]),
    key: &str,
) -> Option<Held> {
    let start = chosen.start.as_deref().filter(|_| key != model::DELETED)?;
    let (_, over) = stood(&Moment::of(then.doc, Some(start)), (here, path), key)?;
    if !chosen.made(&over) {
        return None;
    }
    let left = Moment::before(then.doc, start, chosen);
    let (hidden, by) = stood(&left, (here, path), key)?;
    let was = stood(then, (was, path), key).filter(|(_, was)| !chosen.made(was));
    let is_older = was.is_none_or(|(_, was)| !is_later(&was, &by));
    (!chosen.made(&by) && is_older).then_some(hidden)
}

pub(crate) fn row_of(path: &[Step]) -> Option<&[Step]> {
    match path {
        [row @ .., Step::Key(cells)] if row.len() == 4 && cells == database::CELLS => Some(row),
        _ => None,
    }
}

fn stood(then: &Moment, (map, path): (&ObjId, &[Step]), key: &str) -> Option<Stood> {
    let mut stood = then.standing(map, key);
    let newest = stood.pop()?;
    let Some(row) = row_of(path).filter(|_| !stood.is_empty()) else {
        return Some(newest);
    };
    stood.push(newest);
    stood.reverse();
    if stood
        .iter()
        .any(|(held, _)| matches!(held, Held::Object(..)))
    {
        return stood.into_iter().next();
    }
    let mark = then.held(&then.at(row)?, &format!("{MARK}{key}"));
    if let Some(Held::Scalar(mark)) = mark
        && let Some(filled) = mark.as_str().and_then(filled_by)
        && stood.iter().any(|(held, _)| *held != filled)
    {
        stood.retain(|(held, _)| *held != filled);
    }
    let spot = |stood: Stood| (place_of(then, path, (key, &stood.0)), stood);
    let mut placed: Vec<_> = stood.into_iter().map(spot).collect();
    placed.sort_by(|(one, _), (other, _)| match (one, other) {
        (Some((one, a)), Some((other, b))) => compare((one.as_deref(), a), (other.as_deref(), b)),
        _ => one.is_none().cmp(&other.is_none()),
    });
    placed.into_iter().next().map(|(_, stood)| stood)
}

fn filled_by(mark: &str) -> Option<Held> {
    let mark: AiMark = serde_json::from_str(mark).ok()?;
    match mark.state {
        MarkState::Filled(Choice::Option(option)) => Some(Held::Scalar(option.as_str().into())),
        MarkState::Filled(Choice::Checked(checked)) => Some(Held::Scalar(checked.into())),
        _ => None,
    }
}

fn place_of(
    then: &Moment,
    path: &[Step],
    (field, chosen): (&str, &Held),
) -> Option<(Option<String>, String)> {
    let Held::Scalar(chosen) = chosen else {
        return None;
    };
    let chosen = chosen.as_str()?.to_owned();
    match kind_of(then, path, field)? {
        FieldKind::Link => Some((None, chosen)),
        FieldKind::Select => {
            let mut entry = path[..2].to_vec();
            let below = [database::FIELDS, field, database::OPTIONS, &chosen];
            entry.extend(below.map(|key| Step::Key(key.to_owned())));
            let option = then.at(&entry)?;
            let sort = match then.held(&option, model::SORT) {
                Some(Held::Scalar(value)) => usable(value.as_str()).map(str::to_owned),
                _ => None,
            };
            Some((sort, chosen))
        }
        _ => None,
    }
}

pub(crate) fn kind_of(then: &Moment, path: &[Step], field: &str) -> Option<FieldKind> {
    let [Step::Key(blocks), Step::Key(table), ..] = path else {
        return None;
    };
    let entry = [blocks, table, database::FIELDS, field].map(|key| Step::Key(key.to_owned()));
    match then.held(&then.at(&entry)?, model::KIND)? {
        Held::Scalar(name) => database::kind(name.as_str()),
        Held::Object(..) => None,
    }
}
