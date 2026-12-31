use super::sorted_reads::{Model, asks, every_row};
use super::table_reads::{field, tasks};
use super::*;
use crate::{
    Cell, FieldTotal, GroupUnit, NumberFormat, NumberStyle, RowQuery, SubGrouping, TabSetup, Total,
};

#[test]
fn totals_follow_edits_to_the_summed_field_across_windows() {
    let mut tasks = tasks();
    let labels = tasks.label_rows();
    let (table, title, hours) = (&tasks.tasks, &tasks.title, &tasks.hours);
    let w = &mut tasks.workspace;
    let rows = w.row_ids(table, &every_row()).unwrap();
    let set = |field: &FieldId, value: Cell| cell_change(table, &rows[7], field, value);
    let sum = FieldTotal {
        field: hours.clone(),
        total: Total::Sum,
    };
    let summed = |w: &mut Workspace<MemoryStore>, start| {
        let query = RowQuery {
            start,
            limit: 5,
            totals: vec![sum.clone()],
            ..every_row()
        };
        let rows = w.rows(table, &query).unwrap();
        w.groups(table, &query, &labels).unwrap();
        rows.totals[0].1.clone()
    };
    let known = summed(w, 0);
    assert_eq!(summed(w, 9), known);
    apply(w, set(title, Cell::Empty)).unwrap();
    assert_eq!(summed(w, 0), known);
    apply(w, set(hours, Cell::Number(1_000.0))).unwrap();
    assert_ne!(summed(w, 0), known);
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
        let known = read(&mut self.model.workspace);
        let anew = read_anew(&mut self.model.workspace, read);
        let mut lines = known.lines().zip(anew.lines());
        let first = lines.position(|(known, anew)| known != anew);
        assert!(known == anew, "{query:?} by {group}, line {first:?}");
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
        let set = |row: usize, name, value| cell_change(&table, &rows[row], &of(&own, name), value);
        let kind = |name, kind| kind_change(&table, &of(&own, name), kind);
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
    for seed in seeds {
        let mut model = Remembering::new(seed);
        for _ in 0..80 {
            model.check();
            model.model.step();
        }
    }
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
