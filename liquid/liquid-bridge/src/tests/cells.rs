use super::space::{Space, query, region};
use super::typing::each_ends_typing;
use super::workspace::typed;
use crate::api::cells::{
    BridgeAnswers, BridgeCellFill, BridgeCellRange, BridgeClipboard, BridgePasteAnswer,
    BridgePasteAnswerKind, BridgePasteMisfit, BridgePasteTarget, BridgeRangeRow, BridgeRangeTable,
    BridgeTypedCell, cells_for_table,
};
use crate::given::given;
use liquid_core::{AddressKind, FieldKind, RevertKind};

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
        version: 0,
        queries: vec![],
        rows: rows.collect(),
    }
}

#[test]
fn a_range_is_pasted_filled_copied_and_cleared_through_one_call_each() {
    let space = Space::new("range");
    let table = space.table("Invoices");
    let amount = space.field(&table, "Amount", FieldKind::Number);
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
        let ids = space.row_ids(vec![query!(Rows, block = &table)]).unwrap();
        ids.into_iter().map(|row| row.row).collect::<Vec<_>>()
    };
    let before = ids();
    assert_eq!(before[..3], rows);
    assert!(space.rows_dependents(whole()).unwrap().is_empty());
    let one = space.row_ids(vec![query!(Rows, block = &table, row = &rows[1])]);
    let one = one.unwrap();
    assert_eq!((one.len(), &one[0].row), (1, &rows[1]));
    space.remove_rows(whole(), vec![]).unwrap();
    assert_eq!(ids(), before[3..]);
}

#[test]
fn a_large_paste_checks_only_the_cells_it_will_replace() {
    let space = Space::new("range-writers");
    let table = space.table("Invoices");
    let amount = space.field(&table, "Amount", FieldKind::Number);
    let tax = space.field(&table, "Tax", FieldKind::Number);
    let row = space.row(&table);
    let version = space.find(query!(Rows, block = &table)).revision;
    let target = |fields: &[&String]| BridgePasteTarget {
        range: BridgeCellRange {
            version,
            ..range(&table, fields, &[&row])
        },
        height: 1,
        width: 1,
        grows: true,
        fill: Vec::new(),
    };
    let other = space.door().open().unwrap();
    let outside = |field| {
        let mut to = target(&[field]);
        to.range.version = 0;
        other
            .paste_cells(copied("7"), to, region(), None, true)
            .unwrap();
    };
    let paste = || {
        space.paste_cells(
            copied(&"5\n".repeat(65)),
            target(&[&amount, &tax]),
            region(),
            None,
            true,
        )
    };
    outside(&tax);
    assert!(paste().unwrap().report.is_some());
    outside(&amount);
    assert!(paste().is_err());
    let shown = space
        .range_summary(range(&table, &[&amount, &tax], &[&row]))
        .unwrap();
    assert_eq!(shown.sum, Some(14.0));
}

