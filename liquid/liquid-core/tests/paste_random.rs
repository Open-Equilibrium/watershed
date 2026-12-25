#![allow(clippy::unwrap_used)]

mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::*;
use liquid_core::{
    Answers, BlockId, Cell, CellFill, CellRange, Clipboard, Created, Database, Field, FieldChange,
    FieldId, FieldKind, Given, Mutation, NewOption, NumberFormat, NumberStyle, OptionId, Origin,
    PageId, Paste, PasteAnswer, PasteMisfit, PasteQuestion, PasteReport, PasteTarget, Pasted,
    RangeRow, RangeTable, Region, RowChange, RowId, TableChange, TypedCell, read_cells,
};

const ROUNDS: u64 = 60;
const TEXTS: [&str; 21] = [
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
    "12345678901234567890",
    "",
];
const LONG: [f64; 6] = [5.0, 1240.5, -3.0, 0.05, 3.456, 1_234_567_890_123_456.0];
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
    lists: [Side; 2],
}

struct Seen {
    fields: Vec<Field>,
    rows: Vec<RowId>,
    cells: Vec<Vec<Given>>,
}

#[derive(Clone, Debug, Default)]
struct Value {
    text: String,
    number: Option<f64>,
    currency: Option<String>,
    day: Option<String>,
    tick: Option<bool>,
    own: Option<(Cell, Option<BlockId>)>,
    from: Option<(FieldKind, NumberStyle)>,
    mixed: bool,
}

