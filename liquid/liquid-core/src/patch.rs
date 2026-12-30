use std::collections::{HashMap, HashSet};

use automerge::legacy::{Key, ObjectId, OpId, OpType};
use automerge::transaction::Transactable;
use automerge::{
    AutoCommit, Change, ChangeHash, ObjId, ObjType, Patch, PatchAction, Prop, ROOT, ReadDoc,
    ScalarValue, Span, Value, ValueRef, hydrate,
};

use crate::Error;
use crate::model::{self, DELETED, WRITTEN};
use crate::numbering;
use crate::section::{lay, letters};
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

pub(crate) const LOOKED_UP: usize = 64;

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

pub(crate) fn may_touch(
    doc: &AutoCommit,
    change: &Change,
    keys: &HashSet<(ObjId, String)>,
    holders: &HashSet<ObjId>,
) -> bool {
    let mut above = Holders::default();
    let mut known = HashSet::new();
    change.decode().operations.iter().any(|operation| {
        let object = object(&operation.obj);
        let key = match &operation.key {
            Key::Map(key) => Some(key.to_string()),
            Key::Seq(_) => None,
        };
        let uncovers = key.is_some() && matches!(operation.action, OpType::Delete);
        uncovers
            || !holders.is_empty() && known.insert(object.clone()) && {
                let mut path = above.path(doc, &object).into_iter();
                path.any(|(holder, _)| holders.contains(&holder))
            }
            || key.is_some_and(|key| keys.contains(&(object, key)))
    })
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

struct Rich {
    path: Vec<Prop>,
    spans: Vec<Span>,
}

#[derive(Default)]
struct Drafted {
    path: Vec<Prop>,
    rich: Vec<Rich>,
}

impl Drafted {
    fn value(
        &mut self,
        source: &AutoCommit,
        from: &ObjId,
        names: &Names,
    ) -> Result<hydrate::Value, Error> {
        Ok(match source.object_type(from)? {
            ObjType::Map | ObjType::Table => {
                hydrate::Value::Map(self.fields(source, from, names)?.into())
            }
            ObjType::List => {
                let mut items = Vec::new();
                for (at, item) in source.list_range(from, ..).enumerate() {
                    let child = item.id();
                    items.push(match item.value.into_value() {
                        Value::Object(_) => self.child(source, &child, Prop::Seq(at), names)?,
                        Value::Scalar(scalar) => renamed(&scalar, names).into(),
                    });
                }
                hydrate::Value::List(items.into())
            }
            ObjType::Text => {
                let spans: Vec<Span> = source.spans(from)?.collect();
                let text = hydrate::Text::new(source.text_encoding(), letters(&spans));
                self.rich.push(Rich {
                    path: self.path.clone(),
                    spans,
                });
                hydrate::Value::Text(text)
            }
        })
    }

    fn child(
        &mut self,
        source: &AutoCommit,
        from: &ObjId,
        at: Prop,
        names: &Names,
    ) -> Result<hydrate::Value, Error> {
        self.path.push(at);
        let value = self.value(source, from, names);
        self.path.pop();
        value
    }

    fn fields(
        &mut self,
        source: &AutoCommit,
        from: &ObjId,
        names: &Names,
    ) -> Result<HashMap<String, hydrate::Value>, Error> {
        let mut fields = HashMap::new();
        for item in source.map_range(from, ..) {
            let key = item.key.to_string();
            let child = item.id();
            match item.value.into_value() {
                Value::Object(_) if tombstone(source, &child) => {}
                Value::Object(_) => {
                    let value = self.child(source, &child, Prop::Map(key.clone()), names)?;
                    fields.insert(key, value);
                }
                Value::Scalar(scalar) => {
                    let value = renamed(&scalar, names);
                    if let Some(value) = numbering::copied(source, from, &key, value) {
                        fields.insert(crate::tab::copied(key, names), value.into());
                    }
                }
            }
        }
        Ok(fields)
    }

    fn write(
        self,
        target: &mut AutoCommit,
        (to, at, insert): (&ObjId, Prop, bool),
        value: &hydrate::Value,
        names: &Names,
    ) -> Result<ObjId, Error> {
        let made = target.batch_create_object(to, at, value, insert)?;
        for Rich { path, spans } in self.rich {
            let mut text = made.clone();
            for step in path {
                (_, text) = target.get(&text, step)?.ok_or(Error::NotFound)?;
            }
            lay(target, &text, spans, names)?;
        }
        Ok(made)
    }
}

pub(crate) fn create(
    source: &AutoCommit,
    (from, keys): (&ObjId, Option<&[&str]>),
    target: &mut AutoCommit,
    (map, id): (&str, &str),
    fields: &[(&str, &str)],
    names: &Names,
) -> Result<ObjId, Error> {
    let mut drafted = Drafted::default();
    let mut held = match keys {
        None => drafted.fields(source, from, names)?,
        Some(keys) => {
            let mut held = HashMap::new();
            for key in keys {
                let value = match source.get(from, *key)? {
                    Some((Value::Object(_), child)) => {
                        drafted.child(source, &child, (*key).into(), names)?
                    }
                    Some((Value::Scalar(scalar), _)) => renamed(&scalar, names).into(),
                    None => continue,
                };
                held.insert((*key).to_owned(), value);
            }
            held
        }
    };
    held.insert(DELETED.to_owned(), ScalarValue::Boolean(false).into());
    let fields = fields.iter();
    held.extend(fields.map(|(key, value)| ((*key).to_owned(), ScalarValue::from(*value).into())));
    let map = model::top(target, map)?;
    let value = hydrate::Value::Map(held.into());
    drafted.write(target, (&map, id.into(), false), &value, names)
}

pub(crate) fn copy(
    source: &AutoCommit,
    from: &ObjId,
    target: &mut AutoCommit,
    to: &ObjId,
    names: &Names,
) -> Result<(), Error> {
    let made = |target: &mut AutoCommit, child: &ObjId, at: (&ObjId, Prop, bool)| {
        let mut drafted = Drafted::default();
        let value = drafted.value(source, child, names)?;
        drafted.write(target, at, &value, names)
    };
    match source.object_type(from)? {
        ObjType::Map | ObjType::Table => {
            for item in source.map_range(from, ..) {
                let key = item.key.to_string();
                let child = item.id();
                match item.value.into_value() {
                    Value::Object(_) if tombstone(source, &child) => {}
                    Value::Object(_) => match model::child(target, to, &key) {
                        Some(held) => copy(source, &child, target, &held, names)?,
                        None => {
                            made(target, &child, (to, key.into(), false))?;
                        }
                    },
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
                    Value::Object(_) => {
                        made(target, &child, (to, at.into(), true))?;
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
