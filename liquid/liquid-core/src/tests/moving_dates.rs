use serde_json::{Value, json};

use super::*;
use crate::chart_axis::day_of;
use crate::clock::fixed;
use crate::{
    AutomationSetup, AutomationStep, Cell, ChartSetup, ChartSource, FieldId, Filter, GroupUnit,
    Match, MovingDate, Permission, RowId, RowQuery, Sort, Step, Trigger, Zone,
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
        let vienna = Zone::new(vec![(0, HOUR)]);
        shown.workspace.set_zone(vienna);
        let table = shown.tables[0].clone();
        let due = add_field(&mut shown, "Due", FieldKind::Date);
        let hours = add_field(&mut shown, "Hours", FieldKind::Number);
        let twice = add_field(&mut shown, "Twice", FieldKind::Formula);
        let formula = Mutation::SetFieldFormula {
            block: table.clone(),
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
    shown.workspace.set_zone(Zone::new(vec![(0, HOUR)]));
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
    let set = Mutation::SetTabFilter {
        page: page.clone(),
        view: view.clone(),
        tab: tab(&mut plans.shown.workspace).id,
        filters: filters.clone(),
    };
    apply(&mut plans.shown.workspace, set).unwrap();
    plans.shown = plans.shown.reopened(|_| {});
    let zone = Zone::new(vec![(0, HOUR)]);
    plans.shown.workspace.set_zone(zone);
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
    let plain = plans.liq("table rows", json!({"table": table})).unwrap();
    assert_eq!(plain.get("dates"), None);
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
        let add = Mutation::AddChartBlock {
            id: None,
            page: page.clone(),
            after: None,
        };
        let workspace = &mut plans.shown.workspace;
        let Created::Block { block, .. } = created(workspace, add) else {
            panic!("a Chart")
        };
        let setup = ChartSetup {
            source: source.clone(),
            group: (!over_time).then(|| plans.due.clone()),
            unit: GroupUnit::Month,
            filters: filters.clone(),
            over_time,
            ..Default::default()
        };
        let set = Mutation::SetChart {
            page: page.clone(),
            block: block.clone(),
            setup,
        };
        apply(workspace, set).unwrap();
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
