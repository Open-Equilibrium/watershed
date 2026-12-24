use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId, ObjType, ROOT, ReadDoc};

use crate::patch::Holders;

#[test]
fn every_object_is_found_where_it_is_held_however_many_are_asked_for() {
    let mut doc = AutoCommit::new();
    let rows = doc.put_object(ROOT, "rows", ObjType::Map).unwrap();
    let lines = doc.put_object(ROOT, "lines", ObjType::List).unwrap();
    let mut objects: Vec<ObjId> = vec![ROOT, rows.clone(), lines.clone()];
    for at in 0..100 {
        let row = doc
            .put_object(&rows, format!("row {at}"), ObjType::Map)
            .unwrap();
        let cells = doc.put_object(&row, "cells", ObjType::Map).unwrap();
        let text = doc.put_object(&cells, "text", ObjType::Text).unwrap();
        let line = doc.insert_object(&lines, at, ObjType::Map).unwrap();
        let word = doc.put_object(&line, "word", ObjType::Text).unwrap();
        objects.extend([row, cells, text, line, word]);
    }
    doc.delete(&rows, "row 7").unwrap();
    doc.put_object(&rows, "row 8", ObjType::Map).unwrap();
    doc.commit();
    objects.reverse();
    let mut holders = Holders::default();
    for object in &objects {
        let known = doc.parents(object).unwrap().path();
        assert_eq!(holders.path(&doc, object), known, "{object}");
    }
}
