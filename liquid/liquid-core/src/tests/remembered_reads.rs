use super::sorted_reads::{Model, asks, by, every_row};
use super::table_reads::{field, tasks};
use super::*;
use crate::database_query::SOUGHT;
use crate::distinct::NUMBERED;
use crate::row_order::KEYED;
use crate::total::SUMMED;
use crate::{
    Cell, FieldTotal, Filter, GroupUnit, Match, NumberFormat, NumberStyle, RowQuery, SubGrouping,
    TabSetup, Total,
};

fn visited<T>(run: impl FnOnce() -> T) -> [usize; 4] {
    let counts = [&NUMBERED, &SOUGHT, &KEYED, &SUMMED];
    counts.iter().for_each(|count| count.set(0));
    run();
    counts.map(|count| count.get())
}

#[test]
fn a_large_table_visits_only_the_rows_a_change_touches() {
    let mut tasks = tasks();
    let labels = tasks.label_rows();
    let (table, title, hours) = (&tasks.tasks, &tasks.title, &tasks.hours);
    let w = &mut tasks.workspace;
    let rows = w.row_ids(table, &every_row()).unwrap();
    let all = rows.len();
    let option = w.database(table).unwrap().unwrap();
    let option = option.field(&labels).unwrap().options[1].id.clone();
    let set = |field: &FieldId, value: Cell| Mutation::SetCell {
        block: table.clone(),
        row: rows[7].clone(),
        field: field.clone(),
        value,
    };
    let sum = FieldTotal {
        field: hours.clone(),
        total: Total::Sum,
    };
    let query = |start, sorts, totals| RowQuery {
        sorts,
        totals,
        start,
        limit: 5,
        ..every_row()
    };
    let board = |w: &mut Workspace<MemoryStore>, start| {
        w.groups(table, &query(start, vec![], vec![]), &labels)
            .unwrap();
    };
    assert_eq!(visited(|| board(w, 0)), [all, 0, 0, 0]);
    assert_eq!(visited(|| board(w, 9)), [0; 4]);
    let steps = [
        (set(title, Cell::Text("New".into())), 0),
        (set(&labels, Cell::Options(vec![option.clone()])), 1),
        (
            Mutation::SetOption {
                block: table.clone(),
                field: labels.clone(),
                option,
                name: "Garden".into(),
                color: 0,
            },
            0,
        ),
        (
            Mutation::RemoveRow {
                block: table.clone(),
                row: rows[3].clone(),
            },
            0,
        ),
    ];
    for (step, numbered) in steps {
        let told = format!("{step:?}");
        let seen = visited(|| {
            apply(w, step).unwrap();
            board(w, 0);
        });
        assert_eq!(seen, [numbered, 0, 0, 0], "{told}");
    }
    let person = Actor::Person(PersonId::new("benni"));
    let restored = visited(|| {
        w.undo(&person).unwrap().unwrap();
        board(w, 0);
    });
    assert_eq!(restored, [1, 0, 0, 0]);

    let sorted = |w: &mut Workspace<MemoryStore>, start| {
        let sorts = vec![by(title, false)];
        w.rows(table, &query(start, sorts, vec![])).unwrap();
    };
    sorted(w, 0);
    let change = |w: &mut Workspace<MemoryStore>, field, value| {
        apply(w, set(field, value)).unwrap();
    };
    change(w, hours, Cell::Number(1_000.0));
    assert_eq!(visited(|| sorted(w, 9)), [0; 4]);
    change(w, title, Cell::Text("Newer".into()));
    assert_eq!(visited(|| sorted(w, 9)), [0, all, all, 0]);

    let summed = |w: &mut Workspace<MemoryStore>, start| {
        let query = query(start, vec![], vec![sum.clone()]);
        let rows = w.rows(table, &query).unwrap();
        w.groups(table, &query, &labels).unwrap();
        rows.totals[0].1.clone()
    };
    let known = summed(w, 0);
    assert_eq!(visited(|| assert_eq!(summed(w, 9), known)), [0; 4]);
    change(w, title, Cell::Empty);
    assert_eq!(visited(|| assert_eq!(summed(w, 0), known)), [0; 4]);
    change(w, hours, Cell::Number(0.0));
    let [.., added] = visited(|| assert_ne!(summed(w, 0), known));
    assert!(added > all, "{added}");
}

