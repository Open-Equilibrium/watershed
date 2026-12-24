#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    BlockId, Cell, CellFill, CellRange, CellsFilled, Error, FieldId, FieldKind, GroupUnit, Match,
    Mutation, NumberFormat, NumberStyle, Origin, PasteMisfit, PasteReport, Pasted, RangeRow,
    RangeTable, Region, RowId, RowQuery, Sort,
};

struct Sheet {
    w: Workspace,
    table: BlockId,
    field: FieldId,
    rows: Vec<RowId>,
}

fn region() -> Region {
    Region {
        decimal: '.',
        group: ',',
        day_first: false,
        currency: "USD".into(),
        language: "en".into(),
        months: Vec::new(),
    }
}

fn sheet(kind: FieldKind, cells: &[Cell], more: usize) -> Sheet {
    let mut w = workspace();
    let area = area(&mut w, "Private");
    let table = table_in_area(&mut w, &area, "Schedule");
    let field = field(&mut w, &table, "Value", kind);
    let rows: Vec<RowId> = (0..cells.len() + more)
        .map(|_| row(&mut w, &table))
        .collect();
    for (row, cell) in rows.iter().zip(cells) {
        set_cell(&mut w, &table, row, &field, cell.clone());
    }
    Sheet {
        w,
        table,
        field,
        rows,
    }
}

impl Sheet {
    fn row(&self, at: usize) -> RangeRow {
        RangeRow {
            table: 0,
            row: self.rows[at].clone(),
        }
    }

    fn down(&self, selected: usize) -> CellFill {
        CellFill {
            from: CellRange {
                tables: vec![RangeTable {
                    table: self.table.clone(),
                    fields: vec![Some(self.field.clone())],
                }],
                rows: (0..selected).map(|at| self.row(at)).collect(),
            },
            onto: (selected..self.rows.len()).map(|at| self.row(at)).collect(),
            added: 0,
            up: false,
            repeat: false,
            values: Vec::new(),
        }
    }

    fn fill(&mut self, fill: &CellFill) -> (bool, PasteReport) {
        let filled = self
            .w
            .fill_cells(owner(), Origin::Ui, fill, &region(), None)
            .unwrap();
        match filled {
            CellsFilled {
                continues,
                written: Pasted::Written(report),
            } => (continues, *report),
            asked => panic!("{asked:?}"),
        }
    }

    fn cells(&mut self) -> Vec<Cell> {
        let rows = self.w.rows(&self.table, &all()).unwrap().rows;
        let cell = |row: &liquid_core::Row| row.cell(&self.field).cloned();
        rows.iter()
            .map(|row| cell(row).unwrap_or(Cell::Empty))
            .collect()
    }
}

fn days(days: &[&str]) -> Vec<Cell> {
    days.iter().map(|day| Cell::Date((*day).into())).collect()
}

fn numbers(numbers: &[f64]) -> Vec<Cell> {
    numbers.iter().copied().map(Cell::Number).collect()
}

