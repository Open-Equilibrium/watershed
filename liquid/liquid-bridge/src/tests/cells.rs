use super::space::{Space, mutation, query, region, written};
use super::typing::each_ends_typing;
use crate::api::cells::{
    BridgeAnswers, BridgeCellFill, BridgeCellRange, BridgeClipboard, BridgePasteAnswer,
    BridgePasteAnswerKind, BridgePasteMisfit, BridgePasteTarget, BridgeRangeRow, BridgeRangeTable,
    BridgeTypedCell, cells_for_table,
};
use crate::api::database::{BridgeAddressKind, BridgeCellKind, BridgeFieldKind};

fn copied(text: &str) -> BridgeClipboard {
    BridgeClipboard {
        text: Some(text.into()),
        html: None,
        own: None,
    }
}

fn range(table: &str, fields: &[&String], rows: &[&String]) -> BridgeCellRange {
    let rows = rows.iter().map(|&row| BridgeRangeRow {
        table: 0,
        row: row.clone(),
    });
    BridgeCellRange {
        tables: vec![BridgeRangeTable {
            table: table.into(),
            fields: fields.iter().map(|&field| Some(field.clone())).collect(),
        }],
        rows: rows.collect(),
    }
}

#[test]
fn a_range_is_pasted_filled_copied_and_cleared_through_one_call_each() {
    let space = Space::new("range");
    let table = space.table("Invoices");
    let amount = space.field(&table, "Amount", BridgeFieldKind::Number);
    let rows = [space.row(&table), space.row(&table), space.row(&table)];
    let whole = || range(&table, &[&amount], &[&rows[0], &rows[1], &rows[2]]);
    let target = || BridgePasteTarget {
        range: whole(),
        height: 1,
        width: 1,
        grows: true,
        fill: Vec::new(),
    };
    let paste = |text: &str, answers| {
        let pasted = space.paste_cells(copied(text), target(), region(), answers, false);
        pasted.unwrap()
    };
    let held = || {
        let rows = space.find(query!(Rows, block = &table)).rows;
        let cell = |row: crate::api::database::BridgeRow| {
            let cell = row.cells.into_iter().find(|cell| cell.field == amount);
            cell.map(|cell| cell.value.number)
        };
        rows.into_iter().map(cell).collect::<Vec<_>>()
    };
    paste("8\n9", None);
    let asked = paste("1,5\nopen", None).asked.unwrap();
    assert_eq!(asked.questions[0].problem, BridgePasteMisfit::NoNumber);
    assert_eq!((asked.rows, asked.columns, asked.fitting), (2, 1, 1));
    let answers = BridgeAnswers {
        asked: asked.asked,
        answers: vec![BridgePasteAnswer {
            kind: BridgePasteAnswerKind::Empty,
            row: None,
        }],
    };
    let report = paste("1,5\nopen", Some(answers)).report.unwrap();
    assert!(report.applied.is_some());
    assert_eq!(held(), [Some(1.5), None, None]);
    paste("1,5\n2", None);

    let fill = || BridgeCellFill {
        from: range(&table, &[&amount], &[&rows[0], &rows[1]]),
        onto: whole().rows.split_off(2),
        added: 1,
        up: false,
        repeat: false,
        values: Vec::new(),
    };
    let shown = space.fill_shown(fill(), region(), 0, 10).unwrap();
    assert_eq!(shown[1][0].as_ref().unwrap().cell.number, 3.0);
    let filled = space.fill_cells(fill(), region(), None).unwrap();
    assert!(filled.continues);
    assert_eq!(filled.report.unwrap().added, 1);
    assert_eq!(held(), [Some(1.5), Some(2.0), Some(2.5), Some(3.0)]);

    let summary = space.range_summary(whole()).unwrap();
    assert_eq!((summary.cells, summary.sum), (3, Some(6.0)));
    let clipboard = space.copy_cells(whole(), None, region()).unwrap();
    assert_eq!(clipboard.text.as_deref(), Some("1,5\n2\n2,5\n"));
    assert!(cells_for_table(clipboard.clone()).is_some());
    let cut = || space.cut_cells(whole(), region(), clipboard.clone());
    paste("7", None);
    assert!(cut().is_err());
    space.undo().unwrap();
    assert!(cut().unwrap().is_some());
    assert_eq!(space.clear_cells(whole()).unwrap(), None);
    assert_eq!(space.range_summary(whole()).unwrap().sum, None);

    let ids = || {
        let ids = space.row_ids(query!(Rows, block = &table)).unwrap();
        ids.into_iter().map(|row| row.row).collect::<Vec<_>>()
    };
    let before = ids();
    assert_eq!(before[..3], rows);
    assert!(space.rows_dependents(whole()).unwrap().is_empty());
    let one = space.row_ids(query!(Rows, block = &table, row = &rows[1]));
    assert_eq!(one.unwrap()[0].row, rows[1]);
    let one = space.row_ids(query!(Rows, block = &table, row = &rows[1]));
    assert_eq!(one.unwrap().len(), 1);
    space.remove_rows(whole()).unwrap();
    assert_eq!(ids(), before[3..]);
}

