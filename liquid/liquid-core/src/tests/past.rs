use automerge::transaction::{CommitOptions, Transactable};

use super::changes::{
    cell_change, create_table, filter, kind_change, link_change, moved_rows, new_field, new_row,
    remove_row,
};
use super::{apply, created, new_page, started};
use crate::chart_axis::day_of;
use crate::clock::fixed;
use crate::database::{CELLS, ROWS};
use crate::model::{self};
use crate::{
    Actor, BlockId, Cell, Chart, ChartEdge, ChartKind, ChartMoves, ChartRead, ChartSetup,
    ChartSource, ChartValue, Created, Document, Error, FieldId, FieldKind, Match, MemoryStore,
    Mutation, OptionId, OverTime, PageId, Permission, PersonId, Place, Purge, RowId, Workspace,
    database,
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

impl Board {
    fn set_kind(&mut self, field: &FieldId, kind: FieldKind) {
        apply(&mut self.w, kind_change(&self.table, field, kind)).unwrap();
    }

    fn new() -> Self {
        let (mut w, area, page) = started::<MemoryStore>();
        let table = id_of!(Table, created(&mut w, create_table(&area, "Tickets")));
        let mut field = |name: &str, kind| {
            let field = new_field(&table, name, kind);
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
        apply(&mut self.w, cell_change(&self.table, row, field, value)).unwrap();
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
            filters: vec![filter(
                &self.status,
                Match::IsNot(Cell::Select(self.done.clone())),
            )],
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
        apply(&mut self.w, link_change(&self.table, &link, table)).unwrap();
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
        let table = id_of!(Table, created(&mut self.w, create_table(&area, name)));
        let own = std::mem::replace(&mut self.table, table);
        let title = self.titled();
        let rows = titles.map(|name| {
            let add = new_row(&self.table, vec![(title.clone(), Cell::Text(name.into()))]);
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
    apply(&mut b.w, remove_row(&b.table, &third)).unwrap();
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
    assert_eq!(b.told(&chart, "2026-01-10"), [" Restored: 0 → 8"]);
    let even = ChartSetup {
        even: true,
        from: ChartEdge::Day("2026-01-04".into()),
        ..b.left()
    };
    let even = b.chart(even).unwrap();
    assert_eq!(b.read(&even).even_line()[0].label, "2026-01-05");
    let before = b.plan(&chart);
    let purge = Purge::Table(b.table.clone());
    b.w.purge(&owner(), &purge).unwrap();
    assert!(before.draw().points.is_empty());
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
        filters: vec![filter(&link, Match::Is(Cell::Links(vec![alpha])))],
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
    setup
        .filters
        .push(filter(&link, Match::Is(Cell::Links(vec![alpha.clone()]))));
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
            formula: format!("SUM({{{}.{chart}}})", b.page),
            ..Default::default()
        },
    };
    apply(&mut b.w, line).unwrap();
    let read = b.w.calculation(&b.page, &block).unwrap().unwrap();
    assert!(matches!(read.lines[0].value, crate::Value::Error(_)));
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
    let read = b.read(&chart).drawn_at;
    assert_eq!(b.moves(&chart, "2026-01-05").drawn_at, read);
    b.w.stand_in("WINTER0SUMMER-1,J1/0,J6/1");
    let moves = b.moves(&chart, "2026-01-05").drawn_at;
    assert_ne!(moves, read);
    assert_eq!(b.read(&chart).drawn_at, moves);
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
fn a_day_ends_at_midnight_also_when_the_clocks_change() {
    clock("2026-03-27", 9);
    let mut b = Board::new();
    let chart = b.chart(b.left()).unwrap();
    fixed::set(at("2026-03-27", 22) + 59 * 60);
    b.ticket(1.0);
    clock("2026-03-30", 9);
    b.w.stand_in("Europe/Vienna");
    assert_eq!(shown(&b.read(&chart))[0], ("2026-03-27", 1.0));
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
fn a_value_of_an_earlier_option_kind_is_read_as_the_kind_of_today() {
    clock("2026-01-05", 9);
    let mut b = Board::new();
    b.ticket(7.0);
    clock("2026-01-06", 9);
    b.set_kind(&b.status.clone(), FieldKind::Text);
    let setup = ChartSetup {
        filters: vec![filter(&b.status, Match::Is(Cell::Text("Open".into())))],
        ..b.left()
    };
    let chart = b.chart(setup).unwrap();
    let expected = [("2026-01-05", 7.0), ("2026-01-06", 7.0)];
    assert_eq!(shown(&b.read(&chart)), expected);
}

#[test]
fn a_link_counts_only_while_its_row_lives_and_its_table_is_there() {
    clock("2026-01-05", 9);
    let mut b = Board::new();
    let area = new_page(&mut b.w).0;
    let [epics, plans, archive] = ["Epics", "Plans", "Archive"]
        .map(|name| id_of!(Table, created(&mut b.w, create_table(&area, name))));
    let link = b.link_to(&epics);
    let [moved, gone] = [2.0, 1.0].map(|points| {
        let epic = id_of!(Row, created(&mut b.w, new_row(&epics, Vec::new())));
        let ticket = b.ticket(points);
        b.set(&ticket, &link, Cell::Links(vec![epic.clone()]));
        epic
    });
    let setup = ChartSetup {
        filters: vec![filter(&link, Match::NotEmpty)],
        ..b.left()
    };
    let chart = b.chart(setup).unwrap();
    let own = b.w.row_page(&epics, &moved).unwrap();
    clock("2026-01-06", 9);
    let remove = remove_row(&epics, &gone);
    apply(&mut b.w, remove).unwrap();
    for (day, to) in [("2026-01-06", plans), ("2026-01-07", archive)] {
        clock(day, 9);
        let (from, row) = b.w.row_of(&own).unwrap().unwrap();
        let moving = moved_rows(&from, vec![row], &to);
        apply(&mut b.w, moving).unwrap();
    }
    clock("2026-01-08", 9);
    let (block, row) = b.w.row_of(&own).unwrap().unwrap();
    apply(&mut b.w, Mutation::RemoveRow { block, row }).unwrap();
    let expected = [
        ("2026-01-05", 3.0),
        ("2026-01-06", 2.0),
        ("2026-01-07", 2.0),
        ("2026-01-08", 0.0),
    ];
    assert_eq!(shown(&b.read(&chart)), expected);
    apply(&mut b.w, Mutation::DeleteTable { block: epics }).unwrap();
    assert_eq!(shown(&b.read(&chart))[0], ("2026-01-05", 0.0));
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
        let table = create_table(&area, "Counted");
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
fn a_value_two_devices_replace_ends_with_the_first_of_them() {
    clock("2026-01-05", 9);
    let mut b = Board::new();
    let row = b.ticket(3.0);
    let chart = b.chart(b.left()).unwrap();
    clock("2026-01-08", 9);
    let table = Document::Table(b.table.clone());
    let doc = &mut b.w.docs.get_mut(&table).unwrap().doc;
    let mut cells = automerge::ROOT;
    for key in ["blocks", b.table.as_str(), "rows", row.as_str(), "cells"] {
        cells = model::child(doc, &cells, key).unwrap();
    }
    let mut other = doc.fork();
    doc.delete(&cells, b.points.as_str()).unwrap();
    doc.commit_with(CommitOptions::default().with_time(at("2026-01-06", 9)));
    b.read(&chart);
    other.put(&cells, b.points.as_str(), 8.0).unwrap();
    other.commit_with(CommitOptions::default().with_time(at("2026-01-07", 9)));
    let doc = &mut b.w.docs.get_mut(&table).unwrap().doc;
    doc.merge(&mut other).unwrap();
    let expected = [
        ("2026-01-05", 3.0),
        ("2026-01-06", 0.0),
        ("2026-01-07", 8.0),
        ("2026-01-08", 8.0),
    ];
    assert_eq!(shown(&b.read(&chart)), expected);
}