#[test]
fn days_and_numbers_in_even_steps_go_on_and_all_else_repeats() {
    let text = |text: &str| Cell::Text(text.into());
    let cases = [
        (
            FieldKind::Date,
            days(&["2026-02-27"]),
            days(&["2026-02-28", "2026-03-01"]),
            true,
        ),
        (
            FieldKind::Date,
            days(&["2026-04-01", "2026-04-08"]),
            days(&["2026-04-15", "2026-04-22"]),
            true,
        ),
        (
            FieldKind::Date,
            days(&["2025-12-31", "2026-01-31"]),
            days(&["2026-02-28", "2026-03-31", "2026-04-30"]),
            true,
        ),
        (
            FieldKind::Date,
            days(&["2026-01-30", "2026-02-28"]),
            days(&["2026-03-30", "2026-04-30"]),
            true,
        ),
        (
            FieldKind::Date,
            days(&["2024-02-29", "2023-02-28"]),
            days(&["2022-02-28", "2021-02-28", "2020-02-29"]),
            true,
        ),
        (
            FieldKind::Date,
            days(&["2026-04-01", "2026-04-02", "2026-04-09"]),
            days(&["2026-04-01", "2026-04-02"]),
            false,
        ),
        (
            FieldKind::Date,
            days(&["9999-12-31"]),
            vec![Cell::Empty; 2],
            true,
        ),
        (
            FieldKind::Number,
            numbers(&[7.0]),
            numbers(&[7.0, 7.0]),
            false,
        ),
        (
            FieldKind::Number,
            numbers(&[0.1, 0.2]),
            numbers(&[0.3, 0.4, 0.5]),
            true,
        ),
        (
            FieldKind::Number,
            numbers(&[120.0, 110.0, 100.0]),
            numbers(&[90.0, 80.0]),
            true,
        ),
        (
            FieldKind::Number,
            numbers(&[1.0, 2.0, 4.0]),
            numbers(&[1.0, 2.0, 4.0, 1.0]),
            false,
        ),
        (
            FieldKind::Text,
            vec![text("Item 1"), text("Item 2")],
            vec![text("Item 1"), text("Item 2"), text("Item 1")],
            false,
        ),
        (
            FieldKind::Checkbox,
            vec![Cell::Checkbox(true)],
            vec![Cell::Checkbox(true)],
            false,
        ),
    ];
    for (kind, given, wanted, continues) in cases {
        let mut s = sheet(kind, &given, wanted.len());
        let fill = s.down(given.len());
        let before = s.cells();
        let shown = s.w.fill_shown(&fill, &region(), 0, 500).unwrap();
        let shown = shown.into_iter().map(|mut row| row.remove(0).unwrap().cell);
        assert_eq!(shown.collect::<Vec<_>>(), wanted);
        let (went_on, report) = s.fill(&fill);
        assert_eq!(went_on, continues, "{given:?}");
        assert_eq!(report.rows, wanted.len());
        assert_eq!(s.cells(), [given.clone(), wanted.clone()].concat());
        let changes = wanted.iter().any(|cell| *cell != Cell::Empty);
        assert_eq!(report.applied.is_some(), changes);
        if changes {
            s.w.undo(&owner()).unwrap().unwrap();
        }
        assert_eq!(s.cells(), before);
    }
}

#[test]
fn a_fill_can_repeat_go_up_and_add_rows() {
    let mut s = sheet(FieldKind::Number, &numbers(&[10.0, 20.0]), 3);
    let fill = CellFill {
        repeat: true,
        ..s.down(2)
    };
    s.fill(&fill);
    assert_eq!(s.cells(), numbers(&[10.0, 20.0, 10.0, 20.0, 10.0]));

    let mut from = s.down(2);
    from.from.rows = vec![s.row(3), s.row(4)];
    let up = CellFill {
        onto: vec![s.row(2), s.row(1), s.row(0)],
        up: true,
        ..from
    };
    s.fill(&up);
    assert_eq!(s.cells(), numbers(&[50.0, 40.0, 30.0, 20.0, 10.0]));
    s.fill(&CellFill {
        repeat: true,
        ..up.clone()
    });
    assert_eq!(s.cells(), numbers(&[10.0, 20.0, 10.0, 20.0, 10.0]));
    let above = CellFill { added: 1, ..up };
    let refused = s.w.fill_cells(owner(), Origin::Ui, &above, &region(), None);
    assert_eq!(refused, Err(Error::OutOfRange));

    let title = s.w.database(&s.table).unwrap().unwrap().fields[0]
        .id
        .clone();
    let mut fill = s.down(5);
    fill.from.rows.drain(..3);
    fill.added = 2;
    fill.values = vec![(title.clone(), Cell::Text("mine".into()))];
    let (_, report) = s.fill(&fill);
    assert_eq!((report.changed, report.added), (0, 2));
    assert_eq!(s.cells()[3..], numbers(&[20.0, 10.0, 0.0, -10.0]));
    let rows = s.w.rows(&s.table, &all()).unwrap().rows;
    assert_eq!(rows[6].cell(&title), Some(&Cell::Text("mine".into())));
}

