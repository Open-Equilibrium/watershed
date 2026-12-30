use serde_json::{Value, json};

use super::*;
use crate::chart_axis::day_of;
use crate::clock::fixed;
use crate::moving_date::Today;
use crate::new_row::{values_on, values_that_stay};
use crate::section_value::RECALCULATED;
use crate::{
    AgentsAnswer, AutomationSetup, AutomationStep, Cell, Changed, ChartSetup, ChartSource, FieldId,
    Filter, GroupUnit, GroupsShown, LineSetup, Match, MovingDate, OptionId, Permission, RowId,
    RowQuery, RowsDeed, RowsEdit, RowsShown, SectionEdit, Sort, Step, TabChange, Trigger, Used,
};

const HOUR: i64 = 3_600;

struct Plans {
    shown: Shown,
    due: FieldId,
    twice: FieldId,
    rows: Vec<(String, RowId)>,
}

fn now(day: &str, hour: i64) {
    fixed::set(day_of(day) * 24 * HOUR + (hour - 1) * HOUR);
}

fn moving(field: &FieldId, moving: MovingDate) -> Filter {
    Filter {
        field: field.clone(),
        matches: Match::Moving(moving),
    }
}

fn asking(filters: Vec<Filter>) -> RowQuery {
    RowQuery {
        sorts: Vec::new(),
        filters,
        unit: GroupUnit::default(),
        within: Vec::new(),
        start: 0,
        limit: usize::MAX,
        search: None,
        totals: Vec::new(),
        empty_groups: None,
    }
}

impl Plans {
    fn new() -> Self {
        let mut shown = view_over(1);
        shown.workspace.stand_in("Europe/Vienna");
        let table = shown.tables[0].clone();
        let due = add_field(&mut shown, "Due", FieldKind::Date);
        let hours = add_field(&mut shown, "Hours", FieldKind::Number);
        let twice = add_field(&mut shown, "Twice", FieldKind::Formula);
        let formula = Mutation::SetFieldFormula {
            block: table,
            field: twice.clone(),
            formula: format!("{{{hours}}} * 2"),
        };
        apply(&mut shown.workspace, formula).unwrap();
        let days = (20..=31).map(|day| format!("2026-12-{day}"));
        let days = days.chain((1..=31).map(|day| format!("2027-01-{day:02}")));
        let mut rows = Vec::new();
        for (at, day) in days.enumerate() {
            let cells = vec![
                (due.clone(), Cell::Date(day.clone())),
                (hours.clone(), Cell::Number(at as f64)),
            ];
            rows.push((day, add_row(&mut shown, cells)));
        }
        add_row(&mut shown, Vec::new());
        Self {
            shown,
            due,
            twice,
            rows,
        }
    }

    fn table(&self) -> BlockId {
        self.shown.tables[0].clone()
    }

    fn found(&mut self, query: &RowQuery) -> Vec<&str> {
        let table = self.table();
        let found = self.shown.workspace.row_ids(&table, query).unwrap();
        let day = |id: &RowId| {
            let (day, _) = self.rows.iter().find(|(_, row)| row == id).unwrap();
            day.as_str()
        };
        found.iter().map(day).collect()
    }

    fn meets(&mut self, query: &RowQuery, from: &str, until: &str) {
        let expected: Vec<String> = {
            let days = self.rows.iter().map(|(day, _)| day.clone());
            days.filter(|day| from <= day.as_str() && day.as_str() <= until)
                .collect()
        };
        let mut found = self.found(query);
        found.sort_unstable();
        assert_eq!(found, expected, "{query:?}");
        let (table, due) = (self.table(), self.due.clone());
        let workspace = &mut self.shown.workspace;
        let rows = workspace.rows(&table, query).unwrap();
        assert_eq!(
            (rows.count, rows.rows.len()),
            (expected.len(), expected.len())
        );
        let by_day = RowQuery {
            unit: GroupUnit::Day,
            ..query.clone()
        };
        let groups = workspace.groups(&table, &by_day, &due).unwrap().groups;
        let days: Vec<_> = groups.into_iter().map(|group| group.value).collect();
        let expected: Vec<_> = expected.into_iter().map(Cell::Date).collect();
        assert_eq!(days, expected);
    }

