#![allow(clippy::unwrap_used)]

use std::time::Instant;

use liquid_core::{
    Actor, Cell, Created, FieldChange, FieldId, FieldKind, MemoryStore, Mutation, NumberFormat,
    Origin, PersonId, Request, RowChange, RowId, TableChange, Workspace,
};

fn owner() -> Actor {
    Actor::Person(PersonId::new("owner"))
}

fn apply(w: &mut Workspace<MemoryStore>, mutation: Mutation) -> Option<Created> {
    let request = Request {
        actor: owner(),
        origin: Origin::Ui,
        mutation,
    };
    w.apply(request).unwrap().created
}

fn timed<T>(name: &str, work: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let done = work();
    println!("{name}: {:.1} ms", start.elapsed().as_secs_f64() * 1000.0);
    done
}

fn main() {
    let rows: usize = std::env::args()
        .nth(1)
        .map_or(10_000, |it| it.parse().unwrap());
    let columns = 10;
    let mut w = Workspace::create(PersonId::new("owner"), MemoryStore::default()).unwrap();
    let area = Mutation::CreateArea {
        id: None,
        name: "Private".into(),
    };
    let Some(Created::Area(area)) = apply(&mut w, area) else {
        panic!()
    };
    let table = Mutation::CreateTable {
        id: None,
        area,
        name: "Rows".into(),
    };
    let Some(Created::Table(table)) = apply(&mut w, table) else {
        panic!()
    };
    let fields: Vec<FieldChange> = (0..columns)
        .map(|at| FieldChange {
            field: FieldId::new().unwrap(),
            added: true,
            name: format!("Column {at}"),
            kind: [FieldKind::Text, FieldKind::Number][at % 2],
            several: false,
            format: NumberFormat::default(),
            link: None,
            formula: String::new(),
            found: false,
        })
        .collect();
    let ids: Vec<RowId> = (0..rows).map(|_| RowId::new().unwrap()).collect();
    let change = |added: bool, round: usize| {
        let made = if added { RowChange::new } else { RowChange::of };
        let rows = ids.iter().enumerate().map(|(row, id)| {
            let cells = fields
                .iter()
                .enumerate()
                .map(|(at, field)| {
                    let value = match at % 2 {
                        0 => Cell::Text(format!("Text {round} {row} {at}")),
                        _ => Cell::Number((row * at + round) as f64),
                    };
                    (field.field.clone(), value)
                })
                .collect();
            made(id.clone(), cells)
        });
        TableChange {
            fields: if added { fields.clone() } else { Vec::new() },
            rows: rows.collect(),
            ..TableChange::of(table.clone())
        }
    };
    println!("{rows} rows, {columns} columns");
    for (name, tables) in [
        ("add rows", vec![change(true, 0)]),
        ("change rows", vec![change(false, 1)]),
    ] {
        timed(name, || apply(&mut w, Mutation::ChangeTables { tables }));
    }
    timed("undo", || w.undo(&owner()).unwrap().unwrap());
    timed("undo adding", || w.undo(&owner()).unwrap().unwrap());
    timed("redo adding", || w.redo(&owner()).unwrap().unwrap());
}
