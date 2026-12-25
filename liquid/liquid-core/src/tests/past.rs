use automerge::transaction::{CommitOptions, Transactable};
use automerge::{ActorId, AutoCommit, ObjId, ObjType, ReadDoc};

use super::{apply, created, new_page};
use crate::chart_axis::{date_of, day_of};
use crate::clock::fixed;
use crate::database::{CELLS, Index, ROWS};
use crate::model::{self, DELETED};
use crate::{
    Actor, BlockId, Cell, Chart, ChartEdge, ChartKind, ChartMoves, ChartRead, ChartSetup,
    ChartSource, ChartValue, Created, Document, Error, FieldId, FieldKind, Filter, Match,
    MemoryStore, MovedRow, Mutation, OptionId, OverTime, PageId, Permission, PersonId, Place,
    Purge, RowId, Used, Value, Workspace, Zone, database,
};

const HOUR: i64 = 3_600;

fn at(day: &str, hour: i64) -> i64 {
    day_of(day) * 24 * HOUR + hour * HOUR
}

fn clock(day: &str, hour: i64) {
    fixed::set(at(day, hour));
}

fn owner() -> Actor {
    Actor::Person(PersonId::new("benni"))
}

struct Board {
    w: Workspace<MemoryStore>,
    page: PageId,
    table: BlockId,
    status: FieldId,
    open: OptionId,
    done: OptionId,
    points: FieldId,
}

struct Names {
    table: BlockId,
    status: FieldId,
    open: OptionId,
    done: OptionId,
    points: FieldId,
}

impl Board {
    fn names(&self) -> Names {
        Names {
            table: self.table.clone(),
            status: self.status.clone(),
            open: self.open.clone(),
            done: self.done.clone(),
            points: self.points.clone(),
        }
    }

    fn set_kind(&mut self, field: &FieldId, kind: FieldKind) {
        let set = Mutation::SetFieldKind {
            block: self.table.clone(),
            field: field.clone(),
            kind,
            several: false,
        };
        apply(&mut self.w, set).unwrap();
    }

    fn new() -> Self {
        let mut w = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
        let (area, page) = new_page(&mut w);
        let table = Mutation::CreateTable {
            area,
            name: "Tickets".into(),
            id: None,
        };
        let Created::Table(table) = created(&mut w, table) else {
            panic!("a Table")
        };
        let mut field = |name: &str, kind| {
            let field = Mutation::AddField {
                block: table.clone(),
                place: Place::Last,
                name: name.into(),
                kind,
            };
            match created(&mut w, field) {
                Created::Field(field) => field,
                _ => panic!("a field"),
            }
        };
        let status = field("Status", FieldKind::Select);
        let points = field("Points", FieldKind::Number);
        let [open, done] = ["Open", "Done"].map(|name| {
            let option = Mutation::AddOption {
                block: table.clone(),
                field: status.clone(),
                name: name.into(),
                color: 0,
            };
            match created(&mut w, option) {
                Created::Option(option) => option,
                _ => panic!("an option"),
            }
        });
        Self {
            w,
            page,
            table,
            status,
            open,
            done,
            points,
        }
    }

    fn set(&mut self, row: &RowId, field: &FieldId, value: Cell) {
        let set = Mutation::SetCell {
            block: self.table.clone(),
            row: row.clone(),
            field: field.clone(),
            value,
        };
        apply(&mut self.w, set).unwrap();
    }

    fn move_to(&mut self, row: &RowId, option: &OptionId) {
        self.set(row, &self.status.clone(), Cell::Select(option.clone()));
    }

    fn ticket(&mut self, points: f64) -> RowId {
        self.ticket_with(Cell::Number(points))
    }

    fn ticket_with(&mut self, points: Cell) -> RowId {
        let add = Mutation::AddRow {
            block: self.table.clone(),
            place: Place::Last,
            cells: vec![
                (self.points.clone(), points),
                (self.status.clone(), Cell::Select(self.open.clone())),
            ],
        };
        match created(&mut self.w, add) {
            Created::Row(row) => row,
            _ => panic!("a row"),
        }
    }

    fn left(&self) -> ChartSetup {
        ChartSetup {
            kind: ChartKind::Line,
            source: Some(ChartSource::Table(self.table.clone())),
            value: ChartValue::Sum(self.points.clone()),
            filters: vec![Filter {
                field: self.status.clone(),
                matches: Match::IsNot(Cell::Select(self.done.clone())),
            }],
            unit: crate::GroupUnit::Day,
            over_time: true,
            ..Default::default()
        }
    }

    fn chart(&mut self, setup: ChartSetup) -> Result<BlockId, Error> {
        let add = Mutation::AddChartBlock {
            id: None,
            page: self.page.clone(),
            after: None,
        };
        let Created::Block { block, .. } = created(&mut self.w, add) else {
            panic!("a Chart")
        };
        let set = Mutation::SetChart {
            page: self.page.clone(),
            block: block.clone(),
            setup,
        };
        apply(&mut self.w, set).map(|_| block)
    }

    fn read(&mut self, chart: &BlockId) -> Chart {
        self.w.chart(&self.page.clone(), chart).unwrap().unwrap()
    }

    fn moves(&mut self, chart: &BlockId, day: &str) -> ChartMoves {
        let plan = self.plan(chart);
        self.w.chart_moves(&plan, plan.moves(day)).unwrap()
    }

    fn adds_up(&mut self, chart: &BlockId, stood: &[(String, Stood)], step: usize) {
        let (day, now) = &stood[step];
        let was = &stood[step - 1].1;
        let of = self.read(chart).setup.value;
        let plan = self.plan(chart);
        let all = plan.largest_moves(day, usize::MAX);
        let few = plan.moves(day);
        assert_eq!(few.rows, all.rows[..all.rows.len().min(3)], "{day}");
        assert_eq!((few.rows.len() + few.more, all.more), (all.rows.len(), 0));

        let shown = |stood: &Stood| match of {
            ChartValue::Sum(_) => stood.sum,
            ChartValue::Count => stood.rows,
            ChartValue::Average(_) if stood.numbers == 0.0 => 0.0,
            ChartValue::Average(_) => stood.sum / stood.numbers,
        };
        let (start, share) = match of {
            ChartValue::Average(_) => (shown(was), now.numbers),
            _ => (0.0, 1.0),
        };
        let moved = |row: &MovedRow| row.after.unwrap_or(start) - row.before.unwrap_or(start);
        let moved: Vec<f64> = all.rows.iter().map(moved).collect();
        let largest = |a: &f64, b: &f64| a.abs() > b.abs() - 1e-9;
        assert!(moved.is_sorted_by(largest), "{day}: {moved:?}");
        if share > 0.0 {
            let by = moved.iter().sum::<f64>() / share;
            assert!((by - (shown(now) - shown(was))).abs() < 1e-9, "{day}: {by}");
        }
    }

