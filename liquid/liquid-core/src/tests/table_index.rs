use automerge::transaction::Transactable;
use automerge::{ActorId, AutoCommit, ObjId, ObjType, ReadDoc};

use super::*;
use crate::database::{Index, MAX_LINKS, ROWS_SOUGHT};
use crate::{Cell, RowId};

const KINDS: [&str; 9] = [
    "text", "number", "date", "checkbox", "select", "agent", "link", "file", "formula",
];

struct Dice(u64);

impl Dice {
    fn below(&mut self, sides: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % sides
    }
}

fn table() -> AutoCommit {
    let mut doc = crate::model::load(&[], &ActorId::random()).unwrap();
    let blocks = doc
        .put_object(automerge::ROOT, "blocks", ObjType::Map)
        .unwrap();
    let table = doc.put_object(&blocks, "table", ObjType::Map).unwrap();
    doc.put(&table, "kind", "database").unwrap();
    doc.put(&table, "deleted", false).unwrap();
    let fields = doc.put_object(&table, "fields", ObjType::Map).unwrap();
    for kind in KINDS {
        let field = doc.put_object(&fields, kind, ObjType::Map).unwrap();
        doc.put(&field, "kind", kind).unwrap();
        doc.put(&field, "deleted", kind == "formula").unwrap();
    }
    doc.put_object(&table, "rows", ObjType::Map).unwrap();
    doc
}

fn within(doc: &AutoCommit, path: &[&str]) -> Option<ObjId> {
    path.iter().try_fold(automerge::ROOT, |object, key| {
        crate::model::child(doc, &object, key)
    })
}

fn put_anything(doc: &mut AutoCommit, dice: &mut Dice, object: &ObjId, key: &str) {
    match dice.below(10) {
        0 => doc.put(object, key, dice.below(2) == 0).unwrap(),
        1 => doc.put(object, key, dice.below(90) as f64).unwrap(),
        2 => doc.put(object, key, dice.below(90) as u64).unwrap(),
        3 => doc.put(object, key, "2026-12-22").unwrap(),
        4 => doc.put(object, key, "a5").unwrap(),
        5 => doc.put(object, key, "").unwrap(),
        6 => {
            let list = doc.put_object(object, key, ObjType::List).unwrap();
            for at in 0..dice.below(2 * MAX_LINKS) {
                if dice.below(9) == 0 {
                    doc.insert(&list, at, false).unwrap();
                } else {
                    doc.insert(&list, at, format!("row {at}")).unwrap();
                }
            }
        }
        7 => {
            let list = doc.put_object(object, key, ObjType::List).unwrap();
            for at in 0..dice.below(4) {
                let file = doc.insert_object(&list, at, ObjType::Map).unwrap();
                doc.put(&file, "name", "plan.pdf").unwrap();
                doc.put(&file, "attachment", "ab".repeat(16)).unwrap();
                if dice.below(3) > 0 {
                    doc.put(&file, "size", 7_u64).unwrap();
                }
            }
        }
        8 => {
            doc.put_object(object, key, ObjType::Map).unwrap();
        }
        _ => {
            if doc.get(object, key).unwrap().is_some() {
                doc.delete(object, key).unwrap();
            }
        }
    }
}

fn change(doc: &mut AutoCommit, dice: &mut Dice) {
    let rows = within(doc, &["blocks", "table", "rows"]).unwrap();
    let key = format!("row {}", dice.below(12));
    let row = crate::model::child(doc, &rows, &key)
        .filter(|row| doc.object_type(row) == Ok(ObjType::Map) && dice.below(40) > 0);
    let Some(row) = row else {
        let row = doc.put_object(&rows, &key, ObjType::Map).unwrap();
        doc.put(&row, "deleted", false).unwrap();
        doc.put(&row, "sort", format!("a{}", dice.below(9)))
            .unwrap();
        doc.put_object(&row, "cells", ObjType::Map).unwrap();
        return;
    };
    match dice.below(12) {
        0 => doc.put(&row, "deleted", dice.below(3) == 0).unwrap(),
        1 => doc.put(&row, "written", dice.below(2) == 0).unwrap(),
        2 => doc
            .put(&row, "sort", format!("a{}", dice.below(9)))
            .unwrap(),
        3 if dice.below(4) == 0 => {
            let key = ["sort", "cells", "written"][dice.below(3)];
            put_anything(doc, dice, &row, key);
        }
        4 if dice.below(6) == 0 => put_anything(doc, dice, &rows, &key),
        _ => {
            if let Some(cells) = crate::model::child(doc, &row, "cells")
                && doc.object_type(&cells) == Ok(ObjType::Map)
            {
                let kind = KINDS[dice.below(KINDS.len())];
                put_anything(doc, dice, &cells, kind);
            }
        }
    }
}

fn entries(index: &Index) -> Vec<(String, Vec<(String, Cell)>, bool)> {
    let rows: Vec<RowId> = index.entries().map(|(row, _)| row.clone()).collect();
    let written = |row: &RowId| index.named(std::slice::from_ref(row))[0].written;
    index
        .entries()
        .zip(&rows)
        .map(|((row, cells), id)| {
            let mut cells: Vec<_> = cells.clone().into_iter().collect();
            cells.sort_by(|one, other| one.0.cmp(&other.0));
            (row.to_string(), cells, written(id))
        })
        .collect()
}

#[test]
fn a_table_reads_in_one_walk_what_its_rows_read_one_by_one() {
    let block = BlockId::stored("table");
    let rows: Vec<RowId> = (0..12)
        .map(|row| RowId::stored(&format!("row {row}")))
        .collect();
    let mut filled = 0;
    for seed in 0..10 {
        let mut dice = Dice(seed);
        let mut here = table();
        let mut there = crate::model::load(&here.save(), &ActorId::random()).unwrap();
        for _ in 0..6 {
            for _ in 0..60 {
                change(&mut here, &mut dice);
                change(&mut there, &mut dice);
            }
            here.merge(&mut there).unwrap();
            there.merge(&mut here).unwrap();
            ROWS_SOUGHT.set(0);
            let mut index = Index::read(&here, &block).unwrap();
            assert_eq!(ROWS_SOUGHT.get(), 0);
            let walked = entries(&index);
            index.reread(&here, &block, &rows).unwrap();
            assert_eq!(walked, entries(&index), "seed {seed}");
            assert_eq!(walked, entries(&Index::read(&there, &block).unwrap()));
            filled += walked
                .iter()
                .map(|(_, cells, _)| cells.len())
                .sum::<usize>();
        }
    }
    assert!(filled > 1_000, "{filled}");
}
