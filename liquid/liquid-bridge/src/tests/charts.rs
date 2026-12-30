use std::cell::Cell;
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use liquid_core::{Actor, BlockId, PageId, Purge};

use super::database::first_field;
use super::space::{Space, all_of, cell, mutation, query, written};
use crate::api::chart::{
    BridgeChart, BridgeChartEdge, BridgeChartKind, BridgeChartSetup, BridgeChartValue,
    BridgeRowTurn,
};
use crate::api::database::{
    BridgeCell, BridgeCellKind, BridgeFieldKind, BridgeFilter, BridgeGroupUnit, BridgeLinkedRow,
    BridgeMatch,
};
use crate::api::workspace::{BridgeAnswer, BridgeResource, BridgeResourceKind};

struct Board {
    space: Space,
    table: String,
    points: String,
    day: String,
    chart: String,
}

fn number(number: f64) -> BridgeCell {
    BridgeCell {
        number,
        ..cell(BridgeCellKind::Number)
    }
}

impl Board {
    fn new(name: &str) -> Self {
        let space = Space::new(name);
        space.rest_nothing();
        let table = space.table("Tickets");
        let points = space.field(&table, "Points", BridgeFieldKind::Number);
        let day = space.field(&table, "Day", BridgeFieldKind::Date);
        for (size, date) in [(3.0, "2026-01-05"), (5.0, "2026-01-20"), (8.0, "")] {
            let ticket = space.row(&table);
            space.fill(&table, &ticket, &points, number(size));
            if !date.is_empty() {
                space.fill(&table, &ticket, &day, written(BridgeCellKind::Date, date));
            }
        }
        let chart = space.make(mutation!(AddChartBlock, page = &space.page));
        let chart = chart.block.unwrap();
        Self {
            space,
            table,
            points,
            day,
            chart,
        }
    }

    fn sum(&self) -> BridgeChartSetup {
        BridgeChartSetup {
            kind: BridgeChartKind::Line,
            table: Some(self.table.clone()),
            page: None,
            block: None,
            source: None,
            group: None,
            value: BridgeChartValue::Sum,
            field: Some(self.points.clone()),
            filters: vec![BridgeFilter {
                field: self.points.clone(),
                matches: BridgeMatch::Above,
                value: Some(number(4.0)),
                until: None,
                moving: None,
            }],
            unit: Some(BridgeGroupUnit::Month),
            from: None,
            to: None,
            over_time: false,
            even: false,
        }
    }

    fn over_time(&self) -> BridgeChartSetup {
        let day = |day: &str| BridgeChartEdge {
            day: Some(day.into()),
            field: None,
        };
        BridgeChartSetup {
            unit: Some(BridgeGroupUnit::Month),
            from: Some(day("2026-01-01")),
            to: None,
            over_time: true,
            even: true,
            ..self.sum()
        }
    }

    fn days(&self) -> BridgeChartSetup {
        BridgeChartSetup {
            unit: Some(BridgeGroupUnit::Day),
            from: None,
            ..self.over_time()
        }
    }

    fn draw(&self, setup: &BridgeChartSetup) -> BridgeChart {
        let (page, block) = (&self.space.page, &self.chart);
        let chart = setup.clone();
        self.space.make(mutation!(
            SetChart,
            page = page,
            block = block,
            chart = chart
        ));
        let drawn = self.read();
        assert_eq!(drawn.setup, *setup);
        drawn
    }

    fn answer(&self) -> BridgeAnswer {
        let shown = query!(Chart, page = &self.space.page, block = &self.chart);
        self.space.find(shown)
    }

    fn read(&self) -> BridgeChart {
        self.answer().chart.unwrap()
    }

    fn holds_table(&self) -> bool {
        let table = BlockId::parse(&self.table).unwrap();
        self.space.is_table_loaded(&table)
    }

    fn follows_table(&self) -> BridgeResource {
        BridgeResource {
            block: Some(self.table.clone()),
            ..all_of(BridgeResourceKind::Table)
        }
    }
}