    fn each_value(&mut self) -> [BlockId; 3] {
        let points = self.points.clone();
        let values = [
            ChartValue::Sum(points.clone()),
            ChartValue::Count,
            ChartValue::Average(points),
        ];
        values.map(|value| {
            let setup = ChartSetup {
                value,
                ..self.left()
            };
            self.chart(setup).unwrap()
        })
    }

    fn agrees(&mut self, charts: &[BlockId; 3], now: i64, seed: u64) {
        let names = self.names();
        let table = Document::Table(self.table.clone());
        let mut doc = self.w.doc(&table).unwrap().clone();
        let stood = stood(&mut doc, &names, now);
        let as_told = |value: fn(&Stood) -> f64| -> Vec<(String, f64)> {
            let days = stood.iter().map(|(day, stood)| (day.clone(), value(stood)));
            days.filter(|(_, value)| !value.is_nan()).collect()
        };
        let expected = [
            as_told(|stood| stood.sum),
            as_told(|stood| stood.rows),
            as_told(|stood| stood.sum / stood.numbers),
        ];
        let owned = |chart: Chart| -> Vec<(String, f64)> {
            let points = chart.points.into_iter();
            points.map(|point| (point.label, point.value)).collect()
        };
        for (chart, expected) in charts.iter().zip(&expected) {
            assert_eq!(owned(self.read(chart)), *expected, "seed {seed}");
        }
        assert_eq!(owned(self.rebuilt(&charts[0])), expected[0], "seed {seed}");
        for step in 1..stood.len() {
            for chart in charts {
                self.adds_up(chart, &stood, step);
            }
        }
    }

    fn told(&mut self, chart: &BlockId, day: &str) -> Vec<String> {
        let moves = self.moves(chart, day);
        let rows = moves.rows.iter().map(|moved| {
            let mut told = format!(
                "{} {:?}: {} → {}",
                moved.row.name,
                moved.turn,
                moved.before.unwrap_or(0.0),
                moved.after.unwrap_or(0.0)
            );
            for cell in &moved.changes {
                let name = |row: &RowId| cell.links.iter().find(|known| known.id == *row).unwrap();
                let text = |held: &Cell| match held {
                    Cell::Links(rows) => {
                        let rows = rows.iter().map(|row| name(row).name.as_str());
                        rows.collect::<Vec<_>>().join("+")
                    }
                    Cell::Select(option) if *option == self.open => "Open".into(),
                    Cell::Select(option) if *option == self.done => "Done".into(),
                    Cell::Number(number) => number.to_string(),
                    held => format!("{held:?}"),
                };
                told += &format!(", {} → {}", text(&cell.before), text(&cell.after));
            }
            told
        });
        let mut told: Vec<String> = rows.collect();
        if moves.more > 0 {
            told.push(format!("{} more", moves.more));
        }
        told
    }

    fn field(&mut self, name: &str, place: Place<FieldId>, kind: FieldKind) -> FieldId {
        let add = Mutation::AddField {
            block: self.table.clone(),
            place,
            name: name.into(),
            kind,
        };
        match created(&mut self.w, add) {
            Created::Field(field) => field,
            _ => panic!("a field"),
        }
    }

    fn titled(&mut self) -> FieldId {
        self.field("Title", Place::First, FieldKind::Text)
    }

    fn link_to(&mut self, table: &BlockId) -> FieldId {
        let link = self.field("Part of", Place::Last, FieldKind::Link);
        let to = Mutation::SetFieldLink {
            block: self.table.clone(),
            field: link.clone(),
            table: Some(table.clone()),
        };
        apply(&mut self.w, to).unwrap();
        link
    }

    fn write_at(&mut self, stamp: i64, row: &RowId, points: f64) {
        let table = Document::Table(self.table.clone());
        let loaded = self.w.docs.get_mut(&table).unwrap();
        let entry = database::entry(&loaded.doc, &self.table).unwrap();
        let rows = database::map(&loaded.doc, &entry, ROWS).unwrap();
        let row = model::child(&loaded.doc, &rows, row.as_str()).unwrap();
        let cells = model::child(&loaded.doc, &row, CELLS).unwrap();
        loaded
            .doc
            .put(&cells, self.points.as_str(), points)
            .unwrap();
        loaded
            .doc
            .commit_with(CommitOptions::default().with_time(stamp));
    }

    fn other(&mut self, name: &str, titles: [&str; 2]) -> (BlockId, [RowId; 2]) {
        let (area, _) = new_page(&mut self.w);
        let table = Mutation::CreateTable {
            area,
            name: name.into(),
            id: None,
        };
        let Created::Table(table) = created(&mut self.w, table) else {
            panic!("a Table")
        };
        let own = std::mem::replace(&mut self.table, table);
        let title = self.titled();
        let rows = titles.map(|name| {
            let add = Mutation::AddRow {
                block: self.table.clone(),
                place: Place::Last,
                cells: vec![(title.clone(), Cell::Text(name.into()))],
            };
            match created(&mut self.w, add) {
                Created::Row(row) => row,
                _ => panic!("a row"),
            }
        });
        (std::mem::replace(&mut self.table, own), rows)
    }

    fn numbered(&mut self, prefix: &str) {
        let add = Mutation::AddIdField {
            block: self.table.clone(),
            place: Place::Last,
            name: "ID".into(),
            prefix: prefix.into(),
            numbers: None,
        };
        apply(&mut self.w, add).unwrap();
    }

    fn plan(&mut self, chart: &BlockId) -> Box<OverTime> {
        match self.w.read_chart(&self.page.clone(), chart).unwrap() {
            Some(ChartRead::OverTime(plan)) => plan,
            _ => panic!("a Chart over time"),
        }
    }

    fn remove(&mut self, row: &RowId) {
        let remove = Mutation::RemoveRow {
            block: self.table.clone(),
            row: row.clone(),
        };
        apply(&mut self.w, remove).unwrap();
    }

    fn pack(&mut self, reopened: bool) {
        let table = Document::Table(self.table.clone());
        let packed = self.w.loose_document(&table).unwrap().packed().unwrap();
        assert!(self.w.replace_packed(packed).unwrap());
        if reopened {
            self.w.docs.remove(&table);
        }
    }

    fn rebuilt(&mut self, chart: &BlockId) -> Chart {
        let table = Document::Table(self.table.clone());
        self.w.docs.get_mut(&table).unwrap().past = None;
        self.read(chart)
    }
}

fn shown(chart: &Chart) -> Vec<(&str, f64)> {
    let points = chart.points.iter();
    points
        .map(|point| (point.label.as_str(), point.value))
        .collect()
}

