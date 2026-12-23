use std::collections::{HashMap, HashSet};

use automerge::legacy::{ObjectId, OpId};
use automerge::marks::Mark;
use automerge::transaction::Transactable;
use automerge::{
    AutoCommit, Change, ChangeHash, ObjId, ObjType, Patch, PatchAction, Prop, ROOT, ReadDoc,
    ScalarValue, Value, ValueRef,
};

use crate::Error;
use crate::model::WRITTEN;

#[derive(Default)]
pub(crate) struct Ids(HashMap<ObjId, ObjId>);

impl Ids {
    fn of(&self, obj: &ObjId) -> ObjId {
        self.0.get(obj).cloned().unwrap_or_else(|| obj.clone())
    }
}

fn put_value(
    doc: &mut AutoCommit,
    ids: &mut Ids,
    obj: &ObjId,
    prop: Prop,
    value: &Value<'static>,
    source: &ObjId,
) -> Result<(), Error> {
    match value {
        Value::Object(kind) => {
            let made = match prop {
                Prop::Map(key) => doc.put_object(obj, key, *kind)?,
                Prop::Seq(index) => doc.put_object(obj, index, *kind)?,
            };
            ids.0.insert(source.clone(), made);
        }
        Value::Scalar(scalar) => match prop {
            Prop::Map(key) => doc.put(obj, key, scalar.as_ref().clone())?,
            Prop::Seq(index) => doc.put(obj, index, scalar.as_ref().clone())?,
        },
    }
    Ok(())
}

pub(crate) fn apply(doc: &mut AutoCommit, ids: &mut Ids, patches: Vec<Patch>) -> Result<(), Error> {
    for patch in patches {
        let obj = ids.of(&patch.obj);
        match patch.action {
            PatchAction::PutMap { key, value, .. } => {
                put_value(doc, ids, &obj, Prop::Map(key), &value.0, &value.1)?;
            }
            PatchAction::PutSeq { index, value, .. } => {
                put_value(doc, ids, &obj, Prop::Seq(index), &value.0, &value.1)?;
            }
            PatchAction::Insert { index, values } => {
                for (at, (value, source, _)) in values.iter().enumerate() {
                    match value {
                        Value::Object(kind) => {
                            let made = doc.insert_object(&obj, index + at, *kind)?;
                            ids.0.insert(source.clone(), made);
                        }
                        Value::Scalar(scalar) => {
                            doc.insert(&obj, index + at, scalar.as_ref().clone())?;
                        }
                    }
                }
            }
            PatchAction::SpliceText {
                index,
                value,
                marks,
            } => {
                let text = value.make_string();
                doc.splice_text(&obj, index, 0, &text)?;
                let end = index + text.encode_utf16().count();
                if end > index && doc.object_type(&obj)? == ObjType::Text {
                    let found = crate::section::found(marks.as_ref());
                    crate::section::exact(doc, &obj, (index, end), &found)?;
                    crate::section::keep_legacy_values(doc, &obj, (index, end), marks.as_ref())?;
                }
            }
            PatchAction::DeleteMap { key } => doc.delete(&obj, key)?,
            PatchAction::DeleteSeq { index, length } => {
                if doc.object_type(&obj)? == ObjType::Text {
                    doc.splice_text(&obj, index, length as isize, "")?;
                } else {
                    for _ in 0..length {
                        doc.delete(&obj, index)?;
                    }
                }
            }
            PatchAction::Increment { prop, value } => doc.increment(&obj, prop, value)?,
            PatchAction::Mark { marks } => {
                for mark in marks {
                    let name = mark.name().to_owned();
                    let expand = crate::section::expand(&name);
                    match mark.value() {
                        ScalarValue::Null => {
                            doc.unmark(&obj, &name, mark.start, mark.end, expand)?;
                        }
                        value => {
                            let made = Mark::new(name, value.clone(), mark.start, mark.end);
                            doc.mark(&obj, made, expand)?;
                        }
                    }
                }
            }
            PatchAction::Conflict { .. } => {}
        }
    }
    Ok(())
}

pub(crate) fn is_mark(patch: &Patch) -> bool {
    matches!(
        &patch.action,
        PatchAction::PutMap { key, .. } | PatchAction::DeleteMap { key } if key == WRITTEN
    )
}

fn shown_objects(patch: &Patch) -> Vec<&ObjId> {
    match &patch.action {
        PatchAction::PutMap { value, .. } | PatchAction::PutSeq { value, .. } => value
            .0
            .is_object()
            .then_some(&value.1)
            .into_iter()
            .collect(),
        PatchAction::Insert { values, .. } => values
            .iter()
            .filter(|(value, _, _)| value.is_object())
            .map(|(_, id, _)| id)
            .collect(),
        _ => Vec::new(),
    }
}

pub(crate) fn object(id: &ObjectId) -> ObjId {
    match id {
        ObjectId::Root => ROOT,
        ObjectId::Id(OpId(counter, actor)) => ObjId::Id(*counter, actor.clone(), 0),
    }
}

pub(crate) fn of_change(doc: &mut AutoCommit, change: &Change, back: bool) -> Vec<Patch> {
    let made = |object: &ObjId| {
        matches!(object, ObjId::Id(counter, actor, _)
            if actor == change.actor_id()
                && (change.start_op().get()..=change.max_op()).contains(counter))
    };
    let (this, deps) = (vec![change.hash()], change.deps().to_vec());
    let (from, to) = if back { (this, deps) } else { (deps, this) };
    let mut objects: Vec<ObjId> = change
        .decode()
        .operations
        .iter()
        .map(|operation| object(&operation.obj))
        .filter(|object| !back || !made(object))
        .collect();
    objects.sort();
    objects.dedup();
    let mut patches = Vec::new();
    for object in &objects {
        patches.extend(doc.diff_obj(object, &from, &to, false).unwrap_or_default());
    }
    let reappears = patches
        .iter()
        .flat_map(shown_objects)
        .any(|object| !made(object));
    if reappears {
        return doc.diff(&from, &to);
    }
    patches
}