    fn chart(&mut self, setup: ChartSetup) -> BlockId {
        let page = self.shown.page.clone();
        let add = Mutation::AddChartBlock {
            id: None,
            page: page.clone(),
            after: None,
        };
        let workspace = &mut self.shown.workspace;
        let Created::Block { block, .. } = created(workspace, add) else {
            panic!("a Chart")
        };
        let set = Mutation::SetChart {
            page,
            block: block.clone(),
            setup,
        };
        apply(workspace, set).unwrap();
        block
    }

    fn calculation(&mut self, formula: &str) -> BlockId {
        let page = self.shown.page.clone();
        let add = Mutation::AddCalculationBlock {
            id: None,
            page: page.clone(),
            after: None,
        };
        let workspace = &mut self.shown.workspace;
        let Created::Block { block, .. } = created(workspace, add) else {
            panic!("a Calculation")
        };
        let line = Mutation::AddLine {
            page,
            block: block.clone(),
            after: None,
            line: LineSetup {
                label: "Due".into(),
                formula: formula.into(),
                ..Default::default()
            },
        };
        apply(workspace, line).unwrap();
        block
    }

    fn liq(&mut self, command: &str, args: Value) -> Result<Value, liquid_channel::Failure> {
        let owner = Actor::Person(PersonId::new("benni"));
        let answer = self.shown.workspace.cli(owner, command, args);
        answer.map(|(answer, _)| answer)
    }
}

fn add_field(shown: &mut Shown, name: &str, kind: FieldKind) -> FieldId {
    let add = Mutation::AddField {
        block: shown.tables[0].clone(),
        place: Place::Last,
        name: name.into(),
        kind,
    };
    match created(&mut shown.workspace, add) {
        Created::Field(field) => field,
        other => panic!("a field, not {other:?}"),
    }
}

fn add_row(shown: &mut Shown, cells: Vec<(FieldId, Cell)>) -> RowId {
    let add = Mutation::AddRow {
        block: shown.tables[0].clone(),
        place: Place::Last,
        cells,
    };
    match created(&mut shown.workspace, add) {
        Created::Row(row) => row,
        other => panic!("a row, not {other:?}"),
    }
}

#[test]
fn a_moving_date_finds_other_rows_after_midnight_where_the_reader_is() {
    now("2026-12-31", 23);
    let mut plans = Plans::new();
    let (due, twice) = (plans.due.clone(), plans.twice.clone());
    let words = [
        (MovingDate::Today, ["2026-12-31"; 2], ["2027-01-01"; 2]),
        (MovingDate::Tomorrow, ["2027-01-01"; 2], ["2027-01-02"; 2]),
        (
            MovingDate::ThisWeek,
            ["2026-12-28", "2027-01-03"],
            ["2026-12-28", "2027-01-03"],
        ),
        (
            MovingDate::NextSevenDays,
            ["2026-12-31", "2027-01-06"],
            ["2027-01-01", "2027-01-07"],
        ),
        (
            MovingDate::ThisMonth,
            ["2026-12-01", "2026-12-31"],
            ["2027-01-01", "2027-01-31"],
        ),
        (
            MovingDate::PastSevenDays,
            ["2026-12-25", "2026-12-31"],
            ["2026-12-26", "2027-01-01"],
        ),
    ];
    for (word, before, after) in words {
        let sorted = |field: &FieldId| {
            vec![Sort {
                field: field.clone(),
                descending: true,
            }]
        };
        let plain = asking(vec![moving(&due, word)]);
        let within = RowQuery {
            within: plain.filters.clone(),
            ..asking(Vec::new())
        };
        let queries = [
            plain.clone(),
            within,
            RowQuery {
                sorts: sorted(&due),
                ..plain.clone()
            },
            RowQuery {
                sorts: sorted(&twice),
                ..plain
            },
        ];
        for query in &queries {
            for (day, hour, [from, until]) in [
                ("2026-12-31", 23, before),
                ("2027-01-01", 0, after),
                ("2026-12-31", 0, before),
            ] {
                now(day, hour);
                plans.meets(query, from, until);
            }
        }
    }
    now("2027-01-04", 0);
    plans.meets(
        &asking(vec![moving(&due, MovingDate::ThisWeek)]),
        "2027-01-04",
        "2027-01-10",
    );
}

