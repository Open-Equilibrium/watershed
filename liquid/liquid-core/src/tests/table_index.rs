use automerge::transaction::Transactable;
use automerge::{ActorId, AutoCommit, ObjId, ObjType, ReadDoc};

use super::wander::Dice;
use super::*;
use crate::database::{self, Index, ROWS_SOUGHT};
use crate::row_order::Order;
use crate::values::MAX_VALUES;
use crate::{Cell, RowId};

const KINDS: [&str; 11] = [
    "text", "number", "date", "checkbox", "select", "selects", "agent", "link", "links", "file",
    "formula",
];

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
        let one = kind.trim_end_matches('s');
        doc.put(&field, "kind", one).unwrap();
        doc.put(&field, "several", kind != one).unwrap();
        doc.put(&field, "deleted", kind == "formula").unwrap();
        let options = doc.put_object(&field, "options", ObjType::Map).unwrap();
        for id in ["a5", "row 1", "row 3"] {
            let option = doc.put_object(&options, id, ObjType::Map).unwrap();
            doc.put(&option, "deleted", id == "row 3").unwrap();
        }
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
            for at in 0..dice.below(2 * MAX_VALUES) {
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
                let one = ["a5", "row 1", "row 2", "row 3"].get(dice.below(8));
                let key = one.map_or(kind.to_string(), |id| format!("{kind}/{id}"));
                match (one, dice.below(4)) {
                    (None, _) | (_, 0) => put_anything(doc, dice, &cells, &key),
                    (_, rank) => doc.put(&cells, key, rank as i64).unwrap(),
                }
            }
        }
    }
}

fn stands(index: &mut Index, field: &str) -> (u64, Vec<(String, Option<Cell>)>) {
    let field = crate::FieldId::stored(field);
    let all = Order::Stored(index.rows.len());
    let cells = index.distinct(&field, &all);
    let values = cells.values();
    let cells = cells.rows().map(|(value, _)| values[value].cloned());
    let rows = index.row_ids().into_iter().map(|row| row.to_string());
    (
        index.version([&field].into_iter()),
        rows.zip(cells).collect(),
    )
}

type Told = (String, Vec<(String, Cell)>, bool);

fn entries(index: &Index) -> Vec<Told> {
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
    let mut several = 0;
    let mut gone = 0;
    for seed in 0..30 {
        let mut dice = Dice(seed);
        let mut here = table();
        let mut there = crate::model::load(&here.save(), &ActorId::random()).unwrap();
        for _ in 0..6 {
            let mut index = Index::read(&here, &block).unwrap();
            let known = KINDS.map(|field| stands(&mut index, field));
            for _ in 0..60 {
                change(&mut here, &mut dice);
                change(&mut there, &mut dice);
            }
            here.merge(&mut there).unwrap();
            there.merge(&mut here).unwrap();
            ROWS_SOUGHT.set(0);
            let fresh = Index::read(&here, &block).unwrap();
            assert_eq!(ROWS_SOUGHT.get(), 0);
            let walked = entries(&fresh);
            index.reread(&here, &block, &rows).unwrap();
            assert_eq!(walked, entries(&index), "seed {seed}");
            for (field, (version, stood)) in KINDS.into_iter().zip(known) {
                let (now, stands) = stands(&mut index, field);
                let cells = walked.iter().map(|(_, cells, _)| {
                    let mut cells = cells.iter().filter(|(known, _)| known == field);
                    cells.next().map(|(_, cell)| cell.clone())
                });
                let ids = walked.iter().map(|(row, ..)| row.clone());
                assert!(ids.zip(cells).eq(stands.iter().cloned()), "seed {seed}");
                assert!(now > version || stands == stood, "seed {seed}");
            }
            assert_eq!(index.gone, fresh.gone, "seed {seed}");
            assert_eq!(index.values, fresh.values, "seed {seed}");
            let there = Index::read(&there, &block).unwrap();
            assert_eq!(walked, entries(&there));
            assert_eq!(fresh.gone, there.gone);
            gone += there.gone.len();
            let cells = walked.iter().flat_map(|(_, cells, _)| cells);
            several += cells
                .filter(|(_, cell)| crate::values::ids(cell).len() > 1)
                .count();
            filled += walked
                .iter()
                .map(|(_, cells, _)| cells.len())
                .sum::<usize>();
        }
    }
    assert!(
        gone > 10 && filled > 1_000 && several > 100,
        "{filled} {several} {gone}"
    );
}

#[test]
fn replacing_a_found_kind_counts_the_cells_it_empties() {
    let block = BlockId::stored("table");
    let mut doc = table();
    let mut index = Index::read(&doc, &block).unwrap();
    let mut change = crate::FieldChange {
        field: crate::FieldId::new().unwrap(),
        added: true,
        name: "Price".into(),
        kind: FieldKind::Text,
        several: false,
        format: Default::default(),
        link: None,
        formula: String::new(),
        found: true,
    };
    database::change_field(&mut doc, &mut index, &block, (&change, &[])).unwrap();
    let row = database::add_row(&mut doc, &mut index, &block, crate::Place::Last).unwrap();
    let text = Cell::Text("twelve".into());
    let (field, written) = (change.field.clone(), (true, &[][..]));
    database::set_cell(&mut doc, &mut index, &block, &row, &field, &text, written).unwrap();
    assert_eq!(index.values, "twelve".len());
    (change.added, change.kind) = (false, FieldKind::Number);
    database::change_field(&mut doc, &mut index, &block, (&change, &[])).unwrap();
    assert_eq!(index.values, 0);
}

#[test]
fn the_memory_of_a_table_counts_the_marks_beside_its_cells() {
    let block = BlockId::stored("table");
    let mut doc = table();
    let mut index = Index::read(&doc, &block).unwrap();
    database::add_row(&mut doc, &mut index, &block, crate::Place::Last).unwrap();
    let without = Index::read(&doc, &block).unwrap().memory();
    let row = index.row_ids()[0].clone();
    let entry = within(&doc, &["blocks", "table", "rows", row.as_str()]).unwrap();
    let mark = r#"{"id":"a","at":1,"automation":"b","state":"Unsure"}"#;
    doc.put(&entry, "ai.text", mark).unwrap();
    doc.put(&entry, "not_sorted.select.a5", "1").unwrap();
    let with = Index::read(&doc, &block).unwrap().memory();
    let least = size_of::<crate::AiMark>() + 4 * size_of::<String>();
    assert!(with >= without + least, "{with} for {without}");
}
