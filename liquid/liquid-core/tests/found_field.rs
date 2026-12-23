#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    BlockId, Cell, Error, Field, FieldChange, FieldId, FieldKind, Mutation, NewOption,
    NumberFormat, NumberStyle, OptionId, Origin, Region, RowChange, RowId, TableChange, Typed,
    TypedCell,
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

fn sheet() -> Sheet {
    let mut w = workspace();
    let area = area(&mut w, "Private");
    let table = table_in_area(&mut w, &area, "Invoices");
    field(&mut w, &table, "Amount", FieldKind::Number);
    let rows = (0..3).map(|_| row(&mut w, &table)).collect();
    let made = w.add_found_field(owner(), Origin::Ui, &table).unwrap();
    assert_eq!(made.name, "Column 3");
    Sheet {
        w,
        table,
        field: made.field,
        rows,
    }
}

impl Sheet {
    fn read(&mut self) -> Field {
        let database = self.w.database(&self.table).unwrap().unwrap();
        let mut fields = database.fields.into_iter();
        fields.find(|field| field.id == self.field).unwrap()
    }

    fn typed(&mut self, row: usize, text: &str) -> Result<Typed, Error> {
        let typed = TypedCell {
            table: self.table.clone(),
            row: self.rows[row].clone(),
            field: self.field.clone(),
            text: text.into(),
        };
        self.w.type_found(owner(), Origin::Ui, &typed, &region())
    }

    fn kind(&mut self, row: usize, text: &str) -> Option<FieldKind> {
        let turned = self.typed(row, text).unwrap().turned;
        turned.map(|(kind, _)| kind)
    }

    fn cells(&mut self) -> Vec<Option<Cell>> {
        let rows = self.w.rows(&self.table, &all()).unwrap().rows;
        rows.iter()
            .map(|row| row.cell(&self.field).cloned())
            .collect()
    }
}

#[test]
fn the_first_value_gives_the_kind_and_one_that_does_not_fit_makes_it_text() {
    let mut s = sheet();
    let five = s.typed(0, "5%").unwrap();
    assert!(five.first);
    let turned = five.turned.unwrap();
    assert_eq!(turned.0, FieldKind::Number);
    assert_eq!(turned.1.style, NumberStyle::Percent);
    assert_eq!(s.cells()[0], Some(Cell::Number(0.05)));

    let seven = s.typed(1, "7%").unwrap();
    assert_eq!((seven.turned, seven.first), (None, false));
    assert_eq!(s.kind(2, "none"), Some(FieldKind::Text));
    let text = |text: &str| Some(Cell::Text(text.into()));
    assert_eq!(s.cells(), [text("5%"), text("7%"), text("none")]);
    assert_eq!(s.kind(2, "5"), None);
    assert_eq!(s.cells()[2], text("5"));

    s.w.undo(&owner()).unwrap();
    s.w.undo(&owner()).unwrap();
    assert_eq!(s.read().kind, FieldKind::Number);
    assert_eq!(
        s.cells(),
        [Some(Cell::Number(0.05)), Some(Cell::Number(0.07)), None]
    );
}

#[test]
fn a_lone_value_can_give_another_kind_until_there_is_a_second_one() {
    let mut s = sheet();
    assert_eq!(s.kind(0, "2026-04-03"), Some(FieldKind::Date));
    assert_eq!(s.kind(0, "yes"), Some(FieldKind::Checkbox));
    assert_eq!(s.cells()[0], Some(Cell::Checkbox(true)));
    assert_eq!(s.kind(0, "Aster"), Some(FieldKind::Text));
    assert_eq!(s.kind(0, ""), None);
    assert_eq!(s.cells(), [None, None, None]);
    assert_eq!(s.kind(1, "$5"), Some(FieldKind::Number));
    assert_eq!(s.read().format.style, NumberStyle::Currency("USD".into()));
}

#[test]
fn a_number_of_another_currency_does_not_fit() {
    let mut s = sheet();
    s.typed(0, "$5").unwrap();
    assert_eq!(s.kind(1, "7"), None);
    assert_eq!(s.cells()[1], Some(Cell::Number(7.0)));
    assert_eq!(s.kind(2, "€8"), Some(FieldKind::Text));
}