#[test]
fn a_call_about_cells_ends_typing_first() {
    let space = Space::new("range-typing");
    let table = space.table("Invoices");
    let amount = space.field(&table, "Amount", FieldKind::Number);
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
    let detected = || {
        let database = space.find(query!(Database, block = &table)).database;
        let mut fields = database.unwrap().fields.into_iter();
        let field = fields.find(|field| field.id == found).unwrap();
        (field.address, field.found)
    };
    let calls: [(&str, &dyn Fn()); 11] = [
        ("paste", &|| assert!(paste("8\n9").report.is_some())),
        ("asked paste", &|| assert!(paste("open").asked.is_some())),
        ("row ids", &|| {
            let ids = space.row_ids(vec![query!(Rows, block = &table)]);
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
                version: 0,
                table: table.clone(),
                row: rows[0].clone(),
                field: found.clone(),
                text: "5 %".into(),
            };
            assert!(space.type_found(typed, region()).unwrap().applied.is_some());
        }),
    ];
    each_ends_typing(&space, &calls);
    assert_eq!(detected(), (None, true));
    let phone = Some(AddressKind::Phone);
    each_ends_typing(
        &space,
        &[("chosen kind", &|| {
            let kind = FieldKind::Text;
            let chosen =
                space.choose_found_kind(table.clone(), found.clone(), kind, phone, region(), None);
            chosen.unwrap();
        })],
    );
    assert_eq!(detected(), (phone, false));
    let calls: [(&str, &dyn Fn()); 5] = [
        ("preview of a kind", &|| {
            let (kind, field) = (FieldKind::Number, found.clone());
            let told = space.conversion(table.clone(), field, kind, false, region());
            assert_eq!(told.unwrap().fitting, 1);
        }),
        ("changed kind", &|| {
            let (kind, field) = (FieldKind::Number, found.clone());
            let changed = space.convert_field(table.clone(), field, kind, false, None, region());
            changed.unwrap();
        }),
        ("cells as a Table", &|| {
            let (page, name) = (space.page.clone(), "Table".to_owned());
            let cells = cells_for_table(copied("A\tB\n1\t2\n")).unwrap();
            let made = space.paste_table(page, None, None, name, cells, region());
            assert_eq!(made.unwrap().rows, 1);
        }),
        ("dependents", &|| {
            assert!(space.rows_dependents(whole()).unwrap().is_empty());
        }),
        ("delete rows", &|| {
            drop(space.remove_rows(whole(), vec![]).unwrap())
        }),
    ];
    each_ends_typing(&space, &calls);

    let (page, after) = (space.page.clone(), Some(space.view.clone()));
    let cells = cells_for_table(copied("A\tB\n1\t2\n")).unwrap();
    let made = space.paste_table(page, after, None, "After".into(), cells, region());
    assert!(made.unwrap().applied.view.is_some());
}

#[test]
fn an_edit_while_rows_are_being_removed_survives_without_a_partial_deletion() {
    let space = Space::new("deleting-rows");
    let table = space.table("Orders");
    let rows = [space.row(&table), space.row(&table)];
    let selected = range(&table, &[], &[&rows[0], &rows[1]]).to_core().unwrap();
    let shown = || space.find(query!(Rows, block = &table)).rows.len();
    let canceled = space.large_with(Some(Default::default()), |w, owner| {
        let removed = w.remove_rows(owner.clone(), liquid_core::Origin::Ui, &selected, &[])?;
        space.stop_change();
        Ok((Some(removed), ()))
    });
    assert!(canceled.is_err());
    assert_eq!(shown(), 2);
    let (sent, received) = std::sync::mpsc::channel();
    let mut attempts = 0;
    std::thread::scope(|scope| {
        let change = space.large_with(Some(Default::default()), |w, owner| {
            let removed = w.remove_rows(owner.clone(), liquid_core::Origin::Ui, &selected, &[])?;
            attempts += 1;
            if attempts == 1 {
                scope.spawn(|| {
                    assert_eq!(shown(), 2);
                    space.row(&table);
                    sent.send(()).unwrap();
                });
                received
                    .recv_timeout(std::time::Duration::from_secs(5))
                    .unwrap();
            }
            Ok((Some(removed), ()))
        });
        change.unwrap();
    });
    assert_eq!(attempts, 2);
    assert_eq!(shown(), 1);
    space.undo().unwrap();
    assert_eq!(shown(), 3);
}

#[test]
fn typing_elsewhere_does_not_start_a_large_revert_of_a_table_again() {
    let space = Space::new("revert-once");
    let block: liquid_core::BlockId = given(&space.table("Orders"), "table").unwrap();
    let rows = (0..200).map(|_| Vec::new()).collect();
    let add = liquid_core::Mutation::AddRows {
        block: block.clone(),
        rows,
    };
    space.done(add).unwrap();
    let add = liquid_core::Mutation::AddField {
        block,
        place: liquid_core::Place::Last,
        name: "Later".into(),
        kind: liquid_core::FieldKind::Text,
    };
    let added = space.done(add).unwrap().action;
    let mut attempts = 0;
    let large = Some(Default::default());
    let done = space.large_with(large, |workspace, owner| {
        let done = workspace.revert(owner, std::slice::from_ref(&added))?;
        attempts += 1;
        std::thread::scope(|scope| {
            let typed = typed(&space.page, &space.block, 10, " typed");
            scope.spawn(|| space.make(typed));
        });
        Ok((Some(done), ()))
    });
    done.unwrap();
    assert_eq!(attempts, 1);
    assert_eq!(space.text(&space.block).concat(), "Five days typed");
}