#[test]
fn a_chart_over_time_shows_every_day_as_it_stood_that_evening() {
    clock("2026-01-05", 9);
    let mut b = Board::new();
    let [first, second] = [3.0, 5.0].map(|points| b.ticket(points));
    let setup = ChartSetup {
        from: ChartEdge::Day("2026-01-03".into()),
        to: ChartEdge::Day("2026-01-11".into()),
        ..b.left()
    };
    let chart = b.chart(setup).unwrap();
    assert_eq!(shown(&b.read(&chart)), [("2026-01-05", 8.0)]);

    clock("2026-01-06", 10);
    b.move_to(&second, &b.done.clone());
    clock("2026-01-08", 9);
    let third = b.ticket(8.0);
    b.set(&first, &b.points.clone(), Cell::Number(4.0));
    clock("2026-01-08", 23);
    b.move_to(&second, &b.open.clone());
    clock("2026-01-09", 12);
    let remove = Mutation::RemoveRow {
        block: b.table.clone(),
        row: third,
    };
    apply(&mut b.w, remove).unwrap();
    let expected = [
        ("2026-01-05", 8.0),
        ("2026-01-06", 3.0),
        ("2026-01-07", 3.0),
        ("2026-01-08", 17.0),
        ("2026-01-09", 9.0),
    ];
    let read = b.read(&chart);
    assert_eq!(shown(&read), expected);
    let axis = read.axis.unwrap();
    assert_eq!(axis.steps.len(), 9);
    assert_eq!(axis.steps[0], "2026-01-03");

    clock("2026-01-10", 12);
    b.w.undo(&owner()).unwrap().unwrap();
    let read = b.read(&chart);
    assert_eq!(shown(&read)[..5], expected);
    assert_eq!(shown(&read)[5], ("2026-01-10", 17.0));
    assert_eq!(shown(&b.rebuilt(&chart)), shown(&read));
}

#[test]
fn a_day_names_the_rows_that_moved_its_value_and_how() {
    clock("2026-01-05", 9);
    let mut b = Board::new();
    let title = b.titled();
    let chart = b.chart(b.left()).unwrap();
    let names = ["Quotes", "Typos", "Login", "Rates", "Dark mode"];
    let rows: Vec<RowId> = (1..)
        .zip(names)
        .map(|(points, name)| {
            let row = b.ticket(f64::from(points));
            b.set(&row, &title, Cell::Text(name.into()));
            row
        })
        .collect();
    assert!(b.told(&chart, "2026-01-05").is_empty());

    clock("2026-01-06", 9);
    b.move_to(&rows[1], &b.done.clone());
    b.set(&rows[2], &b.points.clone(), Cell::Number(10.0));
    b.set(&rows[3], &b.points.clone(), Cell::Number(9.0));
    b.set(&rows[3], &b.points.clone(), Cell::Number(4.0));
    let late = b.ticket(5.0);
    clock("2026-01-08", 9);
    b.remove(&rows[4]);
    clock("2026-01-09", 9);
    b.w.undo(&owner()).unwrap().unwrap();
    for row in [&rows[0], &rows[2], &rows[3], &late] {
        b.move_to(row, &b.done.clone());
    }
    let expected: [(&str, &[&str]); 5] = [
        ("2026-01-05", &[]),
        (
            "2026-01-06",
            &[
                "Login Changed: 3 → 10, 3 → 10",
                " Added: 0 → 5",
                "Typos Changed: 2 → 0, Open → Done",
            ],
        ),
        ("2026-01-07", &[]),
        ("2026-01-08", &["Dark mode Deleted: 5 → 0"]),
        (
            "2026-01-09",
            &[
                "Login Changed: 10 → 0, Open → Done",
                "Dark mode Restored: 0 → 5",
                " Changed: 5 → 0, Open → Done",
                "2 more",
            ],
        ),
    ];
    for (day, told) in expected {
        assert_eq!(b.told(&chart, day), told, "{day}");
    }
    assert!(b.told(&chart, "2026-01-10").is_empty());

    clock("2026-01-10", 9);
    b.w.purge(&owner(), &Purge::Table(b.table.clone())).unwrap();
    for (day, _) in expected {
        assert!(b.told(&chart, day).is_empty());
    }
}

#[test]
fn a_tip_reads_only_the_rows_it_names() {
    clock("2026-01-05", 9);
    let mut b = Board::new();
    let title = b.titled();
    b.numbered("APP");
    let (projects, [alpha, beta]) = b.other("Projects", ["Alpha", "Beta"]);
    let link = b.link_to(&projects);
    let ticket = b.ticket(2.0);
    b.set(&ticket, &title, Cell::Text("Quotes".into()));
    b.set(&ticket, &link, Cell::Links(vec![alpha.clone()]));
    let setup = ChartSetup {
        filters: vec![Filter {
            field: link.clone(),
            matches: Match::Is(Cell::Links(vec![alpha])),
        }],
        ..b.left()
    };
    let chart = b.chart(setup).unwrap();
    clock("2026-01-06", 9);
    b.set(&ticket, &link, Cell::Links(vec![beta]));
    let tables = [b.table.clone(), projects.clone()].map(Document::Table);
    for table in &tables {
        b.w.docs.get_mut(table).unwrap().databases.clear();
    }
    let told = ["Quotes Changed: 2 → 0, Alpha → Beta"];
    assert_eq!(b.told(&chart, "2026-01-06"), told);
    let moves = b.moves(&chart, "2026-01-06");
    assert_eq!(moves.named, [projects]);
    assert_eq!(moves.rows[0].row.shown_id.as_deref(), Some("APP-1"));
    for table in &tables {
        assert!(b.w.docs[table].databases.is_empty());
    }
    let whole =
        b.w.row_names(&Permission::Owner, &b.table.clone(), None)
            .unwrap();
    assert_eq!(moves.rows[0].row, whole[&ticket]);
}

#[test]
fn one_action_over_many_rows_moves_a_day_by_all_of_them() {
    clock("2026-01-05", 9);
    let mut b = Board::new();
    let title = b.titled();
    let rows: Vec<RowId> = (1..=200).map(|at| b.ticket(f64::from(at))).collect();
    for (row, name) in rows.iter().rev().zip(["Last", "Second", "Third"]) {
        b.set(row, &title, Cell::Text(name.into()));
    }
    let chart = b.chart(b.left()).unwrap();
    clock("2026-01-06", 9);
    let done = vec![(b.status.clone(), Cell::Select(b.done.clone()))];
    let set = Mutation::SetRows {
        block: b.table.clone(),
        sets: vec![(rows.clone(), done)],
        placed: None,
    };
    apply(&mut b.w, set).unwrap();
    clock("2026-01-07", 9);
    b.w.undo(&owner()).unwrap().unwrap();
    clock("2026-01-08", 9);
    let remove = Mutation::RemoveRows {
        block: b.table.clone(),
        rows,
    };
    apply(&mut b.w, remove).unwrap();
    let expected = [20_100.0, 0.0, 20_100.0, 0.0];
    let days = ["2026-01-05", "2026-01-06", "2026-01-07", "2026-01-08"];
    let read = b.read(&chart);
    assert_eq!(
        shown(&read),
        days.into_iter().zip(expected).collect::<Vec<_>>()
    );
    let told = [
        ("2026-01-06", "Changed: 200 → 0, Open → Done"),
        ("2026-01-07", "Changed: 0 → 200, Done → Open"),
        ("2026-01-08", "Deleted: 200 → 0"),
    ];
    for (day, how) in told {
        let moved = b.told(&chart, day);
        assert_eq!(moved[0], format!("Last {how}"));
        assert_eq!((moved.len(), moved[3].as_str()), (4, "197 more"));
    }
}

