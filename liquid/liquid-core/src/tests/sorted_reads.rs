use std::cmp::Ordering;

use super::table_reads::{field, row, tasks};
use super::wander::{Dice, Wander, person};
use super::*;
use crate::database_query::{SOUGHT, checked, matches, value_cell};
use crate::moving_date::Today;
use crate::row_order::KEYED;
use crate::{
    Cell, Database, FieldId, FieldTotal, Match, NumberFormat, NumberStyle, Row, RowId, RowQuery,
    Sort, Total,
};

pub(super) fn every_row() -> RowQuery {
    RowQuery {
        limit: usize::MAX,
        ..row_query()
    }
}

pub(super) fn by(field: &FieldId, descending: bool) -> Sort {
    Sort {
        field: field.clone(),
        descending,
    }
}

fn read<T>(ask: impl FnOnce() -> T) -> (T, [usize; 2]) {
    SOUGHT.set(0);
    KEYED.set(0);
    let read = ask();
    (read, [SOUGHT.get(), KEYED.get()])
}

#[test]
fn one_row_move_or_edit_does_not_read_every_rows_history() {
    let super::table_reads::Tasks {
        mut workspace,
        tasks,
        title,
        ..
    } = tasks();
    let w = &mut workspace;
    let ids = w.row_ids(&tasks, &every_row()).unwrap();
    for row in &ids[..20] {
        let page = w.row_page(&tasks, row).unwrap();
        add_text(w, &page, None, "Note");
    }
    HISTORY_READS.set(0);
    let credit = w.carried_edits(&tasks, &ids[..1]).unwrap();
    let read = HISTORY_READS.get();
    assert_eq!(credit.len(), 1);
    assert!(read < 10, "{read}");
    field(w, &tasks, "Edited", FieldKind::EditedBy);
    w.rows(&tasks, &every_row()).unwrap();
    apply(
        w,
        Mutation::SetCell {
            block: tasks.clone(),
            row: ids[1].clone(),
            field: title.clone(),
            value: Cell::Text("New".into()),
        },
    )
    .unwrap();
    HISTORY_READS.set(0);
    w.rows(&tasks, &every_row()).unwrap();
    let read = HISTORY_READS.get();
    assert!(read < 15, "{read}");
    let gone = Mutation::RemoveRow {
        block: tasks.clone(),
        row: ids[2].clone(),
    };
    for change in [gone, cell_change(&tasks, &ids[3], &title, Cell::Empty)] {
        apply(w, change).unwrap();
        w.rows(&tasks, &every_row()).unwrap();
        HISTORY_READS.set(0);
        w.undo(&person()).unwrap();
        let shown = w.rows(&tasks, &every_row()).unwrap();
        let read = HISTORY_READS.get();
        assert!(read < 100, "{read}");
        w.docs.clear();
        assert_eq!(w.rows(&tasks, &every_row()).unwrap(), shown);
    }
}

#[test]
fn scrolling_a_sorted_table_sorts_its_rows_once() {
    let mut tasks = tasks();
    let (table, title) = (tasks.tasks.clone(), tasks.title.clone());
    let workspace = &mut tasks.workspace;
    let count = workspace.rows(&table, &every_row()).unwrap().count;
    let mut sorted = RowQuery {
        sorts: vec![by(&title, true)],
        limit: 10,
        ..every_row()
    };
    let (_, first) = read(|| workspace.rows(&table, &sorted).unwrap());
    assert_eq!(first, [count, count]);
    for start in [10, 40, 0] {
        sorted.start = start;
        let (_, scrolled) = read(|| {
            workspace.rows(&table, &sorted).unwrap();
            workspace.row_ids(&table, &sorted).unwrap();
            workspace.groups(&table, &sorted, &title).unwrap();
        });
        assert_eq!(scrolled, [0, 0]);
    }
    let filtered = RowQuery {
        filters: vec![filter(&title, Match::Contains("1".into()))],
        ..sorted.clone()
    };
    let (found, first) = read(|| workspace.rows(&table, &filtered).unwrap().count);
    assert_eq!(first, [count, found]);
    let (_, again) = read(|| {
        workspace.rows(&table, &filtered).unwrap();
        workspace.rows(&table, &sorted).unwrap();
    });
    assert_eq!(again, [0, 0]);
    let first = workspace.rows(&table, &sorted).unwrap().rows[0].id.clone();
    let rename = cell_change(&table, &first, &title, Cell::Text("A task".into()));
    apply(workspace, rename).unwrap();
    let last = RowQuery {
        start: count - 1,
        ..sorted
    };
    let (shown, after) = read(|| workspace.rows(&table, &last).unwrap().rows);
    assert_eq!((&shown[0].id, after), (&first, [count, count]));
}