#[test]
fn an_equals_sign_first_makes_a_formula_for_every_row() {
    let mut s = sheet();
    s.typed(0, "7").unwrap();
    assert!(s.typed(0, "= Amount * (").is_err());
    assert_eq!(s.kind(0, "= Amount * 2"), Some(FieldKind::Formula));
    let rows = s.w.rows(&s.table, &all()).unwrap().rows;
    assert!(rows.iter().all(|row| row.cell(&s.field).is_none()));
    assert!(
        rows.iter()
            .all(|row| row.computed.iter().any(|(field, _)| *field == s.field))
    );
    s.w.undo(&owner()).unwrap();
    assert_eq!(s.cells()[0], Some(Cell::Number(7.0)));

    s.typed(1, "8").unwrap();
    assert_eq!(s.kind(0, "= Amount * 2"), Some(FieldKind::Text));
}

#[test]
fn a_typed_formula_finds_the_fields_it_names() {
    let mut s = sheet();
    let table = s.table.clone();
    let amount = field(&mut s.w, &table, "Net amount", FieldKind::Number);
    let sum = field(&mut s.w, &table, "Sum", FieldKind::Number);
    for (typed, kept) in [
        ("= net AMOUNT*2", format!("{{{amount}}}*2")),
        (
            "=SUM(Net amount, Sum)",
            format!("SUM({{{amount}}}, {{{sum}}})"),
        ),
        ("= \"Net amount\" & Sums", "\"Net amount\" & Sums".into()),
    ] {
        assert_eq!(s.kind(0, typed), Some(FieldKind::Formula));
        assert_eq!(s.read().formula, kept);
        s.w.undo(&owner()).unwrap();
    }
    for name in ["-", "- 2"] {
        field(&mut s.w, &s.table.clone(), name, FieldKind::Number);
    }
    s.kind(0, "= 1 - 2");
    assert_eq!(s.read().formula, "1 - 2");
}

#[test]
fn a_chosen_kind_no_longer_turns() {
    let chosen: [fn(BlockId, FieldId) -> Mutation; 2] = [
        |block, field| Mutation::SetFieldKind {
            block,
            field,
            kind: FieldKind::Number,
            several: false,
        },
        |block, field| Mutation::SetFieldFormat {
            block,
            field,
            format: NumberFormat::default(),
        },
    ];
    for choose in chosen {
        let mut s = sheet();
        s.typed(0, "5").unwrap();
        assert!(s.read().found);
        let choice = choose(s.table.clone(), s.field.clone());
        apply(&mut s.w, choice).unwrap();
        assert!(!s.read().found);
        assert_eq!(s.typed(1, "none"), Err(Error::WrongKind));
        assert_eq!(s.cells()[0], Some(Cell::Number(5.0)));
    }
}

#[test]
fn a_person_may_choose_any_kind_and_then_it_stays() {
    for kind in [
        FieldKind::Text,
        FieldKind::Select,
        FieldKind::Link,
        FieldKind::File,
        FieldKind::Button,
        FieldKind::Formula,
    ] {
        let mut s = sheet();
        s.typed(0, "Aster").unwrap();
        let (table, field) = (s.table.clone(), s.field.clone());
        s.w.choose_found_kind(owner(), Origin::Ui, &table, &field, kind)
            .unwrap();
        assert_eq!((s.read().kind, s.read().found), (kind, false));
        let kept = matches!(kind, FieldKind::Text | FieldKind::Select);
        assert_eq!(s.cells()[0].is_some(), kept, "{kind:?}");
        let again =
            s.w.choose_found_kind(owner(), Origin::Ui, &table, &field, FieldKind::Text);
        assert_eq!(again, Err(Error::WrongKind));
        s.w.undo(&owner()).unwrap().unwrap();
        assert_eq!((s.read().kind, s.read().found), (FieldKind::Text, true));
        assert_eq!(s.cells()[0], Some(Cell::Text("Aster".into())));
    }
}

const KINDS: [(FieldKind, bool, &str); 10] = [
    (FieldKind::Text, false, "Aster"),
    (FieldKind::Number, false, "5"),
    (FieldKind::Date, false, "2026-05-02"),
    (FieldKind::Checkbox, false, "true"),
    (FieldKind::Select, false, "Open"),
    (FieldKind::Select, true, "Open, Paid"),
    (FieldKind::Link, false, "Aster"),
    (FieldKind::Link, true, "Aster, Birch"),
    (FieldKind::Formula, false, "6"),
    (FieldKind::File, false, ""),
];