#[test]
fn a_row_named_while_a_large_revert_unlinks_it_is_not_found_where_it_was_linked() {
    use liquid_core::{BlockId, Cell, FieldId, Mutation, RowId};
    let space = Space::new("revert-link");
    let (people, orders) = (space.table("People"), space.table("Orders"));
    let first = space.with_core(|core| core.database(&BlockId::parse(&people).unwrap()));
    let first = first.unwrap().unwrap().unwrap().fields[0].id.to_string();
    let buyer = space.field(&orders, "Buyer", FieldKind::Link);
    let (person, order) = (space.row(&people), space.row(&orders));
    let set = |table: &str, row: &str, field: &str, value| Mutation::SetCell {
        block: BlockId::parse(table).unwrap(),
        row: RowId::parse(row).unwrap(),
        field: FieldId::parse(field).unwrap(),
        value,
    };
    let link = Mutation::SetFieldLink {
        block: BlockId::parse(&orders).unwrap(),
        field: FieldId::parse(&buyer).unwrap(),
        table: Some(BlockId::parse(&people).unwrap()),
    };
    let linked = space.done(link).unwrap();
    let chosen = Cell::Links(vec![RowId::parse(&person).unwrap()]);
    space.done(set(&orders, &order, &buyer, chosen)).unwrap();
    let mut name = Some(set(&people, &person, &first, Cell::Text("Maria".into())));
    let large = Some(Default::default());
    let done = space.large_with(large, |workspace, owner| {
        let done = workspace.revert(owner, std::slice::from_ref(&linked.action))?;
        if let Some(name) = name.take() {
            space.done(name).unwrap();
        }
        Ok((Some(done), ()))
    });
    done.unwrap();
    let found = space.with_core(|core| core.search("Maria", liquid_core::Found::Row, 9));
    let found = found.unwrap().unwrap();
    assert!(found.iter().any(|hit| hit.id.starts_with(&people)));
    assert!(!found.iter().any(|hit| hit.id.starts_with(&orders)));
}

#[test]
fn a_large_undo_redo_or_revert_keeps_its_change_while_a_person_goes_on() {
    for kind in [RevertKind::Undo, RevertKind::Redo, RevertKind::Revert] {
        let space = Space::new("chosen-once");
        let table = space.table("Orders");
        let rows = (0..200).map(|_| Vec::new()).collect();
        let block = given(&table, "table").unwrap();
        let added = space.done(liquid_core::Mutation::AddRows { block, rows });
        let added = added.unwrap().action;
        if kind == RevertKind::Redo {
            space.undo().unwrap();
        }
        let ids = if kind == RevertKind::Revert {
            vec![added]
        } else {
            vec![]
        };
        let mut attempts = 0;
        std::thread::scope(|scope| {
            let done = space.history_step(kind, &ids, |_, _| {
                attempts += 1;
                if attempts == 1 {
                    let (sent, received) = std::sync::mpsc::channel();
                    let space = &space;
                    let table = &table;
                    scope.spawn(move || {
                        space.row(table);
                        space.make(typed(&space.page, &space.block, 10, " typed"));
                        sent.send(()).unwrap();
                    });
                    received
                        .recv_timeout(std::time::Duration::from_secs(5))
                        .unwrap();
                }
            });
            done.unwrap();
        });
        assert_eq!(attempts, 2);
        assert_eq!(space.text(&space.block).concat(), "Five days typed");
        let left = space.find(query!(Rows, block = &table)).count;
        assert_eq!(left, if kind == RevertKind::Redo { 201 } else { 1 });
    }
}