#[test]
fn a_card_moved_across_sub_groups_is_one_row_with_both_changes() {
    clock("2026-01-05", 9);
    let mut b = Board::new();
    let title = b.titled();
    let (projects, [alpha, beta]) = b.other("Projects", ["Alpha", "Beta"]);
    let link = b.link_to(&projects);
    let ticket = b.ticket(5.0);
    b.set(&ticket, &title, Cell::Text("Quotes".into()));
    b.set(&ticket, &link, Cell::Links(vec![alpha.clone()]));
    let mut setup = b.left();
    setup.filters.push(Filter {
        field: link.clone(),
        matches: Match::Is(Cell::Links(vec![alpha.clone()])),
    });
    let chart = b.chart(setup).unwrap();
    clock("2026-01-06", 9);
    let to = Mutation::MoveRow {
        block: b.table.clone(),
        row: ticket,
        place: Place::Last,
        group: Some((b.status.clone(), Cell::Select(b.done.clone()))),
        from: None,
        sub: Some(Box::new(crate::Regroup {
            field: link,
            value: Cell::Links(vec![beta]),
            from: Some(Cell::Links(vec![alpha])),
        })),
    };
    apply(&mut b.w, to).unwrap();
    clock("2026-01-07", 9);
    b.w.undo(&owner()).unwrap().unwrap();
    let moved = "Quotes Changed: 5 → 0, Open → Done, Alpha → Beta";
    assert_eq!(b.told(&chart, "2026-01-06"), [moved]);
    let back = "Quotes Changed: 0 → 5, Done → Open, Beta → Alpha";
    assert_eq!(b.told(&chart, "2026-01-07"), [back]);
}

#[test]
fn a_packed_table_keeps_its_days_open_or_opened_again() {
    clock("2026-01-05", 9);
    let mut b = Board::new();
    let title = b.titled();
    let row = b.ticket(3.0);
    b.set(&row, &title, Cell::Text("Quotes".into()));
    let chart = b.chart(b.left()).unwrap();
    let mut expected = vec![("2026-01-05", 3.0)];
    let days = ["2026-01-06", "2026-01-07", "2026-01-08"];
    for (day, reopened) in days.into_iter().zip([false, true, false]) {
        clock(day, 9);
        let points = expected.len() as f64 * 10.0;
        b.set(&row, &b.points.clone(), Cell::Number(points));
        expected.push((day, points));
        b.pack(reopened);
        assert_eq!(shown(&b.read(&chart)), expected);
        assert_eq!(shown(&b.rebuilt(&chart)), expected);
    }
    let told = ["Quotes Changed: 10 → 20, 10 → 20"];
    assert_eq!(b.told(&chart, "2026-01-07"), told);
}

#[test]
fn an_average_names_first_the_row_that_pulled_it_away_the_most() {
    clock("2026-01-05", 9);
    let mut b = Board::new();
    let title = b.titled();
    let names = ["One", "Two", "Three", "Four"];
    let rows = names.map(|name| {
        let row = b.ticket(100.0);
        b.set(&row, &title, Cell::Text(name.into()));
        row
    });
    let setup = ChartSetup {
        value: ChartValue::Average(b.points.clone()),
        ..b.left()
    };
    let chart = b.chart(setup).unwrap();
    clock("2026-01-06", 9);
    for row in &rows[..3] {
        b.set(row, &b.points.clone(), Cell::Number(101.0));
    }
    let [nothing, level] = [0.0, 100.0].map(|points| b.ticket(points));
    for (row, name) in [(&nothing, "Nothing"), (&level, "Level")] {
        b.set(row, &title, Cell::Text(name.into()));
    }
    let expected = [
        "Nothing Added: 0 → 0",
        "One Changed: 100 → 101, 100 → 101",
        "Two Changed: 100 → 101, 100 → 101",
        "2 more",
    ];
    assert_eq!(b.told(&chart, "2026-01-06"), expected);
    let first = &b.moves(&chart, "2026-01-06").rows[0];
    assert_eq!((first.before, first.after), (None, Some(0.0)));
}

#[test]
fn an_average_counts_what_a_row_did_and_not_that_others_came() {
    clock("2026-01-05", 9);
    let mut b = Board::new();
    let [_, high] = [0.0, 200.0].map(|points| b.ticket(points));
    let setup = ChartSetup {
        value: ChartValue::Average(b.points.clone()),
        ..b.left()
    };
    let chart = b.chart(setup).unwrap();
    clock("2026-01-06", 9);
    b.set(&high, &b.points.clone(), Cell::Number(201.0));
    let came = [150.0; 3].map(|points| b.ticket(points));
    let moves = b.moves(&chart, "2026-01-06");
    let named: Vec<_> = moves.rows.iter().map(|moved| &moved.row.id).collect();
    assert_eq!(named.len(), 3);
    assert!(came.iter().all(|row| named.contains(&row)), "{moves:?}");
    assert_eq!(moves.more, 1);
}

#[test]
fn the_largest_moves_are_named_also_where_their_size_passes_every_number() {
    clock("2026-01-05", 9);
    let mut b = Board::new();
    let sizes = [1.0e308, -1.1e308, 1.2e308, -1.3e308];
    let rows = sizes.map(|size| (b.ticket(-size), size));
    let chart = b.chart(b.left()).unwrap();
    clock("2026-01-06", 9);
    for (row, size) in &rows {
        b.set(row, &b.points.clone(), Cell::Number(*size));
    }
    let moves = b.moves(&chart, "2026-01-06");
    let named = moves.rows.iter().map(|moved| moved.after.unwrap());
    assert_eq!(named.collect::<Vec<_>>(), [-1.3e308, 1.2e308, -1.1e308]);
    let last = b.read(&chart).points.pop().unwrap();
    assert!((last.value + 0.2e308).abs() < 1e293, "{last:?}");
}

#[test]
fn a_zone_with_the_same_midnight_today_but_other_days_before_tells_another_picture() {
    clock("2026-01-04", 9);
    let mut b = Board::new();
    b.ticket(1.0);
    let chart = b.chart(b.left()).unwrap();
    clock("2026-01-07", 9);
    let summer = Zone::new(vec![(0, HOUR), (at("2026-01-06", 0), 0)]);
    let read = b.read(&chart).drawn_at;
    assert_eq!(b.moves(&chart, "2026-01-05").drawn_at, read);
    b.w.set_zone(summer);
    let moves = b.moves(&chart, "2026-01-05").drawn_at;
    assert_ne!(moves, read);
    assert_eq!(b.read(&chart).drawn_at, moves);
}

