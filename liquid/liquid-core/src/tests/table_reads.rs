use super::*;
use crate::database_query::COPIED;
use crate::workspace_read::SCHEMAS;
use crate::{
    Cell, FieldId, FieldTotal, Filter, GroupUnit, Match, RowId, RowQuery, Sort, SubGrouping, Total,
};

const ROWS: usize = 120;

struct Tasks {
    workspace: Workspace<MemoryStore>,
    people: BlockId,
    tasks: BlockId,
    title: FieldId,
    hours: FieldId,
    who: FieldId,
    cost: FieldId,
}

fn table(workspace: &mut Workspace<MemoryStore>, page: &PageId, name: &str) -> BlockId {
    let Created::Block { block, .. } = created(
        workspace,
        Mutation::AddDatabaseBlock {
            id: None,
            page: page.clone(),
            after: None,
            name: name.into(),
            layout: Layout::Table,
        },
    ) else {
        panic!("a Table")
    };
    block
}

fn field(
    workspace: &mut Workspace<MemoryStore>,
    table: &BlockId,
    name: &str,
    kind: FieldKind,
) -> FieldId {
    let Created::Field(field) = created(
        workspace,
        Mutation::AddField {
            block: table.clone(),
            place: Place::Last,
            name: name.into(),
            kind,
        },
    ) else {
        panic!("a field")
    };
    field
}

fn row(
    workspace: &mut Workspace<MemoryStore>,
    table: &BlockId,
    cells: Vec<(FieldId, Cell)>,
) -> RowId {
    let Created::Row(row) = created(
        workspace,
        Mutation::AddRow {
            block: table.clone(),
            place: Place::Last,
            cells,
        },
    ) else {
        panic!("a row")
    };
    row
}

fn tasks() -> Tasks {
    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    let people = table(&mut workspace, &page, "People");
    let name = field(&mut workspace, &people, "Name", FieldKind::Text);
    let first = workspace.database(&people).unwrap().unwrap().fields[0]
        .id
        .clone();
    let city = field(&mut workspace, &people, "City", FieldKind::Text);
    let tasks = table(&mut workspace, &page, "Tasks");
    let title = field(&mut workspace, &tasks, "Title", FieldKind::Text);
    let hours = field(&mut workspace, &tasks, "Hours", FieldKind::Number);
    let who = field(&mut workspace, &tasks, "Who", FieldKind::Link);
    let cost = field(&mut workspace, &tasks, "Cost", FieldKind::Formula);
    for mutation in [
        Mutation::SetFieldLink {
            block: tasks.clone(),
            field: who.clone(),
            table: Some(people.clone()),
        },
        Mutation::SetFieldFormula {
            block: tasks.clone(),
            field: cost.clone(),
            formula: format!("{{{hours}}} * -2"),
        },
    ] {
        apply(&mut workspace, mutation).unwrap();
    }
    for at in 0..ROWS {
        let text = |label: &str| Cell::Text(format!("{label} {at}"));
        let mut cells = vec![
            (first.clone(), text("Person")),
            (city.clone(), text("City")),
        ];
        if name != first {
            cells.push((name.clone(), text("Name")));
        }
        let person = row(&mut workspace, &people, cells);
        let hours_spent = Cell::Number(((at * 37) % 50) as f64);
        row(
            &mut workspace,
            &tasks,
            vec![
                (title.clone(), text("Task")),
                (hours.clone(), hours_spent),
                (who.clone(), Cell::Links(vec![person])),
            ],
        );
    }
    Tasks {
        workspace,
        people,
        tasks,
        title,
        hours,
        who,
        cost,
    }
}

impl Tasks {
    fn window(&self) -> RowQuery {
        RowQuery {
            sorts: Vec::new(),
            filters: Vec::new(),
            unit: GroupUnit::default(),
            within: Vec::new(),
            start: 40,
            limit: 10,
            search: None,
            totals: Vec::new(),
            empty_groups: None,
        }
    }

    fn by(field: &FieldId, descending: bool) -> Vec<Sort> {
        vec![Sort {
            field: field.clone(),
            descending,
        }]
    }

    fn sum(field: &FieldId) -> FieldTotal {
        FieldTotal {
            field: field.clone(),
            total: Total::Sum,
        }
    }