fn shown(row: &Row, field: &FieldId) -> Option<Cell> {
    match row.computed(field) {
        Some(value) => value_cell(value),
        None => row.cell(field).cloned(),
    }
}

fn rank(cell: &Cell) -> u8 {
    match cell {
        Cell::Number(_) => 1,
        Cell::Date(_) => 2,
        Cell::Text(_) => 3,
        Cell::Checkbox(_) => 4,
        Cell::Select(_) | Cell::Options(_) => 5,
        _ => panic!("{cell:?} in a sorted field"),
    }
}

fn anew(a: &Cell, b: &Cell, database: &Database) -> Ordering {
    let place = |cell: &Cell| {
        let mut options = database.fields.iter().flat_map(|field| &field.options);
        let first = crate::values::ids(cell).first().copied()?.to_owned();
        options.position(|option| option.id.as_str() == first)
    };
    match (a, b) {
        (Cell::Text(a), Cell::Text(b)) => a.to_lowercase().cmp(&b.to_lowercase()),
        (Cell::Number(a), Cell::Number(b)) => a.total_cmp(b),
        (Cell::Date(a), Cell::Date(b)) => a.cmp(b),
        (Cell::Id(a), Cell::Id(b)) => (&a.prefix, a.number).cmp(&(&b.prefix, b.number)),
        (Cell::Checkbox(a), Cell::Checkbox(b)) => a.cmp(b),
        (Cell::Select(_) | Cell::Options(_), Cell::Select(_) | Cell::Options(_)) => {
            place(a).cmp(&place(b))
        }
        _ => rank(a).cmp(&rank(b)),
    }
}

fn found(database: &Database, row: &Row, search: &str) -> bool {
    database
        .fields
        .iter()
        .any(|field| match row.cell(&field.id) {
            Some(Cell::Text(text)) => text.to_lowercase().contains(search),
            Some(Cell::Id(id)) => id.to_string().to_lowercase().contains(search),
            Some(cell) => field.options.iter().any(|option| {
                crate::values::ids(cell).contains(&option.id.as_str())
                    && option.name.to_lowercase().contains(search)
            }),
            None => false,
        })
}

fn read_anew(database: &Database, all: &[Row], query: &RowQuery) -> Vec<Row> {
    let mut rows: Vec<Row> = all
        .iter()
        .filter(|row| {
            query
                .filters
                .iter()
                .all(|filter| matches(shown(row, &filter.field).as_ref(), &filter.matches))
        })
        .filter(|row| match &query.search {
            Some(search) => found(database, row, search),
            None => true,
        })
        .cloned()
        .collect();
    rows.sort_by(|a, b| {
        let one = |sort: &Sort| match (shown(a, &sort.field), shown(b, &sort.field)) {
            (None, None) => Ordering::Equal,
            (None, Some(_)) => Ordering::Greater,
            (Some(_), None) => Ordering::Less,
            (Some(a), Some(b)) if sort.descending => anew(&b, &a, database),
            (Some(a), Some(b)) => anew(&a, &b, database),
        };
        let mut orders = query.sorts.iter().map(one);
        orders
            .find(|order| *order != Ordering::Equal)
            .unwrap_or(Ordering::Equal)
    });
    rows
}

pub(super) fn asks(dice: &mut Dice, database: &Database, all: &[Row]) -> RowQuery {
    let sortable: Vec<&FieldId> = database
        .fields
        .iter()
        .filter(|field| field.kind != FieldKind::Link)
        .map(|field| &field.id)
        .collect();
    let mut query = every_row();
    for _ in 0..dice.below(3) {
        let field = *dice.one_of(&sortable).unwrap();
        query.sorts.push(by(field, dice.below(2) == 0));
    }
    if dice.below(2) == 0 {
        let field = &dice.one_of(&database.fields).unwrap();
        let held = dice.one_of(all).and_then(|row| shown(row, &field.id));
        let matches = match (dice.below(4), held) {
            (0, _) => Match::Empty,
            (1, _) => Match::NotEmpty,
            (2, Some(cell @ (Cell::Number(_) | Cell::Date(_)))) => Match::Above(cell),
            (_, Some(Cell::Options(held))) => Match::NoneOf(Cell::Options(held)),
            (_, Some(Cell::Id(id))) => {
                Match::Below(Cell::Number(id.number.unwrap_or_default() as f64))
            }
            (_, Some(Cell::Links(_)) | None) => Match::NotEmpty,
            (_, Some(cell)) => Match::IsNot(cell),
        };
        query.filters.push(filter(&field.id, matches));
    }
    if dice.below(4) == 0 {
        query.search = Some(["home", "work", "a"][dice.below(3)].into());
    }
    query
}

