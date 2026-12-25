#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    AreaId, BlockId, Cell, Error, FieldId, FieldKind, ImportChoices, ImportedFile, Mutation,
    NumberFormat, NumberStyle, Permission, Region, RowId, SheetChoices, TableImport,
};

const TEXTS: [&str; 30] = [
    "Lopez",
    "lopez",
    "Lopez, Ana",
    "\"quoted\"",
    "\"half",
    "a;b",
    "a, b, a",
    " spaced ",
    "=1+1",
    "'=1+1",
    "'n Abend",
    "-5,50",
    "+43 660",
    "1.234",
    "1,234",
    "007",
    "12 %",
    "#N/A",
    "#N/A, soon",
    "2026-04-03 14:30",
    "03/04/2026",
    "13.04.2026 08:00",
    "yes",
    "x",
    "two\nlines",
    "tab\tbed",
    "＝full",
    "ÄÖ ß",
    "–",
    "Untitled",
];
const NUMBERS: [f64; 17] = [
    0.0,
    -0.0,
    5.0,
    -5.5,
    1.234,
    2.375,
    1_234.0,
    1_234.5,
    1_234_567.0,
    0.30000000000000004,
    1.0 / 3.0,
    123_456_789.123_456_79,
    1e-7,
    1e21,
    f64::MAX,
    0.125,
    0.07,
];
const DAYS: [&str; 5] = [
    "2026-04-03",
    "2026-12-31",
    "1950-01-02",
    "1066-10-14",
    "2049-01-01",
];
const KINDS: [FieldKind; 8] = [
    FieldKind::Text,
    FieldKind::Number,
    FieldKind::Date,
    FieldKind::Checkbox,
    FieldKind::Select,
    FieldKind::Link,
    FieldKind::File,
    FieldKind::Formula,
];
const NAMES: [&str; 8] = [
    "Amount",
    "amount",
    "=Sum",
    "a;b",
    "Due, or not",
    "12",
    "2026",
    "Column 3",
];

struct Dice(u64);

impl Dice {
    fn below(&mut self, sides: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005) + 1;
        (self.0 >> 33) as usize % sides
    }

    fn of<T: Copy>(&mut self, all: &[T]) -> T {
        all[self.below(all.len())]
    }
}

fn regions() -> [Region; 4] {
    let region = |decimal, group, day_first, language: &str, currency: &str| Region {
        decimal,
        group,
        day_first,
        currency: currency.into(),
        language: language.into(),
        months: Vec::new(),
    };
    [
        region('.', ',', false, "en", "USD"),
        region(',', '.', true, "de", "EUR"),
        region(',', '\u{202f}', true, "fr", "EUR"),
        region('.', '’', true, "de", "CHF"),
    ]
}

struct Model {
    w: Workspace,
    dice: Dice,
    table: BlockId,
    people: BlockId,
    known: Vec<RowId>,
}

impl Model {
    fn of(seed: u64) -> Self {
        let mut w = workspace();
        let area: AreaId = area(&mut w, "Office");
        let people = table_in_area(&mut w, &area, "People");
        let table = table_in_area(&mut w, &area, "Things");
        let mut model = Self {
            w,
            dice: Dice(seed),
            table,
            people,
            known: Vec::new(),
        };
        let people = model.people.clone();
        let title = model.title(&people);
        for _ in 0..6 {
            let row = row(&mut model.w, &people);
            let name = Cell::Text(model.dice.of(&TEXTS).into());
            set_cell(&mut model.w, &people, &row, &title, name);
            model.known.push(row);
        }
        model
    }

    fn title(&mut self, table: &BlockId) -> FieldId {
        let database = self.w.database(table).unwrap().unwrap();
        database.title().unwrap().id.clone()
    }

    fn field(&mut self, kind: FieldKind) -> (FieldId, FieldKind, bool) {
        let name = self.dice.of(&NAMES);
        let id = field(&mut self.w, &self.table, name, kind);
        let block = self.table.clone();
        let mut several = false;
        match kind {
            FieldKind::Number => {
                let format = NumberFormat {
                    style: match self.dice.below(3) {
                        0 => NumberStyle::Plain,
                        1 => NumberStyle::Percent,
                        _ => NumberStyle::Currency("EUR".into()),
                    },
                    decimals: self.dice.of(&[None, Some(0), Some(3)]),
                    thousands: self.dice.below(2) == 0,
                };
                let field = id.clone();
                let set = Mutation::SetFieldFormat {
                    block,
                    field,
                    format,
                };
                apply(&mut self.w, set).unwrap();
            }
            FieldKind::Link => {
                let link = Mutation::SetFieldLink {
                    block,
                    field: id.clone(),
                    table: Some(self.people.clone()),
                };
                apply(&mut self.w, link).unwrap();
                several = true;
            }
            FieldKind::Select => several = true,
            _ => {}
        }
        if several {
            several = self.dice.below(2) == 0;
            let set = Mutation::SetFieldSeveral {
                block: self.table.clone(),
                field: id.clone(),
                several,
                rest: None,
            };
            match apply(&mut self.w, set) {
                Ok(_) | Err(Error::NoChange) => {}
                Err(error) => panic!("{error:?}"),
            }
        }
        (id, kind, several)
    }

