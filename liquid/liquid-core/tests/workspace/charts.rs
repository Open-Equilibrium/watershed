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
    let link = Mutation::SetFieldLink {
        block: tickets.clone(),
        field: sprint.clone(),
        table: Some(sprints.clone()),
    };
    apply(&mut w, link).unwrap();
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
fn a_chart_refuses_a_filter_its_table_cannot_answer_and_drops_one_whose_field_is_gone() {
    let mut s = sprint();
    let board = s.page.clone();
    let wrong = Filter {
        field: s.points.clone(),
        matches: Match::ThisRow,
    };
    let refused = s.draw(&board, s.points(vec![wrong]));
    assert_eq!(refused.unwrap_err(), Error::WrongKind);
    let no_table = ChartSetup {
        filters: vec![s.not_done()],
        ..Default::default()
    };
    assert_eq!(s.draw(&board, no_table).unwrap_err(), Error::WrongKind);

    let chart = s
        .draw(&board, s.points(vec![s.not_done(), s.of_this_row()]))
        .unwrap();
    let gone = Mutation::RemoveField {
        block: s.tickets.clone(),
        field: s.sprint.clone(),
    };
    apply(&mut s.w, gone).unwrap();
    let read = s.read(&board, &chart);
    assert_eq!(values(&read), [("Tickets", 11.0)]);
    assert_eq!(read.setup.filters, [s.not_done()]);
}

struct Visits {
    w: Workspace,
    page: PageId,
    table: BlockId,
    day: FieldId,
    size: FieldId,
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
        size,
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
fn a_date_field_makes_a_time_axis_without_holes() {
    let mut v = visits(&[
        ("2026-02-03", 4.0),
        ("2025-12-30", 1.0),
        ("2026-02-28", 2.0),
        ("", 9.0),
    ]);
    let page = v.page.clone();
    let months = v.draw(&page, v.along(GroupUnit::Month)).unwrap();
    assert_eq!(
        values(&months),
        [
            ("2025-12-01", 1.0),
            ("2026-01-01", 0.0),
            ("2026-02-01", 2.0)
        ]
    );
    let axis = months.axis.clone().unwrap();
    assert_eq!(
        (axis.unit, axis.undated, axis.cut),
        (GroupUnit::Month, 1, false)
    );
    assert_eq!(axis.steps, ["2025-12-01", "2026-01-01", "2026-02-01"]);

    let sums = ChartSetup {
        value: ChartValue::Sum(v.size.clone()),
        ..v.along(GroupUnit::Week)
    };
    let weeks = v.draw(&page, sums).unwrap();
    assert_eq!(weeks.points.len(), 9);
    assert_eq!(values(&weeks)[0], ("2025-12-29", 1.0));
    assert_eq!(values(&weeks)[5], ("2026-02-02", 4.0));
    assert_eq!(values(&weeks)[8], ("2026-02-23", 2.0));

    let average = ChartSetup {
        value: ChartValue::Average(v.size.clone()),
        ..v.along(GroupUnit::Month)
    };
    let average = v.draw(&page, average).unwrap();
    assert_eq!(values(&average), [("2025-12-01", 1.0), ("2026-02-01", 3.0)]);
    assert_eq!(average.axis.unwrap().steps.len(), 3);
}

#[test]
fn a_time_axis_runs_between_two_days_or_two_dates_of_this_row() {
    let mut v = visits(&[
        ("2026-01-03", 1.0),
        ("2026-01-05", 1.0),
        ("2026-01-09", 1.0),
    ]);
    let page = v.page.clone();
    let fixed = ChartSetup {
        from: ChartEdge::Day("2026-01-04".into()),
        to: ChartEdge::Day("2026-01-06".into()),
        ..v.along(GroupUnit::Day)
    };
    let expected = [
        ("2026-01-04", 0.0),
        ("2026-01-05", 1.0),
        ("2026-01-06", 0.0),
    ];
    let drawn = v.draw(&page, fixed.clone()).unwrap();
    assert_eq!(values(&drawn), expected);

    let (sprints, _) = table(&mut v.w, &page, "Sprints");
    let [start, end] =
        ["Start", "End"].map(|name| field(&mut v.w, &sprints, name, FieldKind::Date));
    let sprint = row(&mut v.w, &sprints);
    for (field, date) in [(&start, "2026-01-04"), (&end, "2026-01-06")] {
        set_cell(&mut v.w, &sprints, &sprint, field, Cell::Date(date.into()));
    }
    let own = v.w.row_page(&sprints, &sprint).unwrap();
    let of_row = ChartSetup {
        from: ChartEdge::Field(start.clone()),
        to: ChartEdge::Field(end),
        ..v.along(GroupUnit::Day)
    };
    let drawn = v.draw(&own, of_row.clone()).unwrap();
    assert_eq!(values(&drawn), expected);
    assert!(drawn.uses.contains(&Used::Table(sprints.clone())));

    assert_eq!(v.draw(&page, of_row).unwrap_err(), Error::WrongKind);
    for from in [
        ChartEdge::Day("2026-02-30".into()),
        ChartEdge::Field(v.size.clone()),
    ] {
        let wrong = ChartSetup {
            from,
            ..v.along(GroupUnit::Day)
        };
        assert_eq!(v.draw(&own, wrong).unwrap_err(), Error::WrongKind);
    }
    let backwards = ChartSetup {
        to: ChartEdge::Day("2026-01-01".into()),
        ..fixed
    };
    assert!(v.draw(&page, backwards).unwrap().points.is_empty());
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

#[test]
fn a_filter_that_does_not_fit_the_new_source_leaves_the_setup() {
    let mut s = sprint();
    let page = s.page.clone();
    let setup = s.points(vec![s.not_done()]);
    let chart = s.draw(&page, setup.clone()).unwrap();
    let set = |s: &mut Sprint, setup: ChartSetup| {
        let set = Mutation::SetChart {
            page: page.clone(),
            block: chart.clone(),
            setup,
        };
        apply(&mut s.w, set).map(|_| ())
    };
    let elsewhere = ChartSetup {
        source: Some(ChartSource::Table(s.sprints.clone())),
        value: ChartValue::Count,
        ..setup.clone()
    };
    set(&mut s, elsewhere.clone()).unwrap();
    let count = values(&s.read(&page, &chart))
        .iter()
        .map(|(_, value)| *value)
        .collect::<Vec<_>>();
    assert_eq!(count, [2.0]);
    let back = ChartSetup {
        filters: s.read(&page, &chart).setup.filters,
        ..setup.clone()
    };
    assert!(back.filters.is_empty());
    set(&mut s, back).unwrap();
    assert_eq!(s.read(&page, &chart).setup.filters, []);

    set(&mut s, setup.clone()).unwrap();
    let nothing = ChartSetup {
        source: None,
        value: ChartValue::Count,
        ..setup
    };
    set(&mut s, nothing).unwrap();
    assert!(s.read(&page, &chart).setup.filters.is_empty());
    let wrong = ChartSetup {
        filters: vec![s.not_done(), s.of_this_row()],
        ..elsewhere
    };
    assert_eq!(set(&mut s, wrong), Err(Error::NotFound));
}