#[test]
fn a_new_field_takes_its_kind_from_the_first_value() {
    let space = Space::new("found");
    let table = space.table("Invoices");
    let rows = [space.row(&table), space.row(&table)];
    let field = space.add_found_field(table.clone()).unwrap().field;
    let typed = |row: usize, text: &str| {
        let typed = BridgeTypedCell {
            table: table.clone(),
            row: rows[row].clone(),
            field: field.clone(),
            text: text.into(),
        };
        space.type_found(typed, region()).unwrap().turned
    };
    let read = || {
        let database = space.find(query!(Database, block = &table)).database;
        database.unwrap().fields.pop().unwrap()
    };
    assert_eq!(typed(0, "5 %"), Some(BridgeFieldKind::Number));
    assert!(read().found);
    assert_eq!(typed(1, "none"), Some(BridgeFieldKind::Text));
    let first = space.find(query!(Rows, block = &table)).rows.remove(0);
    assert_eq!(first.cells[0].value, written(BridgeCellKind::Text, "5%"));
    space.make(mutation!(
        SetFieldKind,
        block = &table,
        field = &field,
        field_kind = BridgeFieldKind::Text
    ));
    assert!(!read().found);
}

#[test]
fn an_address_kind_is_found_set_and_chosen() {
    let space = Space::new("addresses");
    let table = space.table("Contacts");
    let rows = [space.row(&table), space.row(&table)];
    let field = space.add_found_field(table.clone()).unwrap().field;
    let read = || {
        let database = space.find(query!(Database, block = &table)).database;
        let field = database.unwrap().fields.pop().unwrap();
        (field.kind, field.address, field.found)
    };
    let text = BridgeFieldKind::Text;
    let typed = |row: usize, value: &str| {
        let typed = BridgeTypedCell {
            table: table.clone(),
            row: rows[row].clone(),
            field: field.clone(),
            text: value.into(),
        };
        let typed = space.type_found(typed, region()).unwrap();
        (typed.turned, typed.address)
    };
    let url = Some(BridgeAddressKind::Url);
    assert_eq!(typed(0, "https://adler.example"), (Some(text), url));
    assert_eq!(typed(1, "www.haas.example"), (None, None));
    assert_eq!(read(), (text, url, true));

    let phone = Some(BridgeAddressKind::Phone);
    let chosen = space.choose_found_kind(table.clone(), field.clone(), text, phone, region());
    chosen.unwrap();
    assert_eq!(read(), (text, phone, false));
    let set = mutation!(SetFieldAddress, block = &table, field = &field);
    assert!(space.apply(set).is_err(), "an address needs its kind");
    space.make(mutation!(
        SetFieldAddress,
        block = &table,
        field = &field,
        address = BridgeAddressKind::Email
    ));
    assert_eq!(read(), (text, Some(BridgeAddressKind::Email), false));
}