#[test]
fn a_week_begins_on_the_readers_first_day_in_filters_groups_and_charts() {
    now("2026-12-31", 12);
    let mut plans = Plans::new();
    let (page, table, due) = (plans.shown.page.clone(), plans.table(), plans.due.clone());
    let week = asking(vec![moving(&due, MovingDate::ThisWeek)]);
    let charts = [false, true].map(|over_time| {
        plans.chart(ChartSetup {
            source: Some(ChartSource::Table(table.clone())),
            group: (!over_time).then(|| due.clone()),
            unit: GroupUnit::Week,
            filters: week.filters.clone(),
            over_time,
            ..Default::default()
        })
    });
    for (after_monday, from, until) in [
        (0, "2026-12-28", "2027-01-03"),
        (6, "2026-12-27", "2027-01-02"),
        (5, "2026-12-26", "2027-01-01"),
        (0, "2026-12-28", "2027-01-03"),
    ] {
        plans.shown.workspace.begin_weeks(after_monday);
        plans.meets(&week, from, until);
        let workspace = &mut plans.shown.workspace;
        let by_week = RowQuery {
            unit: GroupUnit::Week,
            ..week.clone()
        };
        let groups = workspace.groups(&table, &by_week, &due).unwrap().groups;
        let told: Vec<_> = groups.iter().map(|it| (&it.value, it.count)).collect();
        assert_eq!(told, [(&Cell::Date(from.into()), 7)]);
        for chart in &charts {
            let drawn = workspace.chart(&page, chart).unwrap().unwrap();
            let last = drawn.points.last().unwrap();
            assert_eq!((last.label.as_str(), last.value), (from, 7.));
        }
    }
}

#[test]
fn a_range_finds_the_same_days_whichever_end_is_named_first() {
    let mut plans = Plans::new();
    let due = plans.due.clone();
    for (first, last) in [("2026-12-30", "2027-01-02"), ("2027-01-02", "2026-12-30")] {
        let matches = Match::Between(first.into(), last.into());
        let field = due.clone();
        let query = asking(vec![Filter { field, matches }]);
        plans.meets(&query, "2026-12-30", "2027-01-02");
    }
}

#[test]
fn a_view_of_several_tables_reads_its_moving_date_again_after_midnight() {
    now("2026-12-31", 23);
    let mut shown = view_over(2);
    shown.workspace.stand_in("Europe/Vienna");
    let tables = shown.tables.clone();
    for table in &tables {
        shown.tables[0] = table.clone();
        let due = add_field(&mut shown, "Due", FieldKind::Date);
        for day in ["2026-12-31", "2027-01-01", "2027-01-02"] {
            add_row(&mut shown, vec![(due.clone(), Cell::Date(day.into()))]);
        }
    }
    shown.tables = tables;
    let every = shown.tables.clone();
    shown.choose(&every).unwrap();
    let (page, view, owner) = (shown.page.clone(), shown.view.clone(), Permission::Owner);
    let workspace = &mut shown.workspace;
    let plan = workspace.joined_plan(&owner, &page, &view).unwrap();
    let mut columns = plan.shown.columns.iter();
    let due = columns.find(|column| column.field.name == "Due").unwrap();
    let due = due.field.id.clone();
    let today = asking(vec![moving(&due, MovingDate::Today)]);
    for (day, hour) in [("2026-12-31", 23), ("2027-01-01", 0), ("2027-01-02", 5)] {
        now(day, hour);
        let rows = workspace.joined_rows(&owner, &page, &view, &today).unwrap();
        let days: Vec<_> = rows
            .rows
            .iter()
            .flat_map(|row| row.row.cells.iter().map(|(_, cell)| cell.clone()))
            .collect();
        assert_eq!(days, [Cell::Date(day.into()), Cell::Date(day.into())]);
        let ids = workspace.joined_row_ids(&owner, &page, &view, &today);
        assert_eq!(ids.unwrap().len(), 2);
        let groups = workspace.joined_groups(&owner, &page, &view, &today, &due);
        assert_eq!(groups.unwrap().groups.len(), 1);
    }
}