#[test]
fn an_even_line_runs_from_the_first_value_down_to_nothing_on_the_last_day() {
    clock("2026-01-05", 9);
    let mut b = Board::new();
    let ticket = b.ticket(8.0);
    let setup = ChartSetup {
        from: ChartEdge::Day("2026-01-04".into()),
        to: ChartEdge::Day("2026-01-08".into()),
        even: true,
        ..b.left()
    };
    let chart = b.chart(setup.clone()).unwrap();
    clock("2026-01-06", 9);
    b.set(&ticket, &b.points.clone(), Cell::Number(2.0));
    let read = b.read(&chart);
    assert_eq!(read.axis.as_ref().unwrap().even, Some(8.0));
    let even = read.even_line();
    let even: Vec<_> = even.iter().map(|p| (p.label.as_str(), p.value)).collect();
    let expected = [
        ("2026-01-05", 6.0),
        ("2026-01-06", 4.0),
        ("2026-01-07", 2.0),
        ("2026-01-08", 0.0),
    ];
    assert_eq!(even, expected);
    let now = ChartSetup {
        over_time: false,
        ..setup
    };
    assert_eq!(b.chart(now).unwrap_err(), Error::WrongKind);
}

#[test]
fn weeks_and_months_show_their_last_evening_and_an_average_skips_what_is_empty() {
    clock("2026-01-20", 9);
    let mut b = Board::new();
    let ticket = b.ticket(2.0);
    clock("2026-01-30", 9);
    b.set(&ticket, &b.points.clone(), Cell::Number(6.0));
    clock("2026-02-03", 9);
    b.set(&ticket, &b.points.clone(), Cell::Empty);
    clock("2026-02-04", 9);
    let mut setup = b.left();
    setup.unit = crate::GroupUnit::Week;
    let weeks = b.chart(setup.clone()).unwrap();
    let expected = [
        ("2026-01-19", 2.0),
        ("2026-01-26", 6.0),
        ("2026-02-02", 0.0),
    ];
    assert_eq!(shown(&b.read(&weeks)), expected);
    setup.unit = crate::GroupUnit::Month;
    setup.value = ChartValue::Average(b.points.clone());
    let months = b.chart(setup).unwrap();
    assert_eq!(shown(&b.read(&months)), [("2026-01-01", 6.0)]);
}

#[test]
fn a_day_ends_at_midnight_where_the_reader_is_also_when_the_clocks_change() {
    fixed::set(at("2026-03-27", 12));
    let mut b = Board::new();
    let summer = at("2026-03-29", 1);
    let vienna = Zone::new(vec![(0, HOUR), (summer, 2 * HOUR)]);
    let chart = b.chart(b.left()).unwrap();
    for (day, points) in [
        ("2026-03-27", 1.0),
        ("2026-03-28", 10.0),
        ("2026-03-29", 100.0),
    ] {
        fixed::set(at(day, 22) + 59 * 60);
        b.ticket(points);
    }
    clock("2026-03-30", 12);
    let days = |chart: &Chart| -> Vec<f64> { chart.points.iter().map(|p| p.value).collect() };
    assert_eq!(days(&b.read(&chart)), [1.0, 11.0, 111.0, 111.0]);
    b.w.set_zone(vienna);
    assert_eq!(days(&b.read(&chart)), [1.0, 11.0, 11.0, 111.0]);
}

#[test]
fn what_is_unknown_is_a_gap_and_deleting_earlier_versions_makes_one() {
    clock("2026-01-05", 9);
    let mut b = Board::new();
    b.ticket(3.0);
    let chart = b.chart(b.left()).unwrap();
    clock("2026-01-07", 9);
    assert_eq!(b.read(&chart).points.len(), 3);
    let before = b.w.read_chart(&b.page.clone(), &chart).unwrap().unwrap();
    let ChartRead::OverTime(before) = before else {
        panic!("a Chart over time")
    };
    assert!(b.w.accepts(&before));
    b.w.purge(&owner(), &Purge::Table(b.table.clone())).unwrap();
    assert!(!b.w.accepts(&before));
    assert!(before.draw().points.is_empty());
    clock("2026-01-08", 9);
    let expected = [("2026-01-07", 3.0), ("2026-01-08", 3.0)];
    assert_eq!(shown(&b.read(&chart)), expected);
}

#[test]
fn days_that_are_all_still_to_come_or_all_unknown_show_no_point() {
    clock("2026-01-05", 9);
    let mut b = Board::new();
    b.ticket(3.0);
    for (from, to) in [("2026-02-01", "2026-02-03"), ("2025-12-01", "2025-12-03")] {
        let setup = ChartSetup {
            from: ChartEdge::Day(from.into()),
            to: ChartEdge::Day(to.into()),
            even: true,
            ..b.left()
        };
        let chart = b.chart(setup).unwrap();
        let read = b.read(&chart);
        assert!(read.points.is_empty() && read.even_line().is_empty());
        assert_eq!(read.axis.unwrap().steps.len(), 3);
    }
}

#[test]
fn values_of_an_earlier_kind_are_read_as_the_kind_of_today() {
    clock("2026-01-05", 9);
    let mut b = Board::new();
    let (points, status) = (b.points.clone(), b.status.clone());
    b.set_kind(&points, FieldKind::Text);
    let ticket = b.ticket_with(Cell::Text("7".into()));
    b.move_to(&ticket, &b.done.clone());
    clock("2026-01-06", 9);
    b.move_to(&ticket, &b.open.clone());
    clock("2026-01-07", 9);
    b.set_kind(&points, FieldKind::Number);
    b.set_kind(&status, FieldKind::Text);
    let setup = ChartSetup {
        filters: vec![Filter {
            field: status,
            matches: Match::Is(Cell::Text("Open".into())),
        }],
        ..b.left()
    };
    let chart = b.chart(setup).unwrap();
    let expected = [
        ("2026-01-05", 0.0),
        ("2026-01-06", 7.0),
        ("2026-01-07", 7.0),
    ];
    assert_eq!(shown(&b.read(&chart)), expected);
}

#[test]
fn a_link_to_a_row_that_was_gone_that_evening_counts_as_empty() {
    clock("2026-01-05", 9);
    let mut b = Board::new();
    let link = b.link_to(&b.table.clone());
    let (whole, part) = (b.ticket(1.0), b.ticket(2.0));
    b.set(&part, &link, Cell::Links(vec![whole.clone()]));
    let title = b.titled();
    for (row, name) in [(&whole, "Import"), (&part, "Quotes")] {
        b.set(row, &title, Cell::Text(name.into()));
    }
    clock("2026-01-06", 9);
    let remove = Mutation::RemoveRow {
        block: b.table.clone(),
        row: whole,
    };
    apply(&mut b.w, remove).unwrap();
    let setup = ChartSetup {
        filters: vec![Filter {
            field: link,
            matches: Match::NotEmpty,
        }],
        ..b.left()
    };
    let chart = b.chart(setup).unwrap();
    let expected = [("2026-01-05", 2.0), ("2026-01-06", 0.0)];
    assert_eq!(shown(&b.read(&chart)), expected);
    let told = ["Quotes Changed: 2 → 0, Import → Empty"];
    assert_eq!(b.told(&chart, "2026-01-06"), told);
}

