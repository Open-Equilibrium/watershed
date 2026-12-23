#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    Answers, BlockId, Cell, CellRange, Clipboard, Created, FieldId, FieldKind, Fill, Given,
    Mutation, NumberFormat, NumberStyle, OptionId, Origin, PageId, Paste, PasteAnswer, PasteReport,
    PasteTarget, Pasted, Question, RangeRow, RangeTable, Region, RowId, read_cells,
};

const ROUNDS: u64 = 60;
const TEXTS: [&str; 20] = [
    "Aster",
    "Birch",
    "12",
    "5%",
    "€3.50",
    "$7",
    "1,240.5",
    "2026-05-02",
    "03/04/2026",
    "yes",
    "no",
    "x",
    "Open",
    "Paid, Open",
    "Miller, Jr",
    "none",
    "=1+2",
    "two\nlines",
    "a \"b\"",
    "",
];
const KINDS: [FieldKind; 9] = [
    FieldKind::Text,
    FieldKind::Number,
    FieldKind::Date,
    FieldKind::Checkbox,
    FieldKind::Select,
    FieldKind::Link,
    FieldKind::File,
    FieldKind::Formula,
    FieldKind::Button,
];

struct Side {
    table: BlockId,
    fields: Vec<FieldId>,
    rows: Vec<RowId>,
}

struct Sheets {
    w: Workspace,
    page: PageId,
    region: Region,
    sides: Vec<Side>,
}

type Shown = Vec<Vec<Given>>;

struct Column {
    name: String,
    kind: FieldKind,
    several: bool,
}

struct Seen {
    columns: Vec<Column>,
    cells: Shown,
}

fn listed(w: &mut Workspace, area: &liquid_core::AreaId, name: &str, rows: &[&str]) -> Side {
    let table = table_in_area(w, area, name);
    let title = w.database(&table).unwrap().unwrap().fields[0].id.clone();
    let rows = rows.iter().map(|text| {
        let added = row(w, &table);
        set_cell(w, &table, &added, &title, Cell::Text((*text).into()));
        added
    });
    Side {
        rows: rows.collect(),
        fields: vec![title],
        table,
    }
}

impl Sheets {
    fn new(random: &mut Random) -> Self {
        let mut w = workspace();
        let area = area(&mut w, "Private");
        let page = page(&mut w, &area, "Notes");
        let lists = [
            listed(&mut w, &area, "Customers", &["Aster", "Birch", "Birch"]),
            listed(&mut w, &area, "Products", &["Miller, Jr", "Open", "12"]),
        ];
        let german = random.below(2) == 0;
        let mut sheets = Self {
            region: Region {
                decimal: if german { ',' } else { '.' },
                group: if german { '.' } else { ',' },
                day_first: german,
                currency: "EUR".into(),
                language: if german { "de" } else { "en" }.into(),
                months: Vec::new(),
            },
            sides: Vec::new(),
            page,
            w,
        };
        for name in ["Invoices", "Offers"] {
            let side = listed(&mut sheets.w, &area, name, &["Aster", "2", "Open", "no"]);
            sheets.sides.push(side);
            for at in 0..4 {
                sheets.add_field(random, &format!("{name} {at}"), &lists);
            }
        }
        sheets
    }

    fn add_field(&mut self, random: &mut Random, name: &str, lists: &[Side]) {
        let kind = *random.one(&KINDS);
        let Self { w, sides, .. } = self;
        let side = sides.last_mut().unwrap();
        let (block, id) = (side.table.clone(), field(w, &side.table, name, kind));
        let several = random.below(2) == 0;
        let list = random.one(lists);
        let options: Vec<OptionId> = match kind {
            FieldKind::Select => ["Open", "Paid"]
                .map(|name| option(w, &block, &id, name))
                .to_vec(),
            _ => Vec::new(),
        };
        let setup = match kind {
            FieldKind::Number => Some(Mutation::SetFieldFormat {
                block: block.clone(),
                field: id.clone(),
                format: NumberFormat {
                    style: random
                        .one(&[NumberStyle::Plain, NumberStyle::Currency("USD".into())])
                        .clone(),
                    ..NumberFormat::default()
                },
            }),
            FieldKind::Link => Some(Mutation::SetFieldLink {
                block: block.clone(),
                field: id.clone(),
                table: Some(list.table.clone()),
            }),
            FieldKind::Formula => Some(Mutation::SetFieldFormula {
                block: block.clone(),
                field: id.clone(),
                formula: "2*3".into(),
            }),
            _ => None,
        };
        setup.map(|setup| apply(w, setup).unwrap());
        if several && kind == FieldKind::Select {
            let several = Mutation::SetFieldSeveral {
                block: block.clone(),
                field: id.clone(),
                several,
                rest: None,
            };
            apply(w, several).unwrap();
        }
        for row in &side.rows {
            let cell = match kind {
                FieldKind::Text => Cell::Text((*random.one(&TEXTS)).into()),
                FieldKind::Number => Cell::Number(*random.one(&[5.0, 1240.5, -3.0, 0.05])),
                FieldKind::Date => Cell::Date((*random.one(&["2026-05-02", "2026-12-31"])).into()),
                FieldKind::Checkbox => Cell::Checkbox(random.below(2) == 0),
                FieldKind::Select if several => Cell::Options(options.clone()),
                FieldKind::Select => Cell::Select(random.one(&options).clone()),
                FieldKind::Link => {
                    let most = if random.below(2) == 0 { 2 } else { 1 };
                    Cell::Links(list.rows[..most].to_vec())
                }
                FieldKind::File => Cell::Files(vec![file(w, "tax.txt")]),
                _ => continue,
            };
            if random.below(4) > 0 && cell != Cell::Text(String::new()) {
                set_cell(w, &block, row, &id, cell);
            }
        }
        side.fields.push(id);
    }