#[test]
fn a_field_that_fills_itself_stays_and_shows_nothing_coming() {
    let mut s = sheet(FieldKind::Number, &numbers(&[1.0, 2.0]), 1);
    let id = give_ids(&mut s.w, &s.table, "INV");
    let mut fill = s.down(2);
    fill.from.tables[0].fields.insert(0, Some(id.clone()));
    let shown = s.w.fill_shown(&fill, &region(), 0, 1).unwrap();
    assert_eq!(shown[0][0], None);
    assert!(shown[0][1].is_some());
    let before = s.w.rows(&s.table, &all()).unwrap().rows;
    s.fill(&fill);
    let after = s.w.rows(&s.table, &all()).unwrap().rows;
    assert_eq!(after[2].cell(&id), before[2].cell(&id));
    assert_eq!(s.cells(), numbers(&[1.0, 2.0, 3.0]));
}

#[test]
fn the_ids_of_a_view_are_those_of_its_rows() {
    let mut s = sheet(FieldKind::Number, &numbers(&[3.0, 1.0, 2.0, 1.0]), 1);
    let formula = field(&mut s.w, &s.table, "Twice", FieldKind::Formula);
    let set = Mutation::SetFieldFormula {
        block: s.table.clone(),
        field: formula.clone(),
        formula: "Value * 2".into(),
    };
    apply(&mut s.w, set).unwrap();
    let title = s.w.database(&s.table).unwrap().unwrap().fields[0]
        .id
        .clone();
    let row = s.rows[2].clone();
    set_cell(&mut s.w, &s.table, &row, &title, Cell::Text("Aster".into()));
    let sorted = |field: &FieldId| {
        vec![Sort {
            field: field.clone(),
            descending: true,
        }]
    };
    let queries = [
        all(),
        RowQuery {
            sorts: sorted(&s.field),
            start: 1,
            limit: 2,
            ..all()
        },
        RowQuery {
            sorts: sorted(&formula),
            ..all()
        },
        RowQuery {
            within: vec![liquid_core::Filter {
                field: s.field.clone(),
                matches: Match::Is(Cell::Number(1.0)),
            }],
            unit: GroupUnit::Day,
            ..all()
        },
        RowQuery {
            search: Some("aster".into()),
            ..all()
        },
    ];
    for query in queries {
        let rows = s.w.rows(&s.table, &query).unwrap().rows;
        let ids: Vec<RowId> = rows.into_iter().map(|row| row.id).collect();
        assert!(!ids.is_empty());
        assert_eq!(s.w.row_ids(&s.table, &query).unwrap(), ids);
    }
}

#[test]
fn a_row_named_twice_is_filled_once_and_adds_no_other() {
    let mut s = sheet(FieldKind::Number, &numbers(&[1.0, 2.0]), 1);
    let fill = CellFill {
        onto: vec![s.row(2), s.row(2)],
        added: 1,
        ..s.down(2)
    };
    let shown = s.w.fill_shown(&fill, &region(), 0, 500).unwrap();
    let shown = shown.into_iter().flatten().map(|it| it.unwrap().cell);
    assert_eq!(shown.collect::<Vec<_>>(), numbers(&[3.0, 4.0]));
    let (_, report) = s.fill(&fill);
    assert_eq!((report.changed, report.added), (1, 1));
    assert_eq!(s.cells(), numbers(&[1.0, 2.0, 3.0, 4.0]));
}