#[derive(Default)]
struct Reader {
    asked: Vec<RowQuery>,
    read: usize,
    kept: usize,
}

impl Reader {
    fn check<S: Store>(&mut self, workspace: &mut Workspace<S>, table: &BlockId, dice: &mut Dice) {
        let Ok(Some(database)) = workspace.database(table) else {
            return;
        };
        let Ok(all) = workspace.rows(table, &every_row()) else {
            return;
        };
        for _ in 0..3 {
            if self.asked.is_empty() || dice.below(3) == 0 {
                self.asked.insert(0, asks(dice, &database, &all.rows));
                self.asked.truncate(3);
            }
            let asked = dice.one_of(&self.asked).unwrap();
            let today = Today {
                day: 0,
                week_begins: 0,
            };
            let Ok(known) = checked(&database, asked, today) else {
                continue;
            };
            let whole = read_anew(&database, &all.rows, &known);
            let query = RowQuery {
                start: dice.below(12),
                limit: [0, 3, 9, usize::MAX][dice.below(4)],
                totals: vec![FieldTotal {
                    field: database.fields[0].id.clone(),
                    total: Total::Filled,
                }],
                ..asked.clone()
            };
            let end = whole.len().min(query.start.saturating_add(query.limit));
            let window = &whole[end.min(query.start)..end];
            let (rows, [sought, _]) = read(|| workspace.rows(table, &query).unwrap());
            assert_eq!(
                (rows.count, &rows.rows[..]),
                (whole.len(), window),
                "{asked:?}"
            );
            let named = |row: &&Row| row.cell(&database.fields[0].id).is_some();
            let named = whole.iter().filter(named).count() as f64;
            assert_eq!(rows.totals[0].1, crate::Value::Number(named));
            let ids: Vec<&RowId> = window.iter().map(|row| &row.id).collect();
            let listed = workspace.row_ids(table, &query).unwrap();
            assert_eq!(listed.iter().collect::<Vec<_>>(), ids);
            self.read += 1;
            self.kept += usize::from(sought == 0);
            self.check_groups(workspace, table, &database, &query, &whole);
        }
    }

    fn check_groups<S: Store>(
        &self,
        workspace: &mut Workspace<S>,
        table: &BlockId,
        database: &Database,
        query: &RowQuery,
        whole: &[Row],
    ) {
        let mut selects = database.fields.iter();
        let Some(select) = selects.find(|field| field.kind == FieldKind::Select) else {
            return;
        };
        for group in workspace.groups(table, query, &select.id).unwrap().groups {
            let within = |row: &&Row| match (&group.value, row.cell(&select.id)) {
                (Cell::Select(option), Some(cell)) => {
                    crate::values::ids(cell).contains(&option.as_str())
                }
                (value, cell) => *value == Cell::Empty && cell.is_none(),
            };
            let held: Vec<&Row> = whole.iter().filter(within).collect();
            assert_eq!(group.count, held.len());
            if query.limit > 0 {
                let window = held.into_iter().skip(query.start).take(query.limit);
                assert!(group.rows.iter().eq(window), "{query:?}");
            }
        }
    }
}

pub(super) struct Model {
    pub(super) workspace: Workspace<MemoryStore>,
    pub(super) dice: Dice,
    pub(super) table: BlockId,
    pub(super) people: BlockId,
}

