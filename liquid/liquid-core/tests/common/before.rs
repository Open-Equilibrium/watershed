use automerge::transaction::Transactable;
use automerge::{AutoCommit, LoadOptions, ObjId, ObjType, ROOT, ReadDoc, TextEncoding, Value};

fn copy(source: &AutoCommit, from: &ObjId, target: &mut AutoCommit, to: &ObjId, without: &[&str]) {
    for item in source.map_range(from, ..) {
        let (key, child) = (item.key.to_string(), item.id());
        let top = *from == ROOT;
        if top && without.contains(&key.as_str()) {
            continue;
        }
        match item.value.into_value() {
            Value::Object(ObjType::Map) if top && source.length(&child) == 0 => {}
            Value::Object(ObjType::Text) => {
                let made = target.put_object(to, key, ObjType::Text).unwrap();
                let text = source.text(&child).unwrap();
                target.splice_text(&made, 0, 0, &text).unwrap();
            }
            Value::Object(kind) => {
                let made = target.put_object(to, key, kind).unwrap();
                copy(source, &child, target, &made, &[]);
            }
            Value::Scalar(value) => target.put(to, key, value.into_owned()).unwrap(),
        }
    }
}

pub fn from_before(bytes: &[u8], without: &[&str]) -> Vec<u8> {
    let utf16 = TextEncoding::Utf16CodeUnit;
    let options = LoadOptions::new().text_encoding(utf16);
    let source = AutoCommit::load_with_options(bytes, options).unwrap();
    let mut doc = AutoCommit::new_with_encoding(utf16);
    copy(&source, &ROOT, &mut doc, &ROOT, without);
    doc.save()
}