    fn range(&self, random: &mut Random, width: usize) -> CellRange {
        let first = random.below(2);
        let joined = random.below(2) == 0;
        let sides = [&self.sides[first], &self.sides[1 - first]];
        let sides = &sides[..if joined { 2 } else { 1 }];
        let tables = sides.iter().map(|side| {
            let from = random.below(side.fields.len() - width + 1);
            let fields = side.fields[from..from + width].iter();
            RangeTable {
                table: side.table.clone(),
                fields: fields.cloned().map(Some).collect(),
            }
        });
        let tables = tables.collect();
        let mut left: Vec<RangeRow> = Vec::new();
        for (table, side) in sides.iter().enumerate() {
            left.extend(side.rows.iter().cloned().map(|row| RangeRow { table, row }));
        }
        let count = 1 + random.below(left.len());
        let rows = (0..count).map(|_| left.swap_remove(random.below(left.len())));
        CellRange {
            tables,
            rows: rows.collect(),
        }
    }

    fn clipboard(&mut self, random: &mut Random) -> Clipboard {
        let width = 1 + random.below(4);
        if random.below(2) == 0 {
            let range = self.range(random, width);
            let names: Vec<String> = (0..width).map(|at| format!("Field {at}")).collect();
            let names = (random.below(3) == 0).then_some(names.as_slice());
            return self.w.copy_cells(&range, names, &self.region).unwrap();
        }
        let line = |random: &mut Random| {
            let cells = (0..width).map(|_| {
                let text = random.one(&TEXTS);
                match text.contains(['\n', '"']) {
                    true => format!("\"{}\"", text.replace('"', "\"\"")),
                    false => (*text).to_owned(),
                }
            });
            cells.collect::<Vec<_>>().join("\t") + "\n"
        };
        let lines = (0..=random.below(5)).map(|_| line(random));
        Clipboard {
            text: Some(lines.collect()),
            ..Clipboard::default()
        }
    }

    fn seen(&mut self, table: &BlockId) -> (Vec<RowId>, Seen) {
        let fields = self.w.database(table).unwrap().unwrap().fields;
        let rows = self.w.rows(table, &all()).unwrap().rows;
        let rows: Vec<RowId> = rows.into_iter().map(|row| row.id).collect();
        let range = CellRange {
            tables: vec![RangeTable {
                table: table.clone(),
                fields: fields.iter().map(|field| Some(field.id.clone())).collect(),
            }],
            rows: rows
                .iter()
                .cloned()
                .map(|row| RangeRow { table: 0, row })
                .collect(),
        };
        let copied = self.w.copy_cells(&range, None, &self.region).unwrap();
        let columns = fields.into_iter().map(|field| Column {
            name: field.name,
            kind: field.kind,
            several: field.several,
        });
        let seen = Seen {
            columns: columns.collect(),
            cells: read_cells(&copied).unwrap(),
        };
        (rows, seen)
    }
}

fn names(text: &str) -> String {
    text.replace('"', "").to_lowercase()
}