#[test]
fn a_filtered_board_reads_the_cells_it_shows() {
    let mut tasks = tasks();
    let (table, title) = (&tasks.tasks, &tasks.title);
    let w = &mut tasks.workspace;
    let files = field(w, table, "Files", FieldKind::File);
    for (matches, first, found) in [
        (Match::Is(Cell::Text("Task 7".into())), 1, 1),
        (Match::IsNot(Cell::Text("Task 7".into())), 120, 119),
    ] {
        let mut query = RowQuery {
            filters: vec![Filter {
                field: title.clone(),
                matches,
            }],
            limit: 1,
            ..every_row()
        };
        let mut read = |start| {
            query.start = start;
            let [numbered, ..] = visited(|| w.groups(table, &query, title).unwrap());
            numbered
        };
        assert_eq!([read(0), read(1), read(0)], [first, found, found]);
    }
    let refused = visited(|| assert!(w.groups(table, &every_row(), &files).is_err()));
    assert_eq!(refused, [0; 4]);
}

#[test]
fn what_is_remembered_goes_with_the_text_and_fields_it_was_read_from() {
    let mut tasks = tasks();
    let table = tasks.tasks.clone();
    let w = &mut tasks.workspace;
    let row = w.row_ids(&table, &every_row()).unwrap()[0].clone();
    let query = RowQuery {
        totals: vec![FieldTotal {
            field: tasks.hours.clone(),
            total: Total::Sum,
        }],
        ..every_row()
    };
    let mut lasting = None;
    for at in 0..10 {
        let note = field(w, &table, "Note", FieldKind::Text);
        let mut write = |text: String| {
            let set = Mutation::SetCell {
                block: table.clone(),
                row: row.clone(),
                field: note.clone(),
                value: Cell::Text(text),
            };
            apply(w, set).unwrap();
            w.groups(&table, &query, &note).unwrap();
            w.table_index(&table).unwrap().1.memory()
        };
        let short = write("a".into());
        let long = write(format!("{at}{}", "b".repeat(30_000)));
        assert!(long >= short + 30_000, "{long} after {short}");
        let cleared = write("c".into());
        assert!(cleared < short + 5_000, "{cleared} after {short}");
        let remove = Mutation::RemoveField {
            block: table.clone(),
            field: note,
        };
        apply(w, remove).unwrap();
        let (_, index) = w.table_index(&table).unwrap();
        assert!(index.distinct.iter().all(|(_, known)| known.is_none()));
        let kept = (index.changed.len(), index.distinct.len());
        assert_eq!(*lasting.get_or_insert(kept), kept);
    }
    w.rows(&table, &query).unwrap();
    let summed = w.table_index(&table).unwrap().1.totals.memory();
    let set = Mutation::SetCell {
        block: table.clone(),
        row,
        field: tasks.hours,
        value: Cell::Number(1_000.0),
    };
    apply(w, set).unwrap();
    let left = w.table_index(&table).unwrap().1.totals.memory();
    assert!(left == 0 && summed > 0, "{left} of {summed}");
}

fn read_anew<T>(
    workspace: &mut Workspace<MemoryStore>,
    ask: impl Fn(&mut Workspace<MemoryStore>) -> T,
) -> T {
    let kept = workspace.docs.iter_mut();
    let kept = kept.map(|(id, loaded)| (id.clone(), std::mem::take(&mut loaded.databases)));
    let kept: Vec<_> = kept.collect();
    let joined = std::mem::take(&mut workspace.joined);
    let read = ask(workspace);
    for (id, databases) in kept {
        if let Some(loaded) = workspace.docs.get_mut(&id) {
            loaded.databases = databases;
        }
    }
    workspace.joined = joined;
    read
}

struct Ask {
    query: RowQuery,
    group: FieldId,
    sub: SubGrouping,
    joined: bool,
}

struct Remembering {
    model: Model,
    view: (PageId, ViewId),
    asked: Vec<Ask>,
    reads: usize,
    remembered: usize,
}