#[test]
fn cells_pasted_into_a_page_come_back_as_its_new_table() {
    let space = Space::new("page_cells");
    let clipboard = copied("Name\tDay\nAster\t20.04.2026\n");
    let after = Some(space.view.clone());
    let made = space.paste_table(
        space.page.clone(),
        after,
        "Table".into(),
        cells_for_table(clipboard).unwrap(),
        region(),
    );
    let made = made.unwrap();
    assert_eq!(made.rows, 1);
    let views = space.views();
    assert_eq!(made.applied.view.as_ref(), Some(&views[1].id));
    let database = space.find(query!(Database, block = made.applied.block.unwrap()));
    assert_eq!(
        database.database.unwrap().fields[1].kind,
        BridgeFieldKind::Date
    );
}

#[test]
fn a_call_about_cells_ends_typing_first() {
    let space = Space::new("range-typing");
    let table = space.table("Invoices");
    let amount = space.field(&table, "Amount", BridgeFieldKind::Number);
    let found = space.add_found_field(table.clone()).unwrap().field;
    let rows = [space.row(&table), space.row(&table)];
    let whole = || range(&table, &[&amount], &[&rows[0], &rows[1]]);
    let paste = |text: &str| {
        let target = BridgePasteTarget {
            range: whole(),
            height: 1,
            width: 1,
            grows: true,
            fill: Vec::new(),
        };
        let pasted = space.paste_cells(copied(text), target, region(), None, false);
        pasted.unwrap()
    };
    let fill = || BridgeCellFill {
        from: range(&table, &[&amount], &[&rows[0]]),
        onto: whole().rows.split_off(1),
        added: 0,
        up: false,
        repeat: false,
        values: Vec::new(),
    };
    let copy = || space.copy_cells(whole(), None, region()).unwrap();
    let calls: [(&str, &dyn Fn()); 17] = [
        ("paste", &|| assert!(paste("8\n9").report.is_some())),
        ("asked paste", &|| assert!(paste("open").asked.is_some())),
        ("row ids", &|| {
            let ids = space.row_ids(query!(Rows, block = &table));
            assert_eq!(ids.unwrap().len(), 2);
        }),
        ("summary", &|| {
            assert_eq!(space.range_summary(whole()).unwrap().sum, Some(17.0));
        }),
        ("copy", &|| drop(copy())),
        ("fill preview", &|| {
            assert_eq!(space.fill_shown(fill(), region(), 0, 9).unwrap().len(), 1);
        }),
        ("fill", &|| {
            drop(space.fill_cells(fill(), region(), None).unwrap())
        }),
        ("cut", &|| {
            let cut = space.cut_cells(whole(), region(), copy());
            assert!(cut.unwrap().is_some());
        }),
        ("clear", &|| {
            assert_eq!(space.clear_cells(whole()).unwrap(), None);
        }),
        ("new field", &|| {
            drop(space.add_found_field(table.clone()).unwrap());
        }),
        ("typed value", &|| {
            let typed = BridgeTypedCell {
                table: table.clone(),
                row: rows[0].clone(),
                field: found.clone(),
                text: "5 %".into(),
            };
            assert!(space.type_found(typed, region()).unwrap().applied.is_some());
        }),
        ("chosen kind", &|| {
            let kind = BridgeFieldKind::Text;
            let chosen =
                space.choose_found_kind(table.clone(), found.clone(), kind, None, region());
            chosen.unwrap();
        }),
        ("preview of a kind", &|| {
            let (kind, field) = (BridgeFieldKind::Number, found.clone());
            let told = space.conversion(table.clone(), field, kind, false, region());
            assert_eq!(told.unwrap().fitting, 1);
        }),
        ("changed kind", &|| {
            let (kind, field) = (BridgeFieldKind::Number, found.clone());
            let changed = space.convert_field(table.clone(), field, kind, false, None, region());
            changed.unwrap();
        }),
        ("cells as a Table", &|| {
            let (page, name) = (space.page.clone(), "Table".to_owned());
            let cells = cells_for_table(copied("A\tB\n1\t2\n")).unwrap();
            let made = space.paste_table(page, None, name, cells, region());
            assert_eq!(made.unwrap().rows, 1);
        }),
        ("dependents", &|| {
            assert!(space.rows_dependents(whole()).unwrap().is_empty());
        }),
        ("delete rows", &|| drop(space.remove_rows(whole()).unwrap())),
    ];
    each_ends_typing(&space, &calls);
}