fn holds(column: &Column, given: &Given, shown: &Given) -> bool {
    let text = given.text.trim();
    let same = given.own.is_some() && given.own == shown.own;
    match column.kind {
        _ if text.is_empty() || same => true,
        FieldKind::Text => shown.text == given.text,
        FieldKind::Number => matches!(shown.own, Some(Cell::Number(_))),
        FieldKind::Date => matches!(shown.own, Some(Cell::Date(_))),
        FieldKind::Checkbox => match text.to_lowercase().as_str() {
            "no" => shown.own != Some(Cell::Checkbox(true)),
            _ => shown.own == Some(Cell::Checkbox(true)),
        },
        FieldKind::Select | FieldKind::Link if column.several => {
            let shown = names(&shown.text);
            names(text)
                .split(',')
                .all(|name| shown.contains(name.trim()))
        }
        FieldKind::Select | FieldKind::Link => names(&shown.text) == names(text),
        FieldKind::File => shown.text == given.text,
        _ => true,
    }
}

type Answered = Vec<(Question, PasteAnswer)>;

fn settled(
    random: &mut Random,
    mut write: impl FnMut(Option<Answers>) -> Pasted,
) -> (PasteReport, Answered) {
    let (asked, questions) = match write(None) {
        Pasted::Written(report) => return (report, Vec::new()),
        Pasted::Asked {
            asked, questions, ..
        } => (asked, questions),
    };
    let answered = questions.into_iter().map(|question| {
        let mut offered = vec![PasteAnswer::Empty];
        offered.extend(question.as_text.as_ref().map(|_| PasteAnswer::AsText));
        match &question.problem {
            liquid_core::Misfit::Missing { may_add: true, .. } => {
                offered.push(PasteAnswer::AddRows);
            }
            liquid_core::Misfit::Several { rows, .. } => {
                offered.push(PasteAnswer::Row(rows[0].0.clone()));
            }
            _ => {}
        }
        (question, random.one(&offered).clone())
    });
    let answered: Answered = answered.collect();
    let answers = answered.iter().map(|(_, answer)| answer.clone()).collect();
    match write(Some(Answers { asked, answers })) {
        Pasted::Written(report) => (report, answered),
        again => panic!("{again:?}"),
    }
}

fn told(answered: &Answered, column: &Column, given: &Given, seen: &Seen, row: usize) -> bool {
    let named = |(question, _): &&(Question, PasteAnswer)| {
        let parts = names(&given.text);
        let asked = question
            .examples
            .iter()
            .any(|it| parts.contains(&names(it)));
        question.field == column.name && (asked || question.count > question.examples.len())
    };
    answered.iter().filter(named).any(|(question, answer)| {
        let beside = question.as_text.as_ref().and_then(|name| {
            let at = seen.columns.iter().position(|it| it.name == *name)?;
            Some(seen.cells[row][at].text == given.text)
        });
        match answer {
            PasteAnswer::Empty => true,
            PasteAnswer::AsText => beside == Some(true),
            _ => false,
        }
    })
}

fn all_seen(sheets: &mut Sheets) -> Vec<(Vec<(String, FieldKind)>, Shown)> {
    let tables = sheets.w.every_table().unwrap();
    let seen = tables.into_iter().map(|table| {
        let (_, seen) = sheets.seen(&table.id);
        let columns = seen.columns.into_iter().map(|it| (it.name, it.kind));
        (columns.collect(), seen.cells)
    });
    seen.collect()
}

#[test]
fn every_pasted_value_is_in_the_table_the_question_or_the_report() {
    for seed in 1..=ROUNDS {
        let mut random = Random::of(seed);
        let random = &mut random;
        let mut s = Sheets::new(random);
        let clipboard = s.clipboard(random);
        let width = 1 + random.below(4);
        let range = s.range(random, width);
        let before = all_seen(&mut s);
        let paste = |answers| Paste {
            target: PasteTarget {
                grows: range.tables.len() == 1,
                range: range.clone(),
                height: 1,
                width: 1,
                fill: Vec::new(),
            },
            clipboard: clipboard.clone(),
            region: s.region.clone(),
            answers,
        };
        let (report, answered) = settled(random, |answers| {
            let written = s.w.paste_cells(owner(), Origin::Ui, &paste(answers));
            written.unwrap_or_else(|error| panic!("{seed}: {error:?}"))
        });
        let mut given = read_cells(&clipboard).unwrap();
        if report.names_skipped {
            given.remove(0);
        }
        let sides: Vec<_> = range.tables.iter().map(|it| s.seen(&it.table)).collect();
        for (at, cells) in given.iter().enumerate() {
            let place = range.rows.get(at);
            let table = place.map_or(0, |place| place.table);
            if place.is_none() && range.tables.len() > 1 {
                assert!(report.rows_left > 0, "{seed}");
                continue;
            }
            let (rows, seen) = &sides[table];
            let row = match place {
                Some(place) => rows.iter().position(|row| *row == place.row).unwrap(),
                None => 4 + at - range.rows.len(),
            };
            let first = range.tables[table].fields[0].as_ref().unwrap();
            let side = s
                .sides
                .iter()
                .find(|it| it.table == range.tables[table].table);
            let fields = &side.unwrap().fields;
            let first = fields.iter().position(|field| field == first).unwrap();
            for (column, given) in cells.iter().enumerate() {
                if column >= width && range.tables.len() > 1 {
                    assert!(report.columns_left > 0, "{seed}");
                    continue;
                }
                let column = match column < width {
                    true => first + column,
                    false => fields.len() + column - width,
                };
                let shown = &seen.cells[row][column];
                let column = &seen.columns[column];
                assert!(
                    holds(column, given, shown) || told(&answered, column, given, seen, row),
                    "{seed}: {given:?} into {} {:?} shows {shown:?}, asked {answered:?}",
                    column.name,
                    column.kind,
                );
            }
        }
        if report.applied.is_some() {
            s.w.undo(&owner()).unwrap().unwrap();
        }
        assert!(all_seen(&mut s) == before, "{seed}");
    }
}