impl Remembering {
    fn new(seed: u64) -> Self {
        let mut model = Model::new(seed);
        let w = &mut model.workspace;
        let (_, page) = new_page(w);
        let add = Mutation::AddTableView {
            page: page.clone(),
            after: None,
            table: model.table.clone(),
            title: "Everything".into(),
            tabs: vec![TabSetup::of(Layout::Board)],
        };
        let Created::Block { view, .. } = created(w, add) else {
            panic!("a View")
        };
        field(w, &model.people, "Due", FieldKind::Date);
        let hours = field(w, &model.people, "Hours", FieldKind::Number);
        let format = Mutation::SetFieldFormat {
            block: model.people.clone(),
            field: hours,
            format: NumberFormat {
                style: NumberStyle::Currency("EUR".into()),
                ..NumberFormat::default()
            },
        };
        apply(w, format).unwrap();
        let choose = Mutation::SetViewTables {
            page: page.clone(),
            view: view.clone(),
            tables: vec![model.table.clone(), model.people.clone()],
        };
        apply(w, choose).unwrap();
        Self {
            model,
            view: (page, view),
            asked: Vec::new(),
            reads: 0,
            remembered: 0,
        }
    }

    fn ask(&mut self) -> Option<Ask> {
        let Model {
            workspace: w,
            dice,
            table,
            ..
        } = &mut self.model;
        let joined = dice.below(3) == 0;
        let database = match joined {
            true => {
                let (page, view) = &self.view;
                let plan = w.joined_plan(&Permission::Owner, page, view).ok()?;
                plan.database.clone()
            }
            false => w.database(table).ok()??,
        };
        let rows = w.rows(table, &every_row()).ok()?.rows;
        let mut query = asks(dice, &database, &rows);
        let kinds = [
            Total::Sum,
            Total::Average,
            Total::Max,
            Total::Empty,
            Total::Filled,
            Total::Count,
        ];
        for _ in 0..dice.below(3) {
            let field = dice.one_of(&database.fields)?.id.clone();
            let total = match dice.below(4) {
                0 => Total::Formula(format!("COUNTA({{{field}}})")),
                _ => dice.one_of(&kinds)?.clone(),
            };
            query.totals.push(FieldTotal { field, total });
        }
        query.unit = [GroupUnit::Day, GroupUnit::Week][dice.below(2)];
        query.empty_groups = [None, Some(true), Some(false)][dice.below(3)];
        Some(Ask {
            query,
            group: dice.one_of(&database.fields)?.id.clone(),
            sub: SubGrouping {
                field: dice.one_of(&database.fields)?.id.clone(),
                folded: Vec::new(),
                hidden: Vec::new(),
                most: 5,
            },
            joined,
        })
    }

    fn check(&mut self) {
        for _ in 0..3 {
            if self.asked.len() < 4 || self.model.dice.below(4) == 0 {
                let ask = self.ask();
                self.asked.splice(..0, ask);
                self.asked.truncate(4);
            }
            let dice = &mut self.model.dice;
            let Some(at) = (!self.asked.is_empty()).then(|| dice.below(self.asked.len())) else {
                return;
            };
            self.asked[at].query.start = dice.below(6);
            self.asked[at].query.limit = [0, 3, 9, usize::MAX][dice.below(4)];
            self.compare(at);
        }
    }

    fn compare(&mut self, at: usize) {
        let (ask, table, (page, view)) = (&self.asked[at], &self.model.table, &self.view);
        let Ask {
            query, group, sub, ..
        } = ask;
        let owner = &Permission::Owner;
        let read = |w: &mut Workspace<MemoryStore>| match ask.joined {
            true => format!(
                "{:#?}",
                (
                    w.joined_rows(owner, page, view, query),
                    w.joined_groups(owner, page, view, query, group),
                    w.joined_sub_groups(owner, page, view, query, (group, sub)),
                )
            ),
            false => format!(
                "{:#?}",
                (
                    w.rows(table, query),
                    w.groups(table, query, group),
                    w.sub_groups(table, query, group, sub),
                )
            ),
        };
        let mut known = String::new();
        let seen = visited(|| known = read(&mut self.model.workspace));
        let anew = read_anew(&mut self.model.workspace, read);
        let mut lines = known.lines().zip(anew.lines());
        let first = lines.position(|(known, anew)| known != anew);
        assert!(known == anew, "{query:?} by {group}, line {first:?}");
        self.reads += 1;
        self.remembered += usize::from(seen == [0; 4]);
    }
}