#[test]
fn a_tab_keeps_the_words_and_liq_names_the_days_they_meant() {
    now("2026-12-31", 12);
    let mut plans = Plans::new();
    let (page, view) = (plans.shown.page.clone(), plans.shown.view.clone());
    let tab = |workspace: &mut Workspace<Flaky>| {
        let mut views = workspace.views(&page, 0, usize::MAX).unwrap().into_iter();
        views.find(|shown| shown.id == view).unwrap().tabs.remove(0)
    };
    let filters = vec![moving(&plans.due, MovingDate::NextSevenDays)];
    let set = Mutation::SetTab {
        page: page.clone(),
        view: view.clone(),
        tab: tab(&mut plans.shown.workspace).id,
        change: Box::new(TabChange {
            filters: Some(filters.clone()),
            ..TabChange::default()
        }),
    };
    apply(&mut plans.shown.workspace, set).unwrap();
    plans.shown = plans.shown.reopened(|_| {});
    plans.shown.workspace.stand_in("Europe/Vienna");
    let kept = tab(&mut plans.shown.workspace).setup;
    assert_eq!(kept.filters, filters);

    let meant = |from: &str, until: &str| json!([{"field": "Due", "is": "next 7 days", "from": from, "until": until}]);
    let asked = json!({"view": view.to_string(), "tab": kept.name});
    for (day, until, count) in [
        ("2026-12-31", "2027-01-06", 7),
        ("2027-01-28", "2027-02-03", 4),
    ] {
        now(day, 0);
        let read = plans.liq("view rows", asked.clone()).unwrap();
        assert_eq!(
            (&read["count"], &read["dates"]),
            (&json!(count), &meant(day, until))
        );
        let table = plans.table().to_string();
        let given = json!({"table": table, "where": ["Due=Next 7 days"]});
        let read = plans.liq("table rows", given).unwrap();
        assert_eq!(
            (&read["count"], &read["dates"]),
            (&json!(count), &meant(day, until))
        );
    }
    let mut narrowed = asked;
    narrowed["where"] = json!(["Due=today"]);
    let read = plans.liq("view rows", narrowed).unwrap();
    assert_eq!(
        (&read["count"], &read["dates"][1]["is"]),
        (&json!(1), &json!("today"))
    );
    let table = plans.table().to_string();
    let unknown = json!({"table": table, "where": ["Due=next 9 days"]});
    assert_eq!(
        plans.liq("table rows", unknown).unwrap_err().code,
        "bad_value"
    );
    let apart = [
        (
            "table rows",
            json!({"table": table, "where": ["Due!=today"]}),
        ),
        (
            "view rows",
            json!({"view": view.to_string(), "where": ["Due!=today"]}),
        ),
    ];
    for (command, asked) in apart {
        let refused = plans.liq(command, asked).unwrap_err();
        assert_eq!(refused.code, "bad_value");
        assert_eq!(
            refused.error,
            "Due!= takes a date such as 2026-12-31, not today."
        );
    }
    let plain = plans.liq("table rows", json!({"table": table})).unwrap();
    assert_eq!(plain.get("dates"), None);
}