#[test]
fn every_filled_value_is_in_the_table_or_the_question() {
    for seed in 1..=ROUNDS {
        let mut random = Random::of(seed);
        let random = &mut random;
        let mut s = Sheets::new(random);
        let width = 1 + random.below(4);
        let mut from = s.range(random, width);
        while from.rows.len() < 2 {
            from = s.range(random, width);
        }
        let onto = from.rows.split_off(1 + random.below(from.rows.len() - 1));
        let copied = s.w.copy_cells(&from, None, &s.region).unwrap();
        let given = read_cells(&copied).unwrap();
        let before = all_seen(&mut s);
        let fill = Fill {
            from,
            onto,
            added: 0,
            up: false,
            repeat: true,
            values: Vec::new(),
        };
        let (report, answered) = settled(random, |answers| {
            let Sheets { w, region, .. } = &mut s;
            let filled = w.fill_cells(owner(), Origin::Ui, &fill, region, answers.as_ref());
            filled
                .unwrap_or_else(|error| panic!("{seed}: {error:?}"))
                .written
        });
        for (at, place) in fill.onto.iter().enumerate() {
            let RangeTable { table, fields } = &fill.from.tables[place.table];
            let (rows, seen) = s.seen(table);
            let row = rows.iter().position(|row| *row == place.row).unwrap();
            let side = s.sides.iter().find(|side| side.table == *table).unwrap();
            for (column, given) in given[at % given.len()].iter().enumerate() {
                let field = fields[column].as_ref().unwrap();
                let column = side.fields.iter().position(|it| it == field).unwrap();
                let shown = &seen.cells[row][column];
                let column = &seen.columns[column];
                assert!(
                    holds(column, given, shown) || told(&answered, column, given, &seen, row),
                    "{seed}: {given:?} into {} {:?} shows {shown:?}, asked {answered:?}",
                    column.name,
                    column.kind,
                );
            }
        }
        if report.applied.is_some() {
            s.w.undo(&owner()).unwrap().unwrap();
        }
        assert!(all_seen(&mut s) == before, "{seed}");
    }
}

#[test]
fn every_value_pasted_into_a_page_is_in_its_new_table() {
    for seed in 1..=ROUNDS {
        let mut random = Random::of(seed);
        let random = &mut random;
        let mut s = Sheets::new(random);
        let clipboard = s.clipboard(random);
        let place = (&s.page.clone(), None);
        let region = s.region.clone();
        let made =
            s.w.paste_table(owner(), Origin::Ui, place, "Table", &clipboard, &region);
        let made = made.unwrap_or_else(|error| panic!("{seed}: {error:?}"));
        let Some(Created::Block { block, .. }) = made.applied.created else {
            panic!("{seed}: no Table")
        };
        let mut given = read_cells(&clipboard).unwrap();
        let (_, seen) = s.seen(&block);
        if made.rows < given.len() {
            for (given, column) in given.remove(0).iter().zip(&seen.columns) {
                assert!(column.name.starts_with(given.text.trim()), "{seed}");
            }
        }
        assert_eq!(seen.cells.len(), given.len(), "{seed}");
        for (given, shown) in given.iter().zip(&seen.cells) {
            for ((given, shown), column) in given.iter().zip(shown).zip(&seen.columns) {
                assert!(
                    holds(column, given, shown),
                    "{seed}: {given:?} into {:?} shows {shown:?}",
                    column.kind,
                );
            }
        }
    }
}
