use crate::common::*;
use liquid_core::{
    BlockId, Cell, Chart, ChartEdge, ChartSetup, ChartSource, ChartValue, Error, FieldId,
    FieldKind, Filter, GroupUnit, MAX_CHART_STEPS, Match, Mutation, OptionId, PageId, RowId, Used,
};

struct Sprint {
    w: Workspace,
    page: PageId,
    tickets: BlockId,
    status: FieldId,
    done: OptionId,
    points: FieldId,
    sprint: FieldId,
    first: RowId,
    second: RowId,
    sprints: BlockId,
}

fn sprint() -> Sprint {
    let (mut w, _, page) = private_page("Board");
    let (tickets, _) = table(&mut w, &page, "Tickets");
    let (sprints, _) = table(&mut w, &page, "Sprints");
    let status = field(&mut w, &tickets, "Status", FieldKind::Select);
    let open = option(&mut w, &tickets, &status, "Open");
    let done = option(&mut w, &tickets, &status, "Done");
    let points = field(&mut w, &tickets, "Points", FieldKind::Number);
    let sprint = field(&mut w, &tickets, "Sprint", FieldKind::Link);
    set_field_link(&mut w, &tickets, &sprint, &sprints);
    let [first, second] = [(); 2].map(|()| row(&mut w, &sprints));
    for (state, size, at) in [
        (&open, 3.0, &first),
        (&done, 5.0, &first),
        (&open, 8.0, &second),
    ] {
        let ticket = row(&mut w, &tickets);
        set_cell(
            &mut w,
            &tickets,
            &ticket,
            &status,
            Cell::Select(state.clone()),
        );
        set_cell(&mut w, &tickets, &ticket, &points, Cell::Number(size));
        let to = Cell::Links(vec![at.clone()]);
        set_cell(&mut w, &tickets, &ticket, &sprint, to);
    }
    Sprint {
        w,
        page,
        tickets,
        status,
        done,
        points,
        sprint,
        first,
        second,
        sprints,
    }
}

impl Sprint {
    fn draw(&mut self, page: &PageId, setup: ChartSetup) -> Result<BlockId, Error> {
        let chart = chart_block(&mut self.w, page);
        let set = Mutation::SetChart {
            page: page.clone(),
            block: chart.clone(),
            setup,
        };
        apply(&mut self.w, set).map(|_| chart)
    }

    fn read(&mut self, page: &PageId, chart: &BlockId) -> Chart {
        self.w.chart(page, chart).unwrap().unwrap()
    }

    fn points(&self, filters: Vec<Filter>) -> ChartSetup {
        ChartSetup {
            source: Some(ChartSource::Table(self.tickets.clone())),
            value: ChartValue::Sum(self.points.clone()),
            filters,
            ..Default::default()
        }
    }

    fn of_this_row(&self) -> Filter {
        Filter {
            field: self.sprint.clone(),
            matches: Match::ThisRow,
        }
    }

    fn not_done(&self) -> Filter {
        Filter {
            field: self.status.clone(),
            matches: Match::IsNot(Cell::Select(self.done.clone())),
        }
    }
}

fn values(chart: &Chart) -> Vec<(&str, f64)> {
    let points = chart.points.iter();
    points
        .map(|point| (point.label.as_str(), point.value))
        .collect()
}

#[test]
fn a_chart_counts_only_the_rows_its_filters_let_through() {
    let mut s = sprint();
    let board = s.page.clone();
    let chart = s.draw(&board, s.points(vec![s.not_done()])).unwrap();
    assert_eq!(values(&s.read(&board, &chart)), [("Tickets", 11.0)]);
    let by_status = ChartSetup {
        group: Some(s.status.clone()),
        ..s.points(vec![s.not_done()])
    };
    let chart = s.draw(&board, by_status).unwrap();
    assert_eq!(values(&s.read(&board, &chart)), [("Open", 11.0)]);
}