impl Model {
    pub(super) fn new(seed: u64) -> Self {
        let (mut workspace, _, page) = started::<MemoryStore>();
        let people = commands::table_on(&mut workspace, &page, "People");
        let rows = commands::table_on(&mut workspace, &page, "Tasks");
        let hours = field(&mut workspace, &rows, "Hours", FieldKind::Number);
        for (name, kind) in [
            ("Due", FieldKind::Date),
            ("Done", FieldKind::Checkbox),
            ("State", FieldKind::Select),
            ("Labels", FieldKind::Select),
            ("Note", FieldKind::Text),
        ] {
            let made = field(&mut workspace, &rows, name, kind);
            if kind != FieldKind::Select {
                continue;
            }
            for name in ["Home", "Work", "Food"] {
                let add = Mutation::AddOption {
                    block: rows.clone(),
                    field: made.clone(),
                    name: name.into(),
                    color: 0,
                };
                apply(&mut workspace, add).unwrap();
            }
            if name == "Labels" {
                apply(&mut workspace, several_change(&rows, &made, true)).unwrap();
            }
        }
        let who = field(&mut workspace, &rows, "Who", FieldKind::Link);
        let cost = field(&mut workspace, &rows, "Cost", FieldKind::Formula);
        let care = field(&mut workspace, &rows, "Care", FieldKind::Formula);
        let age = field(&mut workspace, &people, "Age", FieldKind::Number);
        for mutation in [
            link_change(&rows, &who, &people),
            formula_change(&rows, &cost, &format!("{{{hours}}} * -2")),
            formula_change(&rows, &care, &format!("SUM({{{who}}}.{{{age}}})")),
            Mutation::AddIdField {
                block: rows.clone(),
                place: Place::Last,
                name: "ID".into(),
                prefix: "TAS".into(),
                numbers: None,
            },
        ] {
            apply(&mut workspace, mutation).unwrap();
        }
        for _ in 0..4 {
            row(&mut workspace, &people, Vec::new());
        }
        let mut model = Self {
            workspace,
            dice: Dice(seed),
            table: rows,
            people,
        };
        for _ in 0..12 {
            model.add_row();
        }
        model
    }

    fn rows(&mut self, table: &BlockId) -> Vec<RowId> {
        self.workspace.row_ids(table, &every_row()).unwrap()
    }

    fn value(&mut self, field: &crate::Field) -> Cell {
        let people = self.rows(&self.people.clone());
        let dice = &mut self.dice;
        if dice.below(5) == 0 {
            return Cell::Empty;
        }
        match field.kind {
            FieldKind::Text => Cell::Text(
                ["Rent", "rent", "Äpfel", "äpfel", "Zoo", "10", "9"][dice.below(7)].into(),
            ),
            FieldKind::Number => Cell::Number([0., -0., -3.5, 7., 40.][dice.below(5)]),
            FieldKind::Date => Cell::Date(format!("2026-12-{:02}", 1 + dice.below(5))),
            FieldKind::Checkbox => Cell::Checkbox(dice.below(2) == 0),
            FieldKind::Select if field.several => {
                let options = field.options.iter().rev().map(|option| option.id.clone());
                Cell::Options(options.filter(|_| dice.below(2) == 0).collect())
            }
            FieldKind::Select => match dice.one_of(&field.options) {
                Some(option) => Cell::Select(option.id.clone()),
                None => Cell::Empty,
            },
            FieldKind::Link => match dice.one_of(&people) {
                Some(person) => Cell::Links(vec![person.clone()]),
                None => Cell::Empty,
            },
            _ => Cell::Empty,
        }
    }

    fn fields(&mut self) -> Vec<crate::Field> {
        let database = self.workspace.database(&self.table).unwrap().unwrap();
        database.fields
    }

    fn add_row(&mut self) {
        let fields = self.fields();
        let cells = fields
            .iter()
            .map(|field| (field.id.clone(), self.value(field)))
            .filter(|(_, cell)| !matches!(cell, Cell::Empty | Cell::Options(_)))
            .collect();
        let rows = self.rows(&self.table.clone());
        let place = match self.dice.one_of(&rows) {
            Some(row) => Place::After(row.clone()),
            None => Place::Last,
        };
        let add = Mutation::AddRow {
            block: self.table.clone(),
            place,
            cells,
        };
        apply(&mut self.workspace, add).unwrap();
    }