fn after_a_second() -> i64 {
    let now = || SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let next = now().as_secs() + 1;
    let deadline = Instant::now() + Duration::from_secs(10);
    while now().as_secs() < next {
        assert!(Instant::now() < deadline);
        sleep(Duration::from_millis(20));
    }
    next as i64
}

fn split_days_at(space: &Space, moment: i64) {
    let past = moment.rem_euclid(24 * 3_600);
    let (hours, minutes, seconds) = (past / 3_600, past / 60 % 60, past % 60);
    let zone = format!("HERE+{hours:02}:{minutes:02}:{seconds:02}");
    space.state().unwrap().workspace.stand_in(&zone);
}

fn values(chart: &BridgeChart) -> Vec<f64> {
    chart.points.iter().map(|point| point.value).collect()
}

#[test]
fn a_chart_takes_filters_a_date_axis_and_values_over_time() {
    let board = Board::new("charts");
    assert_eq!(values(&board.draw(&board.sum())), [13.0]);

    let weeks = board.draw(&BridgeChartSetup {
        group: Some(board.day.clone()),
        unit: Some(BridgeGroupUnit::Week),
        filters: Vec::new(),
        ..board.sum()
    });
    assert_eq!(values(&weeks), [3.0, 0.0, 5.0]);
    let axis = weeks.axis.unwrap();
    assert_eq!(axis.steps, ["2026-01-05", "2026-01-12", "2026-01-19"]);
    assert_eq!((axis.undated, axis.even), (1, None));

    let over_time = board.draw(&board.over_time());
    let axis = over_time.axis.unwrap();
    assert_eq!((&axis.steps[0][..], axis.even), ("2026-01-01", Some(13.0)));
    let last = over_time.points.last().unwrap();
    assert_eq!((Some(&last.label), last.value), (axis.steps.last(), 13.0));
    assert!(board.answer().follows.contains(&board.follows_table()));
    let drawn_from = board.answer().drawn_from.into_iter();
    let mut states = drawn_from.filter(|from| from.resource == board.follows_table());
    assert!(states.next().unwrap().seq > 0);
    assert!(!board.holds_table(), "nobody follows the Page");

    let heard = board.space.hear(3, all_of(BridgeResourceKind::Today));
    board.space.day_began().unwrap();
    assert_eq!(heard.lock().unwrap().len(), 2);

    board.draw(&BridgeChartSetup {
        group: Some(board.day.clone()),
        unit: Some(BridgeGroupUnit::Week),
        filters: Vec::new(),
        ..board.sum()
    });
    board.space.state().unwrap().workspace.begin_weeks(6);
    let page = &board.space.page;
    let version = board.space.versions(page).remove(0).after;
    let then = board.space.preview(page.clone(), version).unwrap();
    let asked = query!(Chart, page = page, block = &board.chart);
    let axis = then.find(asked).chart.unwrap().axis.unwrap();
    assert_eq!(axis.steps, ["2026-01-04", "2026-01-11", "2026-01-18"]);

    let views = BridgeResource {
        page: Some(page.clone()),
        ..all_of(BridgeResourceKind::Views)
    };
    board.space.hear(1, views);
    board.draw(&board.over_time());
    assert!(board.holds_table());
    let mut views = board.space.views().into_iter();
    let chart = views.find(|view| view.block == board.chart).unwrap();
    board
        .space
        .make(mutation!(RemoveView, page = page, view = &chart.id));
    assert!(!board.holds_table(), "the Chart was removed");
}

#[test]
fn a_chart_whose_past_was_deleted_while_it_was_drawn_is_read_again() {
    let board = Board::new("chart-again");
    board.draw(&board.over_time());
    let page = PageId::parse(&board.space.page).unwrap();
    let block = BlockId::parse(&board.chart).unwrap();
    let table = BlockId::parse(&board.table).unwrap();
    let reads = Cell::new(0);
    let drawn = board.space.drawn(|inner| {
        let workspace = &mut inner.workspace;
        let read = workspace.read_chart(&page, &block).unwrap();
        if reads.replace(reads.get() + 1) == 0 {
            let owner = Actor::Person(workspace.owner().clone());
            let purge = Purge::Table(table.clone());
            workspace.purge(&owner, &purge).unwrap();
        }
        Ok::<_, String>(read.map(|read| ((), read)))
    });
    assert!(drawn.is_ok());
    assert_eq!(reads.get(), 2);
}