    fn label_rows(&mut self) -> FieldId {
        let labels = field(
            &mut self.workspace,
            &self.tasks,
            "Labels",
            FieldKind::Select,
        );
        let change = |mutation| Request {
            actor: Actor::Person(PersonId::new("benni")),
            origin: Origin::Ui,
            mutation,
        };
        for name in ["Home", "Work", "Food"] {
            let add = Mutation::AddOption {
                block: self.tasks.clone(),
                field: labels.clone(),
                name: name.into(),
                color: 0,
            };
            self.workspace.apply(change(add)).unwrap();
        }
        let several = Mutation::SetFieldSeveral {
            block: self.tasks.clone(),
            field: labels.clone(),
            several: true,
            rest: None,
        };
        self.workspace.apply(change(several)).unwrap();
        let database = self.workspace.database(&self.tasks).unwrap().unwrap();
        let options = &database.field(&labels).unwrap().options;
        let every = RowQuery {
            start: 0,
            limit: usize::MAX,
            ..self.window()
        };
        let rows = self.workspace.rows(&self.tasks, &every).unwrap().rows;
        for (at, row) in rows.into_iter().enumerate() {
            let held = options.iter().enumerate();
            let held = held.filter(|(bit, _)| at >> bit & 1 == 1);
            let held: Vec<_> = held.map(|(_, option)| option.id.clone()).collect();
            if held.is_empty() {
                continue;
            }
            let set = Mutation::SetCell {
                block: self.tasks.clone(),
                row: row.id,
                field: labels.clone(),
                value: Cell::Options(held),
            };
            self.workspace.apply(change(set)).unwrap();
        }
        labels
    }

    fn copied(&mut self, query: &RowQuery) -> usize {
        let table = self.tasks.clone();
        self.workspace.rows(&table, query).unwrap();
        COPIED.set(0);
        let read = self.workspace.rows(&table, query).unwrap();
        assert_eq!(read.rows.len(), query.limit);
        COPIED.get()
    }
}

#[test]
fn a_window_copies_its_own_cells_and_names_only() {
    let mut tasks = tasks();
    let window = tasks.window();
    let shown = 10 * 3 + 10;
    assert_eq!(tasks.copied(&window), shown);
    let total = |field| RowQuery {
        totals: vec![Tasks::sum(field)],
        ..window.clone()
    };
    let (hours, cost) = (total(&tasks.hours), total(&tasks.cost));
    assert_eq!(tasks.copied(&hours), shown);
    assert_eq!(tasks.copied(&cost), shown);
    let sorted = RowQuery {
        sorts: Tasks::by(&tasks.cost, false),
        ..window.clone()
    };
    assert_eq!(tasks.copied(&sorted), shown);
    let both = RowQuery {
        sorts: [Tasks::by(&tasks.cost, false), Tasks::by(&tasks.title, true)].concat(),
        ..window
    };
    assert_eq!(tasks.copied(&both), ROWS + shown);
}

#[test]
fn a_board_split_by_a_formula_copies_the_cells_of_its_cards_only() {
    let mut tasks = tasks();
    let table = tasks.tasks.clone();
    let one = RowQuery {
        start: 0,
        limit: 1,
        ..tasks.window()
    };
    let split = |tasks: &mut Tasks, by: &FieldId, sub: &FieldId| {
        let sub = SubGrouping {
            field: sub.clone(),
            folded: Vec::new(),
            hidden: Vec::new(),
            most: 3,
        };
        COPIED.set(0);
        let found = tasks.workspace.sub_groups(&table, &one, by, &sub).unwrap();
        let cells = found.subs.iter().flat_map(|sub| &sub.cells);
        let cards = cells.map(|cell| cell.rows.len()).sum::<usize>();
        assert_eq!((cards, found.left), (3, 47));
        COPIED.get()
    };
    let (hours, cost) = (tasks.hours.clone(), tasks.cost.clone());
    let cards = 3 * 3 + 3;
    assert_eq!(split(&mut tasks, &hours, &hours), cards);
    assert_eq!(split(&mut tasks, &hours, &cost), ROWS + cards);
}

#[test]
fn groups_read_the_fields_of_their_tables_once() {
    let mut tasks = tasks();
    let table = tasks.tasks.clone();
    let window = RowQuery {
        start: 0,
        totals: vec![Tasks::sum(&tasks.cost)],
        ..tasks.window()
    };
    let mut read = |by: &FieldId, limit| {
        let query = RowQuery {
            limit,
            ..window.clone()
        };
        tasks.workspace.groups(&table, &query, by).unwrap();
        SCHEMAS.set(0);
        let groups = tasks.workspace.groups(&table, &query, by).unwrap().groups;
        assert!(groups.len() >= 50);
        SCHEMAS.get()
    };
    let empty = read(&tasks.hours, 0);
    assert!(empty < 4, "{empty} for groups without rows");
    for by in [&tasks.hours, &tasks.cost] {
        for limit in [2, usize::MAX] {
            let shown = read(by, limit);
            assert!(shown < 8, "{shown} for {limit} rows");
        }
    }
}

