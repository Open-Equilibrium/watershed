use std::collections::{HashMap, HashSet};

use automerge::{
    AutoCommit, ChangeHash, ObjId, ObjType, Patch, PatchAction, Prop, ROOT, ReadDoc, Value,
};

use crate::model::{self, DELETED};
use crate::patch::{self, Ids};
use crate::source::SOURCES;
use crate::{Action, Document, Error, connection, link_index, section_value};

pub(crate) struct Step {
    pub(crate) own: Vec<ChangeHash>,
    pub(crate) before: Vec<ChangeHash>,
    pub(crate) after: Vec<ChangeHash>,
}

pub(crate) type Gone = HashSet<(&'static str, String)>;

pub(crate) fn step(
    doc: &mut AutoCommit,
    actions: &[Action],
    document: &Document,
) -> Result<Option<Step>, Error> {
    let changes = actions.iter().flat_map(|action| &action.changes);
    let own: Vec<ChangeHash> = changes
        .filter(|(held, _)| held == document)
        .map(|(_, hash)| *hash)
        .collect();
    let mut before = Vec::new();
    for hash in &own {
        let change = doc.get_change_by_hash(hash).ok_or(Error::Purged)?;
        before.extend(change.deps().iter().copied());
    }
    let mut after = own.clone();
    after.retain(|hash| !before.contains(hash));
    before.retain(|hash| !own.contains(hash));
    Ok((!before.is_empty()).then_some(Step { own, before, after }))
}

fn key_of(patch: &Patch) -> Option<&str> {
    match &patch.action {
        PatchAction::PutMap { key, .. } | PatchAction::DeleteMap { key } => Some(key),
        _ => None,
    }
}

fn top_of(patch: &Patch) -> Option<&str> {
    match patch.path.first() {
        Some((_, Prop::Map(map))) => Some(map),
        Some((_, Prop::Seq(_))) => None,
        None => key_of(patch),
    }
}

fn entry_of(patch: &Patch) -> Option<(&str, &str)> {
    let key = key_of(patch);
    let mut path = patch.path.iter().filter_map(|(_, prop)| match prop {
        Prop::Map(key) => Some(key.as_str()),
        Prop::Seq(_) => None,
    });
    let map = path.next()?;
    Some((map, path.next().or(key)?))
}

fn concerns(patch: &Patch, gone: &Gone) -> bool {
    entry_of(patch).is_some_and(|(map, id)| gone.iter().any(|(on, held)| *on == map && held == id))
}

fn source_returns(patch: &Patch) -> bool {
    matches!(patch.path.first(), Some((_, Prop::Map(map))) if map == SOURCES)
        && matches!(
            &patch.action,
            PatchAction::PutMap { key, .. } | PatchAction::DeleteMap { key } if key == DELETED
        )
}

fn derived(document: &Document, patch: &Patch) -> bool {
    patch::is_mark(patch)
        || connection::is_connection(document, patch)
        || (*document == Document::Workspace
            && top_of(patch)
                .is_some_and(|map| [section_value::REGISTRY, link_index::LINKERS].contains(&map)))
}

pub(crate) fn visibly_changed(
    doc: &mut AutoCommit,
    document: &Document,
    since: &[ChangeHash],
) -> bool {
    let now = doc.get_heads();
    let patches = doc.diff(since, &now);
    patches.iter().any(|patch| !derived(document, patch))
}

fn alike(doc: &AutoCommit, obj: &ObjId, at: &[ChangeHash], now: &ObjId) -> bool {
    if let (Ok(ObjType::Text), Ok(ObjType::Text)) = (doc.object_type(obj), doc.object_type(now)) {
        return matches!((doc.text_at(obj, at), doc.text(now)), (Ok(then), Ok(now)) if then == now);
    }
    matches!(
        (doc.hydrate(obj, Some(at.into())), doc.hydrate(now, None)),
        (Ok(then), Ok(now)) if then == now
    )
}

fn unchanged(doc: &AutoCommit, obj: &ObjId, key: &str, at: &[ChangeHash]) -> bool {
    let then = doc.get_at(obj, key, at).ok().flatten();
    match (then, doc.get(obj, key).ok().flatten()) {
        (None, None) => true,
        (Some((Value::Object(_), then)), Some((Value::Object(_), now))) => {
            then == now || alike(doc, &then, at, &now)
        }
        (Some((then, _)), Some((now, _))) => then == now,
        _ => false,
    }
}

fn entries(
    doc: &AutoCommit,
    obj: &ObjId,
    key: &str,
    at: &[ChangeHash],
    gone: &Gone,
) -> Option<Vec<String>> {
    let (Value::Object(ObjType::Map), map) = doc.get_at(obj, key, at).ok()?? else {
        return None;
    };
    let whole = *obj == ROOT && doc.get_at(&map, DELETED, at).ok()?.is_none();
    let known = |id: &String| gone.iter().any(|(on, held)| *on == key && held == id);
    whole.then(|| doc.keys_at(&map, at).filter(|id| !known(id)).collect())
}

fn entries_unchanged(doc: &AutoCommit, key: &str, entries: &[String], at: &[ChangeHash]) -> bool {
    let Ok(Some((_, then))) = doc.get_at(ROOT, key, at) else {
        return false;
    };
    doc.get(ROOT, key).is_ok_and(|now| {
        now.is_some_and(|(_, now)| {
            now == then && entries.iter().all(|entry| unchanged(doc, &then, entry, at))
        })
    })
}

fn outside_made(doc: &AutoCommit, patches: Vec<Patch>) -> Vec<Patch> {
    let mut made: HashSet<ObjId> = HashSet::new();
    let keep = |patch: &Patch| {
        let within = made.contains(&patch.obj);
        let mut add = |value: &Value<'static>, id: &ObjId| {
            let whole = within || matches!(doc.get(id, DELETED), Ok(Some(_)));
            if whole && matches!(value, Value::Object(_)) {
                made.insert(id.clone());
            }
        };
        match &patch.action {
            PatchAction::PutMap { value, .. } | PatchAction::PutSeq { value, .. } => {
                add(&value.0, &value.1);
            }
            PatchAction::Insert { values, .. } => {
                values.iter().for_each(|(value, id, _)| add(value, id));
            }
            _ => {}
        }
        !within
    };
    let mut patches = patches;
    patches.retain(keep);
    patches
}

