use std::cell::Cell;
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use liquid_core::{Actor, BlockId, OverTime, PageId, Purge};

use super::database::first_field;
use super::space::{Space, all_of, cell, mutation, query, written};
use crate::api::chart::{
    BridgeChart, BridgeChartEdge, BridgeChartKind, BridgeChartSetup, BridgeChartValue,
    BridgeRowTurn, BridgeZoneOffset,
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

    fn follows_table(&self) -> BridgeResource {
        BridgeResource {
            block: Some(self.table.clone()),
            ..all_of(BridgeResourceKind::Table)
        }
    }

    fn holds_table(&self) -> bool {
        let table = BlockId::parse(&self.table).unwrap();
        self.space
            .ask(|core| Ok(core.is_table_loaded(&table)))
            .unwrap()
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
    let hour = 3_600;
    let evening = (36 * hour - moment).rem_euclid(24 * hour) - 18 * hour;
    let offset = |from, seconds| BridgeZoneOffset { from, seconds };
    let zone = vec![offset(0, evening), offset(moment, evening + 6 * hour)];
    space.set_zone(zone).unwrap();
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
}

#[test]
fn a_day_is_the_readers_and_not_the_one_of_utc() {
    let board = Board::new("chart-zone");
    let days = BridgeChartSetup {
        unit: Some(BridgeGroupUnit::Day),
        from: None,
        to: None,
        ..board.over_time()
    };
    board.draw(&days);
    let half = 12 * 3_600;
    let last = |seconds: i64| {
        let offset = BridgeZoneOffset { from: 0, seconds };
        board.space.set_zone(vec![offset]).unwrap();
        board.read().points.pop().unwrap().label
    };
    let (west, east) = (last(-half), last(half));
    assert!(west < east, "{west} {east}");
}

#[test]
fn a_chart_is_drawn_again_when_its_past_was_deleted_meanwhile() {
    let board = Board::new("chart-again");
    board.draw(&board.over_time());
    let page = PageId::parse(&board.space.page).unwrap();
    let block = BlockId::parse(&board.chart).unwrap();
    let table = BlockId::parse(&board.table).unwrap();
    let drawn = |purges: usize| {
        let reads = Cell::new(0);
        let chart = board.space.drawn(|inner| {
            let workspace = &mut inner.workspace;
            let read = workspace.read_chart(&page, &block).unwrap();
            if reads.replace(reads.get() + 1) < purges {
                let owner = Actor::Person(workspace.owner().clone());
                let purge = Purge::Table(table.clone());
                workspace.purge(&owner, &purge).unwrap();
            }
            Ok::<_, String>(read.map(|read| ((), read)))
        });
        (chart, reads.get())
    };
    let (chart, reads) = drawn(1);
    let ((), chart) = chart.unwrap().unwrap();
    assert_eq!((chart.points.last().unwrap().value, reads), (13.0, 2));
    let (never, _) = drawn(usize::MAX);
    assert!(never.unwrap_err().contains("Try again"));
}

#[test]
fn a_picture_says_which_state_of_its_tables_it_shows() {
    let board = Board::new("chart-state");
    board.draw(&board.over_time());
    let read = |board: &Board| {
        let answer = board.answer();
        let mut from = answer.drawn_from.into_iter();
        let from = from.find(|from| from.resource == board.follows_table());
        let last = answer.chart.unwrap().points.pop().unwrap();
        (last.value, from.unwrap())
    };
    let (value, first) = read(&board);
    assert_eq!(value, 13.0);
    let ticket = board.space.row(&board.table);
    let points = (&board.points, number(6.0));
    board.space.fill(&board.table, &ticket, points.0, points.1);
    let heard = board.space.hear(1, board.follows_table());
    let now = heard.lock().unwrap()[0].clone();
    assert!(now.seq > first.seq);
    assert_eq!(read(&board), (19.0, now));
}

#[test]
fn a_table_stays_with_the_page_of_its_chart_and_leaves_memory_with_it() {
    let board = Board::new("chart-held");
    board.draw(&board.over_time());
    assert!(!board.holds_table(), "nobody follows the Page");
    let views = BridgeResource {
        page: Some(board.space.page.clone()),
        ..all_of(BridgeResourceKind::Views)
    };
    board.space.hear(1, views.clone());
    board.read();
    assert!(board.holds_table());
    board.space.close(1);
    assert!(!board.holds_table());

    let page = PageId::parse(&board.space.page).unwrap();
    let block = BlockId::parse(&board.chart).unwrap();
    for refused in [false, true] {
        board.space.hear(2, views.clone());
        board.read();
        let read = board.space.settled(
            |inner| {
                let read = inner.workspace.read_chart(&page, &block).unwrap();
                Ok::<_, String>(read.map(|read| ((), read)))
            },
            |plan| {
                board.space.close(2);
                OverTime::draw(plan)
            },
            |_, (), _| match refused {
                true => Err("refused".to_owned()),
                false => Ok(()),
            },
        );
        assert_eq!(read.is_err(), refused);
        assert!(!board.holds_table(), "the Page closed while it was drawn");
    }
}

#[test]
fn a_removed_chart_lets_go_of_its_tables_while_its_page_stays_open() {
    let board = Board::new("chart-removed");
    let views = BridgeResource {
        page: Some(board.space.page.clone()),
        ..all_of(BridgeResourceKind::Views)
    };
    board.space.hear(1, views);
    let mut views = board.space.views().into_iter();
    let chart = views.find(|view| view.block == board.chart).unwrap();
    let page = &board.space.page;
    board.draw(&board.over_time());
    assert!(board.holds_table());
    let setup = BridgeChartSetup {
        table: None,
        filters: Vec::new(),
        value: BridgeChartValue::Count,
        field: None,
        ..board.sum()
    };
    let block = &board.chart;
    board.space.make(mutation!(
        SetChart,
        page = page,
        block = block,
        chart = setup
    ));
    assert!(!board.holds_table(), "it reads another source");
    board.draw(&board.over_time());
    board
        .space
        .make(mutation!(RemoveView, page = page, view = &chart.id));
    assert!(!board.holds_table(), "it was removed");
}

#[test]
fn a_tip_says_which_state_it_tells_and_which_tables_it_names() {
    let board = Board::new("chart-named");
    let space = &board.space;
    let projects = space.table("Projects");
    let title = first_field(space, &projects);
    let [alpha, beta] = ["Alpha", "Beta"].map(|name| {
        let project = space.row(&projects);
        let name = written(BridgeCellKind::Text, name);
        space.fill(&projects, &project, &title, name);
        project
    });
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
    let picture = board.answer();
    let tip = || {
        let (page, block) = (&space.page, &board.chart);
        let asked = query!(ChartMoves, page = page, block = block, step = &last);
        space.find(asked)
    };
    let tells = |tip: &BridgeAnswer| {
        let same = |from| tip.drawn_from.contains(from);
        picture.drawn_from.iter().all(same)
    };
    let projects_table = BridgeResource {
        block: Some(projects.clone()),
        ..board.follows_table()
    };
    let first = tip();
    let moves = first.moves.as_ref().unwrap();
    assert_eq!(moves.rows[0].changes[0].after.links[0].name, "Beta");
    assert_eq!(moves.drawn_at, picture.chart.as_ref().unwrap().drawn_at);
    assert!(tells(&first));
    assert_eq!(first.follows, std::slice::from_ref(&projects_table));
    let heard = space.hear(1, projects_table);
    let standing = heard.lock().unwrap()[0].clone();
    assert!(first.drawn_from.contains(&standing));

    let name = written(BridgeCellKind::Text, "Gamma");
    space.fill(&projects, &beta, &title, name);
    let renamed = tip();
    assert!(tells(&renamed));
    let moves = renamed.moves.as_ref().unwrap();
    assert_eq!(moves.rows[0].changes[0].after.links[0].name, "Gamma");
    let newest = heard.lock().unwrap().last().unwrap().clone();
    assert_ne!(newest, standing);
    assert!(renamed.drawn_from.contains(&newest));
    assert_eq!(renamed.follows, first.follows);
    space.row(&board.table);
    assert!(!tells(&tip()));
    let kept = picture.drawn_from.clone();
    space.make(mutation!(
        SetChart,
        page = &space.page,
        block = &board.chart,
        chart = board.days()
    ));
    let block = kept.iter().find(|from| from.resource.page.is_some());
    assert!(!tip().drawn_from.contains(block.unwrap()));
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
}