#[test]
fn today_is_the_day_where_the_device_is_now_also_when_its_clock_or_zone_changes() {
    now("2027-01-01", 2);
    let mut plans = Plans::new();
    let table = plans.table().to_string();
    let mut today = |zone: &str, at: &str, hour: i64| {
        plans.shown.workspace.stand_in(zone);
        now(at, hour);
        let asked = json!({"table": table, "where": ["Due=today"]});
        let read = plans.liq("table rows", asked).unwrap();
        read["dates"][0]["from"].as_str().unwrap().to_owned()
    };
    assert_eq!(today("Europe/Vienna", "2027-01-01", 2), "2027-01-01");
    assert_eq!(today("America/New_York", "2027-01-01", 2), "2026-12-31");
    assert_eq!(today("Europe/Vienna", "2027-01-01", 2), "2027-01-01");
    for (day, seen) in [
        ("2026-03-28", "2026-03-28"),
        ("2026-03-29", "2026-03-30"),
        ("2026-10-24", "2026-10-25"),
        ("2026-10-25", "2026-10-25"),
    ] {
        assert_eq!(today("Europe/Vienna", day, 23), seen, "{day}");
    }
}

#[test]
fn one_read_stays_on_the_day_it_began_although_midnight_passes_meanwhile() {
    now("2027-01-01", 0);
    let mut plans = Plans::new();
    let today = moving(&plans.due, MovingDate::Today);
    let chart = plans.chart(ChartSetup {
        source: Some(ChartSource::Table(plans.table())),
        group: Some(plans.due.clone()),
        filters: vec![today],
        unit: GroupUnit::Day,
        ..Default::default()
    });
    let (page, table) = (plans.shown.page.clone(), plans.table().to_string());
    let asked = json!({"table": table, "where": ["Due=today"], "fields": ["Due"]});
    for last in 1..20 {
        fixed::set(day_of("2026-12-31") * 24 * HOUR + 23 * HOUR - last);
        fixed::pass_at_each_look(1);
        let read = plans.liq("table rows", asked.clone()).unwrap();
        let day = read["dates"][0]["from"].as_str().unwrap();
        assert!(read["rows"].to_string().contains(day), "{read}");
        fixed::set(day_of("2026-12-31") * 24 * HOUR + 23 * HOUR - last);
        let drawn = plans.shown.workspace.chart(&page, &chart).unwrap().unwrap();
        assert_eq!(drawn.points[0].label, drawn.dates[0].from);
        fixed::pass_at_each_look(0);
    }
}

#[test]
fn a_change_of_many_rows_judges_the_view_by_one_day() {
    now("2027-01-01", 0);
    let mut plans = Plans::new();
    let dated = Filter {
        field: plans.due.clone(),
        matches: Match::NotEmpty,
    };
    let shown = RowsShown {
        query: asking(vec![moving(&plans.due, MovingDate::Today)]),
        groups: vec![GroupsShown {
            shown: vec![dated.clone()],
            hidden: vec![dated],
        }],
    };
    let around = |day: &str| ["2026-12-31", "2027-01-01"].contains(&day);
    let rows = plans.rows.iter().filter(|(day, _)| around(day));
    let rows: Vec<RowId> = rows.map(|(_, row)| row.clone()).collect();
    let owner = Actor::Person(PersonId::new("benni"));
    for last in 1..10 {
        let edit = RowsDeed::Edit(RowsEdit {
            table: plans.table(),
            rows: vec![(rows.clone(), Vec::new())],
            place: Some(Place::First),
            carried: false,
        });
        fixed::set(day_of("2026-12-31") * 24 * HOUR + 23 * HOUR - last);
        fixed::pass_at_each_look(1);
        let w = &mut plans.shown.workspace;
        let agents = AgentsAnswer::default();
        let done = w.change_together(&owner, Origin::Ui, edit, &shown, &agents);
        fixed::pass_at_each_look(0);
        assert_eq!(done.unwrap().left_out, 1, "{last}");
    }
}