    fn cell(&mut self, (field, kind, several): &(FieldId, FieldKind, bool)) -> Cell {
        let count = if *several { 1 + self.dice.below(3) } else { 1 };
        match kind {
            FieldKind::Text => Cell::Text(self.dice.of(&TEXTS).into()),
            FieldKind::Number => Cell::Number(self.dice.of(&NUMBERS)),
            FieldKind::Date => Cell::Date(self.dice.of(&DAYS).into()),
            FieldKind::Checkbox => Cell::Checkbox(self.dice.below(2) == 0),
            FieldKind::Link => {
                let from = self.dice.below(self.known.len());
                let known = self.known.iter().cycle().skip(from);
                Cell::Links(known.take(count).cloned().collect())
            }
            FieldKind::Select => {
                let database = self.w.database(&self.table).unwrap().unwrap();
                let mut fields = database.fields.into_iter();
                let known = fields.find(|it| it.id == *field).unwrap().options;
                let mut chosen = Vec::new();
                for _ in 0..count {
                    let name = self.dice.of(&TEXTS);
                    let known = known.iter().find(|it| it.name == name.trim());
                    chosen.push(match known {
                        Some(known) => known.id.clone(),
                        None => option(&mut self.w, &self.table, field, name),
                    });
                }
                match several {
                    true => Cell::Options(chosen),
                    false => Cell::Select(chosen.remove(0)),
                }
            }
            FieldKind::File => Cell::Files(vec![file(&mut self.w, "a, b.pdf")]),
            _ => Cell::Empty,
        }
    }

    fn fill(&mut self) -> usize {
        let numbered = self.dice.below(2) == 0;
        let title = self.title(&self.table.clone());
        let fields = 1 + self.dice.below(6);
        let fields = (0..fields).map(|_| {
            let kind = self.dice.of(&KINDS);
            self.field(kind)
        });
        let fields: Vec<_> = fields.collect();
        let rows = 1 + self.dice.below(9);
        let first = self.dice.below(TEXTS.len());
        for at in 0..rows {
            let row = row(&mut self.w, &self.table);
            let mut cells = Vec::new();
            for field in &fields {
                if self.dice.below(4) > 0 {
                    cells.push((field.0.clone(), self.cell(field)));
                }
            }
            let name = match numbered {
                true => self.dice.of(&TEXTS).to_owned(),
                false => TEXTS[(first + at) % TEXTS.len()].to_owned(),
            };
            if name != "#N/A" || numbered {
                cells.push((title.clone(), Cell::Text(name)));
            } else {
                cells.push((title.clone(), Cell::Text("N/A".into())));
            }
            for (field, cell) in cells {
                if cell != Cell::Empty {
                    set_cell(&mut self.w, &self.table, &row, &field, cell);
                }
            }
        }
        if numbered {
            give_ids(&mut self.w, &self.table, "APP");
        }
        rows
    }
}

#[test]
fn an_exported_table_of_any_kind_comes_back_without_a_change() {
    for seed in 0..60 {
        let mut model = Model::of(seed);
        let rows = model.fill();
        let table = model.table.clone();
        let (range, names) = model.w.whole_table(&table).unwrap();
        let export = model.w.export_cells(&Permission::Owner, &range, &names);
        let text = export.unwrap().text;
        let bytes = text.clone().into_bytes();
        for region in regions() {
            let name = "Things.csv".into();
            let bytes = bytes.clone();
            let mut import = TableImport::of(vec![ImportedFile { name, bytes }]).unwrap();
            let choices = ImportChoices {
                sheets: vec![SheetChoices {
                    into: Some(table.clone()),
                    ..SheetChoices::default()
                }],
                starts: false,
            };
            let check = model.w.check_import(&mut import, None, &choices, &region);
            let check = check.unwrap();
            let sheet = &check.sheets[0];
            let told = format!("seed {seed}, {}: {text}\n{sheet:#?}", region.language);
            let counts = (sheet.new, sheet.changed, sheet.same, check.rows);
            assert_eq!(counts, (0, 0, rows, 0), "{told}");
            for column in &sheet.columns {
                assert_eq!((&column.misfit, column.options.len()), (&None, 0), "{told}");
            }
        }
    }
}