    pub(super) fn step(&mut self) -> Option<()> {
        let block = self.table.clone();
        let rows = self.rows(&block);
        let fields = self.fields();
        let selects: Vec<_> = fields
            .iter()
            .filter(|field| field.kind == FieldKind::Select)
            .collect();
        let field = self.dice.one_of(&fields)?.clone();
        let mutation = match self.dice.below(30) {
            0..=8 => Mutation::SetCell {
                block,
                row: self.dice.one_of(&rows)?.clone(),
                value: self.value(&field),
                field: field.id,
            },
            9 | 10 => {
                self.add_row();
                return Some(());
            }
            11 => remove_row(&block, self.dice.one_of(&rows)?),
            12 => Mutation::RemoveRow {
                row: {
                    let people = self.rows(&self.people.clone());
                    self.dice.one_of(&people)?.clone()
                },
                block: self.people.clone(),
            },
            13 | 14 => Mutation::MoveRow {
                block,
                row: self.dice.one_of(&rows)?.clone(),
                place: Place::After(self.dice.one_of(&rows)?.clone()),
                group: None,
                from: None,
                sub: None,
            },
            15 | 16 => {
                let select = self.dice.one_of(&selects)?;
                let option = self.dice.one_of(&select.options)?;
                Mutation::SetOption {
                    block,
                    field: select.id.clone(),
                    option: option.id.clone(),
                    name: ["Arrow", "Boat", "Work"][self.dice.below(3)].into(),
                    color: 1,
                }
            }
            17 => {
                let select = self.dice.one_of(&selects)?;
                Mutation::RemoveOption {
                    block,
                    field: select.id.clone(),
                    option: self.dice.one_of(&select.options)?.id.clone(),
                }
            }
            18 => Mutation::AddOption {
                block,
                field: self.dice.one_of(&selects)?.id.clone(),
                name: format!("More {}", self.dice.below(99)),
                color: 2,
            },
            19 if field.kind == FieldKind::Id => Mutation::SetPrefix {
                block,
                field: field.id,
                prefix: ["ZOO", "ARC"][self.dice.below(2)].into(),
            },
            19 => Mutation::SetFieldKind {
                block,
                field: field.id,
                kind: [FieldKind::Text, FieldKind::Number, FieldKind::Select][self.dice.below(3)],
                several: self.dice.below(2) == 0,
            },
            20 | 21 => {
                let block = self.people.clone();
                let database = self.workspace.database(&block).unwrap()?;
                let field = self.dice.one_of(&database.fields)?;
                let rows = self.rows(&block);
                Mutation::SetCell {
                    row: self.dice.one_of(&rows)?.clone(),
                    value: self.value(field),
                    field: field.id.clone(),
                    block,
                }
            }
            22 => moved_rows(&block, vec![self.dice.one_of(&rows)?.clone()], &self.people),
            23 if self.dice.below(3) == 0 => Mutation::RemoveField {
                block,
                field: field.id,
            },
            24 => Mutation::SetFieldFormat {
                block,
                field: field.id,
                format: NumberFormat {
                    style: NumberStyle::Currency(["EUR", "USD"][self.dice.below(2)].into()),
                    ..NumberFormat::default()
                },
            },
            _ => {
                let person = Actor::Person(PersonId::new("benni"));
                match self.dice.below(3) {
                    0 => self.workspace.redo(&person).unwrap(),
                    _ => self.workspace.undo(&person).unwrap(),
                };
                return Some(());
            }
        };
        apply(&mut self.workspace, mutation).ok().map(drop)
    }
}

#[test]
fn a_table_read_after_any_edit_stands_as_sorted_anew() {
    let mut reader = Reader::default();
    for seed in 0..8 {
        let mut model = Model::new(seed);
        reader.asked.clear();
        for _ in 0..60 {
            reader.check(&mut model.workspace, &model.table, &mut model.dice);
            model.step();
        }
    }
    assert!(
        reader.kept * 4 > reader.read,
        "{} of {}",
        reader.kept,
        reader.read
    );
}

#[test]
fn a_table_read_after_undo_merge_or_purge_stands_as_sorted_anew() {
    for seed in 0..4 {
        let mut wander = Wander::new(seed);
        let mut readers: Vec<Reader> = Vec::new();
        for _ in 0..60 {
            let tables = wander.known.tables.clone();
            readers.resize_with(tables.len(), Reader::default);
            for (table, reader) in tables.iter().zip(&mut readers) {
                reader.check(&mut wander.here, table, &mut wander.dice);
            }
            wander.step();
        }
    }
}

#[test]
fn a_search_by_an_option_follows_its_new_name() {
    let mut tasks = tasks();
    let labels = tasks.label_rows();
    let (table, workspace) = (tasks.tasks.clone(), &mut tasks.workspace);
    let home = RowQuery {
        search: Some("home".into()),
        ..every_row()
    };
    assert!(workspace.rows(&table, &home).unwrap().count > 0);
    let database = workspace.database(&table).unwrap().unwrap();
    let rename = Mutation::SetOption {
        block: table.clone(),
        option: database.field(&labels).unwrap().options[0].id.clone(),
        field: labels,
        name: "Garden".into(),
        color: 0,
    };
    apply(workspace, rename).unwrap();
    assert_eq!(workspace.rows(&table, &home).unwrap().count, 0);
}