#[test]
fn a_remembered_answer_follows_everything_it_reads() {
    for (joined, asks) in [
        (
            false,
            vec![("Due", GroupUnit::Day), ("Due", GroupUnit::Week)],
        ),
        (
            false,
            vec![("Hours", GroupUnit::Day), ("Note", GroupUnit::Day)],
        ),
        (true, vec![("Note", GroupUnit::Day)]),
    ] {
        let mut it = Remembering::new(3);
        let table = it.model.table.clone();
        let w = &mut it.model.workspace;
        let rows = w.row_ids(&table, &every_row()).unwrap();
        let own = w.database(&table).unwrap().unwrap();
        let (page, view) = &it.view;
        let shown = match joined {
            true => w
                .joined_plan(&Permission::Owner, page, view)
                .unwrap()
                .database
                .clone(),
            false => own.clone(),
        };
        let of = |database: &crate::Database, name: &str| {
            let mut fields = database.fields.iter();
            fields.find(|field| field.name == name).unwrap().id.clone()
        };
        let totals = [Total::Sum, Total::Count].map(|total| FieldTotal {
            field: of(&shown, "Hours"),
            total,
        });
        it.asked = asks
            .into_iter()
            .map(|(group, unit)| Ask {
                query: RowQuery {
                    totals: totals.to_vec(),
                    unit,
                    ..every_row()
                },
                group: of(&shown, group),
                sub: SubGrouping {
                    field: of(&shown, "State"),
                    folded: Vec::new(),
                    hidden: Vec::new(),
                    most: 5,
                },
                joined,
            })
            .collect();
        let set = |row: usize, name, value| Mutation::SetCell {
            block: table.clone(),
            row: rows[row].clone(),
            field: of(&own, name),
            value,
        };
        let kind = |name, kind| Mutation::SetFieldKind {
            block: table.clone(),
            field: of(&own, name),
            kind,
            several: false,
        };
        for step in [
            set(0, "Hours", Cell::Number(100.0)),
            set(1, "Note", Cell::Text("Attic".into())),
            set(2, "Hours", Cell::Number(1.0)),
            kind("Note", FieldKind::Select),
            kind("Hours", FieldKind::Text),
        ] {
            (0..it.asked.len()).for_each(|at| it.compare(at));
            apply(&mut it.model.workspace, step).unwrap();
        }
        (0..it.asked.len()).for_each(|at| it.compare(at));
        let person = Actor::Person(PersonId::new("benni"));
        for _ in 0..3 {
            it.model.workspace.undo(&person).unwrap().unwrap();
            (0..it.asked.len()).for_each(|at| it.compare(at));
        }
        let Ask { query, group, .. } = &it.asked[0];
        let w = &mut it.model.workspace;
        let groups = w.groups(&table, query, &of(&own, "Note"));
        for found in groups.into_iter().flat_map(|found| found.groups) {
            let count = crate::Value::Number(found.count as f64);
            assert_eq!(found.totals.last().unwrap().1, count, "{group}");
        }
    }
}

fn remembers(seeds: std::ops::Range<u64>) {
    let (mut reads, mut remembered) = (0, 0);
    for seed in seeds {
        let mut model = Remembering::new(seed);
        for _ in 0..80 {
            model.check();
            model.model.step();
        }
        reads += model.reads;
        remembered += model.remembered;
    }
    assert!(remembered * 8 > reads, "{remembered} of {reads}");
}

#[test]
fn what_a_table_remembers_is_what_it_reads_anew() {
    remembers(0..2);
}

#[test]
#[ignore = "many seeds"]
fn what_a_table_remembers_is_what_it_reads_anew_for_many_seeds() {
    let of = |name| std::env::var(name).unwrap().parse().unwrap();
    remembers(of("FROM")..of("TO"));
}