#[test]
fn what_depends_on_today_says_so_through_formulas_and_charts() {
    now("2026-12-31", 12);
    let mut plans = Plans::new();
    let (page, table) = (plans.shown.page.clone(), plans.table());
    let whole = asking(Vec::new());
    let charted = |filters| ChartSetup {
        source: Some(ChartSource::Table(table.clone())),
        filters,
        ..Default::default()
    };
    let still = Filter {
        matches: Match::Is(Cell::Date("2026-12-31".into())),
        ..moving(&plans.due, MovingDate::Today)
    };
    let still = plans.chart(charted(vec![still]));
    let due = moving(&plans.due, MovingDate::Today);
    let due = plans.chart(charted(vec![due]));
    let over_time = plans.chart(ChartSetup {
        over_time: true,
        ..charted(Vec::new())
    });
    let mut seen = Vec::new();
    for chart in [&still, &due] {
        let sum = format!("SUM({{{page}.{chart}}})");
        let calculation = plans.calculation(&sum);
        let drawn = plans.chart(ChartSetup {
            source: Some(ChartSource::Calculation {
                page: page.clone(),
                block: calculation.clone(),
            }),
            ..Default::default()
        });
        let formula = Mutation::SetFieldFormula {
            block: table.clone(),
            field: plans.twice.clone(),
            formula: sum.clone(),
        };
        let workspace = &mut plans.shown.workspace;
        apply(workspace, formula).unwrap();
        let days = |uses: &[Used]| uses.contains(&Used::Today);
        let mut charts = [chart, &drawn].map(|chart| {
            let read = workspace.chart(&page, chart).unwrap().unwrap();
            days(&read.uses)
        });
        charts.sort_unstable();
        let lines = workspace.calculation(&page, &calculation).unwrap().unwrap();
        let rows = workspace.rows(&table, &whole).unwrap();
        let groups = workspace.groups(&table, &whole, &plans.twice).unwrap();
        let read = [days(&lines.uses), days(&rows.uses), days(&groups.uses)];
        seen.push((charts, read));
    }
    assert_eq!(seen, [([false; 2], [false; 3]), ([true; 2], [true; 3])]);
    let over_time = plans.shown.workspace.chart(&page, &over_time).unwrap();
    assert!(over_time.unwrap().uses.contains(&Used::Today));
}

#[test]
fn a_new_day_reaches_the_sections_that_show_a_value_of_that_day() {
    now("2026-12-31", 12);
    let mut plans = Plans::new();
    let page = plans.shown.page.clone();
    let filters = vec![moving(&plans.due, MovingDate::ThisMonth)];
    let chart = plans.chart(ChartSetup {
        source: Some(ChartSource::Table(plans.table())),
        filters,
        ..Default::default()
    });
    let workspace = &mut plans.shown.workspace;
    let (shows, _) = add_text(workspace, &page, None, "");
    let insert = Mutation::EditSection {
        page: page.clone(),
        block: shows.clone(),
        edits: vec![SectionEdit::Value {
            at: 1,
            formula: format!("SUM({{{page}.{chart}}})"),
        }],
    };
    apply(workspace, insert).unwrap();
    let text = |workspace: &mut _| text_of(workspace, &page, &shows).unwrap();
    let told = [Changed::Block(page.clone(), shows.clone())];
    assert_eq!(text(workspace), "12");
    assert_eq!(workspace.day_began().unwrap(), []);
    now("2027-01-01", 0);
    assert_eq!(workspace.day_began().unwrap(), told);
    assert_eq!(text(workspace), "31");
    let computed = RECALCULATED.get();
    assert_eq!(workspace.values_shown(&page, &shows).unwrap(), []);
    assert_eq!(workspace.day_began().unwrap(), []);
    assert_eq!(RECALCULATED.get(), computed);
    now("2026-12-31", 12);
    assert_eq!(workspace.values_shown(&page, &shows).unwrap(), told);
    assert_eq!(text(workspace), "12");
}