#[test]
fn a_window_shows_what_a_whole_read_shows_there() {
    let mut tasks = tasks();
    let table = tasks.tasks.clone();
    let labels = tasks.label_rows();
    let gone = tasks
        .workspace
        .rows(&tasks.people, &tasks.window())
        .unwrap()
        .rows[3]
        .id
        .clone();
    apply(
        &mut tasks.workspace,
        Mutation::RemoveRow {
            block: tasks.people.clone(),
            row: gone,
        },
    )
    .unwrap();
    let above = Filter {
        field: tasks.cost.clone(),
        matches: Match::Above(Cell::Number(-70.)),
    };
    let linked = |matches| Filter {
        field: tasks.who.clone(),
        matches,
    };
    let (linked, alone) = (linked(Match::NotEmpty), linked(Match::Empty));
    let filled = |total| FieldTotal {
        field: tasks.who.clone(),
        total,
    };
    let filled = [filled(Total::Filled), filled(Total::Empty)];
    let who = tasks.who.clone();
    let check = |rows: &[crate::Row], totals: &[(FieldId, crate::Value)]| {
        let named = rows.iter().filter(|row| row.cell(&who).is_some()).count();
        let counted = [named, rows.len() - named].map(|n| crate::Value::Number(n as f64));
        assert_eq!([&totals[2].1, &totals[3].1], counted.each_ref());
    };
    let sorts = [
        Vec::new(),
        Tasks::by(&tasks.hours, true),
        Tasks::by(&tasks.cost, true),
        [Tasks::by(&tasks.cost, false), Tasks::by(&tasks.title, true)].concat(),
    ];
    for sorts in sorts {
        for filters in [
            Vec::new(),
            vec![above.clone()],
            vec![linked.clone()],
            vec![above.clone(), linked.clone()],
            vec![alone.clone()],
        ] {
            let lone = filters.contains(&alone);
            let window = RowQuery {
                sorts: sorts.clone(),
                filters,
                totals: [
                    vec![Tasks::sum(&tasks.hours), Tasks::sum(&tasks.cost)],
                    filled.to_vec(),
                ]
                .concat(),
                ..tasks.window()
            };
            let whole = RowQuery {
                start: 0,
                limit: usize::MAX,
                ..window.clone()
            };
            let part = tasks.workspace.rows(&table, &window).unwrap();
            let all = tasks.workspace.rows(&table, &whole).unwrap();
            let end = all.rows.len().min(50);
            assert_eq!(part.rows, all.rows[end.min(40)..end]);
            assert_eq!(all.rows.len() == 1, lone);
            check(&all.rows, &all.totals);
            assert_eq!((part.count, &part.totals), (all.count, &all.totals));
            for row in &all.rows {
                let hours = row.number(&tasks.hours).unwrap();
                assert_eq!(row.number(&tasks.cost), Some(hours * -2.));
                let named = row.cell(&tasks.title) != Some(&Cell::Text("Task 43".into()));
                assert_eq!(row.cell(&tasks.who).is_some(), named);
                assert_eq!(row.links[0].1.len(), usize::from(named));
                assert!(
                    row.links[0]
                        .1
                        .iter()
                        .all(|person| person.name.starts_with("Person"))
                );
            }
            let mut groups = |query: &RowQuery, by: &FieldId| {
                tasks.workspace.groups(&table, query, by).unwrap().groups
            };
            let few = RowQuery {
                start: 1,
                limit: 1,
                ..window
            };
            for by in [&tasks.hours, &labels, &who] {
                let (parts, wholes) = (groups(&few, by), groups(&whole, by));
                assert!(wholes.len() > 1 || lone);
                assert_eq!(parts.len(), wholes.len());
                let again: usize = wholes.iter().map(|group| group.again).sum();
                assert_eq!(again > 0, by == &labels);
                let held: usize = wholes.iter().map(|group| group.rows.len()).sum();
                assert_eq!(held, all.count + again);
                for (part, all) in parts.iter().zip(wholes) {
                    let end = all.rows.len().min(2);
                    assert_eq!(part.rows, all.rows[end.min(1)..end]);
                    assert_eq!((part.count, &part.totals), (all.count, &all.totals));
                    check(&all.rows, &all.totals);
                }
            }
            for (by, sub) in [
                (&tasks.hours, &labels),
                (&labels, &who),
                (&who, &tasks.cost),
                (&tasks.cost, &tasks.hours),
            ] {
                let mut split = |limit| {
                    let query = RowQuery {
                        limit,
                        totals: Vec::new(),
                        ..whole.clone()
                    };
                    let sub = SubGrouping {
                        field: sub.clone(),
                        folded: Vec::new(),
                        hidden: Vec::new(),
                        most: usize::MAX,
                    };
                    tasks
                        .workspace
                        .sub_groups(&table, &query, by, &sub)
                        .unwrap()
                };
                let (parts, wholes) = (split(1), split(usize::MAX));
                assert_eq!(parts.groups, wholes.groups);
                assert_eq!(parts.subs.len(), wholes.subs.len());
                let mut held = 0;
                for (part, all) in parts.subs.iter().zip(&wholes.subs) {
                    assert_eq!(part.group, all.group);
                    for (part, all) in part.cells.iter().zip(&all.cells) {
                        assert_eq!((part.at, part.count), (all.at, all.count));
                        assert_eq!(all.count, all.rows.len());
                        assert_eq!(part.rows, all.rows[..1]);
                        held += all.count;
                    }
                }
                assert!(held >= all.count);
            }
        }
    }
}
