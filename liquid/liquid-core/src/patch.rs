use std::collections::HashMap;

use automerge::marks::Mark;
use automerge::transaction::Transactable;
use automerge::{
    AutoCommit, ObjId, ObjType, Patch, PatchAction, Prop, ROOT, ReadDoc, ScalarValue, Value,
};

use crate::Error;
use crate::model::WRITTEN;
use crate::numbering::{GIVEN, NUMBER};

#[derive(Default)]
pub(crate) struct Ids {
    made: HashMap<ObjId, ObjId>,
    numbers: bool,
}

impl Ids {
    pub(crate) fn with_numbers(numbers: bool) -> Self {
        Self {
            numbers,
            ..Self::default()
        }
    }

    fn keeps(&self, patch: &Patch) -> bool {
        let applies = self.numbers || self.made.contains_key(&patch.obj);
        is_mark(patch) && (written(patch) || !applies)
    }

    fn of(&self, obj: &ObjId) -> ObjId {
        self.made.get(obj).cloned().unwrap_or_else(|| obj.clone())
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
            ids.made.insert(source.clone(), made);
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
        if ids.keeps(&patch) {
            continue;
        }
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
                            ids.made.insert(source.clone(), made);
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

fn key(patch: &Patch) -> Option<&str> {
    match &patch.action {
        PatchAction::PutMap { key, .. } | PatchAction::DeleteMap { key } => Some(key),
        _ => None,
    }
}

fn written(patch: &Patch) -> bool {
    key(patch) == Some(WRITTEN)
}

pub(crate) fn is_mark(patch: &Patch) -> bool {
    matches!(key(patch), Some(WRITTEN | NUMBER | GIVEN))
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
            if let Some(given) = crate::numbering::given(source, from) {
                target.put(to, GIVEN, given)?;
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
