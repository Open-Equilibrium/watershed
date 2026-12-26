use crate::common;

use common::*;
use liquid_core::{
    AddressKind, BlockId, Cell, Error, Field, FieldChange, FieldId, FieldKind, Mutation, NewOption,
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

    fn shown(&mut self, row: usize) -> String {
        let field = self.read();
        let cell = self.cells().remove(row);
        let name = |id: &OptionId| {
            let mut options = field.options.iter();
            let option = options.find(|option| option.id == *id);
            option.unwrap().name.clone()
        };
        cell.map_or_else(String::new, |cell| match cell {
            Cell::Text(text) => text,
            Cell::Number(number) => number.to_string(),
            Cell::Select(id) => name(&id),
            Cell::Options(ids) => ids.iter().map(name).collect::<Vec<_>>().join(", "),
            other => format!("{other:?}"),
        })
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
fn a_typed_address_gives_its_kind_until_a_value_is_none() {
    let mut s = sheet();
    let turned = s.typed(0, "https://adler.example").unwrap().turned;
    let (kind, format) = turned.unwrap();
    assert_eq!(
        (kind, format.address()),
        (FieldKind::Text, Some(AddressKind::Url))
    );
    assert_eq!(s.typed(1, "www.haas.example").unwrap().turned, None);
    let turned = s.typed(2, "ask Ben").unwrap().turned.unwrap();
    assert_eq!((turned.0, turned.1.address()), (FieldKind::Text, None));
    assert_eq!(s.read().format.address(), None);
    let held = ["https://adler.example", "www.haas.example", "ask Ben"];
    assert_eq!([0, 1, 2].map(|row| s.shown(row)), held);
    s.w.undo(&owner()).unwrap();
    assert_eq!(s.read().format.address(), Some(AddressKind::Url));
}

#[test]
fn an_address_no_browser_can_read_stays_as_typed() {
    for typed in [
        "https://haas.example:99999",
        "https://[::1",
        "https://haas%20.example",
    ] {
        let mut s = sheet();
        s.typed(0, "https://adler.example").unwrap();
        let turned = s.typed(1, typed).unwrap().turned.unwrap();
        assert_eq!((turned.0, turned.1.address()), (FieldKind::Text, None));
        assert_eq!(
            [0, 1].map(|row| s.shown(row)),
            ["https://adler.example", typed]
        );
    }
}

#[test]
fn a_kind_chosen_for_a_found_field_can_be_an_address() {
    let (url, phone) = (AddressKind::Url, AddressKind::Phone);
    for (typed, kind, address, wanted) in [
        ("015550117", FieldKind::Text, Some(phone), "015550117"),
        ("ask Ben", FieldKind::Text, Some(phone), "ask Ben"),
        (
            "https://a.example",
            FieldKind::Text,
            None,
            "https://a.example",
        ),
        (
            "https://a.example",
            FieldKind::Text,
            Some(phone),
            "https://a.example",
        ),
        (
            "https://a.example",
            FieldKind::Select,
            None,
            "https://a.example",
        ),
        (
            "https://a.example",
            FieldKind::Number,
            None,
            "https://a.example",
        ),
    ] {
        let mut s = sheet();
        s.typed(0, typed).unwrap();
        let (table, field) = (s.table.clone(), s.field.clone());
        s.w.choose_found_kind(
            owner(),
            Origin::Ui,
            &table,
            &field,
            (kind, address),
            &region(),
        )
        .unwrap();
        let read = s.read();
        assert_eq!(
            (read.kind, read.format.address()),
            (kind, address),
            "{typed}"
        );
        assert_eq!(
            (s.shown(0), read.found),
            (wanted.to_owned(), false),
            "{typed}"
        );
    }
    let mut s = sheet();
    let (table, field) = (s.table.clone(), s.field.clone());
    let wrong = (FieldKind::Number, Some(url));
    let chosen =
        s.w.choose_found_kind(owner(), Origin::Ui, &table, &field, wrong, &region());
    assert_eq!(chosen.unwrap_err(), Error::WrongKind);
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
    for name in ["_1", "💰"] {
        let named = field(&mut s.w, &table, name, FieldKind::Number);
        s.kind(0, &format!("= {name} * 2"));
        assert_eq!(s.read().formula, format!("{{{named}}} * 2"));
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
        s.w.choose_found_kind(owner(), Origin::Ui, &table, &field, (kind, None), &region())
            .unwrap();
        assert_eq!((s.read().kind, s.read().found), (kind, false));
        let kept = matches!(kind, FieldKind::Text | FieldKind::Select);
        let shown = kept.then(|| "Aster".to_owned());
        assert_eq!(s.shown(0), shown.unwrap_or_default(), "{kind:?}");
        let again = s.w.choose_found_kind(
            owner(),
            Origin::Ui,
            &table,
            &field,
            (FieldKind::Text, None),
            &region(),
        );
        assert_eq!(again, Err(Error::WrongKind));
        s.w.undo(&owner()).unwrap().unwrap();
        assert_eq!((s.read().kind, s.read().found), (FieldKind::Text, true));
        assert_eq!(s.cells()[0], Some(Cell::Text("Aster".into())));
    }
}

#[test]
fn a_chosen_kind_keeps_what_each_cell_says_as_the_region_writes_it() {
    let german = Region {
        decimal: ',',
        group: '.',
        day_first: true,
        currency: "EUR".into(),
        language: "de".into(),
        months: Vec::new(),
    };
    let cases: [(&[&str], FieldKind, &[&str]); 10] = [
        (&["5%", "7,5%"], FieldKind::Text, &["5%", "7,5%"]),
        (&["1,50", "2,25"], FieldKind::Text, &["1,50", "2,25"]),
        (&["1,50", "2,25"], FieldKind::Select, &["1,50", "2,25"]),
        (
            &["€3,50", "€1.240"],
            FieldKind::Text,
            &["€3,50", "€1.240,00"],
        ),
        (&["-$7"], FieldKind::Text, &["-$7"]),
        (&["= 3/2"], FieldKind::Text, &["1,5"]),
        (&["1,50", "none"], FieldKind::Number, &["1.5", "none"]),
        (&["none", "1.240,5"], FieldKind::Number, &["none", "1240.5"]),
        (
            &["€3,50", "none", "$4"],
            FieldKind::Number,
            &["3.5", "none", "$4"],
        ),
        (
            &["none", "03.04.2026"],
            FieldKind::Date,
            &["none", "Date(\"2026-04-03\")"],
        ),
    ];
    for (typed, kind, wanted) in cases {
        let mut s = sheet();
        let (table, field) = (s.table.clone(), s.field.clone());
        for (row, text) in typed.iter().enumerate() {
            let cell = TypedCell {
                table: table.clone(),
                row: s.rows[row].clone(),
                field: field.clone(),
                text: (*text).into(),
            };
            s.w.type_found(owner(), Origin::Ui, &cell, &german).unwrap();
        }
        let before = (s.read(), s.cells());
        s.w.choose_found_kind(owner(), Origin::Ui, &table, &field, (kind, None), &german)
            .unwrap();
        let told = format!("{typed:?} as {kind:?}");
        let shown: Vec<String> = (0..typed.len()).map(|row| s.shown(row)).collect();
        assert_eq!(shown, wanted, "{told}");
        assert_eq!((s.read().kind, s.read().found), (kind, false), "{told}");
        s.w.undo(&owner()).unwrap().unwrap();
        assert_eq!((s.read(), s.cells()), before, "{told}");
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
        rows: vec![RowChange::of(
            s.rows[0].clone(),
            vec![(s.field.clone(), cell)],
        )],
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
            s.w.choose_found_kind(owner(), Origin::Ui, &table, &field, (to, None), &region())
                .unwrap_or_else(|error| panic!("{told}: {error:?}"));
            let now = s.read();
            if from == to {
                let mut chosen = before.0.clone();
                chosen.found = false;
                assert_eq!((now, s.cells()), (chosen, before.1.clone()), "{told}");
            } else {
                assert_eq!((now.kind, now.found), (to, false), "{told}");
                assert_eq!((now.link, now.formula.as_str()), (None, ""), "{told}");
                let cell = s.cells().remove(0).unwrap_or(Cell::Empty);
                let wanted = match (from, to) {
                    _ if text.is_empty() => Cell::Empty,
                    (_, FieldKind::Select) => {
                        assert_eq!(s.shown(0), text, "{told}");
                        cell.clone()
                    }
                    (FieldKind::Formula, FieldKind::Number) => Cell::Number(6.0),
                    (
                        _,
                        FieldKind::Text | FieldKind::Number | FieldKind::Date | FieldKind::Checkbox,
                    ) => Cell::Text(text.into()),
                    _ => Cell::Empty,
                };
                assert_eq!(cell, wanted, "{told}");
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
