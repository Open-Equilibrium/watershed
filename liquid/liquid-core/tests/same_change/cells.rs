use super::*;
use liquid_core::{AddressKind, Cell, NumberFormat, RowChange, TableChange, Template};
use serde_json::{Value, json};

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
    let set = |field: &FieldId, value: Value| {
        change(
            "SetCell",
            json!({ "block": table, "row": rows[1], "field": field, "value": value }),
        )
    };
    let numbered = |at: usize| json!({ "Number": at as f64 + 1000.5 });
    let turns = vec![
        same("the same cell that a value reads", |at| {
            set(&cost, numbered(at))
        }),
        same("the same title of a row", |at| {
            set(&title, json!({ "Text": format!("Ticket {at}") }))
        }),
        same("the same choice of a row", |at| {
            set(&status, json!({ "Select": options[at % 2] }))
        }),
        same("the same day of a row", |at| {
            set(
                &date,
                json!({ "Date": format!("2026-01-{:02}", at % 28 + 1) }),
            )
        }),
        same("two cells of the same row", |at| {
            let cells = json!([[number, numbered(at)], [title, { "Text": format!("Both {at}") }]]);
            change(
                "SetCells",
                json!({ "block": table, "row": rows[2], "cells": cells }),
            )
        }),
        same("the same cells of several rows", |at| {
            let sets = json!([[rows[..4], [[number, numbered(at)]]]]);
            change("SetRows", json!({ "block": table, "sets": sets }))
        }),
        same("the same values of a row", |at| {
            let cells = json!([[number, numbered(at)]]);
            let with = json!({ "block": table, "row": rows[3], "cells": cells, "values": [] });
            change("ChangeValues", with)
        }),
        same("the same row of a Table changed as a whole", |at| {
            let cells = vec![(number.clone(), Cell::Number(at as f64 + 1000.5))];
            let tables = vec![TableChange {
                table: table.clone(),
                fields: Vec::new(),
                options: Vec::new(),
                rows: vec![RowChange::of(rows[4].clone(), cells)],
                removed: Vec::new(),
                count: None,
            }];
            M::ChangeTables { tables }
        }),
        same("the same row moved", |at| {
            let place = one_of(at, ["First", "Last"]);
            change(
                "MoveRow",
                json!({ "block": table, "row": rows[5], "place": place }),
            )
        }),
        pair(
            "a row added and removed",
            || {
                change(
                    "AddRow",
                    json!({ "block": table, "place": "Last", "cells": [] }),
                )
            },
            |row| change("RemoveRow", json!({ "block": table, "row": row })),
        ),
        pair(
            "rows added and removed",
            || change("AddRows", json!({ "block": table, "rows": [[], []] })),
            |rows| change("RemoveRows", json!({ "block": table, "rows": rows })),
        ),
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
    let on = |kind: &str, field: &FieldId, more: Value| {
        change_of(kind, json!({ "block": table, "field": field }), more)
    };
    let remove = |field: Value| change("RemoveField", json!({ "block": table, "field": field }));
    let mut turns = vec![
        pair(
            "a Field added and removed",
            || {
                let note =
                    json!({ "block": table, "place": "Last", "name": "Note", "kind": "Text" });
                change("AddField", note)
            },
            remove,
        ),
        pair(
            "a Field set up and removed",
            || {
                let stage = json!({ "name": "Stage", "kind": "Select", "several": false, "options": ["Early", "Late"] });
                change("AddFields", json!({ "block": table, "fields": [stage] }))
            },
            remove,
        ),
        pair(
            "an option added and removed",
            || on("AddOption", &status, json!({ "name": "Later", "color": 1 })),
            |option| on("RemoveOption", &status, json!({ "option": option })),
        ),
        same("the same Field renamed", |at| {
            on("RenameField", &date, json!({ "name": format!("Due {at}") }))
        }),
        same("the same option renamed", |at| {
            let named = json!({ "option": options[0], "name": format!("Open {at}"), "color": 1 });
            on("SetOption", &status, named)
        }),
        same("the same formula written", |at| {
            on(
                "SetFieldFormula",
                &formula,
                json!({ "formula": format!("{{{number}}} * {at}") }),
            )
        }),
        same("the same number shown otherwise", |at| {
            let format = NumberFormat {
                decimals: Some((at % 4) as u8),
                ..NumberFormat::default()
            };
            on("SetFieldFormat", &number, json!({ "format": format }))
        }),
        same("the same Field of another kind", |at| {
            on(
                "SetFieldKind",
                &date,
                json!({ "kind": one_of(at, ["Text", "Date"]), "several": false }),
            )
        }),
        same("the same Field for another address", |at| {
            let address = one_of(at, [AddressKind::Url, AddressKind::Email]);
            on("SetFieldAddress", &date, json!({ "address": address }))
        }),
        same("the same Field with several values", |at| {
            on(
                "SetFieldSeveral",
                &status,
                json!({ "several": at.is_multiple_of(2) }),
            )
        }),
        same("the same Field linked elsewhere", |at| {
            on(
                "SetFieldLink",
                &link,
                json!({ "table": one_of(at, [Some(&projects), None]) }),
            )
        }),
        same("the same prefix", |at| {
            on(
                "SetPrefix",
                &ids,
                json!({ "prefix": one_of(at, ["APP", "BUG"]) }),
            )
        }),
        same("the same Table renamed", |at| {
            change(
                "RenameDatabase",
                json!({ "block": table, "name": format!("Tickets {at}") }),
            )
        }),
        same("the same icon of a Table", |at| {
            change(
                "SetTableIcon",
                json!({ "block": table, "icon": one_of(at, ["a", "b"]) }),
            )
        }),
        pair(
            "the same Table protected and not",
            || {
                change(
                    "ProtectTable",
                    json!({ "table": table, "roles": [Template::CanEdit.id()] }),
                )
            },
            |_| change("UnprotectTable", json!({ "table": table })),
        ),
        pair(
            "a Table made and deleted",
            || change("CreateTable", json!({ "area": area, "name": "Ideas" })),
            |table| change("DeleteTable", json!({ "block": table })),
        ),
    ];
    let moved = "the same rows moved to another Table and back";
    let there_and_back = |at: usize, made: Option<&Created>| {
        let [from, to] = one_of(at, [[&table, &projects], [&projects, &table]]);
        let rows = match made {
            Some(Created::Rows(moved)) => moved.clone(),
            _ => vec![rows[6].clone()],
        };
        let with = json!({ "from": from, "rows": rows, "to": to, "fields": [], "apart": false });
        change("MoveRows", with)
    };
    turns.push((moved, Box::new(there_and_back)));
    repeated.all(w, turns);
}