#[test]
fn a_new_row_gets_the_value_that_every_filter_of_a_field_accepts() {
    let due = FieldId::stored("due");
    let day = |day: &str| Cell::Date(day.into());
    let between = |from: &str, until: &str| Match::Between(from.into(), until.into());
    let today = Today {
        day: day_of("2026-12-25"),
        week_begins: 0,
    };
    let given = |asked: &[Match]| {
        let filters = asked.iter().map(|matches| Filter {
            field: due.clone(),
            matches: matches.clone(),
        });
        let mut found = values_on(today, &filters.collect::<Vec<_>>());
        assert!(found.len() < 2);
        found.pop().map_or_else(Vec::new, |(_, cells)| cells)
    };
    let [month, tomorrow, seven, past] = [
        MovingDate::ThisMonth,
        MovingDate::Tomorrow,
        MovingDate::NextSevenDays,
        MovingDate::PastSevenDays,
    ]
    .map(Match::Moving);
    let option = |id: &str| Cell::Select(OptionId::stored(id));
    let options = |ids: &[&str]| Cell::Options(ids.iter().map(|id| OptionId::stored(id)).collect());
    for (asked, stays) in [
        (vec![month.clone()], Some("2026-12-25")),
        (vec![tomorrow.clone()], Some("2026-12-26")),
        (vec![tomorrow, seven.clone()], Some("2026-12-26")),
        (
            vec![Match::Is(day("2026-12-30")), month.clone()],
            Some("2026-12-30"),
        ),
        (
            vec![month.clone(), Match::Is(day("2027-02-01"))],
            Some("2027-02-01"),
        ),
        (
            vec![Match::Above(day("2026-12-28")), month.clone()],
            Some("2026-12-29"),
        ),
        (
            vec![Match::Below(day("2026-12-20")), month.clone()],
            Some("2026-12-19"),
        ),
        (vec![seven, past.clone()], Some("2026-12-25")),
        (
            vec![past, Match::IsNot(day("2026-12-25"))],
            Some("2026-12-24"),
        ),
        (
            vec![
                month.clone(),
                Match::IsNot(day("2026-12-25")),
                Match::IsNot(day("2026-12-26")),
            ],
            Some("2026-12-24"),
        ),
        (
            vec![between("2027-03-09", "2027-03-01")],
            Some("2027-03-01"),
        ),
        (
            vec![between("2027-01-02", "2027-01-05"), month.clone()],
            None,
        ),
        (vec![Match::Above(day("9999-12-31"))], None),
        (vec![Match::IsNot(day("2026-12-25"))], None),
        (vec![Match::NotEmpty], None),
        (vec![Match::Empty, month], None),
    ] {
        let stays: Vec<Cell> = stays.map(day).into_iter().collect();
        assert_eq!(given(&asked), stays, "{asked:?}");
        let turned: Vec<Match> = asked.into_iter().rev().collect();
        assert_eq!(given(&turned), stays, "{turned:?}");
    }
    let any = Match::AnyOf(options(&["a", "b", "c"]));
    for (asked, stays) in [
        (
            vec![any.clone()],
            vec![option("a"), option("b"), option("c")],
        ),
        (
            vec![any.clone(), Match::NoneOf(options(&["a"]))],
            vec![option("b"), option("c")],
        ),
        (vec![any, Match::Is(option("c"))], vec![option("c")]),
        (
            vec![Match::AllOf(options(&["a", "b"]))],
            vec![options(&["a", "b"])],
        ),
        (
            vec![Match::Contains("Milk".into())],
            vec![Cell::Text("Milk".into())],
        ),
        (vec![Match::Is(Cell::Checkbox(false))], vec![]),
        (
            vec![Match::Is(Cell::Checkbox(true))],
            vec![Cell::Checkbox(true)],
        ),
        (vec![Match::Above(Cell::Number(3.0))], vec![]),
    ] {
        assert_eq!(given(&asked), stays, "{asked:?}");
    }
    let now = values_that_stay(&[moving(&due, MovingDate::Today)], 0);
    let [(field, cells)] = &now[..] else {
        panic!("{now:?}")
    };
    assert_eq!((field, cells.len()), (&due, 1));
}