#[test]
fn a_link_to_a_deleted_table_counts_as_empty_and_that_table_is_followed() {
    clock("2026-01-05", 9);
    let mut b = Board::new();
    let (epics, [epic, _]) = b.other("Epics", ["Import", "Quotes"]);
    let link = b.link_to(&epics);
    let ticket = b.ticket(2.0);
    b.set(&ticket, &link, Cell::Links(vec![epic]));
    let filled = ChartSetup {
        filters: vec![Filter {
            field: link,
            matches: Match::NotEmpty,
        }],
        ..b.left()
    };
    let now = ChartSetup {
        over_time: false,
        ..filled.clone()
    };
    let charts = [filled, now].map(|setup| b.chart(setup).unwrap());
    let read = |b: &mut Board| charts.each_ref().map(|chart| b.read(chart));
    for chart in read(&mut b) {
        assert_eq!(chart.points[0].value, 2.0);
        assert!(chart.uses.contains(&Used::Table(epics.clone())));
    }
    let delete = Mutation::DeleteTable {
        block: epics.clone(),
    };
    apply(&mut b.w, delete).unwrap();
    for chart in read(&mut b) {
        assert_eq!(chart.points.first().map_or(0.0, |point| point.value), 0.0);
        assert!(chart.uses.contains(&Used::Table(epics.clone())));
    }
}

#[test]
fn a_link_to_a_moved_row_counts_while_the_row_lives_in_any_table() {
    clock("2026-01-05", 9);
    let mut b = Board::new();
    let (epics, [epic, _]) = b.other("Epics", ["Import", "Quotes"]);
    let homes = ["Plans", "Archive"].map(|name| b.other(name, ["Export", "Prices"]).0);
    let link = b.link_to(&epics);
    let title = b.titled();
    let ticket = b.ticket_with(Cell::Number(2.0));
    b.set(&ticket, &title, Cell::Text("Fix".into()));
    b.set(&ticket, &link, Cell::Links(vec![epic.clone()]));
    let filled = ChartSetup {
        filters: vec![Filter {
            field: link,
            matches: Match::NotEmpty,
        }],
        ..b.left()
    };
    let now = ChartSetup {
        over_time: false,
        ..filled.clone()
    };
    let charts = [filled, now].map(|setup| b.chart(setup).unwrap());
    let own = b.w.row_page(&epics, &epic).unwrap();
    for (day, to) in ["2026-01-06", "2026-01-07"].into_iter().zip(&homes) {
        clock(day, 9);
        let (from, row) = b.w.row_of(&own).unwrap().unwrap();
        let moving = Mutation::MoveRows {
            from,
            rows: vec![row],
            to: to.clone(),
            fields: Vec::new(),
            apart: false,
        };
        apply(&mut b.w, moving).unwrap();
    }
    clock("2026-01-08", 9);
    for chart in &charts {
        let read = b.read(chart);
        assert_eq!(read.points.last().unwrap().value, 2.0);
        assert!(read.uses.contains(&Used::Table(homes[1].clone())));
    }
    let (block, row) = b.w.row_of(&own).unwrap().unwrap();
    apply(&mut b.w, Mutation::RemoveRow { block, row }).unwrap();
    let expected = [
        ("2026-01-05", 2.0),
        ("2026-01-06", 2.0),
        ("2026-01-07", 2.0),
        ("2026-01-08", 0.0),
    ];
    assert_eq!(shown(&b.read(&charts[0])), expected);
    let told = ["Fix Changed: 2 → 0, Import → Empty"];
    assert_eq!(b.told(&charts[0], "2026-01-08"), told);
    let moves = b.moves(&charts[0], "2026-01-08");
    assert!(moves.named.contains(&homes[1]));
}

#[test]
fn an_index_built_while_the_clock_was_wrong_is_built_again() {
    clock("2026-01-05", 9);
    let mut b = Board::new();
    let ticket = b.ticket(1.0);
    let chart = b.chart(b.left()).unwrap();
    clock("2026-02-05", 9);
    b.set(&ticket, &b.points.clone(), Cell::Number(2.0));
    b.read(&chart);
    clock("2026-01-06", 9);
    b.set(&ticket, &b.points.clone(), Cell::Number(3.0));
    clock("2026-01-07", 9);
    let read = b.read(&chart);
    let expected = [
        ("2026-01-05", 2.0),
        ("2026-01-06", 3.0),
        ("2026-01-07", 3.0),
    ];
    assert_eq!(shown(&read), expected);
    assert_eq!(shown(&b.rebuilt(&chart)), expected);
}

#[test]
fn a_change_still_to_come_counts_once_its_time_has_passed_also_while_a_read_waits() {
    clock("2026-01-05", 9);
    let mut b = Board::new();
    let ticket = b.ticket(1.0);
    let chart = b.chart(b.left()).unwrap();
    b.write_at(at("2026-01-06", 9), &ticket, 5.0);
    let waiting = b.plan(&chart);
    clock("2026-01-06", 8);
    let soon = [("2026-01-05", 5.0), ("2026-01-06", 5.0)];
    let read = b.read(&chart);
    assert_eq!(shown(&read), soon);
    let drawn_at = |b: &mut Board| b.moves(&chart, "2026-01-06").drawn_at;
    fixed::set(at("2026-01-06", 8) + HOUR - 1);
    let before = read.drawn_at;
    assert_eq!(drawn_at(&mut b), before);
    let early = b.plan(&chart);
    early.draw();
    assert!(b.w.accepts(&early));
    clock("2026-01-06", 9);
    let due = [("2026-01-05", 1.0), ("2026-01-06", 5.0)];
    let read = b.read(&chart);
    assert_eq!(shown(&read), due);
    assert_eq!(drawn_at(&mut b), read.drawn_at);
    assert_ne!(read.drawn_at, before);
    for before in [waiting, early] {
        before.draw();
        assert!(!b.w.accepts(&before));
    }
}

#[test]
fn a_picture_of_another_time_is_refused_also_once_its_index_is_built_again() {
    clock("2026-01-05", 9);
    let mut b = Board::new();
    let ticket = b.ticket(1.0);
    let chart = b.chart(b.left()).unwrap();
    b.write_at(at("2026-01-06", 9), &ticket, 5.0);
    let early = b.plan(&chart);
    clock("2026-01-07", 9);
    let late = b.plan(&chart);
    assert_eq!(shown(&early.draw()), [("2026-01-05", 5.0)]);
    clock("2026-01-05", 10);
    let back = b.plan(&chart);
    assert!(!b.w.accepts(&early));
    assert_eq!(shown(&back.draw()), [("2026-01-05", 5.0)]);
    assert!(b.w.accepts(&back));
    late.draw();
    assert!(!b.w.accepts(&late));
    assert_eq!(shown(&b.read(&chart)), [("2026-01-05", 5.0)]);
}

