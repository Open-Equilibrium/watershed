#![allow(clippy::unwrap_used)]

use std::fmt::Write;
use std::time::Instant;

use liquid_core::{
    Actor, BlockId, Created, ImportChoices, ImportPlace, Imported, ImportedFile, MemoryStore,
    Mutation, Origin, Permission, PersonId, Region, Request, SheetChoices, TableImport, Workspace,
};

const COLUMNS: usize = 10;

fn timed<T>(name: &str, work: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let done = work();
    println!("{name}: {:.1} ms", start.elapsed().as_secs_f64() * 1000.0);
    done
}

fn file(rows: usize, round: usize) -> TableImport {
    let mut text = String::from("Text 0");
    for at in 1..COLUMNS {
        let _ = write!(text, ",{} {at}", ["Text", "Number"][at % 2]);
    }
    for row in 0..rows {
        let _ = write!(text, "\nRow {row}");
        for at in 1..COLUMNS {
            let _ = match at % 2 {
                0 => write!(text, ",Text {round} {row} {at}"),
                _ => write!(text, ",{}", row * at + round),
            };
        }
    }
    let bytes = text.into_bytes();
    let name = "Rows.csv".into();
    timed("read", || {
        TableImport::of(vec![ImportedFile { name, bytes }]).unwrap()
    })
}

fn import(
    w: &mut Workspace<MemoryStore>,
    import: &mut TableImport,
    place: Option<&ImportPlace>,
    into: Option<BlockId>,
) -> BlockId {
    let owner = Actor::Person(PersonId::new("owner"));
    let region = Region {
        decimal: '.',
        group: ',',
        day_first: false,
        currency: "USD".into(),
        language: "en".into(),
        months: Vec::new(),
    };
    let choices = ImportChoices {
        sheets: vec![SheetChoices {
            into,
            ..SheetChoices::default()
        }],
        starts: false,
    };
    let check = timed("check", || {
        w.check_import(import, place, &choices, &region).unwrap()
    });
    let done = timed("import", || {
        let (asked, told) = ((place, &choices), (&region, check.digest.as_str()));
        w.import_tables((owner, Origin::Ui), import, asked, told, None)
    });
    let Imported::Done { tables, .. } = done.unwrap() else {
        panic!()
    };
    tables[0].table.clone()
}

fn main() {
    let rows: usize = std::env::args()
        .nth(1)
        .map_or(10_000, |it| it.parse().unwrap());
    let owner = Actor::Person(PersonId::new("owner"));
    let mut w = Workspace::create(PersonId::new("owner"), MemoryStore::default()).unwrap();
    let request = Request {
        actor: owner.clone(),
        origin: Origin::Ui,
        mutation: Mutation::CreateArea {
            id: None,
            name: "Private".into(),
        },
    };
    let Some(Created::Area(area)) = w.apply(request).unwrap().created else {
        panic!()
    };
    println!("{rows} rows, {COLUMNS} columns");
    let place = ImportPlace::Area { area, parent: None };
    let table = import(&mut w, &mut file(rows, 0), Some(&place), None);
    import(&mut w, &mut file(rows, 1), None, Some(table.clone()));
    timed("undo the update", || w.undo(&owner).unwrap().unwrap());
    let export = timed("export", || {
        let (range, names) = w.whole_table(&table).unwrap();
        w.export_cells(&Permission::Owner, &range, &names).unwrap()
    });
    assert_eq!(export.rows, rows);
    timed("undo the import", || w.undo(&owner).unwrap().unwrap());
}