type Grid = Vec<Vec<Value>>;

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
            lists,
            page,
            w,
        };
        for name in ["Invoices", "Offers"] {
            let side = listed(&mut sheets.w, &area, name, &["Aster", "2", "Open", "no"]);
            sheets.sides.push(side);
            for at in 0..4 {
                sheets.add_field(random, &format!("{name} {at}"));
            }
        }
        sheets
    }

    fn add_field(&mut self, random: &mut Random, name: &str) {
        let Self {
            w, sides, lists, ..
        } = self;
        let at = sides.last().unwrap().fields.len();
        let first = w.database(&sides[0].table).unwrap().unwrap().fields;
        let kind = match first.get(at).filter(|_| random.below(2) == 0) {
            Some(beside) => beside.kind,
            None => *random.one(&KINDS),
        };
        let even = random.below(2) == 0;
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
                        .one(&[
                            NumberStyle::Plain,
                            NumberStyle::Percent,
                            NumberStyle::Currency("USD".into()),
                            NumberStyle::Currency("EUR".into()),
                        ])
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
        for (at, row) in side.rows.iter().enumerate() {
            let cell = match kind {
                FieldKind::Text => Cell::Text((*random.one(&TEXTS)).into()),
                FieldKind::Number if even => Cell::Number(1.25 * (at + 1) as f64),
                FieldKind::Number => Cell::Number(*random.one(&LONG)),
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

    fn clipboard(&mut self, random: &mut Random) -> (Clipboard, Grid) {
        let width = 1 + random.below(4);
        if random.below(2) == 0 {
            let range = self.range(random, width);
            let names: Vec<String> = (0..width).map(|at| format!("Field {at}")).collect();
            let names = (random.below(3) == 0).then_some(names.as_slice());
            let copied = self.w.copy_cells(&range, names, &self.region).unwrap();
            let mut grid = self.values(&range);
            if let Some(names) = names {
                grid.insert(0, names.iter().map(|name| self.typed(name)).collect());
            }
            return (copied, grid);
        }
        let texts = (0..=random.below(5)).map(|_| {
            let cells = (0..width).map(|_| *random.one(&TEXTS));
            cells.collect::<Vec<_>>()
        });
        let texts: Vec<Vec<&str>> = texts.collect();
        let line = |cells: &Vec<&str>| {
            let cells = cells.iter().map(|text| match text.contains(['\n', '"']) {
                true => format!("\"{}\"", text.replace('"', "\"\"")),
                false => (*text).to_owned(),
            });
            cells.collect::<Vec<_>>().join("\t") + "\n"
        };
        let clipboard = Clipboard {
            text: Some(texts.iter().map(line).collect()),
            ..Clipboard::default()
        };
        let typed = |cells: &Vec<&str>| cells.iter().map(|text| self.typed(text)).collect();
        (clipboard, texts.iter().map(typed).collect())
    }

    fn typed(&self, text: &str) -> Value {
        let (number, currency) = match text {
            "12" => (Some(12.0), None),
            "2" => (Some(2.0), None),
            "5%" => (Some(0.05), None),
            "€3.50" => (Some(3.5), Some("EUR".into())),
            "$7" => (Some(7.0), Some("USD".into())),
            "1,240.5" => (Some(1240.5), None),
            _ => (None, None),
        };
        let day = match text {
            "2026-05-02" => Some("2026-05-02"),
            "03/04/2026" if self.region.day_first => Some("2026-04-03"),
            "03/04/2026" => Some("2026-03-04"),
            _ => None,
        };
        Value {
            text: text.into(),
            number,
            currency,
            day: day.map(str::to_owned),
            tick: match text {
                "yes" | "x" => Some(true),
                "no" => Some(false),
                _ => None,
            },
            ..Value::default()
        }
    }

    fn values(&mut self, range: &CellRange) -> Grid {
        let sides: Vec<Seen> = range.tables.iter().map(|it| self.seen(&it.table)).collect();
        let rows = range.rows.iter().map(|RangeRow { table, row }| {
            let side = &sides[*table];
            let row = side.rows.iter().position(|it| it == row).unwrap();
            let fields = range.tables[*table].fields.iter();
            let cells = fields.map(|id| {
                let column = side
                    .fields
                    .iter()
                    .position(|it| Some(&it.id) == id.as_ref());
                let column = column.unwrap();
                let (field, shown) = (&side.fields[column], &side.cells[row][column]);
                let link = field.link.clone();
                let own = shown.own.clone();
                let value = Value {
                    text: shown.text.clone(),
                    own: own.clone().map(|own| (own, link)),
                    from: Some((field.kind, field.format.style.clone())),
                    ..Value::default()
                };
                match own {
                    Some(Cell::Number(number)) => Value {
                        number: Some(number),
                        currency: currency(field).map(str::to_owned),
                        ..value
                    },
                    Some(Cell::Date(day)) => Value {
                        day: Some(day),
                        ..value
                    },
                    Some(Cell::Checkbox(tick)) => Value {
                        tick: Some(tick),
                        ..value
                    },
                    None if field.kind == FieldKind::Formula => Value {
                        number: Some(6.0),
                        ..value
                    },
                    _ => Value {
                        own: value.own,
                        from: value.from,
                        ..self.typed(&value.text)
                    },
                }
            });
            cells.collect()
        });
        rows.collect()
    }

    fn seen(&mut self, table: &BlockId) -> Seen {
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
        Seen {
            cells: read_cells(&copied).unwrap(),
            fields,
            rows,
        }
    }

    fn every_table(&mut self) -> Vec<(Database, Vec<RowId>, Vec<Vec<Given>>)> {
        let tables = self.w.every_table().unwrap();
        let seen = tables.into_iter().map(|table| {
            let seen = self.seen(&table.id);
            let database = self.w.database(&table.id).unwrap().unwrap();
            (database, seen.rows, seen.cells)
        });
        seen.collect()
    }

    fn amount(&self, text: &str) -> (Option<f64>, Option<&'static str>) {
        let sign = |it: char| text.contains(it);
        let currency = sign('€').then_some("EUR");
        let currency = currency.or_else(|| (sign('$') || text.contains("USD")).then_some("USD"));
        let digits = text.replace(self.region.group, "");
        let digits = digits.replace(self.region.decimal, ".");
        let digits: String = digits
            .chars()
            .filter(|it| it.is_ascii_digit() || "-.".contains(*it))
            .collect();
        let number = digits.parse::<f64>().ok();
        let number = match text.ends_with('%') {
            true => number.map(|number| number / 100.0),
            false => number,
        };
        (number, currency)
    }

    fn says(&self, value: &Value, text: &str) -> bool {
        match &value.own {
            Some((Cell::Number(number), _)) => {
                let (told, currency) = self.amount(text);
                let close = |told: f64| (told - number).abs() < 1e-12;
                told.is_some_and(close) && currency == value.currency.as_deref()
            }
            _ => text == value.text,
        }
    }
}

fn mix(grid: &mut Grid) {
    for column in 0..grid.first().map_or(0, Vec::len) {
        let named = grid.iter().filter_map(|row| row[column].currency.clone());
        let mixed = named.collect::<BTreeSet<_>>().len() > 1;
        grid.iter_mut().for_each(|row| row[column].mixed = mixed);
    }
}

fn currency(field: &Field) -> Option<&str> {
    match &field.format.style {
        NumberStyle::Currency(code) => Some(code),
        _ => None,
    }
}

fn names(text: &str) -> Vec<String> {
    let mut names = vec![String::new()];
    let mut quoted = false;
    for letter in text.chars() {
        let name = names.last_mut().unwrap();
        match letter {
            '"' if quoted || name.trim().is_empty() => quoted = !quoted,
            ',' if !quoted => names.push(String::new()),
            _ => name.push(letter),
        }
    }
    names.iter().map(|name| name.trim().to_owned()).collect()
}

enum Judged {
    Blank,
    Fits,
    Asked(PasteMisfit),
    Named(Vec<String>),
}

#[derive(Default)]
struct Judge {
    asked: BTreeMap<(String, String), BTreeSet<String>>,
    cells: Vec<(BlockId, usize, usize, Value)>,
}

fn problem(misfit: &PasteMisfit) -> String {
    match misfit {
        PasteMisfit::Missing { .. } => "Missing".into(),
        PasteMisfit::Several { .. } => "Several".into(),
        other => format!("{other:?}"),
    }
}

fn named_twice(name: &str) -> bool {
    name == "Birch"
}

impl Sheets {
    fn judged(&mut self, field: &Field, value: &Value, held: &str) -> Judged {
        if value.text.trim().is_empty() {
            return Judged::Blank;
        }
        let other = |value: &Value| match (value.currency.as_deref(), currency(field)) {
            (Some(one), Some(other)) => one != other,
            (Some(_), None) => value.mixed,
            _ => false,
        };
        match field.kind {
            FieldKind::Number if value.number.is_none() => Judged::Asked(PasteMisfit::NoNumber),
            FieldKind::Number if other(value) => Judged::Asked(PasteMisfit::OtherCurrency),
            FieldKind::Date if value.day.is_none() => Judged::Asked(PasteMisfit::NoDate),
            FieldKind::Checkbox if value.tick.is_none() => Judged::Asked(PasteMisfit::NoCheck),
            FieldKind::File if matches!(value.own, Some((Cell::Files(_), _))) => Judged::Fits,
            FieldKind::File if held != value.text => Judged::Asked(PasteMisfit::NoFile),
            FieldKind::Link => {
                let same =
                    matches!(&value.own, Some((Cell::Links(_), link)) if *link == field.link);
                if same || !self.lists(field) {
                    return Judged::Fits;
                }
                let known = self.linked(field);
                let number = matches!(value.own, Some((Cell::Number(_), _)));
                match field.several && !number && !known.contains(&value.text) {
                    true => Judged::Named(names(&value.text)),
                    false => Judged::Named(vec![value.text.clone()]),
                }
            }
            _ => Judged::Fits,
        }
    }

    fn lists(&self, field: &Field) -> bool {
        let mut lists = self.lists.iter();
        lists.any(|it| Some(&it.table) == field.link.as_ref())
    }

    fn linked(&mut self, field: &Field) -> Vec<String> {
        let list = self.lists.iter();
        let mut list = list.filter(|it| Some(&it.table) == field.link.as_ref());
        match list.next().unwrap().rows.len() {
            _ if field.link.as_ref() == Some(&self.lists[0].table) => vec!["Aster", "Birch"],
            _ => vec!["Miller, Jr", "Open", "12"],
        }
        .into_iter()
        .map(str::to_owned)
        .collect()
    }

    fn place(
        &mut self,
        judge: &mut Judge,
        before: &Seen,
        (table, row, column): (&BlockId, usize, usize),
        value: &Value,
    ) {
        let place = (table.clone(), row, column, value.clone());
        judge.cells.push(place);
        let Some(field) = before.fields.get(column) else {
            return;
        };
        let held = before
            .cells
            .get(row)
            .map_or("", |cells| &cells[column].text);
        self.ask(judge, field, value, (row, held));
    }

    fn ask(&mut self, judge: &mut Judge, field: &Field, value: &Value, (row, held): (usize, &str)) {
        let mut ask = |problem: String, key: String| {
            let asked = judge.asked.entry((field.id.to_string(), problem));
            asked.or_default().insert(key);
        };
        match self.judged(field, value, held) {
            Judged::Blank | Judged::Fits => {}
            Judged::Asked(misfit) => ask(problem(&misfit), format!("{row}")),
            Judged::Named(names) => {
                let known = self.linked(field);
                for name in names {
                    if !known.contains(&name) {
                        ask("Missing".into(), name);
                    } else if named_twice(&name) {
                        ask("Several".into(), format!("{name} {row}"));
                    }
                }
            }
        }
    }

    fn settle(
        &mut self,
        told: &str,
        judge: &mut Judge,
        before: &[(BlockId, Seen)],
        given: &Answered,
    ) {
        let after: BTreeMap<BlockId, Seen> = before
            .iter()
            .map(|(table, _)| (table.clone(), self.seen(table)))
            .collect();
        for (table, row, column, value) in judge.cells.clone() {
            let (_, known) = before.iter().find(|(id, _)| *id == table).unwrap();
            if column >= known.fields.len() {
                self.ask(judge, &after[&table].fields[column], &value, (row, ""));
            }
        }
        let mut answers = BTreeMap::new();
        for (question, answer) in given {
            let mut fields = after.values().flat_map(|seen| &seen.fields);
            let field = fields.find(|field| field.name == question.field).unwrap();
            let key = (field.id.to_string(), problem(&question.problem));
            let count = judge.asked.get(&key).map_or(0, BTreeSet::len);
            assert_eq!(question.count, count, "{told}: {question:?}");
            answers.insert(key, (question, answer));
        }
        let wanted: Vec<_> = judge.asked.keys().collect();
        assert_eq!(answers.keys().collect::<Vec<_>>(), wanted, "{told}");
        for (table, row, column, value) in &judge.cells {
            let (_, before) = before.iter().find(|(id, _)| id == table).unwrap();
            let after = &after[table];
            let (field, shown) = (&after.fields[*column], &after.cells[*row][*column]);
            let held = before
                .cells
                .get(*row)
                .and_then(|cells| cells.get(*column))
                .cloned()
                .unwrap_or_default();
            if !fillable(field.kind) {
                let new = *row >= before.rows.len();
                assert!(new || *shown == held, "{told}: {}", field.name);
                continue;
            }
            let answer = |problem: &str| {
                let key = (field.id.to_string(), problem.to_owned());
                answers.get(&key).copied()
            };
            let told = format!("{told}: {value:?} into {field:?} shows {shown:?}, asked {given:?}");
            match self.judged(field, value, &held.text) {
                Judged::Blank => assert!(empty(shown), "{told}"),
                Judged::Fits => assert!(self.holds(field, value, shown), "{told}"),
                Judged::Asked(misfit) => {
                    let (question, answer) = answer(&problem(&misfit)).expect(&told);
                    match field.kind {
                        FieldKind::File => assert_eq!(shown, &held, "{told}"),
                        _ => assert!(empty(shown), "{told}"),
                    }
                    if *answer == PasteAnswer::AsText {
                        let name = question.as_text.as_ref();
                        let mut fields = after.fields.iter();
                        let beside = fields.position(|it| Some(&it.name) == name).unwrap();
                        let beside = &after.cells[*row][beside].text;
                        assert!(self.says(value, beside), "{told}, beside {beside:?}");
                    }
                }
                Judged::Named(mut wanted) => {
                    let known = self.linked(field);
                    let left = |problem: &str| {
                        answer(problem).is_none_or(|(_, answer)| *answer == PasteAnswer::Empty)
                    };
                    wanted.retain(|name| match known.contains(name) {
                        true => !named_twice(name) || !left("Several"),
                        false => !left("Missing"),
                    });
                    let mut shown = names(&shown.text);
                    shown.retain(|name| !name.is_empty());
                    let set = |names: &[String]| names.iter().cloned().collect::<BTreeSet<_>>();
                    assert_eq!(set(&shown), set(&wanted), "{told}");
                }
            }
        }
    }

    fn holds(&self, field: &Field, value: &Value, shown: &Given) -> bool {
        match field.kind {
            FieldKind::Text => self.says(value, &shown.text),
            FieldKind::Number => match (&shown.own, value.number) {
                (Some(Cell::Number(shown)), Some(number)) => (shown - number).abs() < 1e-12,
                _ => false,
            },
            FieldKind::Date => shown.own == value.day.clone().map(Cell::Date),
            FieldKind::Checkbox => {
                shown.own.clone().unwrap_or(Cell::Checkbox(false))
                    == Cell::Checkbox(value.tick.unwrap())
            }
            FieldKind::Select if matches!(value.own, Some((Cell::Number(_), _))) => {
                self.says(value, shown.text.trim_matches('"'))
            }
            FieldKind::Link if !self.lists(field) => !empty(shown),
            FieldKind::Select | FieldKind::Link => {
                let set = |text: &str| {
                    let whole = !field.several && field.kind == FieldKind::Select;
                    let names = if whole {
                        vec![text.into()]
                    } else {
                        names(text)
                    };
                    let names = names.iter().map(|name| name.to_lowercase());
                    names.collect::<BTreeSet<_>>()
                };
                set(&shown.text) == set(&value.text)
            }
            _ => shown.text == value.text,
        }
    }
}

fn fillable(kind: FieldKind) -> bool {
    !matches!(kind, FieldKind::Formula | FieldKind::Button)
}

fn empty(shown: &Given) -> bool {
    matches!(shown.own, None | Some(Cell::Empty | Cell::Checkbox(false)))
}

type Answered = Vec<(PasteQuestion, PasteAnswer)>;

fn settled(
    random: &mut Random,
    mut write: impl FnMut(Option<Answers>) -> Pasted,
) -> (PasteReport, Answered) {
    let (asked, questions) = match write(None) {
        Pasted::Written(report) => return (*report, Vec::new()),
        Pasted::Asked {
            asked, questions, ..
        } => (asked, questions),
    };
    let answered = questions.into_iter().map(|question| {
        let mut offered = vec![PasteAnswer::Empty];
        offered.extend(question.as_text.as_ref().map(|_| PasteAnswer::AsText));
        match &question.problem {
            PasteMisfit::Missing { may_add: true, .. } => {
                offered.push(PasteAnswer::AddRows);
            }
            PasteMisfit::Several { rows, .. } => {
                offered.push(PasteAnswer::Row(rows[0].0.clone()));
            }
            _ => {}
        }
        (question, random.one(&offered).clone())
    });
    let answered: Answered = answered.collect();
    let answers = answered.iter().map(|(_, answer)| answer.clone()).collect();
    match write(Some(Answers { asked, answers })) {
        Pasted::Written(report) => (*report, answered),
        again => panic!("{again:?}"),
    }
}

fn day_after(day: &str, days: i64) -> String {
    let mut parts = day.split('-').map(|part| part.parse::<i64>().unwrap());
    let mut part = || parts.next().unwrap();
    let (mut year, mut month, mut day) = (part(), part(), part() + days);
    let length = |year: i64, month: i64| match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    while day < 1 {
        (year, month) = if month == 1 {
            (year - 1, 12)
        } else {
            (year, month - 1)
        };
        day += length(year, month);
    }
    while day > length(year, month) {
        day -= length(year, month);
        (year, month) = if month == 12 {
            (year + 1, 1)
        } else {
            (year, month + 1)
        };
    }
    format!("{year:04}-{month:02}-{day:02}")
}

fn continued(source: &[Value], place: i64) -> Option<Value> {
    let own = |value: &Value| value.own.is_some();
    let alike = source.iter().all(|it| own(it) && it.from == source[0].from);
    let step = |steps: Vec<f64>| {
        let first = *steps.first()?;
        let even = steps.iter().all(|step| (step - first).abs() < 1e-9);
        (even && first.abs() > 1e-9).then_some(first)
    };
    if !alike {
        return None;
    }
    let numbers: Option<Vec<f64>> = source.iter().map(|it| it.number).collect();
    if let Some(numbers) = numbers.filter(|_| matches!(source[0].own, Some((Cell::Number(_), _)))) {
        let step = step(numbers.windows(2).map(|pair| pair[1] - pair[0]).collect())?;
        let number = step.mul_add(place as f64, numbers[0]);
        let number = (number * 1e6).round() / 1e6;
        return Some(Value {
            text: number.to_string(),
            number: Some(number),
            own: Some((Cell::Number(number), None)),
            currency: source[0].currency.clone(),
            ..Value::default()
        });
    }
    let days: Option<Vec<&str>> = source.iter().map(|it| it.day.as_deref()).collect();
    let days = days.filter(|_| matches!(source[0].own, Some((Cell::Date(_), _))))?;
    let days_from = |day: &str| {
        let day = (-400..400).find(|at| day_after(days[0], *at) == day);
        day.unwrap() as f64
    };
    let days: Vec<f64> = days.iter().map(|day| days_from(day)).collect();
    let step = match days.len() {
        1 => 1.0,
        _ => step(days.windows(2).map(|pair| pair[1] - pair[0]).collect())?,
    };
    let day = day_after(source[0].day.as_ref()?, step as i64 * place);
    Some(Value {
        text: day.clone(),
        own: Some((Cell::Date(day.clone()), None)),
        day: Some(day),
        ..Value::default()
    })
}

#[test]
fn a_paste_writes_each_value_as_it_is_or_asks_about_just_that_value() {
    for seed in 1..=ROUNDS {
        let mut random = Random::of(seed);
        let random = &mut random;
        let mut s = Sheets::new(random);
        let (clipboard, mut grid) = s.clipboard(random);
        let width = 1 + random.below(4);
        let range = s.range(random, width);
        let whole = s.every_table();
        let tables = range.tables.iter().map(|it| it.table.clone());
        let before: Vec<(BlockId, Seen)> = tables.map(|it| (it.clone(), s.seen(&it))).collect();
        let grows = range.tables.len() == 1;
        let paste = |answers| Paste {
            target: PasteTarget {
                grows,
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
        if report.names_skipped {
            grid.remove(0);
        }
        mix(&mut grid);
        let below = grid.len().saturating_sub(range.rows.len());
        let beside = grid.first().map_or(0, Vec::len).saturating_sub(width);
        if !grows {
            assert_eq!(
                (report.rows_left, report.columns_left),
                (below, beside),
                "{seed}"
            );
        }
        let mut judge = Judge::default();
        for (at, values) in grid.iter().enumerate() {
            let place = range.rows.get(at);
            if place.is_none() && !grows {
                continue;
            }
            let table = place.map_or(0, |place| place.table);
            let (id, seen) = &before[table];
            let row = match place {
                Some(place) => seen.rows.iter().position(|row| *row == place.row).unwrap(),
                None => seen.rows.len() + at - range.rows.len(),
            };
            let first = range.tables[table].fields[0].as_ref();
            let first = seen
                .fields
                .iter()
                .position(|it| Some(&it.id) == first)
                .unwrap();
            for (column, value) in values.iter().enumerate() {
                if column >= width && !grows {
                    continue;
                }
                let column = match column < width {
                    true => first + column,
                    false => seen.fields.len() + column - width,
                };
                s.place(&mut judge, seen, (id, row, column), value);
            }
        }
        s.settle(&format!("{seed}"), &mut judge, &before, &answered);
        if report.applied.is_some() {
            s.w.undo(&owner()).unwrap().unwrap();
        }
        assert!(s.every_table() == whole, "{seed}");
    }
}

#[test]
fn a_fill_writes_each_value_as_shown_before_or_asks_about_just_that_value() {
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
        let mut source = s.values(&from);
        mix(&mut source);
        let whole = s.every_table();
        let tables = from.tables.iter().map(|it| it.table.clone());
        let before: Vec<(BlockId, Seen)> = tables.map(|it| (it.clone(), s.seen(&it))).collect();
        let up = random.below(3) == 0;
        let fill = CellFill {
            added: if up || from.tables.len() > 1 {
                0
            } else {
                random.below(3)
            },
            repeat: random.below(2) == 0,
            values: Vec::new(),
            from,
            onto,
            up,
        };
        let shown = s.w.fill_shown(&fill, &s.region, 0, 100).unwrap();
        let (report, answered) = settled(random, |answers| {
            let Sheets { w, region, .. } = &mut s;
            let filled = w.fill_cells(owner(), Origin::Ui, &fill, region, answers.as_ref());
            filled
                .unwrap_or_else(|error| panic!("{seed}: {error:?}"))
                .written
        });
        assert_eq!(shown.len(), fill.onto.len() + fill.added, "{seed}");
        let mut judge = Judge::default();
        for (at, shown) in shown.iter().enumerate() {
            let place = fill.onto.get(at);
            let table = place.map_or(0, |place| place.table);
            let (id, seen) = &before[table];
            let row = match place {
                Some(place) => seen.rows.iter().position(|row| *row == place.row).unwrap(),
                None => seen.rows.len() + at - fill.onto.len(),
            };
            let place = match up {
                true => -1 - at as i64,
                false => (source.len() + at) as i64,
            };
            assert_eq!(shown.len(), width, "{seed}");
            for (column, shown) in shown.iter().enumerate() {
                let values: Vec<Value> = source.iter().map(|row| row[column].clone()).collect();
                let series = continued(&values, place).filter(|_| !fill.repeat);
                let again = place.rem_euclid(values.len() as i64) as usize;
                let value = series.unwrap_or_else(|| values[again].clone());
                let field = fill.from.tables[table].fields[column].as_ref();
                let column = seen
                    .fields
                    .iter()
                    .position(|it| Some(&it.id) == field)
                    .unwrap();
                assert_eq!(
                    shown.is_some(),
                    fillable(seen.fields[column].kind),
                    "{seed}"
                );
                if let Some(shown) = shown {
                    let same = match &shown.cell {
                        Cell::Empty => s.says(&value, &shown.text),
                        Cell::Number(it) => (it - value.number.unwrap()).abs() < 1e-9,
                        Cell::Date(day) => Some(day) == value.day.as_ref(),
                        _ => shown.text == value.text,
                    };
                    assert!(same, "{seed}: {value:?} is shown as {shown:?}");
                }
                s.place(&mut judge, seen, (id, row, column), &value);
            }
        }
        s.settle(&format!("{seed}"), &mut judge, &before, &answered);
        if report.applied.is_some() {
            s.w.undo(&owner()).unwrap().unwrap();
        }
        assert!(s.every_table() == whole, "{seed}");
    }
}

#[test]
fn a_page_paste_makes_a_table_of_every_value_and_undo_takes_it_away() {
    for seed in 1..=ROUNDS {
        let mut random = Random::of(seed);
        let random = &mut random;
        let mut s = Sheets::new(random);
        let (clipboard, mut grid) = s.clipboard(random);
        let whole = s.every_table();
        let views = s.w.views(&s.page, 0, 100).unwrap();
        let place = (&s.page.clone(), None);
        let region = s.region.clone();
        let Some(cells) = liquid_core::cells_for_table(&clipboard) else {
            let one = grid.iter().map(Vec::len).sum::<usize>() < 2;
            assert!(one || clipboard.own.is_none(), "{seed}");
            continue;
        };
        let made =
            s.w.paste_table(owner(), Origin::Ui, place, "Table", cells, &region);
        let made = made.unwrap_or_else(|error| panic!("{seed}: {error:?}"));
        let Some(Created::Block { block, .. }) = made.applied.created else {
            panic!("{seed}: no Table")
        };
        let seen = s.seen(&block);
        assert_eq!(seen.fields.len(), grid[0].len(), "{seed}");
        if made.rows < grid.len() {
            for (given, field) in grid.remove(0).iter().zip(&seen.fields) {
                assert!(field.name.starts_with(given.text.trim()), "{seed}");
            }
        }
        assert_eq!(seen.cells.len(), grid.len(), "{seed}");
        for (values, shown) in grid.iter().zip(&seen.cells) {
            assert_eq!(shown.len(), values.len(), "{seed}");
            for ((value, shown), field) in values.iter().zip(shown).zip(&seen.fields) {
                let kept = match value.text.trim().is_empty() {
                    true => empty(shown),
                    false => s.holds(field, value, shown),
                };
                assert!(kept, "{seed}: {value:?} into {field:?} shows {shown:?}");
            }
        }
        s.w.undo(&owner()).unwrap().unwrap();
        assert_eq!(s.w.views(&s.page, 0, 100).unwrap(), views, "{seed}");
        assert!(s.every_table() == whole, "{seed}");
    }
}

type Said = (
    &'static str,
    [Option<f64>; 2],
    Option<&'static str>,
    Option<bool>,
);
const SAID: [Said; 14] = [
    ("Aster", [None, None], None, None),
    ("7", [Some(7.0), Some(7.0)], None, None),
    ("5%", [Some(0.05), Some(0.05)], None, None),
    ("-3", [Some(-3.0), Some(-3.0)], None, None),
    ("007", [None, None], None, None),
    ("1,50", [None, Some(1.5)], None, None),
    ("2.25", [Some(2.25), None], None, None),
    ("1.240,5", [None, Some(1240.5)], None, None),
    ("1234567890123456", [None, None], None, None),
    ("12345678901234567890", [None, None], None, None),
    ("2026-05-02", [None, None], Some("2026-05-02"), None),
    ("03.04.2026", [None, None], Some("2026-04-03"), None),
    ("yes", [None, None], None, Some(true)),
    ("no", [None, None], None, Some(false)),
];
const SOURCES: [FieldKind; 8] = [
    FieldKind::Text,
    FieldKind::Number,
    FieldKind::Date,
    FieldKind::Checkbox,
    FieldKind::Select,
    FieldKind::Select,
    FieldKind::Link,
    FieldKind::Formula,
];

struct Turning {
    cells: Vec<Cell>,
    texts: Vec<String>,
    number: Option<f64>,
    several: bool,
}

impl Sheets {
    fn spelled(&self, number: f64) -> String {
        let text = number.to_string();
        let (whole, decimals) = text.split_once('.').unwrap_or((&text, ""));
        let (sign, whole) = whole.strip_prefix('-').map_or(("", whole), |it| ("-", it));
        let mut told = String::new();
        for (at, digit) in whole.chars().enumerate() {
            if at > 0 && (whole.len() - at).is_multiple_of(3) {
                told.push(self.region.group);
            }
            told.push(digit);
        }
        match decimals {
            "" => format!("{sign}{told}"),
            _ => format!("{sign}{told}{}{decimals}", self.region.decimal),
        }
    }

    fn turning(&mut self, random: &mut Random, field: &FieldId, kind: FieldKind) -> Turning {
        let count = self.sides[0].rows.len();
        let mut said: Vec<&str> = (0..count).map(|_| random.one(&SAID).0).collect();
        let several = matches!(kind, FieldKind::Select | FieldKind::Link) && random.below(2) == 0;
        let table = self.sides[0].table.clone();
        let mut change = FieldChange {
            field: field.clone(),
            added: true,
            name: "Found".into(),
            kind,
            several,
            format: NumberFormat::default(),
            link: None,
            formula: String::new(),
            found: true,
        };
        let mut options = Vec::new();
        let mut number = None;
        let one = |text: &str| (Cell::Text(text.into()), text.to_owned());
        let told: Vec<(Cell, String)> = match kind {
            FieldKind::Number => {
                let numbers = said.iter().map(|_| *random.one(&LONG));
                let numbers: Vec<f64> = numbers.collect();
                let told = numbers
                    .iter()
                    .map(|it| (Cell::Number(*it), self.spelled(*it)));
                told.collect()
            }
            FieldKind::Date => {
                let days = said
                    .iter()
                    .map(|_| *random.one(&["2026-05-02", "2026-12-31"]));
                days.map(|day| (Cell::Date(day.into()), day.into()))
                    .collect()
            }
            FieldKind::Checkbox => {
                let ticks = said.iter().map(|_| random.below(2) == 0);
                let told = ticks.map(|tick| (Cell::Checkbox(tick), tick.to_string()));
                told.collect()
            }
            FieldKind::Select => {
                let named = said.iter().map(|text| {
                    let known = options.iter().find(|it: &&NewOption| it.name == *text);
                    let option = known.cloned().unwrap_or_else(|| NewOption {
                        field: field.clone(),
                        option: OptionId::new().unwrap(),
                        name: (*text).into(),
                        color: 0,
                    });
                    options.push(option.clone());
                    (option.option, *text)
                });
                let named: Vec<_> = named.collect();
                let mut seen = BTreeSet::new();
                options.retain(|it| seen.insert(it.name.clone()));
                let held = |id: OptionId| match several {
                    true => Cell::Options(vec![id]),
                    false => Cell::Select(id),
                };
                let name = |text: &str| match several && text.contains(',') {
                    true => format!("\"{text}\""),
                    false => text.to_owned(),
                };
                let told = named.into_iter().map(|(id, text)| (held(id), name(text)));
                told.collect()
            }
            FieldKind::Link => {
                let area = area(&mut self.w, "Names");
                said.sort_unstable();
                said.dedup();
                let names = listed(&mut self.w, &area, "Names", &said);
                change.link = Some(names.table.clone());
                let rows = (0..count).map(|_| random.below(names.rows.len()));
                let name = |text: &str| match text.contains(',') {
                    true => format!("\"{text}\""),
                    false => text.to_owned(),
                };
                rows.map(|at| (Cell::Links(vec![names.rows[at].clone()]), name(said[at])))
                    .collect()
            }
            FieldKind::Formula => {
                let text = said[0];
                let told = match random.below(2) {
                    0 => {
                        let long = *random.one(&LONG);
                        number = Some(long);
                        change.formula = long.to_string();
                        self.spelled(long)
                    }
                    _ => {
                        change.formula = format!("\"{text}\"");
                        text.to_owned()
                    }
                };
                change.added = false;
                (0..count).map(|_| (Cell::Empty, told.clone())).collect()
            }
            _ => said.iter().map(|text| one(text)).collect(),
        };
        let rows = self.sides[0].rows.iter().zip(&told);
        let rows = rows.filter(|(_, (cell, _))| *cell != Cell::Empty);
        let rows = rows.map(|(row, (cell, _))| {
            RowChange::of(row.clone(), vec![(field.clone(), cell.clone())])
        });
        let rows = rows.collect();
        let mut fields = vec![change];
        if kind == FieldKind::Formula {
            fields.insert(
                0,
                FieldChange {
                    added: true,
                    kind: FieldKind::Text,
                    formula: String::new(),
                    ..fields[0].clone()
                },
            );
        }
        let tables = vec![TableChange {
            fields,
            options,
            rows,
            ..TableChange::of(table)
        }];
        apply(&mut self.w, Mutation::ChangeTables { tables }).unwrap();
        let (cells, texts) = told.into_iter().unzip();
        Turning {
            cells,
            texts,
            number,
            several,
        }
    }

    fn said(&self, texts: &[String], to: FieldKind) -> Vec<Cell> {
        let own = usize::from(self.region.day_first);
        let known = |text: &String| SAID.iter().find(|it| it.0 == text);
        let spelled = |text: &String, order: usize| known(text).and_then(|it| it.1[order]);
        let count = |order: usize| {
            texts
                .iter()
                .filter(|it| spelled(it, order).is_some())
                .count()
        };
        let misread = texts.iter().any(|text| {
            let said = spelled(text, own);
            said.is_some() && said != spelled(text, 1 - own)
        });
        let order = if count(1 - own) > count(own) && !misread {
            1 - own
        } else {
            own
        };
        let read = |text: &String| match to {
            FieldKind::Number => spelled(text, order).map(Cell::Number),
            FieldKind::Date => {
                let day = known(text).and_then(|it| it.2);
                let day = day.or_else(|| (text == "2026-12-31").then_some("2026-12-31"));
                day.map(|day| Cell::Date(day.into()))
            }
            FieldKind::Checkbox => {
                let tick = known(text).and_then(|it| it.3);
                tick.or_else(|| text.parse().ok()).map(Cell::Checkbox)
            }
            _ => None,
        };
        let read = texts.iter().map(|text| {
            let kept = || Cell::Text(text.clone());
            read(text).unwrap_or_else(kept)
        });
        read.collect()
    }

    fn held(&mut self, field: &FieldId) -> Vec<Cell> {
        let table = self.sides[0].table.clone();
        let rows = self.w.rows(&table, &all()).unwrap().rows;
        let held = rows.iter().map(|row| row.cell(field).cloned());
        held.map(|cell| cell.unwrap_or(Cell::Empty)).collect()
    }
}

#[test]
fn a_found_field_of_any_kind_keeps_or_reads_what_each_cell_says() {
    let kinds = [
        FieldKind::Text,
        FieldKind::Number,
        FieldKind::Date,
        FieldKind::Checkbox,
        FieldKind::Select,
    ];
    let mut wrong = Vec::new();
    for seed in 1..=ROUNDS * 5 {
        let mut random = Random::of(seed);
        let random = &mut random;
        let mut s = Sheets::new(random);
        let table = s.sides[0].table.clone();
        let from = *random.one(&SOURCES);
        let to = *random.one(&kinds);
        let field = FieldId::new().unwrap();
        let held = s.turning(random, &field, from);
        let whole = s.every_table();
        let region = s.region.clone();
        let typed = to == FieldKind::Text && from != FieldKind::Formula && random.below(2) == 0;
        let mut wanted = match to {
            _ if from == to => held.cells.clone(),
            FieldKind::Number if held.number.is_some() => {
                vec![Cell::Number(held.number.unwrap()); held.cells.len()]
            }
            FieldKind::Text | FieldKind::Select => s.said(&held.texts, FieldKind::Text),
            _ => {
                let raw = |text: &String| match from == FieldKind::Select && held.several {
                    true => text.trim_matches('"').to_owned(),
                    false => text.clone(),
                };
                let read = s.said(&held.texts.iter().map(raw).collect::<Vec<_>>(), to);
                let kept = read.into_iter().zip(&held.texts);
                let kept = kept.map(|(cell, text)| match cell {
                    Cell::Text(_) => Cell::Text(text.clone()),
                    cell => cell,
                });
                kept.collect()
            }
        };
        if typed && from != to {
            let cell = TypedCell {
                table: table.clone(),
                row: s.sides[0].rows[0].clone(),
                field: field.clone(),
                text: "perhaps so".into(),
            };
            s.w.type_found(owner(), Origin::Ui, &cell, &region).unwrap();
            wanted[0] = Cell::Text("perhaps so".into());
        } else {
            s.w.choose_found_kind(owner(), Origin::Ui, &table, &field, (to, None), &region)
                .unwrap();
        }
        let database = s.w.database(&table).unwrap().unwrap();
        let read = database.fields.iter().find(|it| it.id == field).unwrap();
        assert_eq!(read.kind, to, "{seed}");
        let mut cells = s.held(&field);
        if to == FieldKind::Select && from != to {
            let name = |id: &OptionId| {
                let option = read.options.iter().find(|it| it.id == *id);
                option.unwrap().name.clone()
            };
            for cell in &mut cells {
                match cell {
                    Cell::Select(id) => *cell = Cell::Text(name(id)),
                    Cell::Options(ids) if ids.len() == 1 => *cell = Cell::Text(name(&ids[0])),
                    _ => {}
                }
            }
            if held.several {
                wanted = wanted
                    .into_iter()
                    .map(|cell| match cell {
                        Cell::Text(text) => Cell::Text(text.trim_matches('"').into()),
                        cell => cell,
                    })
                    .collect();
            }
        }
        if cells != wanted {
            let german = region.day_first;
            wrong.push(format!(
                "{seed}: {from:?} to {to:?}, typed {typed}, German {german}: {:?} became {cells:?}, not {wanted:?}",
                held.texts
            ));
        }
        s.w.undo(&owner()).unwrap().unwrap();
        assert!(s.every_table() == whole, "{seed}");
    }
    assert!(wrong.is_empty(), "{}\n{}", wrong.len(), wrong.join("\n"));
}
