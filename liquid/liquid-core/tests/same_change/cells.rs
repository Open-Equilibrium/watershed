use super::*;
use liquid_core::{
    AddressKind, Cell, Created, FieldId, FieldKind, FieldSetup, Mutation as M, NumberFormat, Place,
    RowChange, TableChange, Template,
};

pub fn cells(repeated: &mut Repeated) {
    let Things {
        w,
        table,
        title,
        status,
        options,
        number,
        cost,
        date,
        rows,
        ..
    } = Things::new();
    let block = || table.clone();
    let set = |row: usize, field: &FieldId, value| M::SetCell {
        block: table.clone(),
        row: rows[row].clone(),
        field: field.clone(),
        value,
    };
    let numbered = |at: usize| Cell::Number(at as f64 + 1000.5);
    let turns: Vec<(&str, Turn)> = vec![
        ("the same cell that a value reads", {
            Box::new(|at, _| set(1, &cost, numbered(at)))
        }),
        ("the same title of a row", {
            Box::new(|at, _| set(1, &title, Cell::Text(format!("Ticket {at}"))))
        }),
        ("the same choice of a row", {
            Box::new(|at, _| set(1, &status, Cell::Select(options[at % 2].clone())))
        }),
        ("the same day of a row", {
            Box::new(|at, _| set(1, &date, Cell::Date(format!("2026-01-{:02}", at % 28 + 1))))
        }),
        ("two cells of the same row", {
            Box::new(|at, _| M::SetCells {
                block: block(),
                row: rows[2].clone(),
                cells: vec![
                    (number.clone(), numbered(at)),
                    (title.clone(), Cell::Text(format!("Both {at}"))),
                ],
            })
        }),
        ("the same cells of several rows", {
            Box::new(|at, _| M::SetRows {
                block: block(),
                sets: vec![(rows[..4].to_vec(), vec![(number.clone(), numbered(at))])],
                placed: None,
            })
        }),
        ("the same values of a row", {
            Box::new(|at, _| M::ChangeValues {
                block: block(),
                row: rows[3].clone(),
                cells: vec![(number.clone(), numbered(at))],
                values: Vec::new(),
            })
        }),
        ("the same row of a Table changed as a whole", {
            Box::new(|at, _| M::ChangeTables {
                tables: vec![TableChange {
                    table: block(),
                    fields: Vec::new(),
                    options: Vec::new(),
                    rows: vec![RowChange::of(
                        rows[4].clone(),
                        vec![(number.clone(), numbered(at))],
                    )],
                    removed: Vec::new(),
                    count: None,
                }],
            })
        }),
        ("the same row moved", {
            Box::new(|at, _| M::MoveRow {
                block: block(),
                row: rows[5].clone(),
                place: one_of(at, [Place::First, Place::Last]),
                group: None,
                from: None,
                sub: None,
            })
        }),
        ("a row added and removed", {
            Box::new(|at, made| match (at % 2, made) {
                (1, Some(Created::Row(row))) => M::RemoveRow {
                    block: block(),
                    row: row.clone(),
                },
                _ => M::AddRow {
                    block: block(),
                    place: Place::Last,
                    cells: Vec::new(),
                },
            })
        }),
        ("rows added and removed", {
            Box::new(|at, made| match (at % 2, made) {
                (1, Some(Created::Rows(rows))) => M::RemoveRows {
                    block: block(),
                    rows: rows.clone(),
                },
                _ => M::AddRows {
                    block: block(),
                    rows: vec![Vec::new(), Vec::new()],
                },
            })
        }),
    ];
    repeated.all(w, turns);
}