#[test]
fn a_last_day_ends_the_week_it_stands_in() {
    clock("2026-01-05", 9);
    let mut b = Board::new();
    let ticket = b.ticket(1.0);
    for (day, points) in [("2026-01-07", 2.0), ("2026-01-09", 3.0)] {
        clock(day, 9);
        b.set(&ticket, &b.points.clone(), Cell::Number(points));
    }
    clock("2026-01-20", 9);
    for (last, expected) in [
        ("2026-01-07", 2.0),
        ("2026-01-08", 2.0),
        ("2026-01-09", 3.0),
    ] {
        for unit in [crate::GroupUnit::Week, crate::GroupUnit::Month] {
            let setup = ChartSetup {
                unit,
                to: ChartEdge::Day(last.into()),
                ..b.left()
            };
            let chart = b.chart(setup).unwrap();
            assert_eq!(b.read(&chart).points[0].value, expected, "{last} {unit:?}");
        }
    }
}

#[test]
fn an_average_of_very_large_or_very_small_numbers_is_shown() {
    let average = ChartValue::Average;
    value_of(average, &[1e308, 1.5e308], 1.25e308);
    value_of(average, &[2, 4].map(f64::from_bits), f64::from_bits(3));
}

#[test]
fn a_small_number_is_left_where_large_ones_cancel_out() {
    let large = 2_f64.powi(897);
    let numbers = [large, 3.0, -large / 2.0, -large / 2.0];
    value_of(ChartValue::Sum, &numbers, 3.0);
    value_of(ChartValue::Average, &numbers, 0.75);
}

fn value_of(value: fn(FieldId) -> ChartValue, numbers: &[f64], shown_as: f64) {
    clock("2026-01-05", 9);
    let mut b = Board::new();
    let day = b.field("Day", Place::Last, FieldKind::Date);
    for points in numbers {
        let ticket = b.ticket(*points);
        b.set(&ticket, &day, Cell::Date("2026-01-05".into()));
    }
    let over_time = ChartSetup {
        value: value(b.points.clone()),
        ..b.left()
    };
    let along = ChartSetup {
        over_time: false,
        group: Some(day),
        ..over_time.clone()
    };
    for setup in [over_time, along] {
        let chart = b.chart(setup).unwrap();
        assert_eq!(shown(&b.read(&chart)), [("2026-01-05", shown_as)]);
    }
}

#[test]
fn past_values_stay_within_their_memory_and_the_longest_unused_go_first() {
    clock("2026-01-05", 9);
    let mut b = Board::new();
    let tables = [(); 3].map(|()| {
        let (area, _) = new_page(&mut b.w);
        let table = Mutation::CreateTable {
            area,
            name: "Counted".into(),
            id: None,
        };
        match created(&mut b.w, table) {
            Created::Table(table) => table,
            _ => panic!("a Table"),
        }
    });
    let charts = tables.each_ref().map(|table| {
        let count = ChartSetup {
            source: Some(ChartSource::Table(table.clone())),
            over_time: true,
            ..Default::default()
        };
        b.chart(count).unwrap()
    });
    let held = |b: &Board| {
        tables.each_ref().map(|table| {
            let loaded = b.w.docs.get(&Document::Table(table.clone()));
            loaded
                .and_then(|loaded| loaded.past.as_ref())
                .map(|past| past.bytes())
        })
    };
    b.read(&charts[0]);
    let one = held(&b)[0].unwrap();
    b.w.past_limit = 2 * one + one / 2;
    for at in [1, 0, 2] {
        b.read(&charts[at]);
    }
    assert_eq!(held(&b).map(|bytes| bytes.is_some()), [true, false, true]);
}

#[test]
fn a_chart_over_time_reads_stored_fields_of_one_table_and_no_formula_reads_it() {
    clock("2026-01-05", 9);
    let mut b = Board::new();
    b.ticket(3.0);
    let twice = b.field("Twice", Place::Last, FieldKind::Formula);
    let left = b.left();
    let wrong = [
        ChartSetup {
            value: ChartValue::Sum(twice.clone()),
            ..left.clone()
        },
        ChartSetup {
            filters: vec![Filter {
                field: twice,
                matches: Match::NotEmpty,
            }],
            ..left.clone()
        },
        ChartSetup {
            group: Some(b.status.clone()),
            ..left.clone()
        },
        ChartSetup {
            kind: ChartKind::Pie,
            ..left.clone()
        },
        ChartSetup {
            source: None,
            filters: Vec::new(),
            value: ChartValue::Count,
            ..left.clone()
        },
    ];
    for setup in wrong {
        assert_eq!(b.chart(setup).unwrap_err(), Error::WrongKind);
    }
    let chart = b.chart(left).unwrap();
    let add = Mutation::AddCalculationBlock {
        id: None,
        page: b.page.clone(),
        after: None,
    };
    let Created::Block { block, .. } = created(&mut b.w, add) else {
        panic!("a Calculation")
    };
    let line = Mutation::AddLine {
        page: b.page.clone(),
        block: block.clone(),
        after: None,
        line: crate::LineSetup {
            label: "Left".into(),
            formula: format!("SUM({{{}.{chart}}})", b.page),
            ..Default::default()
        },
    };
    apply(&mut b.w, line).unwrap();
    let read = b.w.calculation(&b.page, &block).unwrap().unwrap();
    assert!(matches!(read.lines[0].value, Value::Error(_)));
}

struct Random(u64);

impl Random {
    fn row(&mut self) -> RowId {
        let id = [(); 32].map(|()| format!("{:x}", self.next(16)));
        RowId::parse(&id.concat()).unwrap()
    }

    fn next(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % below as u64) as usize
    }
}

fn rows_of(doc: &AutoCommit, table: &BlockId) -> (ObjId, Vec<ObjId>) {
    let entry = database::entry(doc, table).unwrap();
    let rows = database::map(doc, &entry, ROWS).unwrap();
    let all = doc.map_range(&rows, ..).map(|item| item.id()).collect();
    (rows, all)
}

fn change(random: &mut Random, doc: &mut AutoCommit, b: &Names, stamp: i64) {
    let (rows, all) = rows_of(doc, &b.table);
    if all.is_empty() || random.next(4) == 0 {
        let row = random.row();
        let row = doc.put_object(&rows, row.as_str(), ObjType::Map).unwrap();
        doc.put(&row, "sort", "a").unwrap();
        doc.put(&row, DELETED, false).unwrap();
        doc.put_object(&row, CELLS, ObjType::Map).unwrap();
    } else {
        let row = &all[random.next(all.len())];
        match random.next(6) {
            0 => {
                let gone = random.next(2) == 0;
                doc.put(row, DELETED, gone).unwrap();
            }
            1 => {
                let kept = doc.put_object(row, CELLS, ObjType::Map).unwrap();
                doc.put(&kept, b.points.as_str(), 1.0).unwrap();
            }
            2 | 3 => {
                let cells = model::child(doc, row, CELLS).unwrap();
                let option = [&b.open, &b.done][random.next(2)];
                doc.put(&cells, b.status.as_str(), option.as_str()).unwrap();
            }
            4 => {
                let cells = model::child(doc, row, CELLS).unwrap();
                let points = random.next(9) as f64;
                doc.put(&cells, b.points.as_str(), points).unwrap();
            }
            _ => {
                let cells = model::child(doc, row, CELLS).unwrap();
                if doc.get(&cells, b.points.as_str()).unwrap().is_some() {
                    doc.delete(&cells, b.points.as_str()).unwrap();
                }
            }
        }
    }
    doc.commit_with(CommitOptions::default().with_time(stamp));
}

