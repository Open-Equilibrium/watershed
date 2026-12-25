use std::collections::{HashMap, HashSet};

use automerge::legacy::{Key, ObjectId, OpId, OpType};
use automerge::transaction::Transactable;
use automerge::{AutoCommit, Change, ChangeHash, ObjId, ObjType, Prop, ROOT, ReadDoc};

use super::wander::Wander;
use super::*;
use crate::inverse::{Step, touched};
use crate::patch::{Holders, may_touch, object, of_change};
use crate::revision_changes::written;

type Path = Vec<(ObjId, Option<String>)>;

fn asked(doc: &AutoCommit, object: &ObjId, deps: &[ChangeHash]) -> Path {
    let path = doc.parents_at(object, deps).unwrap().path();
    path.into_iter().map(named).collect()
}

fn named((holder, prop): (ObjId, Prop)) -> (ObjId, Option<String>) {
    match prop {
        Prop::Map(key) => (holder, Some(key)),
        Prop::Seq(_) => (holder, None),
    }
}

fn written_as_before(doc: &AutoCommit, change: &Change) -> Vec<(Vec<String>, OpType)> {
    let mut above: HashMap<ObjectId, Vec<String>> = HashMap::new();
    let mut found = Vec::new();
    for (id, operation) in (change.start_op().get()..).zip(change.decode().operations) {
        let path = above.entry(operation.obj).or_insert_with_key(|held| {
            let path = doc.parents_at(object(held), change.deps()).unwrap().path();
            let keys = path.into_iter().map(|(_, prop)| match prop {
                Prop::Map(key) => key,
                Prop::Seq(at) => at.to_string(),
            });
            keys.collect()
        });
        let mut path = path.clone();
        if let Key::Map(last) = &operation.key {
            path.push(last.to_string());
        }
        found.push((path.clone(), operation.action.clone()));
        if matches!(operation.action, OpType::Make(_)) {
            if matches!(operation.key, Key::Seq(_)) {
                path.push(String::new());
            }
            above.insert(ObjectId::Id(OpId(id, change.actor_id().clone())), path);
        }
    }
    found
}

fn steps(path: Path, held: &ObjId) -> Vec<Step> {
    let inside: Vec<ObjId> = path
        .iter()
        .skip(1)
        .map(|(holder, _)| holder.clone())
        .collect();
    let inside = inside.into_iter().chain([held.clone()]);
    path.into_iter()
        .zip(inside)
        .map(|((holder, key), held)| match key {
            Some(key) => Step::Key(key),
            None => Step::Item(holder, held),
        })
        .collect()
}

#[derive(Debug, Default)]
struct Seen {
    objects: usize,
    in_lists: usize,
    hidden: usize,
}

fn uncovers(change: &Change) -> bool {
    let operations = change.decode().operations;
    operations.iter().any(|operation| {
        matches!(
            (&operation.key, &operation.action),
            (Key::Map(_), OpType::Delete)
        )
    })
}

fn compare_paths(doc: &mut AutoCommit, seen: &mut Seen) {
    let changes = doc.get_changes(&[]);
    let mut all = Holders::default();
    for change in &changes {
        let mut held: Vec<ObjId> = Vec::new();
        for operation in change.decode().operations {
            held.push(object(&operation.obj));
        }
        held.sort();
        held.dedup();
        for held in &held {
            let made_here = matches!(held, ObjId::Id(counter, actor, _)
                if actor == change.actor_id()
                    && (change.start_op().get()..=change.max_op()).contains(counter));
            if made_here {
                continue;
            }
            let known = asked(doc, held, change.deps());
            for holders in [&mut all, &mut Holders::default()] {
                let path = holders.path(doc, held).into_iter().map(named);
                assert_eq!(path.collect::<Path>(), known, "{held}");
            }
            let now = doc.parents(held).unwrap();
            seen.objects += 1;
            seen.hidden += usize::from(now.visible_path().is_none());
            seen.in_lists += usize::from(known.iter().any(|(_, key)| key.is_none()));
            let found = touched(doc, std::slice::from_ref(change));
            assert!(found[held].path == steps(known, held), "{held}");
        }
        let patches = of_change(doc, change);
        let none = (HashSet::new(), HashSet::new());
        assert!(!may_touch(doc, change, &none.0, &none.1) || uncovers(change));
        for key in crate::patch::touched(&patches) {
            assert!(may_touch(doc, change, &HashSet::from([key]), &none.1));
        }
        for (holder, _) in patches.iter().flat_map(|patch| &patch.path) {
            let holder = HashSet::from([holder.clone()]);
            assert!(may_touch(doc, change, &none.0, &holder));
        }
        let as_before = written_as_before(doc, change);
        assert_eq!(written(doc, &change.hash()), Some(as_before));
    }
}

#[test]
fn what_a_change_wrote_is_found_where_it_was_when_it_was_written() {
    let mut seen = Seen::default();
    for seed in 0..12 {
        let mut wander = Wander::new(seed);
        for _ in 0..60 {
            wander.step();
        }
        let actions = wander.here.store.inner.history(None, usize::MAX).unwrap();
        let changed = actions.iter().flat_map(|action| &action.changes);
        let mut documents: Vec<Document> = changed.map(|(document, _)| document.clone()).collect();
        documents.sort_by_key(Document::key);
        documents.dedup();
        for document in documents {
            if let Some(doc) = wander.here.held(&document).unwrap() {
                compare_paths(doc, &mut seen);
            }
        }
    }
    assert!(seen.objects > 1_000, "{seen:?}");
}

#[test]
fn an_object_is_found_when_it_was_deleted_overwritten_lost_a_conflict_or_is_in_a_list() {
    let mut doc = AutoCommit::new();
    let rows = doc.put_object(ROOT, "rows", ObjType::Map).unwrap();
    let lines = doc.put_object(ROOT, "lines", ObjType::List).unwrap();
    let mut held = Vec::new();
    for at in 0..100 {
        let row = doc.put_object(&rows, format!("row {at}"), ObjType::Map);
        let cells = doc.put_object(row.unwrap(), "cells", ObjType::Map).unwrap();
        held.push(doc.put_object(&cells, "text", ObjType::Text).unwrap());
        let line = doc.insert_object(&lines, at, ObjType::Map).unwrap();
        held.push(doc.put_object(&line, "word", ObjType::Text).unwrap());
        held.extend([cells, line]);
    }
    doc.commit();
    let mut other = doc.fork();
    for doc in [&mut doc, &mut other] {
        let row = doc.put_object(&rows, "row 8", ObjType::Map).unwrap();
        held.push(doc.put_object(&row, "cells", ObjType::Map).unwrap());
        held.push(row);
        doc.commit();
    }
    doc.merge(&mut other).unwrap();
    for object in &held {
        let _ = doc.put(object, "seen", true);
    }
    doc.commit();
    doc.delete(&rows, "row 7").unwrap();
    doc.insert_object(&lines, 0, ObjType::Map).unwrap();
    doc.delete(&lines, 3).unwrap();
    doc.commit();
    for object in &held {
        let _ = doc.splice_text(object, 0, 0, "a");
    }
    doc.commit();
    let mut seen = Seen::default();
    compare_paths(&mut doc, &mut seen);
    assert!(seen.in_lists > 0 && seen.hidden > 0, "{seen:?}");
}