#[test]
fn the_coming_values_show_only_where_they_will_be_written() {
    let mut s = sheet(FieldKind::Number, &numbers(&[1.0]), 0);
    let area = area(&mut s.w, "Sales");
    let other = table_in_area(&mut s.w, &area, "Offers");
    let twice = field(&mut s.w, &other, "Twice", FieldKind::Formula);
    let there = row(&mut s.w, &other);
    let mut fill = s.down(1);
    fill.from.tables[0].fields.push(Some(s.field.clone()));
    fill.from.tables.push(RangeTable {
        table: other,
        fields: vec![Some(twice), None],
    });
    fill.onto = vec![RangeRow {
        table: 1,
        row: there,
    }];
    let shown = s.w.fill_shown(&fill, &region(), 0, 500).unwrap();
    assert_eq!(shown, [[None, None]]);
}

#[test]
fn a_far_step_reaches_a_number_that_still_fits() {
    let given = numbers(&[-1.5e308, -0.5e308]);
    let mut s = sheet(FieldKind::Number, &given, 1);
    let fill = s.down(2);
    s.fill(&fill);
    let Cell::Number(third) = s.cells()[2] else {
        panic!("a number")
    };
    assert!((third - 0.5e308).abs() < 1e294, "{third}");
}

fn currency(w: &mut Workspace, table: &BlockId, field: &FieldId, code: &str) {
    let format = Mutation::SetFieldFormat {
        block: table.clone(),
        field: field.clone(),
        format: NumberFormat {
            style: NumberStyle::Currency(code.into()),
            ..NumberFormat::default()
        },
    };
    apply(w, format).unwrap();
}

#[test]
fn values_filled_into_a_field_of_another_kind_keep_what_they_say_or_are_asked_about() {
    let amounts = numbers(&[1.25, 3.456]);
    let days = days(&["2026-04-01", "2026-04-02"]);
    let text = |text: &str| Some(Cell::Text(text.into()));
    let cases = [
        (&amounts, false, FieldKind::Text, text("€5.662")),
        (&amounts, true, FieldKind::Text, text("€1.25")),
        (&amounts, false, FieldKind::Number, None),
        (&amounts, true, FieldKind::Number, None),
        (&days, false, FieldKind::Text, text("2026-04-03")),
        (&days, true, FieldKind::Text, text("2026-04-01")),
    ];
    for (given, repeat, kind, wanted) in cases {
        let from = match given[0] {
            Cell::Date(_) => FieldKind::Date,
            _ => FieldKind::Number,
        };
        let mut s = sheet(from, given, 0);
        if from == FieldKind::Number {
            currency(&mut s.w, &s.table, &s.field, "EUR");
        }
        let area = area(&mut s.w, "Sales");
        let other = table_in_area(&mut s.w, &area, "Offers");
        let there = field(&mut s.w, &other, "There", kind);
        if kind == FieldKind::Number {
            currency(&mut s.w, &other, &there, "USD");
        }
        let mut fill = s.down(2);
        fill.repeat = repeat;
        fill.onto = vec![RangeRow {
            table: 1,
            row: row(&mut s.w, &other),
        }];
        fill.from.tables.push(RangeTable {
            table: other.clone(),
            fields: vec![Some(there.clone())],
        });
        let told = format!("{given:?} {repeat} into {kind:?}");
        let shown = s.w.fill_shown(&fill, &region(), 0, 9).unwrap().remove(0);
        let shown = shown[0].clone().unwrap();
        let filled = s.w.fill_cells(owner(), Origin::Ui, &fill, &region(), None);
        match filled.unwrap().written {
            Pasted::Asked { questions, .. } => {
                assert_eq!(questions[0].problem, PasteMisfit::OtherCurrency, "{told}");
                assert_eq!((wanted, shown.cell), (None, Cell::Empty), "{told}");
                assert_eq!([shown.text], questions[0].examples[..], "{told}");
            }
            Pasted::Written(_) => {
                let rows = s.w.rows(&other, &all()).unwrap().rows;
                assert_eq!(rows[0].cell(&there).cloned(), wanted, "{told}");
                assert_eq!(Some(Cell::Text(shown.text)), wanted, "{told}");
            }
        }
    }
}
