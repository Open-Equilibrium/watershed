use std::collections::{HashMap, HashSet};

use automerge::legacy::{ObjectId, OpId};
use automerge::transaction::Transactable;
use automerge::{
    AutoCommit, Change, ChangeHash, ObjId, ObjType, Patch, PatchAction, Prop, ROOT, ReadDoc,
    ScalarValue, Value, ValueRef,
};

use crate::Error;
use crate::model::{self, WRITTEN};
use crate::numbering;
use crate::template::Names;

const WALKED: usize = 200;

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

pub(crate) struct Above<T> {
    known: HashMap<ObjId, Vec<T>>,
    step: fn(&ObjId, Prop, &ObjId) -> T,
}

impl<T: Clone> Above<T> {
    pub(crate) fn new(
        doc: &AutoCommit,
        changes: &[Change],
        step: fn(&ObjId, Prop, &ObjId) -> T,
    ) -> Self {
        let mut above = Self {
            known: HashMap::new(),
            step,
        };
        let operations = changes.iter().flat_map(|change| change.decode().operations);
        let containers: HashSet<ObjectId> = operations.map(|operation| operation.obj).collect();
        if containers.len() > WALKED {
            above.walk(doc, &ROOT, &mut Vec::new());
        }
        above
    }

    fn walk(&mut self, doc: &AutoCommit, map: &ObjId, path: &mut Vec<T>) {
        self.known.insert(map.clone(), path.clone());
        for item in doc.map_range(map, ..) {
            if matches!(item.value, ValueRef::Object(ObjType::Map)) {
                let child = item.id();
                path.push((self.step)(map, Prop::Map(item.key.to_string()), &child));
                self.walk(doc, &child, path);
                path.pop();
            }
        }
    }

    pub(crate) fn path(&mut self, doc: &AutoCommit, object: &ObjId, deps: &[ChangeHash]) -> Vec<T> {
        let mut climbed = Vec::new();
        let mut child = object.clone();
        let mut parents = doc.parents_at(object, deps).into_iter().flatten();
        let mut path = loop {
            if let Some(path) = self.known.get(&child) {
                break path.clone();
            }
            let Some(parent) = parents.next() else {
                break Vec::new();
            };
            let step = (self.step)(&parent.obj, parent.prop, &child);
            climbed.push((child, step));
            child = parent.obj;
        };
        for (object, step) in climbed.into_iter().rev() {
            path.push(step);
            self.known.insert(object, path.clone());
        }
        path
    }
}

pub(crate) fn of_change(doc: &mut AutoCommit, change: &Change) -> Vec<Patch> {
    let made = |object: &ObjId| {
        matches!(object, ObjId::Id(counter, actor, _)
            if actor == change.actor_id()
                && (change.start_op().get()..=change.max_op()).contains(counter))
    };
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

pub(crate) fn rebuild(source: &AutoCommit, target: &mut AutoCommit) -> Result<(), Error> {
    copy(source, &ROOT, target, &ROOT, &Names::default())
}