pub(crate) fn changed_later(
    doc: &mut AutoCommit,
    document: &Document,
    step: &Step,
    gone: &Gone,
) -> bool {
    let patches: Vec<Patch> = doc
        .diff(&step.before, &step.after)
        .into_iter()
        .filter(|patch| !derived(document, patch) && !concerns(patch, gone))
        .collect();
    let patches = outside_made(doc, patches);
    let mut seen = HashSet::new();
    patch::touched(&patches).into_iter().any(|(obj, key)| {
        if !seen.insert((obj.clone(), key.clone())) {
            return false;
        }
        let same = match entries(doc, &obj, &key, &step.after, gone) {
            Some(entries) => entries_unchanged(doc, &key, &entries, &step.after),
            None => [&step.after, &step.before]
                .into_iter()
                .any(|at| unchanged(doc, &obj, &key, at)),
        };
        !same
    })
}

#[derive(Clone)]
enum Spot {
    Here,
    Apart,
    Moved(ObjId),
}

impl Spot {
    fn apart(self) -> Self {
        match self {
            Self::Here => Self::Apart,
            found => found,
        }
    }
}

fn spot(doc: &AutoCommit, obj: &ObjId, at: &[ChangeHash]) -> Result<Spot, Error> {
    let mut moved: Option<ObjId> = None;
    let mut path = doc.parents_at(obj, at)?.path();
    path.push((obj.clone(), Prop::Seq(0)));
    for step in path.windows(2) {
        let [(parent, prop), (child, _)] = step else {
            continue;
        };
        if moved.is_none() && matches!(prop, Prop::Seq(_)) && !alike(doc, parent, at, parent) {
            continue;
        }
        let from = moved.as_ref().unwrap_or(parent);
        let Some((Value::Object(_), now)) = doc.get(from, prop.clone())? else {
            return Err(Error::Conflict);
        };
        if moved.is_some() {
            moved = Some(now);
        } else if now != *child {
            if !alike(doc, child, at, &now) {
                return Err(Error::Conflict);
            }
            moved = Some(now);
        }
    }
    Ok(moved.map_or(Spot::Here, Spot::Moved))
}

fn sequence(doc: &AutoCommit, obj: &ObjId) -> Result<bool, Error> {
    Ok(*obj != ROOT && matches!(doc.object_type(obj)?, ObjType::Text | ObjType::List))
}

pub(crate) fn take_back(
    doc: &mut AutoCommit,
    document: &Document,
    step: &Step,
    gone: &Gone,
) -> Result<Option<AutoCommit>, Error> {
    let mut fork = doc.fork_at(&step.after)?;
    let between = fork.get_changes(&step.before);
    let between: HashSet<ChangeHash> = between.iter().map(|change| change.hash()).collect();
    if between != step.own.iter().copied().collect() {
        return Err(Error::Conflict);
    }
    let mut patches = patch::between(doc, &step.after, &step.before)?;
    patches.retain(|patch| {
        !patch::is_mark(patch) && (source_returns(patch) || !concerns(patch, gone))
    });
    if patches.iter().all(|patch| derived(document, patch)) {
        return Ok(None);
    }
    patches.retain(|patch| !connection::links(document, patch));
    let (mut ids, mut forked) = (Ids::default(), Ids::default());
    let mut spots: HashMap<ObjId, Spot> = HashMap::new();
    for patch in patches {
        let obj = &patch.obj;
        if let PatchAction::DeleteMap { key } = &patch.action
            && let Some(entries) = entries(doc, obj, key, &step.after, gone)
            && let Some(map) = model::child(doc, obj, key)
        {
            for entry in entries {
                patch::remove(doc, &map, &entry)?;
            }
            continue;
        }
        if forked.holds(obj) {
            patch::apply(&mut fork, &mut forked, vec![patch])?;
            continue;
        }
        if !ids.holds(obj) {
            let found = match spots.get(obj) {
                Some(found) => found.clone(),
                None if sequence(doc, obj)? && !alike(doc, obj, &step.after, obj) => {
                    spot(doc, obj, &step.after)?.apart()
                }
                None => spot(doc, obj, &step.after)?,
            };
            spots.insert(obj.clone(), found.clone());
            match found {
                Spot::Here => {}
                Spot::Apart => {
                    patch::apply(&mut fork, &mut forked, vec![patch])?;
                    continue;
                }
                Spot::Moved(now) => ids.point(obj, now),
            }
        }
        patch::apply(doc, &mut ids, vec![patch])?;
    }
    Ok(Some(fork))
}