const MOST_COMPARED: usize = 1_000;

pub(crate) type Objects = HashMap<ObjId, Vec<(ObjId, Prop)>>;

pub(crate) fn objects<'a>(patches: impl Iterator<Item = &'a Patch>) -> Objects {
    patches
        .map(|patch| (patch.obj.clone(), patch.path.clone()))
        .collect()
}

pub(crate) fn existing<'a>(patches: impl Iterator<Item = &'a Patch> + Clone) -> Objects {
    let mut objects = objects(patches.clone());
    for made in patches.flat_map(shown_objects) {
        objects.remove(made);
    }
    objects
}

fn all_shown(doc: &AutoCommit, objects: &Objects, at: &[ChangeHash]) -> bool {
    let mut lists: HashMap<&ObjId, HashSet<ObjId>> = HashMap::new();
    let shown = |object: &ObjId| {
        doc.parents_at(object, at)
            .is_ok_and(|mut parents| parents.all(|parent| parent.visible))
    };
    objects
        .iter()
        .all(|(object, path)| match path.split_last() {
            Some((_, above)) if above.iter().any(|(_, prop)| matches!(prop, Prop::Seq(_))) => false,
            Some(((list, Prop::Seq(_)), _)) => lists
                .entry(list)
                .or_insert_with(|| {
                    let items = shown(list).then(|| doc.list_range_at(list, .., at));
                    let items = items.into_iter().flatten();
                    items
                        .filter(|item| matches!(item.value, ValueRef::Object(_)))
                        .map(|item| item.id())
                        .collect()
                })
                .contains(object),
            _ => shown(object),
        })
}

pub(crate) fn between(
    doc: &mut AutoCommit,
    objects: &Objects,
    from: &[ChangeHash],
    to: &[ChangeHash],
) -> Option<Vec<Patch>> {
    if from == to {
        return Some(Vec::new());
    }
    if objects.len() > MOST_COMPARED
        || !all_shown(doc, objects, from)
        || !all_shown(doc, objects, to)
    {
        return None;
    }
    let mut patches = Vec::new();
    for object in objects.keys() {
        patches.extend(doc.diff_obj(object, from, to, false).ok()?);
    }
    Some(patches)
}

pub(crate) fn touched(patches: &[Patch]) -> Vec<(ObjId, String)> {
    patches
        .iter()
        .filter(|patch| !is_mark(patch))
        .filter_map(|patch| match &patch.action {
            PatchAction::PutMap { key, .. } | PatchAction::DeleteMap { key } => {
                Some((patch.obj.clone(), key.clone()))
            }
            _ => None,
        })
        .collect()
}

fn same(obj: &ObjId, then: &AutoCommit, now: &AutoCommit) -> Result<bool, Error> {
    let items = |doc: &AutoCommit| -> Vec<(ObjId, Value<'static>)> {
        doc.list_range(obj, ..)
            .map(|item| (item.id(), item.value.into_value().into_owned()))
            .collect()
    };
    Ok(match then.object_type(obj) {
        Ok(ObjType::Text) => then.spans(obj)?.eq(now.spans(obj)?),
        Ok(ObjType::List) => items(then) == items(now),
        Ok(ObjType::Map | ObjType::Table) | Err(_) => true,
    })
}

pub(crate) fn still_fit(
    replay: &[Vec<Patch>],
    then: &AutoCommit,
    now: &AutoCommit,
) -> Result<bool, Error> {
    let objects: HashSet<&ObjId> = replay.iter().flatten().map(|patch| &patch.obj).collect();
    for obj in objects {
        if !same(obj, then, now)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn tombstone(source: &AutoCommit, obj: &ObjId) -> bool {
    matches!(
        source.get(obj, crate::model::DELETED),
        Ok(Some((Value::Scalar(value), _))) if value.as_ref() == &ScalarValue::Boolean(true)
    )
}

pub(crate) fn copy(
    source: &AutoCommit,
    from: &ObjId,
    target: &mut AutoCommit,
    to: &ObjId,
) -> Result<(), Error> {
    match source.object_type(from)? {
        ObjType::Map | ObjType::Table => {
            for item in source.map_range(from, ..) {
                let key = item.key.to_string();
                let child = item.id();
                match item.value.into_value() {
                    Value::Object(_) if tombstone(source, &child) => {}
                    Value::Object(kind) => {
                        let made = target.put_object(to, key.as_str(), kind)?;
                        copy(source, &child, target, &made)?;
                    }
                    Value::Scalar(scalar) => target.put(to, key.as_str(), scalar.into_owned())?,
                }
            }
        }
        ObjType::List => {
            for (at, item) in source.list_range(from, ..).enumerate() {
                let child = item.id();
                match item.value.into_value() {
                    Value::Object(kind) => {
                        let made = target.insert_object(to, at, kind)?;
                        copy(source, &child, target, &made)?;
                    }
                    Value::Scalar(scalar) => target.insert(to, at, scalar.into_owned())?,
                }
            }
        }
        ObjType::Text => crate::section::copy_between(source, from, target, to)?,
    }
    Ok(())
}

pub(crate) fn rebuild(source: &AutoCommit, target: &mut AutoCommit) -> Result<(), Error> {
    copy(source, &ROOT, target, &ROOT)
}