pub fn fields(repeated: &mut Repeated) {
    let Things {
        w,
        area,
        table,
        projects,
        status,
        options,
        number,
        date,
        link,
        formula,
        ids,
        rows,
        ..
    } = Things::new();
    let block = || table.clone();
    let turns: Vec<(&str, Turn)> = vec![
        ("a Field added and removed", {
            Box::new(|at, made| match (at % 2, made) {
                (1, Some(Created::Field(field))) => M::RemoveField {
                    block: block(),
                    field: field.clone(),
                },
                _ => M::AddField {
                    block: block(),
                    place: Place::Last,
                    name: "Note".into(),
                    kind: FieldKind::Text,
                },
            })
        }),
        ("a Field set up and removed", {
            Box::new(|at, made| match (at % 2, made) {
                (1, Some(Created::Field(field))) => M::RemoveField {
                    block: block(),
                    field: field.clone(),
                },
                _ => M::AddFields {
                    block: block(),
                    fields: vec![FieldSetup {
                        name: "Stage".into(),
                        kind: FieldKind::Select,
                        several: false,
                        options: vec!["Early".into(), "Late".into()],
                        table: None,
                        formula: None,
                        prefix: None,
                    }],
                },
            })
        }),
        ("an option added and removed", {
            Box::new(|at, made| match (at % 2, made) {
                (1, Some(Created::Option(option))) => M::RemoveOption {
                    block: block(),
                    field: status.clone(),
                    option: option.clone(),
                },
                _ => M::AddOption {
                    block: block(),
                    field: status.clone(),
                    name: "Later".into(),
                    color: 1,
                },
            })
        }),
        ("the same Field renamed", {
            Box::new(|at, _| M::RenameField {
                block: block(),
                field: date.clone(),
                name: format!("Due {at}"),
            })
        }),
        ("the same option renamed", {
            Box::new(|at, _| M::SetOption {
                block: block(),
                field: status.clone(),
                option: options[0].clone(),
                name: format!("Open {at}"),
                color: 1,
            })
        }),
        ("the same formula written", {
            Box::new(|at, _| M::SetFieldFormula {
                block: block(),
                field: formula.clone(),
                formula: format!("{{{number}}} * {at}"),
            })
        }),
        ("the same number shown otherwise", {
            Box::new(|at, _| M::SetFieldFormat {
                block: block(),
                field: number.clone(),
                format: NumberFormat {
                    decimals: Some((at % 4) as u8),
                    ..NumberFormat::default()
                },
            })
        }),
        ("the same Field of another kind", {
            Box::new(|at, _| M::SetFieldKind {
                block: block(),
                field: date.clone(),
                kind: one_of(at, [FieldKind::Text, FieldKind::Date]),
                several: false,
            })
        }),
        ("the same Field for another address", {
            Box::new(|at, _| M::SetFieldAddress {
                block: block(),
                field: date.clone(),
                address: one_of(at, [AddressKind::Url, AddressKind::Email]),
            })
        }),
        ("the same Field with several values", {
            Box::new(|at, _| M::SetFieldSeveral {
                block: block(),
                field: status.clone(),
                several: at.is_multiple_of(2),
                rest: None,
            })
        }),
        ("the same Field linked elsewhere", {
            Box::new(|at, _| M::SetFieldLink {
                block: block(),
                field: link.clone(),
                table: one_of(at, [Some(projects.clone()), None]),
            })
        }),
        ("the same prefix", {
            Box::new(|at, _| M::SetPrefix {
                block: block(),
                field: ids.clone(),
                prefix: one_of(at, ["APP", "BUG"]).into(),
            })
        }),
        ("the same Table renamed", {
            Box::new(|at, _| M::RenameDatabase {
                block: block(),
                name: format!("Tickets {at}"),
            })
        }),
        ("the same icon of a Table", {
            Box::new(|at, _| M::SetTableIcon {
                block: block(),
                icon: one_of(at, ["a", "b"]).into(),
            })
        }),
        ("the same Table protected and not", {
            Box::new(|at, _| match at % 2 {
                0 => M::ProtectTable {
                    table: block(),
                    roles: vec![Template::CanEdit.id()],
                },
                _ => M::UnprotectTable { table: block() },
            })
        }),
        ("a Table made and deleted", {
            Box::new(|at, made| match (at % 2, made) {
                (1, Some(Created::Table(table))) => M::DeleteTable {
                    block: table.clone(),
                },
                _ => M::CreateTable {
                    area: area.clone(),
                    name: "Ideas".into(),
                    id: None,
                },
            })
        }),
        ("the same rows moved to another Table and back", {
            Box::new(|at, made| {
                let [from, to] = one_of(at, [[&table, &projects], [&projects, &table]]);
                let moved = match made {
                    Some(Created::Rows(moved)) => moved.clone(),
                    _ => vec![rows[6].clone()],
                };
                M::MoveRows {
                    from: from.clone(),
                    rows: moved,
                    to: to.clone(),
                    fields: Vec::new(),
                    apart: false,
                }
            })
        }),
    ];
    repeated.all(w, turns);
}