#[derive(Clone, Copy, Default)]
struct Stood {
    sum: f64,
    rows: f64,
    numbers: f64,
}

fn stood(doc: &mut AutoCommit, b: &Names, now: i64) -> Vec<(String, Stood)> {
    let changes = doc.get_changes(&[]);
    let mut times = std::collections::HashMap::new();
    for change in &changes {
        let stamp = Some(change.timestamp()).filter(|stamp| *stamp <= now);
        let before = change.deps().iter().map(|dep| times[dep]);
        let time = before.chain(stamp).max().unwrap_or(0);
        times.insert(change.hash(), time);
    }
    let today = now.div_euclid(24 * HOUR);
    let stamped = changes
        .iter()
        .filter(|change| (1..=now).contains(&change.timestamp()));
    let begins = stamped
        .map(|change| times[&change.hash()])
        .min()
        .unwrap_or(now);
    let mut last = (usize::MAX, Stood::default());
    let mut evening = |day: i64| {
        let end = if day == today {
            i64::MAX
        } else {
            (day + 1) * 24 * HOUR
        };
        let known: Vec<_> = changes
            .iter()
            .filter(|change| times[&change.hash()] < end)
            .cloned()
            .collect();
        if known.len() == last.0 {
            return last.1;
        }
        last.0 = known.len();
        let mut then = AutoCommit::new();
        then.apply_changes(known).unwrap();
        let Ok(index) = Index::read(&then, &b.table) else {
            last.1 = Stood::default();
            return last.1;
        };
        let left = index
            .rows
            .iter()
            .filter(|row| row.cells.get(b.status.as_str()) != Some(&Cell::Select(b.done.clone())));
        last.1 = Stood::default();
        for row in left {
            last.1.rows += 1.0;
            if let Some(Cell::Number(points)) = row.cells.get(b.points.as_str()) {
                last.1.sum += points;
                last.1.numbers += 1.0;
            }
        }
        last.1
    };
    let days = begins.div_euclid(24 * HOUR).min(today)..=today;
    days.map(|day| (date_of(day), evening(day))).collect()
}

#[test]
fn a_continued_past_equals_a_rebuilt_one_and_the_versions_it_stands_for() {
    clock("2026-01-05", 9);
    let mut b = Board::new();
    let charts = b.each_value();
    let table = Document::Table(b.table.clone());
    let base = b.w.docs.get_mut(&table).unwrap().doc.save();
    let start = at("2026-01-05", 9);
    let names = b.names();
    for seed in 0..2_000 {
        let mut random = Random(seed * 2 + 0x9E37_79B9_7F4A_7C15);
        let load = |last: u8| model::load(&base, &ActorId::from([last; 16])).unwrap();
        let actors = [[1, 2], [2, 1]][seed as usize % 2];
        let pace = [30, 4][seed as usize / 2 % 2];
        let loaded = b.w.docs.get_mut(&table).unwrap();
        *loaded = crate::workspace::Loaded::new(load(actors[0]), 1);
        let mut other = load(actors[1]);
        let mut now = start;
        for _ in 0..12 {
            now += random.next(pace) as i64 * HOUR;
            let stamp = match random.next(8) {
                0 => now + 1_000 * HOUR,
                1 => now - random.next(90) as i64 * HOUR,
                2 => 0,
                3 => now + 20 * HOUR,
                _ => now,
            };
            let loaded = b.w.docs.get_mut(&table).unwrap();
            if random.next(3) == 0 {
                change(&mut random, &mut other, &names, stamp);
            } else {
                change(&mut random, &mut loaded.doc, &names, stamp);
            }
            if random.next(4) == 0 {
                loaded.doc.merge(&mut other).unwrap();
                if random.next(2) == 0 {
                    other.merge(&mut loaded.doc).unwrap();
                }
            }
            loaded.databases.clear();
            loaded.fields = None;
            if random.next(3) == 0 {
                let wrong = [0, 0, 0, 200][random.next(4)];
                fixed::set(now + wrong * HOUR);
                b.read(&charts[0]);
            }
        }
        fixed::set(now);
        b.agrees(&charts, now, seed);
    }
}

#[test]
fn the_same_holds_for_what_a_person_does_with_undo_and_deleted_versions() {
    for seed in 0..60 {
        let mut random = Random(seed * 2 + 0x51_7CC1);
        clock("2026-01-05", 9);
        let mut b = Board::new();
        let charts = b.each_value();
        let mut rows: Vec<_> = (0..5).map(|at| b.ticket(f64::from(at * at))).collect();
        let pace = [20, 4][seed as usize % 2];
        let mut now = at("2026-01-05", 9);
        let mut undoable = 0;
        for _ in 0..25 {
            now += random.next(pace) as i64 * HOUR;
            fixed::set(now);
            let row = rows[random.next(rows.len())].clone();
            let set = |field: &FieldId, value| Mutation::SetCell {
                block: b.table.clone(),
                row: row.clone(),
                field: field.clone(),
                value,
            };
            match random.next(12) {
                0 => {
                    rows.push(b.ticket(random.next(9) as f64));
                    undoable += 1;
                }
                1 | 2 => {
                    let option = [&b.open, &b.done][random.next(2)].clone();
                    let set = set(&b.status, Cell::Select(option));
                    undoable += usize::from(apply(&mut b.w, set).is_ok());
                }
                3 => {
                    let points = Cell::Number(random.next(9) as f64);
                    let set = set(&b.points, points);
                    undoable += usize::from(apply(&mut b.w, set).is_ok());
                }
                4 => {
                    let remove = Mutation::RemoveRow {
                        block: b.table.clone(),
                        row,
                    };
                    undoable += usize::from(apply(&mut b.w, remove).is_ok());
                }
                5 | 6 if undoable > 0 => {
                    if b.w.undo(&owner()).is_ok_and(|undone| undone.is_some()) {
                        undoable -= 1;
                    }
                }
                7 => {
                    if b.w.redo(&owner()).is_ok_and(|redone| redone.is_some()) {
                        undoable += 1;
                    }
                }
                8 => {
                    let points = Cell::Number(random.next(9) as f64);
                    let set = Mutation::SetRows {
                        block: b.table.clone(),
                        sets: vec![(rows.clone(), vec![(b.points.clone(), points)])],
                        placed: None,
                    };
                    undoable += usize::from(apply(&mut b.w, set).is_ok());
                }
                9 => b.pack(random.next(2) == 0),
                _ if random.next(6) == 0 => {
                    b.w.purge(&owner(), &Purge::Table(b.table.clone())).unwrap();
                    undoable = 0;
                }
                _ => {
                    b.read(&charts[0]);
                }
            }
        }
        b.agrees(&charts, now, seed);
    }
}
