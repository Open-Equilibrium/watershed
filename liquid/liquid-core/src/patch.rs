use std::collections::HashMap;

use automerge::marks::Mark;
use automerge::transaction::Transactable;
use automerge::{
    AutoCommit, ChangeHash, ObjId, ObjType, Patch, PatchAction, Prop, ROOT, ReadDoc, ScalarValue,
    Value,
};

use crate::Error;
use crate::model::{self, DELETED, WRITTEN};

#[derive(Default)]
pub(crate) struct Ids(HashMap<ObjId, ObjId>);

impl Ids {
    fn of(&self, obj: &ObjId) -> ObjId {
        self.0.get(obj).cloned().unwrap_or_else(|| obj.clone())
    }

    pub(crate) fn holds(&self, obj: &ObjId) -> bool {
        self.0.contains_key(obj)
    }

    pub(crate) fn point(&mut self, obj: &ObjId, now: ObjId) {
        self.0.insert(obj.clone(), now);
    }
}

fn holds(doc: &AutoCommit, obj: &ObjId, key: &str, scalar: &ScalarValue) -> Result<bool, Error> {
    let now = doc.get(obj, key)?;
    Ok(matches!(now, Some((Value::Scalar(now), _)) if now.as_ref() == scalar))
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
            Prop::Map(key) if holds(doc, obj, &key, scalar)? => {}
            Prop::Map(key) => doc.put(obj, key, scalar.as_ref().clone())?,
            Prop::Seq(index) => doc.put(obj, index, scalar.as_ref().clone())?,
        },
    }
    Ok(())
}

pub(crate) fn remove(doc: &mut AutoCommit, obj: &ObjId, key: &str) -> Result<(), Error> {
    if let Some(entry) = model::child(doc, obj, key)
        && doc.object_type(&entry)? == ObjType::Map
        && doc.get(&entry, DELETED)?.is_some()
    {
        if holds(doc, &entry, DELETED, &ScalarValue::Boolean(true))? {
            return Ok(());
        }
        return model::mark_undone(doc, &entry);
    }
    Ok(doc.delete(obj, key)?)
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
            PatchAction::DeleteMap { key } => remove(doc, &obj, &key)?,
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

fn missing_marks(
    doc: &AutoCommit,
    patches: &[Patch],
    text: &ObjId,
    to: &[ChangeHash],
) -> Result<Vec<Mark>, Error> {
    let known = doc.marks_at(text, to)?;
    let mut missing = Vec::new();
    for patch in patches.iter().filter(|patch| patch.obj == *text) {
        let PatchAction::SpliceText {
            index,
            value,
            marks,
        } = &patch.action
        else {
            continue;
        };
        let end = index + value.make_string().encode_utf16().count();
        let held = |mark: &Mark| {
            let mut set = marks.iter().flat_map(|set| set.iter());
            set.any(|(name, value)| name == mark.name() && value == mark.value())
        };
        for mark in &known {
            let (start, end) = (mark.start.max(*index), mark.end.min(end));
            if start < end && !held(mark) {
                let name = mark.name().to_owned();
                missing.push(Mark::new(name, mark.value().clone(), start, end));
            }
        }
    }
    Ok(missing)
}

pub(crate) fn between(
    doc: &mut AutoCommit,
    from: &[ChangeHash],
    to: &[ChangeHash],
) -> Result<Vec<Patch>, Error> {
    let mut patches = doc.diff(from, to);
    let mut texts: Vec<ObjId> = Vec::new();
    for patch in &patches {
        if matches!(patch.action, PatchAction::SpliceText { .. })
            && !texts.contains(&patch.obj)
            && doc.object_type(&patch.obj)? == ObjType::Text
        {
            texts.push(patch.obj.clone());
        }
    }
    for text in texts {
        let marks = missing_marks(doc, &patches, &text, to)?;
        if let (false, Some(last)) = (
            marks.is_empty(),
            patches.iter().rfind(|patch| patch.obj == text),
        ) {
            let action = PatchAction::Mark { marks };
            patches.push(Patch {
                action,
                ..last.clone()
            });
        }
    }
    Ok(patches)
}

pub(crate) fn is_mark(patch: &Patch) -> bool {
    matches!(
        &patch.action,
        PatchAction::PutMap { key, .. } | PatchAction::DeleteMap { key } if key == WRITTEN
    )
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

fn tombstone(source: &AutoCommit, obj: &ObjId) -> bool {
    matches!(
        source.get(obj, DELETED),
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
