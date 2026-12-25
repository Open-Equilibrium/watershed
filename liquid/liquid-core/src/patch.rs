use std::collections::{HashMap, HashSet};

use automerge::legacy::{ObjectId, OpId, OpType};
use automerge::transaction::Transactable;
use automerge::{
    AutoCommit, Change, ChangeHash, ObjId, ObjType, Patch, PatchAction, Prop, ROOT, ReadDoc,
    ScalarValue, Value, ValueRef,
};

use crate::Error;
use crate::model::{self, DELETED, WRITTEN};
use crate::numbering;
use crate::template::Names;

pub(crate) fn key(patch: &Patch) -> Option<&str> {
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

const LOOKED_UP: usize = 64;

#[derive(Default)]
pub(crate) struct Holders {
    known: HashMap<ObjId, Option<(ObjId, Prop)>>,
    looked_up: usize,
}

impl Holders {
    pub(crate) fn path(&mut self, doc: &AutoCommit, object: &ObjId) -> Vec<(ObjId, Prop)> {
        let mut path = Vec::new();
        let mut at = object.clone();
        while let Some((holder, prop)) = self.holder(doc, &at) {
            at.clone_from(&holder);
            path.push((holder, prop));
        }
        path.reverse();
        path
    }

    fn holder(&mut self, doc: &AutoCommit, object: &ObjId) -> Option<(ObjId, Prop)> {
        if let Some(known) = self.known.get(object) {
            return known.clone();
        }
        self.looked_up += 1;
        if self.looked_up == LOOKED_UP {
            self.walk(doc);
            return self.holder(doc, object);
        }
        let mut parents = doc.parents(object).into_iter().flatten();
        let found = parents.next().map(|parent| (parent.obj, parent.prop));
        self.known.insert(object.clone(), found.clone());
        found
    }

    fn walk(&mut self, doc: &AutoCommit) {
        let mut open = vec![ROOT];
        while let Some(map) = open.pop() {
            for item in doc.map_range(&map, ..) {
                let ValueRef::Object(kind) = item.value else {
                    continue;
                };
                if kind == ObjType::Map {
                    open.push(item.id());
                }
                let place = (map.clone(), Prop::Map(item.key.to_string()));
                self.known.insert(item.id(), Some(place));
            }
        }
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
    if objects.len() > LOOKED_UP {
        return doc.diff(&from, &to);
    }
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

pub(crate) fn remove(doc: &mut AutoCommit, obj: &ObjId, key: &str) -> Result<(), Error> {
    if let Some(entry) = model::child(doc, obj, key)
        && doc.object_type(&entry)? == ObjType::Map
        && let Some((deleted, _)) = doc.get(&entry, DELETED)?
    {
        if model::is_lost(doc, &entry) {
            doc.delete(&entry, model::LOST)?;
        } else if deleted.as_bool() == Some(true) {
            return Ok(());
        }
        return model::mark_undone(doc, &entry);
    }
    if doc.get(obj, key)?.is_some() {
        doc.delete(obj, key)?;
    }
    Ok(())
}

fn tombstone(source: &AutoCommit, obj: &ObjId) -> bool {
    matches!(
        source.get(obj, DELETED),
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
                            target.put(to, crate::tab::copied(key, names), value)?;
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

pub(crate) fn rename(
    doc: &mut AutoCommit,
    obj: &ObjId,
    keys: Option<&[&str]>,
    names: &Names,
) -> Result<bool, Error> {
    let mut changed = false;
    match doc.object_type(obj)? {
        ObjType::Map | ObjType::Table => {
            let held = doc.map_range(obj, ..);
            let held = held.filter(|item| keys.is_none_or(|keys| keys.contains(&&*item.key)));
            let held: Vec<_> = held
                .map(|item| {
                    (
                        item.key.to_string(),
                        item.id(),
                        item.value.into_value().into_owned(),
                    )
                })
                .collect();
            for (key, child, value) in held {
                match value {
                    Value::Object(_) if tombstone(doc, &child) => {}
                    Value::Object(_) => changed |= rename(doc, &child, None, names)?,
                    Value::Scalar(scalar) => {
                        let value = renamed(&scalar, names);
                        let now = crate::tab::copied(key.clone(), names);
                        if now == key && value == *scalar.as_ref() {
                            continue;
                        }
                        if now != key {
                            doc.delete(obj, key)?;
                        }
                        doc.put(obj, now, value)?;
                        changed = true;
                    }
                }
            }
        }
        ObjType::List => {
            let held = doc.list_range(obj, ..);
            let held: Vec<_> = held
                .map(|item| (item.id(), item.value.into_value().into_owned()))
                .collect();
            for (at, (child, value)) in held.into_iter().enumerate() {
                match value {
                    Value::Object(_) => changed |= rename(doc, &child, None, names)?,
                    Value::Scalar(scalar) => {
                        let value = renamed(&scalar, names);
                        if value != *scalar.as_ref() {
                            doc.put(obj, at, value)?;
                            changed = true;
                        }
                    }
                }
            }
        }
        ObjType::Text => changed = crate::section::rename(doc, obj, names)?,
    }
    Ok(changed)
}

pub(crate) fn rebuild(source: &AutoCommit, target: &mut AutoCommit) -> Result<(), Error> {
    copy(source, &ROOT, target, &ROOT, &Names::default())
}