#[test]
fn a_chart_tip_tells_the_state_of_a_table_it_names() {
    let board = Board::new("chart-named");
    let space = &board.space;
    let projects = space.table("Projects");
    let [alpha, beta] = [(); 2].map(|()| space.row(&projects));
    let link = space.field(&board.table, "Project", BridgeFieldKind::Link);
    space.make(mutation!(
        SetFieldLink,
        block = &board.table,
        field = &link,
        link = &projects
    ));
    let linked = |row: &str| BridgeCell {
        links: vec![BridgeLinkedRow {
            id: row.into(),
            name: String::new(),
            shown_id: None,
            page: false,
            table: None,
            moved: None,
        }],
        ..cell(BridgeCellKind::Links)
    };
    let ticket = space.row(&board.table);
    space.fill(&board.table, &ticket, &link, linked(&alpha));
    let next = after_a_second();
    space.fill(&board.table, &ticket, &link, linked(&beta));
    split_days_at(space, next);
    let setup = BridgeChartSetup {
        value: BridgeChartValue::Count,
        field: None,
        filters: vec![BridgeFilter {
            field: link.clone(),
            matches: BridgeMatch::Is,
            value: Some(linked(&alpha)),
            until: None,
            moving: None,
        }],
        ..board.days()
    };
    let last = board.draw(&setup).axis.unwrap().steps.pop().unwrap();
    let (page, block) = (&space.page, &board.chart);
    let tip = space.find(query!(ChartMoves, page = page, block = block, step = &last));
    let named = BridgeResource {
        block: Some(projects.clone()),
        ..board.follows_table()
    };
    assert!(tip.drawn_from.iter().any(|from| from.resource == named));
}

#[test]
fn the_rows_that_moved_a_value_are_named_with_what_changed() {
    let board = Board::new("chart-moves");
    let title = first_field(&board.space, &board.table);
    let ticket = board.space.row(&board.table);
    let points = |points| {
        let (table, field) = (&board.table, &board.points);
        board.space.fill(table, &ticket, field, number(points));
    };
    let name = written(BridgeCellKind::Text, "Import");
    board.space.fill(&board.table, &ticket, &title, name);
    points(6.0);
    let next = after_a_second();
    points(9.0);
    split_days_at(&board.space, next);
    let steps = board.draw(&board.days()).axis.unwrap().steps;
    assert!(steps.len() > 1);
    let mut moved: Vec<_> = steps
        .iter()
        .map(|step| {
            let (page, block) = (&board.space.page, &board.chart);
            let asked = query!(ChartMoves, page = page, block = block, step = step);
            board.space.find(asked).moves.unwrap().rows
        })
        .collect();
    let last = moved.pop().unwrap();
    assert!(moved.iter().all(Vec::is_empty), "{moved:?}");
    let [moved] = &last[..] else {
        panic!("{last:?}")
    };
    assert_eq!((&moved.row.id, &moved.row.name[..]), (&ticket, "Import"));
    assert_eq!(
        (moved.turn, moved.before, moved.after),
        (BridgeRowTurn::Changed, Some(6.0), Some(9.0))
    );
    let [cell] = &moved.changes[..] else {
        panic!("{moved:?}")
    };
    assert_eq!(cell.field, board.points);
    assert_eq!((cell.before.number, cell.after.number), (6.0, 9.0));

    let last_day = |zone: &str| {
        board.space.state().unwrap().workspace.stand_in(zone);
        board.read().points.pop().unwrap().label
    };
    let (west, east) = (last_day("WEST+12"), last_day("EAST-12"));
    assert!(west < east, "{west} {east}");
}
