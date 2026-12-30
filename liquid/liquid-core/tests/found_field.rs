use crate::common;

use common::*;
use liquid_core::{
    AddressKind, Applied, AutomationSetup, BlockId, Cell, CellRange, Clipboard, Document, Error,
    Field, FieldChange, FieldId, FieldKind, MemoryStore, Mutation, NewOption, NumberFormat,
    NumberStyle, OptionId, Origin, Paste, PasteMisfit, PasteTarget, Pasted, RangeRow, RangeTable,
    Region, RowChange, RowId, Step, TableChange, Trigger, Typed, TypedCell,
};

struct Sheet {
    w: Workspace,
    table: BlockId,
    field: FieldId,
    rows: Vec<RowId>,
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
fn a_number_with_a_currency_fits_a_plain_number_as_it_does_pasted() {
    let mut s = sheet();
    s.typed(0, "7").unwrap();
    assert_eq!(s.kind(1, "€5"), None);
    assert_eq!(s.cells()[1], Some(Cell::Number(5.0)));
    assert_eq!(s.read().format.style, NumberStyle::Plain);
}

#[test]
fn options_made_from_text_ignore_case_and_never_join_two_there_are() {
    let mut s = sheet();
    for (row, text) in ["Open", "open", "OPEN"].into_iter().enumerate() {
        s.typed(row, text).unwrap();
    }
    let (table, field) = (s.table.clone(), s.field.clone());
    let choose = |s: &mut Sheet| {
        let select = (FieldKind::Select, None);
        s.w.choose_found_kind(owner(), Origin::Ui, &table, &field, select, &region())
            .unwrap();
        let options = s.read().options.into_iter();
        let shown: Vec<String> = (0..3).map(|row| s.shown(row)).collect();
        (options.map(|it| it.name).collect::<Vec<_>>(), shown)
    };
    let (options, shown) = choose(&mut s);
    assert_eq!(
        (options, shown),
        (vec!["Open".into()], vec!["Open".to_owned(); 3])
    );

    s.w.undo(&owner()).unwrap();
    let texts = ["Open", "open", "OPEN"].into_iter().zip(s.rows.clone());
    let texts = texts.map(|(text, row)| {
        let text = Cell::Text(text.into());
        RowChange::of(row, vec![(field.clone(), text)])
    });
    let options = ["OPEN", "open"].map(|name| NewOption {
        field: field.clone(),
        option: OptionId::new().unwrap(),
        name: name.into(),
        color: 0,
    });
    for (kind, options, rows) in [
        (FieldKind::Select, options.to_vec(), Vec::new()),
        (FieldKind::Text, Vec::new(), texts.collect()),
    ] {
        let turned = FieldChange {
            field: field.clone(),
            added: false,
            name: "Status".into(),
            kind,
            several: false,
            format: NumberFormat::default(),
            link: None,
            formula: String::new(),
            found: true,
        };
        let tables = vec![TableChange {
            fields: vec![turned],
            options,
            rows,
            ..TableChange::of(table.clone())
        }];
        apply(&mut s.w, Mutation::ChangeTables { tables }).unwrap();
    }
    let (options, shown) = choose(&mut s);
    assert_eq!(options, ["OPEN", "open"]);
    assert_eq!(shown, ["OPEN", "open", "OPEN"]);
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
fn materializing_a_suggested_link_marks_only_the_row_that_copied_outside_text() {
    for to in [FieldKind::Text, FieldKind::Select] {
        let mut s = found(FieldKind::Link, false);
        let table = s.read().link.unwrap();
        let name = s.w.database(&table).unwrap().unwrap().fields[0].id.clone();
        let cells = [(name, Cell::Text("Guest".into()))];
        let (guest, _) = s.w.receive_row(&table, &cells).unwrap();
        let release = Mutation::SetOutsideRow {
            block: table,
            row: guest.clone(),
            state: liquid_core::OutsideState::LetThrough,
            left_out: vec![],
        };
        apply(&mut s.w, release).unwrap();
        set_cell(
            &mut s.w,
            &s.table,
            &s.rows[1],
            &s.field,
            Cell::Links(vec![guest]),
        );
        s.w.choose_found_kind(
            owner(),
            Origin::Ui,
            &s.table,
            &s.field,
            (to, None),
            &region(),
        )
        .unwrap();
        assert_eq!(s.shown(1), "Guest");
        let rows = s.w.rows(&s.table, &all()).unwrap().rows;
        let outside: Vec<_> = rows
            .iter()
            .filter(|row| row.outside.is_some())
            .map(|row| &row.id)
            .collect();
        assert_eq!(outside, [&s.rows[1]]);
    }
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

fn place(decimal: char, group: char, language: &str) -> Region {
    Region {
        decimal,
        group,
        day_first: true,
        currency: "EUR".into(),
        language: language.into(),
        months: Vec::new(),
    }
}

fn german() -> Region {
    place(',', '.', "de")
}

fn holding(kind: FieldKind, values: &[Cell]) -> Sheet {
    let mut s = sheet();
    s.field = field(&mut s.w, &s.table, "Value", kind);
    s.rows.truncate(values.len());
    for (row, value) in s.rows.iter().zip(values) {
        if *value != Cell::Empty {
            set_cell(&mut s.w, &s.table, row, &s.field, value.clone());
        }
    }
    s
}

fn said(texts: &[&str]) -> Vec<Cell> {
    texts.iter().map(|it| Cell::Text((*it).into())).collect()
}

impl Sheet {
    fn turn(&mut self, to: (FieldKind, bool), region: &Region) -> Applied {
        self.turn_shown(to, None, region).unwrap()
    }

    fn turn_shown(
        &mut self,
        to: (FieldKind, bool),
        address: Option<AddressKind>,
        region: &Region,
    ) -> Result<Applied, Error> {
        let (table, field) = (&self.table, &self.field);
        (self.w).convert_field(owner(), Origin::Ui, table, field, (to, address), region)
    }

    fn problems(&mut self, clipboard: Clipboard) -> Vec<(PasteMisfit, usize)> {
        let rows = self.rows.iter().map(|row| RangeRow {
            table: 0,
            row: row.clone(),
        });
        let paste = Paste {
            clipboard,
            target: PasteTarget {
                range: CellRange {
                    tables: vec![RangeTable {
                        table: self.table.clone(),
                        fields: vec![Some(self.field.clone())],
                    }],
                    rows: rows.collect(),
                },
                height: self.rows.len(),
                width: 1,
                grows: false,
                fill: Vec::new(),
            },
            region: region(),
            answers: None,
        };
        match self.w.paste_cells(owner(), Origin::Ui, &paste).unwrap() {
            Pasted::Asked { questions, .. } => {
                let asked = questions.into_iter();
                asked.map(|asked| (asked.problem, asked.count)).collect()
            }
            Pasted::Written(_) => Vec::new(),
        }
    }

    fn held(&mut self) -> Vec<Cell> {
        let held = self.cells().into_iter().take(self.rows.len());
        held.map(|cell| cell.unwrap_or(Cell::Empty)).collect()
    }
}

#[test]
fn a_number_becomes_an_address_as_the_region_writes_it_and_changes_to_another_or_to_text() {
    let mut s = holding(FieldKind::Number, &[Cell::Number(0.5), Cell::Empty]);
    let (text, german) = ((FieldKind::Text, false), german());
    let wrong = s.turn_shown((FieldKind::Date, false), Some(AddressKind::Phone), &german);
    assert_eq!(wrong, Err(Error::WrongKind));
    for address in [Some(AddressKind::Phone), Some(AddressKind::Email), None] {
        s.turn_shown(text, address, &german).unwrap();
        let field = s.read();
        assert_eq!((field.kind, field.format.address()), (text.0, address));
        assert_eq!(s.held(), [Cell::Text("0,5".into()), Cell::Empty]);
        assert_eq!(s.turn_shown(text, address, &german), Err(Error::NoChange));
    }
    s.turn_shown(text, Some(AddressKind::Url), &german).unwrap();
    s.turn((FieldKind::Number, false), &german);
    assert_eq!(s.read().format.address(), None);
    assert_eq!(s.held(), [Cell::Number(0.5), Cell::Empty]);
}

#[test]
fn a_change_of_kind_reads_numbers_in_the_order_of_the_region_and_never_guesses_another() {
    let number = Cell::Number;
    let text = |text: &str| Cell::Text(text.into());
    for region in [
        german(),
        place(',', '\u{a0}', "de"),
        place(',', '\u{202f}', "fr"),
        place(',', '\u{a0}', "pt"),
    ] {
        for (given, wanted) in [
            (["1.234,5", "1.234"], [number(1234.5), number(1234.0)]),
            (["1.234", "2.500"], [number(1234.0), number(2500.0)]),
            (["1.234", "1.5"], [number(1234.0), text("1.5")]),
            (["1,234.5", "1.5"], [number(1234.5), number(1.5)]),
            (["1.2345", "12.34,5"], [number(1.2345), text("12.34,5")]),
        ] {
            let mut s = holding(FieldKind::Text, &said(&given));
            let to = (FieldKind::Number, false);
            let fitting = s.w.conversion(&s.table, &s.field, to, &region).unwrap();
            s.turn(to, &region);
            assert_eq!(s.held(), wanted, "{given:?} in {region:?}");
            let fits = wanted.iter().filter(|it| matches!(it, Cell::Number(_)));
            assert_eq!(fitting.fitting, fits.count(), "{given:?} in {region:?}");
        }
    }
    let swiss = place('.', '’', "de");
    let english = place('.', ',', "en");
    for (region, given, wanted) in [
        (
            &swiss,
            ["1’234.5", "1.234"],
            [number(1234.5), number(1.234)],
        ),
        (&swiss, ["1.234,5", "2,5"], [number(1234.5), number(2.5)]),
        (
            &english,
            ["1,234.5", "1,234"],
            [number(1234.5), number(1234.0)],
        ),
        (&english, ["1,234", "2,5"], [number(1234.0), text("2,5")]),
        (&english, ["1.234,5", "2,5"], [number(1234.5), number(2.5)]),
    ] {
        let mut s = holding(FieldKind::Text, &said(&given));
        s.turn((FieldKind::Number, false), region);
        assert_eq!(s.held(), wanted, "{given:?} in {region:?}");
    }
}

#[test]
fn a_number_comes_back_whole_from_a_text_and_from_a_select() {
    let numbers = [
        1.0 / 3.0,
        0.1 + 0.2,
        1234.5,
        1234.0,
        -0.000_012_345_678_901_234_567,
        98_765.432_109_876_54,
    ];
    let styles = [NumberStyle::Plain, NumberStyle::Percent];
    for region in [region(), german(), place(',', '\u{a0}', "de")] {
        for (through, style) in [
            (FieldKind::Text, false),
            (FieldKind::Select, false),
            (FieldKind::Select, true),
        ]
        .into_iter()
        .flat_map(|through| styles.clone().map(|style| (through, style)))
        {
            for pair in numbers.chunks(3) {
                let values: Vec<Cell> = pair.iter().copied().map(Cell::Number).collect();
                let mut s = holding(FieldKind::Number, &values);
                let format = Mutation::SetFieldFormat {
                    block: s.table.clone(),
                    field: s.field.clone(),
                    format: NumberFormat {
                        style: style.clone(),
                        ..NumberFormat::default()
                    },
                };
                let _ = apply(&mut s.w, format);
                s.turn(through, &region);
                assert_ne!(s.held(), values);
                s.turn((FieldKind::Number, false), &region);
                assert_eq!(s.held(), values, "{through:?} {style:?} {region:?}");
                assert_eq!(s.read().format.style, style);
            }
        }
    }
    let mut s = holding(FieldKind::Number, &[Cell::Number(1.0 / 3.0)]);
    s.turn((FieldKind::Text, false), &german());
    assert_eq!(s.held(), said(&["0,3333333333333333"]));
}

#[test]
fn a_name_with_a_comma_turns_into_another_kind_without_quotes() {
    let names = ["Muster, Anna", "Ben"];
    for from in [FieldKind::Select, FieldKind::Link] {
        for to in [FieldKind::Number, FieldKind::Text, FieldKind::Date] {
            let mut s = sheet();
            let area = area(&mut s.w, "Team");
            let people = table_in_area(&mut s.w, &area, "People");
            let turned = FieldChange {
                field: s.field.clone(),
                added: false,
                name: "Who".into(),
                kind: from,
                several: true,
                format: NumberFormat::default(),
                link: (from == FieldKind::Link).then(|| people.clone()),
                formula: String::new(),
                found: true,
            };
            let tables = vec![TableChange {
                fields: vec![turned],
                ..TableChange::of(s.table.clone())
            }];
            apply(&mut s.w, Mutation::ChangeTables { tables }).unwrap();
            let cells = if from == FieldKind::Link {
                let name = s.w.database(&people).unwrap().unwrap().fields[0].id.clone();
                let ids = names.map(|person| {
                    let id = row(&mut s.w, &people);
                    set_cell(&mut s.w, &people, &id, &name, Cell::Text(person.into()));
                    id
                });
                [ids[..1].to_vec(), ids.to_vec()].map(Cell::Links)
            } else {
                let ids = names.map(|name| option(&mut s.w, &s.table, &s.field, name));
                [ids[..1].to_vec(), ids.to_vec()].map(Cell::Options)
            };
            s.rows.truncate(2);
            for (row, cell) in s.rows.iter().zip(cells) {
                set_cell(&mut s.w, &s.table, row, &s.field, cell);
            }
            let (table, field) = (&s.table, &s.field);
            (s.w)
                .choose_found_kind(owner(), Origin::Ui, table, field, (to, None), &region())
                .unwrap();
            let wanted = said(&["Muster, Anna", "\"Muster, Anna\", Ben"]);
            assert_eq!(s.held(), wanted, "{from:?} to {to:?}");
        }
    }
}

#[test]
fn amounts_in_two_currencies_do_not_fit_a_plain_number_changed_or_pasted() {
    let number = Cell::Number;
    let text = |text: &str| Cell::Text(text.into());
    for (given, wanted) in [
        (["€5", "7", "€6"], [number(5.0), number(7.0), number(6.0)]),
        (["€5", "$4", "7"], [text("€5"), text("$4"), number(7.0)]),
        (
            ["€5", "none", "7"],
            [number(5.0), text("none"), number(7.0)],
        ),
    ] {
        let mut s = holding(FieldKind::Text, &said(&given));
        let to = (FieldKind::Number, false);
        let told = s.w.conversion(&s.table, &s.field, to, &region()).unwrap();
        s.turn(to, &region());
        assert_eq!(s.held(), wanted, "{given:?}");
        assert_eq!(s.read().format.style, NumberStyle::Plain);
        let fits = wanted.iter().filter(|it| matches!(it, Cell::Number(_)));
        assert_eq!(told.fitting, fits.count(), "{given:?}");

        let empty = [Cell::Empty, Cell::Empty, Cell::Empty];
        let mut s = holding(FieldKind::Number, &empty);
        let refused = wanted.iter().any(|it| *it == text("€5"));
        let problems = s.problems(Clipboard {
            text: Some(given.join("\n")),
            ..Clipboard::default()
        });
        let expected = match (refused, given.contains(&"none")) {
            (true, _) => vec![(PasteMisfit::OtherCurrency, 2)],
            (_, true) => vec![(PasteMisfit::NoNumber, 1)],
            _ => Vec::new(),
        };
        assert_eq!(problems, expected, "{given:?}");
    }
}

#[test]
fn a_change_of_kind_starts_no_automation_nor_does_taking_it_back() {
    let mut s = holding(FieldKind::Text, &said(&["5", "none"]));
    let setup = AutomationSetup {
        name: "Tell".into(),
        trigger: Some(Trigger::FieldChanged(s.table.clone(), s.field.clone())),
        conditions: Vec::new(),
        steps: vec![
            Step::Notify {
                message: "Changed".into(),
            }
            .into(),
        ],
        outside: false,
    };
    let setup = Box::new(setup);
    apply(&mut s.w, Mutation::CreateAutomation { setup }).unwrap();
    let set = |s: &Sheet, text: &str| {
        cell_change(&s.table, &s.rows[0], &s.field, Cell::Text(text.into()))
    };
    let one = set(&s, "7");
    assert_eq!(apply(&mut s.w, one).unwrap().ran.len(), 1);
    for kind in [FieldKind::Number, FieldKind::Text, FieldKind::Select] {
        assert_eq!(s.turn((kind, false), &region()).ran, [], "{kind:?}");
        let undone = s.w.undo(&owner()).unwrap().unwrap();
        let redone = s.w.redo(&owner()).unwrap().unwrap();
        assert_eq!((undone.ran, redone.ran), (vec![], vec![]), "{kind:?}");
    }
}

#[test]
fn a_change_of_kind_leaves_what_another_device_wrote_where_it_changes_no_value() {
    for (from, values, to, new) in [
        (
            FieldKind::Date,
            [
                Cell::Date("2026-04-03".into()),
                Cell::Date("2026-04-04".into()),
            ],
            FieldKind::Text,
            (
                Cell::Date("2026-12-24".into()),
                Cell::Text("2026-12-24".into()),
            ),
        ),
        (
            FieldKind::Text,
            [Cell::Text("2026-04-03".into()), Cell::Text("soon".into())],
            FieldKind::Date,
            (Cell::Text("later".into()), Cell::Text("later".into())),
        ),
        (
            FieldKind::Text,
            [Cell::Text("about 5".into()), Cell::Text("none".into())],
            FieldKind::Number,
            (Cell::Text("about 6".into()), Cell::Text("about 6".into())),
        ),
    ] {
        for (at, both) in [(0, false), (1, false), (0, true), (1, true)] {
            let mut here = holding(from, &values);
            let store = here.w.replace_store(MemoryStore::default());
            here.w = Workspace::open(store.clone()).unwrap();
            let mut there = Workspace::open(store).unwrap();
            let (table, field, row) = (
                &here.table.clone(),
                &here.field.clone(),
                &here.rows[at].clone(),
            );
            if both {
                let odd = match from {
                    FieldKind::Date => Cell::Date("2026-01-01".into()),
                    _ => Cell::Text("odd".into()),
                };
                let document = Document::Table(table.clone());
                set_cell(&mut here.w, table, row, field, odd);
                set_cell(&mut there, table, row, field, values[1 - at].clone());
                receive(&mut there, &mut here.w, &document);
                receive(&mut here.w, &mut there, &document);
            }
            set_cell(&mut there, table, row, field, new.0.clone());
            here.turn((to, false), &region());
            receive(&mut here.w, &mut there, &Document::Table(table.clone()));
            let mut wanted = here.w.rows(table, &all()).unwrap().rows;
            let read = wanted.remove(at).cell(field).cloned();
            assert_eq!(
                read,
                Some(new.1.clone()),
                "{from:?} to {to:?}, row {at}, {both}"
            );
        }
    }
}

#[test]
fn copied_amounts_in_two_currencies_do_not_fit_a_plain_number_either() {
    for (other, wanted) in [
        ("EUR", vec![]),
        ("USD", vec![(PasteMisfit::OtherCurrency, 2)]),
    ] {
        let mut s = holding(FieldKind::Number, &[Cell::Empty, Cell::Empty]);
        let amount = |code: &str| {
            format!(r#"[{{"text":"5.00","cell":{{"Number":5.0}},"currency":"{code}"}}]"#)
        };
        let own = format!(r#"{{"rows":[{},{}]}}"#, amount("EUR"), amount(other));
        let clipboard = Clipboard {
            own: Some(own),
            ..Clipboard::default()
        };
        assert_eq!(s.problems(clipboard), wanted, "{other}");
    }
}

#[test]
fn a_text_whose_number_loses_digits_stays() {
    let texts = said(&["4111111111111111", "0.12345678901234567890", "7"]);
    let mut s = holding(FieldKind::Text, &texts);
    s.turn((FieldKind::Number, false), &region());
    let wanted = [texts[0].clone(), texts[1].clone(), Cell::Number(7.0)];
    assert_eq!(s.held(), wanted);
}

#[test]
fn a_share_of_zero_is_written_with_one_zero_before_the_decimals() {
    for (decimals, written) in [(None, "0%"), (Some(2), "0,00%")] {
        let mut s = holding(FieldKind::Number, &[Cell::Number(0.0)]);
        let format = Mutation::SetFieldFormat {
            block: s.table.clone(),
            field: s.field.clone(),
            format: NumberFormat {
                style: NumberStyle::Percent,
                decimals,
                ..NumberFormat::default()
            },
        };
        apply(&mut s.w, format).unwrap();
        s.turn((FieldKind::Text, false), &german());
        assert_eq!(s.held(), said(&[written]));
        s.turn((FieldKind::Number, false), &german());
        assert_eq!(s.held(), [Cell::Number(0.0)]);
    }
}