fn found(kind: FieldKind, several: bool) -> Sheet {
    let mut s = sheet();
    if kind == FieldKind::Formula {
        s.typed(0, "=2*3").unwrap();
        return s;
    }
    let area = area(&mut s.w, "Sales");
    let customers = table_in_area(&mut s.w, &area, "Customers");
    let name = s.w.database(&customers).unwrap().unwrap().fields[0]
        .id
        .clone();
    let linked = ["Aster", "Birch"].map(|text| {
        let added = row(&mut s.w, &customers);
        let text = Cell::Text(text.into());
        set_cell(&mut s.w, &customers, &added, &name, text);
        added
    });
    s.field = FieldId::new().unwrap();
    let options = ["Open", "Paid"].map(|name| NewOption {
        field: s.field.clone(),
        option: OptionId::new().unwrap(),
        name: name.into(),
        color: 0,
    });
    let held = if several { 2 } else { 1 };
    let ids: Vec<OptionId> = options.iter().map(|it| it.option.clone()).collect();
    let cell = match kind {
        FieldKind::Number => Cell::Number(5.0),
        FieldKind::Date => Cell::Date("2026-05-02".into()),
        FieldKind::Checkbox => Cell::Checkbox(true),
        FieldKind::File => Cell::Files(vec![file(&mut s.w, "tax.txt")]),
        FieldKind::Select if several => Cell::Options(ids),
        FieldKind::Select => Cell::Select(ids[0].clone()),
        FieldKind::Link => Cell::Links(linked[..held].to_vec()),
        _ => Cell::Text("Aster".into()),
    };
    let field = FieldChange {
        field: s.field.clone(),
        added: true,
        name: "Found".into(),
        kind,
        several,
        format: NumberFormat::default(),
        link: (kind == FieldKind::Link).then_some(customers),
        formula: String::new(),
        found: true,
    };
    let table = TableChange {
        fields: vec![field],
        options: match kind {
            FieldKind::Select => options.to_vec(),
            _ => Vec::new(),
        },
        rows: vec![RowChange {
            row: s.rows[0].clone(),
            added: false,
            cells: vec![(s.field.clone(), cell)],
        }],
        ..TableChange::of(s.table.clone())
    };
    let tables = vec![table];
    apply(&mut s.w, Mutation::ChangeTables { tables }).unwrap();
    s
}

#[test]
fn every_found_kind_turns_into_every_kind_a_person_chooses() {
    let more = [(FieldKind::Button, false, "")];
    for (from, several, text) in KINDS {
        for (to, ..) in KINDS.into_iter().chain(more) {
            let mut s = found(from, several);
            let before = (s.read(), s.cells());
            let (table, field) = (s.table.clone(), s.field.clone());
            let told = format!("{from:?} {several} to {to:?}");
            s.w.choose_found_kind(owner(), Origin::Ui, &table, &field, to)
                .unwrap_or_else(|error| panic!("{told}: {error:?}"));
            let now = s.read();
            if from == to {
                let chosen = Field {
                    found: false,
                    ..before.0.clone()
                };
                assert_eq!((now, s.cells()), (chosen, before.1.clone()), "{told}");
            } else {
                assert_eq!((now.kind, now.found), (to, false), "{told}");
                assert_eq!((now.link, now.formula.as_str()), (None, ""), "{told}");
                let cell = s.cells().remove(0).unwrap_or(Cell::Empty);
                let keeps = matches!(
                    to,
                    FieldKind::Text
                        | FieldKind::Number
                        | FieldKind::Date
                        | FieldKind::Checkbox
                        | FieldKind::Select
                );
                match to {
                    FieldKind::Text if !text.is_empty() => {
                        assert_eq!(cell, Cell::Text(text.into()), "{told}");
                    }
                    _ => {
                        let empty = !keeps || text.is_empty();
                        assert_eq!(cell == Cell::Empty, empty, "{told}: {cell:?}");
                    }
                }
            }
            s.w.undo(&owner()).unwrap().unwrap();
            assert_eq!((s.read(), s.cells()), before, "{told}");
        }
    }
}

#[test]
fn a_found_field_takes_one_linked_row_when_only_one_is_asked_for() {
    for several in [false, true] {
        let mut s = found(FieldKind::Text, false);
        let area = area(&mut s.w, "Orders");
        let orders = table_in_area(&mut s.w, &area, "Orders");
        let field = FieldChange {
            field: s.field.clone(),
            added: false,
            name: "Order".into(),
            kind: FieldKind::Link,
            several,
            format: NumberFormat::default(),
            link: Some(orders),
            formula: String::new(),
            found: true,
        };
        let tables = vec![TableChange {
            fields: vec![field],
            ..TableChange::of(s.table.clone())
        }];
        apply(&mut s.w, Mutation::ChangeTables { tables }).unwrap();
        assert_eq!(s.read().several, several);
    }
}
