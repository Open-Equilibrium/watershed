use std::collections::{HashMap, HashSet};

use automerge::legacy::{ObjectId, OpId, OpType};
use automerge::transaction::Transactable;
use automerge::{
    AutoCommit, Change, ChangeHash, ObjId, ObjType, Patch, PatchAction, ROOT, ReadDoc, ScalarValue,
    Value,
};

use crate::Error;
use crate::model::{self, WRITTEN};
use crate::numbering;
use crate::template::Names;

fn key(patch: &Patch) -> Option<&str> {
    match &patch.action {
        PatchAction::PutMap { key, .. } | PatchAction::DeleteMap { key } => Some(key),
        _ => None,
    }
}

pub(crate) fn is_mark_key(key: &str) -> bool {
    key == WRITTEN || numbering::is_number(key)
}

pub(crate) fn is_mark(patch: &Patch) -> bool {
    key(patch).is_some_and(is_mark_key)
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

pub(crate) fn made_by(change: &Change, object: &ObjId) -> bool {
    matches!(object, ObjId::Id(counter, actor, _)
        if actor == change.actor_id()
            && (change.start_op().get()..=change.max_op()).contains(counter))
}

fn typed_in(doc: &AutoCommit, change: &Change) -> HashSet<ObjId> {
    let mut left: HashMap<OpId, ObjId> = HashMap::new();
    for (at, operation) in (change.start_op().get()..).zip(&change.decode().operations) {
        let text = object(&operation.obj);
        let is_piece = matches!(operation.action, OpType::Put(_) | OpType::Make(_));
        if operation.insert && is_piece && doc.object_type(&text).ok() == Some(ObjType::Text) {
            left.insert(OpId(at, change.actor_id().clone()), text);
        } else if matches!(operation.action, OpType::Delete) {
            for gone in operation.pred.iter() {
                left.remove(gone);
            }
        }
    }
    let mut found: HashSet<ObjId> = left.values().cloned().collect();
    found.extend(
        left.into_keys()
            .map(|OpId(at, actor)| ObjId::Id(at, actor, 0)),
    );
    found
}

fn text_place(doc: &AutoCommit, text: &ObjId, at: &[ChangeHash]) -> Option<Patch> {
    let mut path: Vec<_> = doc.parents_at(text, at).ok()?.collect();
    path.reverse();
    Some(Patch {
        obj: text.clone(),
        path: path.into_iter().map(|up| (up.obj, up.prop)).collect(),
        action: PatchAction::DeleteSeq {
            index: 0,
            length: 0,
        },
    })
}

pub(crate) fn of_change(doc: &mut AutoCommit, change: &Change) -> Vec<Patch> {
    of_objects(doc, change, &HashSet::new())
}

pub(crate) fn places_of_change(doc: &mut AutoCommit, change: &Change) -> Vec<Patch> {
    let typed = typed_in(doc, change);
    of_objects(doc, change, &typed)
}

fn of_objects(doc: &mut AutoCommit, change: &Change, typed: &HashSet<ObjId>) -> Vec<Patch> {
    let (from, to) = (change.deps().to_vec(), vec![change.hash()]);
    let mut objects: Vec<ObjId> = change
        .decode()
        .operations
        .iter()
        .map(|operation| object(&operation.obj))
        .collect();
    objects.sort();
    objects.dedup();
    let mut patches = Vec::new();
    for object in &objects {
        if !typed.contains(object) {
            patches.extend(doc.diff_obj(object, &from, &to, false).unwrap_or_default());
        } else if doc.object_type(object).ok() == Some(ObjType::Text) {
            patches.extend(text_place(doc, object, &to));
        }
    }
    let reappears = patches
        .iter()
        .flat_map(shown_objects)
        .any(|object| !made_by(change, object));
    if reappears {
        return doc.diff(&from, &to);
    }
    patches
}

pub(crate) fn touched(patches: &[Patch]) -> Vec<(ObjId, String)> {
    patches
        .iter()
        .filter(|patch| !is_mark(patch))
        .filter_map(|patch| Some((patch.obj.clone(), key(patch)?.to_owned())))
        .collect()
}

fn tombstone(source: &AutoCommit, obj: &ObjId) -> bool {
    matches!(
        source.get(obj, model::DELETED),
        Ok(Some((Value::Scalar(value), _))) if value.as_ref() == &ScalarValue::Boolean(true)
    )
}

pub(crate) fn renamed(scalar: &ScalarValue, names: &Names) -> ScalarValue {
    match scalar {
        ScalarValue::Str(text) => ScalarValue::Str(names.within(text).into()),
        kept => kept.clone(),
    }
}

pub(crate) fn copy(
    source: &AutoCommit,
    from: &ObjId,
    target: &mut AutoCommit,
    to: &ObjId,
    names: &Names,
) -> Result<(), Error> {
    match source.object_type(from)? {
        ObjType::Map | ObjType::Table => {
            for item in source.map_range(from, ..) {
                let key = item.key.to_string();
                let child = item.id();
                match item.value.into_value() {
                    Value::Object(_) if tombstone(source, &child) => {}
                    Value::Object(kind) => {
                        let made = match model::child(target, to, &key) {
                            Some(made) => made,
                            None => target.put_object(to, key.as_str(), kind)?,
                        };
                        copy(source, &child, target, &made, names)?;
                    }
                    Value::Scalar(scalar) => {
                        let value = renamed(&scalar, names);
                        if let Some(value) = numbering::copied(source, from, &key, value) {
                            target.put(to, key.as_str(), value)?;
                        }
                    }
                }
            }
        }
        ObjType::List => {
            for (at, item) in source.list_range(from, ..).enumerate() {
                let child = item.id();
                match item.value.into_value() {
                    Value::Object(kind) => {
                        let made = target.insert_object(to, at, kind)?;
                        copy(source, &child, target, &made, names)?;
                    }
                    Value::Scalar(scalar) => target.insert(to, at, renamed(&scalar, names))?,
                }
            }
        }
        ObjType::Text => crate::section::copy_between(source, from, target, to, names)?,
    }
    Ok(())
}

pub(crate) fn rebuild(source: &AutoCommit, target: &mut AutoCommit) -> Result<(), Error> {
    copy(source, &ROOT, target, &ROOT, &Names::default())
}