#[test]
fn a_moving_date_is_refused_where_there_is_no_date() {
    let mut plans = Plans::new();
    let table = plans.table();
    let database = plans.shown.workspace.database(&table).unwrap().unwrap();
    for known in database.fields {
        let asked = asking(vec![moving(&known.id, MovingDate::Today)]);
        let read = plans.shown.workspace.rows(&table, &asked).map(drop);
        let fits = known.kind == FieldKind::Date;
        assert_eq!(read, if fits { Ok(()) } else { Err(Error::WrongKind) });
    }
}

#[test]
fn a_chart_with_a_moving_date_is_drawn_again_for_the_new_day() {
    now("2026-12-31", 12);
    let mut plans = Plans::new();
    let page = plans.shown.page.clone();
    let source = Some(ChartSource::Table(plans.table()));
    let filters = vec![moving(&plans.due, MovingDate::ThisMonth)];
    for over_time in [false, true] {
        let block = plans.chart(ChartSetup {
            source: source.clone(),
            group: (!over_time).then(|| plans.due.clone()),
            unit: GroupUnit::Month,
            filters: filters.clone(),
            over_time,
            ..Default::default()
        });
        let workspace = &mut plans.shown.workspace;
        let mut drawn = Vec::new();
        for (day, hour, count) in [("2026-12-31", 23, 12.), ("2027-01-01", 0, 31.)] {
            now(day, hour);
            let chart = workspace.chart(&page, &block).unwrap().unwrap();
            assert_eq!(chart.setup.filters, filters);
            assert_eq!(chart.points.last().unwrap().value, count, "{over_time}");
            assert_eq!(chart.dates[0].from, format!("{}-01", &day[..7]));
            drawn.push(chart.drawn_at);
        }
        assert_eq!(drawn[0] != drawn[1], over_time);
    }
}

#[test]
fn an_automation_judges_a_date_by_the_day_it_runs() {
    now("2026-12-31", 12);
    let mut plans = Plans::new();
    let (table, due) = (plans.table(), plans.due.clone());
    let button = add_field(&mut plans.shown, "Go", FieldKind::Button);
    let filter = |matches: Match| Filter {
        field: due.clone(),
        matches,
    };
    let near = Match::Between("2026-12-31".into(), "2027-01-02".into());
    let step = AutomationStep {
        act: Step::Notify {
            message: "Due".into(),
        },
        only_if: vec![filter(Match::Moving(MovingDate::NextSevenDays))],
    };
    let setup = AutomationSetup {
        name: "Remind".into(),
        trigger: Some(Trigger::Clicked(table.clone(), button.clone())),
        conditions: vec![filter(near)],
        steps: vec![step],
        outside: false,
    };
    let setup = Box::new(setup);
    let workspace = &mut plans.shown.workspace;
    created(workspace, Mutation::CreateAutomation { setup });
    let owner = Actor::Person(PersonId::new("benni"));
    let row = |day: &str| {
        let mut rows = plans.rows.iter();
        rows.find(|(due, _)| due == day).unwrap().1.clone()
    };
    let mut told = |day: &str, hour, due: &str| -> Vec<usize> {
        now(day, hour);
        let ran = workspace.press(&owner, &table, &row(due), &button).unwrap();
        ran.iter().map(|ran| ran.notices.len()).collect()
    };
    assert_eq!(told("2026-12-26", 23, "2027-01-02"), [0]);
    assert_eq!(told("2026-12-27", 0, "2027-01-02"), [1]);
    assert_eq!(told("2027-01-02", 23, "2027-01-02"), [1]);
    assert_eq!(told("2027-01-03", 0, "2027-01-02"), [0]);
    assert_eq!(told("2027-01-03", 0, "2027-01-03"), [] as [usize; 0]);
}