#[test]
fn a_chart_on_a_row_page_reads_the_rows_that_link_to_this_row() {
    let mut s = sprint();
    let filters = vec![s.of_this_row(), s.not_done()];
    for (row, expected) in [(s.first.clone(), 3.0), (s.second.clone(), 8.0)] {
        let page = s.w.row_page(&s.sprints, &row).unwrap();
        let chart = s.draw(&page, s.points(filters.clone())).unwrap();
        assert_eq!(values(&s.read(&page, &chart)), [("Tickets", expected)]);
    }
    let board = s.page.clone();
    let chart = s.draw(&board, s.points(filters)).unwrap();
    assert!(s.read(&board, &chart).points.is_empty());
}

#[test]
fn a_chart_keeps_only_what_its_source_can_answer_and_tells_what_it_reads() {
    let mut s = sprint();
    let board = s.page.clone();
    let no_table = ChartSetup {
        filters: vec![s.not_done()],
        ..Default::default()
    };
    assert_eq!(s.draw(&board, no_table).unwrap_err(), Error::WrongKind);

    let (releases, _) = table(&mut s.w, &board, "Releases");
    let chart = s.draw(&board, s.points(vec![s.not_done()])).unwrap();
    let elsewhere = ChartSetup {
        source: Some(ChartSource::Table(releases.clone())),
        value: ChartValue::Count,
        ..s.points(vec![s.not_done()])
    };
    let set = Mutation::SetChart {
        page: board,
        block: chart,
        setup: elsewhere,
    };
    apply(&mut s.w, set).unwrap();

    let day = field(&mut s.w, &s.tickets, "Day", FieldKind::Date);
    let end = field(&mut s.w, &releases, "End", FieldKind::Date);
    let release = row(&mut s.w, &releases);
    let own = s.w.row_page(&releases, &release).unwrap();
    let until_the_release = ChartSetup {
        group: Some(day),
        unit: GroupUnit::Day,
        to: ChartEdge::Field(end),
        ..s.points(Vec::new())
    };
    let chart = s.draw(&own, until_the_release).unwrap();
    let uses = s.read(&own, &chart).uses;
    assert!(uses.contains(&Used::Table(releases)));
}

struct Visits {
    w: Workspace,
    page: PageId,
    table: BlockId,
    day: FieldId,
}

fn visits(days: &[(&str, f64)]) -> Visits {
    let (mut w, _, page) = private_page("Clinic");
    let (table, _) = table(&mut w, &page, "Visits");
    let day = field(&mut w, &table, "Day", FieldKind::Date);
    let size = field(&mut w, &table, "Size", FieldKind::Number);
    for (date, number) in days {
        let visit = row(&mut w, &table);
        set_cell(&mut w, &table, &visit, &size, Cell::Number(*number));
        if !date.is_empty() {
            set_cell(&mut w, &table, &visit, &day, Cell::Date((*date).into()));
        }
    }
    Visits {
        w,
        page,
        table,
        day,
    }
}

impl Visits {
    fn along(&self, unit: GroupUnit) -> ChartSetup {
        ChartSetup {
            source: Some(ChartSource::Table(self.table.clone())),
            group: Some(self.day.clone()),
            unit,
            ..Default::default()
        }
    }

    fn draw(&mut self, page: &PageId, setup: ChartSetup) -> Result<Chart, Error> {
        let chart = chart_block(&mut self.w, page);
        let set = Mutation::SetChart {
            page: page.clone(),
            block: chart.clone(),
            setup,
        };
        apply(&mut self.w, set)?;
        Ok(self.w.chart(page, &chart)?.unwrap())
    }
}

#[test]
fn a_time_axis_shows_the_latest_steps_when_there_are_too_many() {
    let mut v = visits(&[("1900-01-01", 1.0), ("2026-01-09", 1.0)]);
    let page = v.page.clone();
    let days = v.draw(&page, v.along(GroupUnit::Day)).unwrap();
    let axis = days.axis.unwrap();
    assert!(axis.cut);
    assert_eq!(axis.steps.len(), MAX_CHART_STEPS);
    assert_eq!(axis.steps.last().unwrap(), "2026-01-09");
    let months = v.draw(&page, v.along(GroupUnit::Month)).unwrap();
    assert!(months.axis.unwrap().cut);
}
