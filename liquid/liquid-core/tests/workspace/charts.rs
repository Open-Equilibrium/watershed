use crate::common::*;
use liquid_core::{
    BlockId, Cell, Chart, ChartEdge, ChartSetup, ChartSource, ChartValue, Error, FieldId,
    FieldKind, Filter, GroupUnit, Match, OptionId, PageId, RowId, Used,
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
        let ticket = filled_row(&mut w, &tickets, &status, Cell::Select(state.clone()));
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
        let set = chart_change(page, &chart, setup);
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
        filter(&self.sprint, Match::ThisRow)
    }

    fn not_done(&self) -> Filter {
        filter(&self.status, Match::IsNot(Cell::Select(self.done.clone())))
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
    let average = ChartSetup {
        value: ChartValue::Average(s.points.clone()),
        ..s.points(vec![s.not_done()])
    };
    let chart = s.draw(&board, average).unwrap();
    assert_eq!(values(&s.read(&board, &chart)), [("Tickets", 5.5)]);
    let by_status = ChartSetup {
        group: Some(s.status.clone()),
        ..s.points(vec![s.not_done()])
    };
    let chart = s.draw(&board, by_status).unwrap();
    assert_eq!(values(&s.read(&board, &chart)), [("Open", 11.0)]);
}

#[test]
fn a_daily_chart_includes_both_ends_of_its_date_range() {
    let mut s = sprint();
    let board = s.page.clone();
    let day = field(&mut s.w, &s.tickets, "Day", FieldKind::Date);
    for (date, points) in [
        ("2026-03-01", 1.0),
        ("2026-03-02", 3.0),
        ("2026-03-02", 6.0),
        ("2026-03-03", 5.0),
        ("2026-03-04", 8.0),
    ] {
        let ticket = filled_row(&mut s.w, &s.tickets, &day, Cell::Date(date.into()));
        set_cell(
            &mut s.w,
            &s.tickets,
            &ticket,
            &s.points,
            Cell::Number(points),
        );
    }
    let daily = ChartSetup {
        group: Some(day),
        unit: GroupUnit::Day,
        from: ChartEdge::Day("2026-03-02".into()),
        to: ChartEdge::Day("2026-03-03".into()),
        ..s.points(Vec::new())
    };
    let average = ChartSetup {
        value: ChartValue::Average(s.points.clone()),
        ..daily.clone()
    };
    for (setup, second) in [(daily, 9.0), (average, 4.5)] {
        let chart = s.draw(&board, setup).unwrap();
        assert_eq!(
            values(&s.read(&board, &chart)),
            [("2026-03-02", second), ("2026-03-03", 5.0)]
        );
    }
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
    let set = chart_change(&board, &chart, elsewhere);
    apply(&mut s.w, set).unwrap();

    let day = field(&mut s.w, &s.tickets, "Day", FieldKind::Date);
    let end = field(&mut s.w, &releases, "End", FieldKind::Date);
    let release = row(&mut s.w, &releases);
    let own = s.w.row_page(&releases, &release).unwrap();
    let until_the_release = ChartSetup {
        group: Some(day),
        unit: GroupUnit::Day,
        to: ChartEdge::Field(end.clone()),
        ..s.points(Vec::new())
    };
    let chart = s.draw(&own, until_the_release).unwrap();
    let uses = s.read(&own, &chart).uses;
    assert!(uses.contains(&Used::Table(releases.clone())));
    apply(&mut s.w, remove_field(&releases, &end)).unwrap();
    assert!(s.read(&own, &chart).problem.is_some());
}

#[test]
fn a_chart_needs_its_group_and_value_fields() {
    let mut s = sprint();
    let page = s.page.clone();
    let day = field(&mut s.w, &s.tickets, "Due", FieldKind::Date);
    let date = Cell::Date("2026-03-01T23:55[America/New_York]".into());
    let row = filled_row(&mut s.w, &s.tickets, &day, date);
    set_cell(&mut s.w, &s.tickets, &row, &s.points, Cell::Number(7.0));
    let setup = ChartSetup {
        group: Some(day.clone()),
        unit: GroupUnit::Day,
        from: ChartEdge::Day("2026-03-01".into()),
        to: ChartEdge::Day("2026-03-01".into()),
        ..s.points(vec![])
    };
    let chart = s.draw(&page, setup).unwrap();
    let expected = [("2026-03-01", 7.0)];
    assert_eq!(values(&s.read(&page, &chart)), expected);
    for field in [day, s.points.clone()] {
        apply(&mut s.w, remove_field(&s.tickets, &field)).unwrap();
        let gone = s.read(&page, &chart);
        assert!(gone.problem.is_some() && gone.points.is_empty());
        s.w.undo(&owner()).unwrap().unwrap();
        assert_eq!(values(&s.read(&page, &chart)), expected);
    }
}

#[test]
fn changing_chart_style_keeps_a_filter_until_its_field_returns() {
    let mut s = sprint();
    let page = s.page.clone();
    let filters = vec![s.not_done()];
    let chart = s.draw(&page, s.points(filters.clone())).unwrap();
    let past = s
        .draw(
            &page,
            ChartSetup {
                over_time: true,
                ..s.points(filters.clone())
            },
        )
        .unwrap();
    let removed = apply(&mut s.w, remove_field(&s.tickets, &s.status)).unwrap();
    assert_eq!(values(&s.read(&page, &chart)), [("Tickets", 16.0)]);
    for block in [&chart, &past] {
        let mut setup = s.read(&page, block).setup;
        setup.kind = liquid_core::ChartKind::Line;
        apply(&mut s.w, chart_change(&page, block, setup)).unwrap();
        assert_eq!(s.read(&page, block).setup.filters, filters);
    }
    s.w.revert(&owner(), &[removed.action]).unwrap();
    assert_eq!(values(&s.read(&page, &chart)), [("Tickets", 11.0)]);
}
