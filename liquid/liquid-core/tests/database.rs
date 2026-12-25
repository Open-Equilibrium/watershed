#![allow(clippy::unwrap_used)]

mod common;

use Cell::{Checkbox, Date, Empty, Number, Select, Text};
use FieldKind as Kind;
use common::*;
use liquid_core::{
    AutomationSetup, BlockId, Cell, CellInput, ChartKind, ChartSetup, ChartSource, ChartValue,
    Error, FieldId, FieldKind, FieldUse, Fill, Filter, MAX_FILTER_TEXT, Match, Mutation::*,
    NumberFormat, NumberStyle, OptionId, Origin, Place, RowId, RowQuery, Sort, Step, Total,
    Trigger, Unsure,
};

fn sheet() -> (Workspace, BlockId) {
    let (mut w, _, p) = private_page("Budget");
    let block = table(&mut w, &p, "Expenses").0;
    (w, block)
}

fn texts(
    w: &mut Workspace,
    block: &BlockId,
    field: &FieldId,
    values: impl IntoIterator<Item = String>,
) -> Vec<RowId> {
    values
        .into_iter()
        .map(|value| {
            let id = row(w, block);
            set_cell(w, block, &id, field, Text(value));
            id
        })
        .collect()
}

fn cells(w: &mut Workspace, block: &BlockId, field: &FieldId, sorts: Vec<Sort>) -> Vec<Cell> {
    let mut query = all();
    query.sorts = sorts;
    w.rows(block, &query)
        .unwrap()
        .rows
        .iter()
        .map(|r| r.cell(field).cloned().unwrap_or(Empty))
        .collect()
}

#[test]
fn conversions_keep_unparsed_text_sort_it_after_numbers_and_group_it_as_blank() {
    let (mut w, t) = sheet();
    let f = field(&mut w, &t, "Amount", Kind::Text);
    let ids = texts(
        &mut w,
        &t,
        &f,
        ["1,200", "about 5", "84.2", "2026-11-01"].map(String::from),
    );
    let convert = |kind| SetFieldKind {
        block: t.clone(),
        field: f.clone(),
        kind,
        several: false,
    };
    apply(&mut w, convert(Kind::Number)).unwrap();
    let mut expected = [
        Number(84.2),
        Number(1200.),
        Text("2026-11-01".into()),
        Text("about 5".into()),
    ];
    for descending in [false, true] {
        let sort = Sort {
            field: f.clone(),
            descending,
        };
        assert_eq!(cells(&mut w, &t, &f, vec![sort]), expected);
        expected.reverse();
    }
    let groups = w.groups(&t, &all(), &f).unwrap().groups;
    assert_eq!(
        groups
            .iter()
            .map(|g| (&g.value, g.count))
            .collect::<Vec<_>>(),
        [(&Empty, 2), (&Number(84.2), 1), (&Number(1200.), 1)]
    );
    assert_eq!(groups[0].rows[0].id, ids[1]);
    apply(&mut w, convert(Kind::Date)).unwrap();
    assert_eq!(
        cells(&mut w, &t, &f, vec![]),
        [
            Text("1200".into()),
            Text("about 5".into()),
            Text("84.2".into()),
            Date("2026-11-01".into())
        ]
    );
    for kind in [Kind::File, Kind::Formula, Kind::Button] {
        assert_eq!(apply(&mut w, convert(kind)), Err(Error::WrongKind));
    }
}

#[test]
fn a_number_field_takes_no_text_it_would_change() {
    let given = [
        "1,234",
        "-12,345,678.9",
        "1.50",
        "1e3",
        "4000000000000000000000",
        "123456789.012345",
        "1,50",
        "1,2345",
        "1234,567",
        "0,123",
        ",123",
        "1.234,5",
        "1,234,5",
        "1234567890123456",
        "0.1234567890123456",
        "1e999",
        "1e-999",
        "1e",
    ];
    let numbers = [1234., -12345678.9, 1.5, 1000., 4e21, 123456789.012345];
    let numbers = numbers.map(Number);
    let kept = given[numbers.len()..].iter();
    let expected: Vec<_> = numbers
        .into_iter()
        .chain(kept.map(|text| Text((*text).into())))
        .collect();
    let (mut w, t) = sheet();
    let own = field(&mut w, &t, "Amount", Kind::Text);
    let found = w.add_found_field(owner(), Origin::Ui, &t).unwrap().field;
    let rows = texts(&mut w, &t, &own, given.map(String::from));
    for (row, text) in rows.iter().zip(given) {
        set_cell(&mut w, &t, row, &found, Text(text.into()));
    }
    for f in [own, found] {
        let told = w.conversion(&t, &f, Kind::Number, false).unwrap();
        assert_eq!((told.values, told.fitting), (given.len(), 6));
        let convert = SetFieldKind {
            block: t.clone(),
            field: f.clone(),
            kind: Kind::Number,
            several: false,
        };
        apply(&mut w, convert).unwrap();
        assert_eq!(cells(&mut w, &t, &f, vec![]), expected);
    }
}

#[test]
fn a_conversion_tells_which_values_do_not_fit_before_it_is_made() {
    let (mut w, t) = sheet();
    let f = field(&mut w, &t, "Points", Kind::Text);
    let points = ["1,200", "big", "3", "", "big", "2-3", "?", "many"].map(String::from);
    texts(&mut w, &t, &f, points.clone());
    let told = w.conversion(&t, &f, Kind::Number, false).unwrap();
    assert_eq!((told.values, told.fitting), (7, 2));
    assert_eq!(told.kept, ["big", "2-3", "?"]);
    let told = w.conversion(&t, &f, Kind::Select, false).unwrap();
    assert_eq!((told.values, told.fitting, told.kept.len()), (7, 7, 0));
    assert_eq!(
        w.conversion(&t, &f, Kind::Link, false).unwrap_err(),
        Error::WrongKind
    );
    let kept = &w.database(&t).unwrap().unwrap().fields[1];
    assert_eq!(
        (&kept.id, kept.kind, kept.options.len()),
        (&f, Kind::Text, 0)
    );
    let held = cells(&mut w, &t, &f, vec![]);
    assert_eq!(held, points.map(Text));
}

#[test]
fn a_value_from_before_a_conversion_goes_back_only_where_the_field_can_show_it() {
    let ways = [
        (Kind::Checkbox, Checkbox(true), Kind::Select, None),
        (Kind::Number, Number(5.), Kind::Text, None),
        (
            Kind::Text,
            Text("soon".into()),
            Kind::Date,
            Some(Text("soon".into())),
        ),
    ];
    for (from, value, to, back) in ways {
        let (mut w, t) = sheet();
        let f = field(&mut w, &t, "Value", from);
        let added = row(&mut w, &t);
        set_cell(&mut w, &t, &added, &f, value);
        let clear = SetCell {
            block: t.clone(),
            row: added,
            field: f.clone(),
            value: Empty,
        };
        let cleared = apply(&mut w, clear).unwrap().action;
        let convert = SetFieldKind {
            block: t.clone(),
            field: f.clone(),
            kind: to,
            several: false,
        };
        apply(&mut w, convert).unwrap();
        let reverted = w.revert(&owner(), &[cleared]).map(|_| ());
        let refused = if back.is_some() {
            Ok(())
        } else {
            Err(Error::Conflict)
        };
        assert_eq!(reverted, refused, "{from:?} to {to:?}");
        assert_eq!(cells(&mut w, &t, &f, vec![]), [back.unwrap_or(Empty)]);
    }
}

#[test]
fn a_conversion_past_the_option_limit_is_refused_before_it_is_made() {
    let (mut w, t) = sheet();
    let f = field(&mut w, &t, "Points", Kind::Text);
    let convert = |kind| SetFieldKind {
        block: t.clone(),
        field: f.clone(),
        kind,
        several: false,
    };
    texts(&mut w, &t, &f, ["old", " "].map(String::from));
    apply(&mut w, convert(Kind::Select)).unwrap();
    apply(&mut w, convert(Kind::Text)).unwrap();
    let many: Vec<String> = (0..499).map(|nth| format!("value {}", nth % 498)).collect();
    texts(&mut w, &t, &f, many);
    let told = w.conversion(&t, &f, Kind::Select, false).unwrap();
    assert_eq!((told.values, told.fitting), (500, 500));
    texts(&mut w, &t, &f, ["value 7"].map(String::from));
    let told = w.conversion(&t, &f, Kind::Select, false).unwrap();
    assert_eq!((told.values, told.fitting), (501, 501));
    texts(&mut w, &t, &f, ["one more"].map(String::from));
    let field = |w: &mut Workspace| w.database(&t).unwrap().unwrap().fields[1].clone();
    let before = (field(&mut w), cells(&mut w, &t, &f, vec![]));
    assert_eq!(before.0.kind, Kind::Text);
    assert_eq!(
        w.conversion(&t, &f, Kind::Select, false).unwrap_err(),
        Error::TooMany
    );
    assert_eq!((field(&mut w), cells(&mut w, &t, &f, vec![])), before);
    assert_eq!(apply(&mut w, convert(Kind::Select)), Err(Error::TooMany));
    assert_eq!((field(&mut w), cells(&mut w, &t, &f, vec![])), before);
}

#[test]
fn select_options_preserve_identity_across_rename_and_convert_back_by_name() {
    let (mut w, t) = sheet();
    let label = field(&mut w, &t, "Label", Kind::Text);
    texts(
        &mut w,
        &t,
        &label,
        ["Home", "Food", "Home"].map(String::from),
    );
    let convert = |kind| SetFieldKind {
        block: t.clone(),
        field: label.clone(),
        kind,
        several: false,
    };
    apply(&mut w, convert(Kind::Select)).unwrap();
    let fields = w.database(&t).unwrap().unwrap().fields;
    let [home, food] = fields[1].options.as_slice() else {
        panic!()
    };
    assert_eq!((&*home.name, &*food.name), ("Home", "Food"));
    let rename = |field, option| SetOption {
        block: t.clone(),
        field,
        option,
        name: "House".into(),
        color: 4,
    };
    assert_eq!(
        apply(&mut w, rename(fields[0].id.clone(), home.id.clone())),
        Err(Error::WrongKind)
    );
    let unknown = OptionId::parse(&"0".repeat(32)).unwrap();
    assert_eq!(
        apply(&mut w, rename(label.clone(), unknown)),
        Err(Error::NotFound)
    );
    apply(&mut w, rename(label.clone(), home.id.clone())).unwrap();
    assert_eq!(
        w.database(&t).unwrap().unwrap().fields[1].options[0].color,
        4
    );
    assert_eq!(
        cells(&mut w, &t, &label, vec![]),
        [
            Select(home.id.clone()),
            Select(food.id.clone()),
            Select(home.id.clone())
        ]
    );
    apply(&mut w, convert(Kind::Text)).unwrap();
    assert_eq!(
        cells(&mut w, &t, &label, vec![]),
        ["House", "Food", "House"].map(|s| Text(s.into()))
    );
}

#[test]
fn an_empty_text_field_keeps_its_kind_for_its_first_value() {
    let (mut w, t) = sheet();
    let f = field(&mut w, &t, "Code", Kind::Text);
    let id = row(&mut w, &t);
    let first = SetFirstCell {
        block: t.clone(),
        field: f.clone(),
        row: id.clone(),
        kind: Kind::Number,
        value: Number(1010.),
    };
    assert_eq!(apply(&mut w, first), Err(Error::WrongKind));
    let set = SetCell {
        block: t.clone(),
        row: id,
        field: f.clone(),
        value: Text("01010".into()),
    };
    apply(&mut w, set).unwrap();
    assert_eq!(cells(&mut w, &t, &f, vec![]), [Text("01010".into())]);
    assert_eq!(w.database(&t).unwrap().unwrap().fields[1].kind, Kind::Text);
}

#[test]
fn an_invalid_number_format_leaves_the_field_intact() {
    let (mut w, t) = sheet();
    let f = field(&mut w, &t, "Amount", Kind::Number);
    let fields = w.database(&t).unwrap().unwrap().fields;
    let currency = |code: &str, decimals| NumberFormat {
        style: NumberStyle::Currency(code.into()),
        decimals: Some(decimals),
        thousands: true,
    };
    let set = |field, format| SetFieldFormat {
        block: t.clone(),
        field,
        format,
    };
    let valid = currency("EUR", 2);
    apply(&mut w, set(f.clone(), valid.clone())).unwrap();
    for invalid in [
        set(fields[0].id.clone(), valid.clone()),
        set(f.clone(), currency("EUR", 9)),
        set(f.clone(), currency("eur", 2)),
    ] {
        assert_eq!(apply(&mut w, invalid), Err(Error::WrongKind));
    }
    assert_eq!(w.database(&t).unwrap().unwrap().fields[1].format, valid);
}

#[test]
fn tab_sorts_and_filters_must_match_the_view_and_field() {
    let (mut w, _, page) = private_page("Budget");
    let (t, view) = table(&mut w, &page, "Expenses");
    let other = section(&mut w, &page, None, "Above").1;
    let amount = field(&mut w, &t, "Amount", Kind::Number);
    let note = field(&mut w, &t, "Note", Kind::Text);
    let files = field(&mut w, &t, "Files", Kind::File);
    let tab = w.view(&page, &view).unwrap().unwrap().tabs[0].id.clone();
    for (view, field, tab) in [
        (other, amount.clone(), Default::default()),
        (view.clone(), files.clone(), tab.clone()),
    ] {
        let sort = SetTabSort {
            page: page.clone(),
            view,
            tab,
            sorts: vec![Sort {
                field,
                descending: false,
            }],
        };
        assert_eq!(apply(&mut w, sort), Err(Error::WrongKind));
    }
    let mut filter = |field: &FieldId, matches| {
        apply(
            &mut w,
            SetTabFilter {
                page: page.clone(),
                view: view.clone(),
                tab: tab.clone(),
                filters: vec![Filter {
                    field: field.clone(),
                    matches,
                }],
            },
        )
        .map(|_| ())
    };
    for (field, matches) in [
        (&amount, Match::Is(Text("5".into()))),
        (&amount, Match::Is(Number(f64::NAN))),
        (&amount, Match::Is(Empty)),
        (&amount, Match::Contains("5".into())),
        (&files, Match::Contains("x".into())),
    ] {
        assert_eq!(filter(field, matches), Err(Error::WrongKind));
    }
    assert_eq!(
        filter(&note, Match::Contains("x".repeat(MAX_FILTER_TEXT + 1))),
        Err(Error::TooLong)
    );
    filter(&files, Match::NotEmpty).unwrap();
    filter(&files, Match::Is(Cell::Files(vec![]))).unwrap();
    filter(&note, Match::Contains("x".into())).unwrap();
}

#[test]
fn unchecked_includes_unset_boxes() {
    let (mut w, t) = sheet();
    let paid = field(&mut w, &t, "Paid", Kind::Checkbox);
    let never = row(&mut w, &t);
    let ticked = row(&mut w, &t);
    set_cell(&mut w, &t, &ticked, &paid, Checkbox(true));
    let groups = w.groups(&t, &all(), &paid).unwrap().groups;
    assert_eq!(
        groups
            .iter()
            .map(|g| (&g.value, &g.rows[0].id))
            .collect::<Vec<_>>(),
        [(&Checkbox(false), &never), (&Checkbox(true), &ticked)]
    );
    for matches in [Match::Is(Checkbox(false)), Match::IsNot(Checkbox(true))] {
        let mut query = all();
        query.filters.push(Filter {
            field: paid.clone(),
            matches,
        });
        let rows = w.rows(&t, &query).unwrap();
        assert_eq!(rows.count, 1);
        assert_eq!(rows.rows[0].id, never);
    }
}

#[test]
fn rows_keep_their_cells_through_moves_deletion_and_conversion() {
    let (mut w, t) = sheet();
    let f = field(&mut w, &t, "Amount", Kind::Text);
    let ids = texts(&mut w, &t, &f, (0..200).map(|i| i.to_string()));
    apply(
        &mut w,
        MoveRow {
            block: t.clone(),
            row: ids[0].clone(),
            place: Place::After(ids[199].clone()),
            group: None,
            from: None,
            sub: None,
        },
    )
    .unwrap();
    apply(
        &mut w,
        RemoveRow {
            block: t.clone(),
            row: ids[100].clone(),
        },
    )
    .unwrap();
    apply(
        &mut w,
        SetFieldKind {
            block: t.clone(),
            field: f.clone(),
            kind: Kind::Number,
            several: false,
        },
    )
    .unwrap();
    set_cell(&mut w, &t, &ids[150], &f, Number(-1.));
    let expected = (1..200)
        .chain([0])
        .filter(|i| *i != 100)
        .map(|i| Number(if i == 150 { -1. } else { f64::from(i) }))
        .collect::<Vec<_>>();
    assert_eq!(cells(&mut w, &t, &f, vec![]), expected);
}

#[test]
fn filters_and_totals_use_the_whole_result_before_paging_and_grouping() {
    use liquid_core::{FieldTotal, Total, Value};
    let (mut w, t) = sheet();
    let amount = field(&mut w, &t, "Amount", Kind::Number);
    let twice = field(&mut w, &t, "Twice", Kind::Formula);
    apply(
        &mut w,
        SetFieldFormula {
            block: t.clone(),
            field: twice.clone(),
            formula: format!("{{{amount}}} * 2"),
        },
    )
    .unwrap();
    let ids = [2., 4., 2., -1.].map(|n| {
        let id = row(&mut w, &t);
        set_cell(&mut w, &t, &id, &amount, Number(n));
        id
    });
    row(&mut w, &t);
    let mut q = all();
    q.limit = 1;
    q.totals = [
        Total::Count,
        Total::Empty,
        Total::Filled,
        Total::Min,
        Total::Max,
        Total::Sum,
        Total::Average,
        Total::Formula(format!("SUM({{{twice}}}) - SUM({{{amount}}})")),
    ]
    .map(|total| FieldTotal {
        field: amount.clone(),
        total,
    })
    .into();
    let values =
        |totals: &[(FieldId, Value)]| totals.iter().map(|(_, v)| v.clone()).collect::<Vec<_>>();
    let page = w.rows(&t, &q).unwrap();
    assert_eq!(page.rows.len(), 1);
    assert_eq!(
        values(&page.totals),
        [5., 1., 4., -1., 4., 7., 1.75, 7.].map(Value::Number)
    );
    q.within = vec![Filter {
        field: twice.clone(),
        matches: Match::Above(Number(0.)),
    }];
    q.sorts = [twice.clone(), amount.clone()]
        .map(|field| Sort {
            field,
            descending: true,
        })
        .into();
    q.totals = vec![FieldTotal {
        field: twice.clone(),
        total: Total::Sum,
    }];
    let page = w.rows(&t, &q).unwrap();
    assert_eq!(page.rows[0].id, ids[1]);
    assert_eq!(page.count, 3);
    assert_eq!(values(&page.totals), [Value::Number(16.)]);
    let groups = w.groups(&t, &q, &twice).unwrap().groups;
    assert_eq!(
        groups
            .iter()
            .map(|g| (&g.value, g.count, g.rows.len(), &g.totals[0].1))
            .collect::<Vec<_>>(),
        [
            (&Number(4.), 2, 1, &Value::Number(8.)),
            (&Number(8.), 1, 1, &Value::Number(8.))
        ]
    );
    q.within = vec![Filter {
        field: amount,
        matches: Match::Below(Number(-1.)),
    }];
    assert_eq!(values(&w.rows(&t, &q).unwrap().totals), [Value::Blank]);
}

#[test]
fn totals_preserve_first_seen_order_for_case_ties_in_a_count_only_query() {
    use liquid_core::{FieldTotal, Total};
    let (mut w, t) = sheet();
    let label = field(&mut w, &t, "Label", Kind::Text);
    let order = field(&mut w, &t, "Order", Kind::Number);
    let ids = texts(&mut w, &t, &label, ["a", "A"].map(String::from));
    for (id, n) in ids.iter().zip([2., 1.]) {
        set_cell(&mut w, &t, id, &order, Number(n));
    }
    let mut q = all();
    q.limit = 0;
    q.sorts.push(Sort {
        field: order.clone(),
        descending: false,
    });
    let before = w.groups(&t, &q, &label).unwrap().groups;
    q.totals.push(FieldTotal {
        field: order,
        total: Total::Sum,
    });
    let after = w.groups(&t, &q, &label).unwrap().groups;
    assert!(
        before
            .iter()
            .map(|g| &g.value)
            .eq(after.iter().map(|g| &g.value))
    );
}

#[test]
fn empty_and_calendar_groups_total_their_own_rows_before_paging() {
    use liquid_core::{FieldTotal, GroupUnit, Total, Value};
    let (mut w, t) = sheet();
    let day = field(&mut w, &t, "Day", Kind::Date);
    let amount = field(&mut w, &t, "Amount", Kind::Number);
    for (date, n) in [
        (None, 7.),
        (Some("2025-01-08"), 2.),
        (Some("2025-01-06"), 3.),
    ] {
        let id = row(&mut w, &t);
        if let Some(date) = date {
            set_cell(&mut w, &t, &id, &day, Date(date.into()));
        }
        set_cell(&mut w, &t, &id, &amount, Number(n));
    }
    let mut q = all();
    q.limit = 1;
    q.totals.push(FieldTotal {
        field: amount,
        total: Total::Sum,
    });
    for (unit, first) in [
        (GroupUnit::Month, "2025-01-01"),
        (GroupUnit::Week, "2025-01-06"),
    ] {
        q.unit = unit;
        let groups = w.groups(&t, &q, &day).unwrap().groups;
        assert_eq!(
            groups
                .iter()
                .map(|g| (&g.value, g.count, &g.totals[0].1))
                .collect::<Vec<_>>(),
            [
                (&Empty, 1, &Value::Number(7.)),
                (&Date(first.into()), 2, &Value::Number(5.))
            ]
        );
    }
}

#[test]
fn date_groups_cross_calendar_years_and_search_uses_option_names() {
    use liquid_core::GroupUnit;
    let (mut w, t) = sheet();
    let day = field(&mut w, &t, "Day", Kind::Date);
    let status = field(&mut w, &t, "Status", Kind::Select);
    let open = option(&mut w, &t, &status, "In Progress");
    let done = option(&mut w, &t, &status, "Done");
    let ids = ["2025-01-01", "2024-12-30", "2025-01-06"].map(|date| {
        let id = row(&mut w, &t);
        set_cell(&mut w, &t, &id, &day, Date(date.into()));
        set_cell(
            &mut w,
            &t,
            &id,
            &status,
            Select(if date.ends_with("06") {
                done.clone()
            } else {
                open.clone()
            }),
        );
        id
    });
    let mut q = all();
    q.filters = vec![Filter {
        field: day.clone(),
        matches: Match::Between("2024-12-30".into(), "2025-01-06".into()),
    }];
    for (unit, expected) in [
        (
            GroupUnit::Day,
            vec![("2024-12-30", 1), ("2025-01-01", 1), ("2025-01-06", 1)],
        ),
        (GroupUnit::Week, vec![("2024-12-30", 2), ("2025-01-06", 1)]),
        (GroupUnit::Month, vec![("2024-12-01", 1), ("2025-01-01", 2)]),
    ] {
        q.unit = unit;
        assert_eq!(
            w.groups(&t, &q, &day)
                .unwrap()
                .groups
                .into_iter()
                .map(|g| (g.value, g.count))
                .collect::<Vec<_>>(),
            expected
                .into_iter()
                .map(|(d, n)| (Date(d.into()), n))
                .collect::<Vec<_>>()
        );
    }
    q.search = Some("pRoGrEsS".into());
    q.sorts = vec![Sort {
        field: day,
        descending: false,
    }];
    let groups = w.groups(&t, &q, &status).unwrap().groups;
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].value, Select(open));
    assert_eq!(
        groups[0].rows.iter().map(|r| &r.id).collect::<Vec<_>>(),
        [&ids[1], &ids[0]]
    );
    assert_eq!(
        (groups[1].value.clone(), groups[1].count),
        (Select(done), 0)
    );
}

#[test]
fn rows_group_by_what_a_formula_gives_and_each_group_reads_its_own_rows() {
    let (mut w, _, page) = private_page("Budget");
    let (t, view) = table(&mut w, &page, "Expenses");
    let tab = w.view(&page, &view).unwrap().unwrap().tabs[0].id.clone();
    let amount = field(&mut w, &t, "Amount", Kind::Number);
    let day = field(&mut w, &t, "Day", Kind::Date);
    let result = field(&mut w, &t, "Result", Kind::Formula);
    for (number, date) in [
        (Some(0.), Some("2026-11-02")),
        (Some(-3.), Some("2026-11-01")),
        (Some(4.), Some("2026-11-02")),
        (None, None),
    ] {
        let id = row(&mut w, &t);
        if let Some(number) = number {
            set_cell(&mut w, &t, &id, &amount, Number(number));
        }
        if let Some(date) = date {
            set_cell(&mut w, &t, &id, &day, Date(date.into()));
        }
    }
    let group = SetTabGroup {
        page: page.clone(),
        view: view.clone(),
        tab: tab.clone(),
        group: Some(result.clone()),
    };
    apply(&mut w, group).unwrap();
    let text = |text: &str| Text(text.into());
    let blank = format!("ISBLANK({{{amount}}})");
    for (formula, expected) in [
        (
            format!("IF({blank}, 0, {{{amount}}} * -1)"),
            vec![(Number(-4.), 1), (Number(0.), 2), (Number(3.), 1)],
        ),
        (
            format!("IF({blank}, \"\", IF({{{amount}}} > 0, \"high\", \"low\"))"),
            vec![(Empty, 1), (text("high"), 1), (text("low"), 2)],
        ),
        (
            format!("IF({blank}, \"\", {{{amount}}} > 0)"),
            vec![(Empty, 1), (Checkbox(false), 2), (Checkbox(true), 1)],
        ),
        (
            format!("10 / {{{amount}}}"),
            vec![(Empty, 2), (Number(-10. / 3.), 1), (Number(2.5), 1)],
        ),
        (
            format!("{{{day}}}"),
            vec![(Empty, 1), (text("2026-11-01"), 1), (text("2026-11-02"), 2)],
        ),
    ] {
        let set = SetFieldFormula {
            block: t.clone(),
            field: result.clone(),
            formula: formula.clone(),
        };
        apply(&mut w, set).unwrap();
        let groups = w.groups(&t, &all(), &result).unwrap().groups;
        let found: Vec<_> = groups.iter().map(|g| (g.value.clone(), g.count)).collect();
        assert_eq!(found, expected, "{formula}");
        for (value, count) in found {
            let held = vec![Filter {
                field: result.clone(),
                matches: match value.clone() {
                    Empty => Match::Empty,
                    value => Match::Is(value),
                },
            }];
            let kept = SetTabFilter {
                page: page.clone(),
                view: view.clone(),
                tab: tab.clone(),
                filters: held.clone(),
            };
            assert_eq!(apply(&mut w, kept).err(), None, "{formula}: {value:?}");
            for (within, filters) in [(held.clone(), Vec::new()), (Vec::new(), held)] {
                let query = RowQuery {
                    within,
                    filters,
                    ..all()
                };
                let rows = w.rows(&t, &query).unwrap();
                assert_eq!(rows.count, count, "{formula}: {value:?}");
            }
        }
    }
}

#[test]
fn a_use_offered_for_a_kind_of_field_is_accepted_and_one_not_offered_is_refused() {
    let mut uses: Vec<FieldUse> = Vec::new();
    for known in Kind::ALL.iter().flat_map(|kind| kind.uses()) {
        if !uses.contains(known) {
            uses.push(*known);
        }
    }
    uses.sort_by_key(|wanted| *wanted == FieldUse::Convert);
    for kind in Kind::ALL {
        let (mut w, _, page) = private_page("Budget");
        let (t, view) = table(&mut w, &page, "Expenses");
        let tab = w.view(&page, &view).unwrap().unwrap().tabs[0].id.clone();
        let name = w.database(&t).unwrap().unwrap().fields[0].id.clone();
        let done = field(&mut w, &t, "Done", Kind::Checkbox);
        let used = match kind {
            Kind::Id => give_ids(&mut w, &t, "EX"),
            kind => field(&mut w, &t, "Used", kind),
        };
        let value = match kind {
            Kind::Number => Number(1.),
            Kind::Select => Select(option(&mut w, &t, &used, "Food")),
            Kind::Date => Date("2026-11-01".into()),
            Kind::Checkbox => Checkbox(true),
            Kind::Link | Kind::File => Empty,
            _ => Text("Rent".into()),
        };
        let first = row(&mut w, &t);
        let board = chart_block(&mut w, &page);
        let filled = Filter {
            field: used.clone(),
            matches: Match::NotEmpty,
        };
        let automation = |trigger: Trigger, conditions: &[Filter], act: Step| CreateAutomation {
            setup: Box::new(AutomationSetup {
                name: "Uses".into(),
                trigger: Some(trigger),
                conditions: conditions.to_vec(),
                steps: vec![act.into()],
                outside: false,
            }),
        };
        let added = || Trigger::RowAdded(t.clone());
        let told = || Step::Notify {
            message: "Used".into(),
        };
        let filling = |read: &FieldId, fill: &FieldId| {
            Step::Fill(Box::new(Fill {
                read: vec![read.clone()],
                fill: vec![fill.clone()],
                instruction: String::new(),
                like: 0,
                unsure: Unsure::default(),
            }))
        };
        let drawn = |setup: ChartSetup| SetChart {
            page: page.clone(),
            block: board.clone(),
            setup: ChartSetup {
                kind: ChartKind::Bar,
                source: Some(ChartSource::Table(t.clone())),
                ..setup
            },
        };
        for wanted in &uses {
            let mutation = match wanted {
                FieldUse::Group => SetTabGroup {
                    page: page.clone(),
                    view: view.clone(),
                    tab: tab.clone(),
                    group: Some(used.clone()),
                },
                FieldUse::Sort => SetTabSort {
                    page: page.clone(),
                    view: view.clone(),
                    tab: tab.clone(),
                    sorts: vec![Sort {
                        field: used.clone(),
                        descending: false,
                    }],
                },
                FieldUse::Filter => SetTabFilter {
                    page: page.clone(),
                    view: view.clone(),
                    tab: tab.clone(),
                    filters: vec![filled.clone()],
                },
                FieldUse::Sum => drawn(ChartSetup {
                    value: ChartValue::Sum(used.clone()),
                    ..Default::default()
                }),
                FieldUse::ChartGroup => drawn(ChartSetup {
                    group: Some(used.clone()),
                    ..Default::default()
                }),
                FieldUse::OverTime => drawn(ChartSetup {
                    filters: vec![filled.clone()],
                    over_time: true,
                    ..Default::default()
                }),
                FieldUse::Watch => {
                    let changed = Trigger::FieldChanged(t.clone(), used.clone());
                    automation(changed, &[], told())
                }
                FieldUse::Condition => automation(added(), std::slice::from_ref(&filled), told()),
                FieldUse::Set => {
                    let (field, value) = (used.clone(), value.clone());
                    automation(added(), &[], Step::Set { field, value })
                }
                FieldUse::Copy => {
                    let cells = vec![(used.clone(), CellInput::Trigger(used.clone()))];
                    let table = t.clone();
                    automation(added(), &[], Step::AddRow { table, cells })
                }
                FieldUse::Read => automation(added(), &[], filling(&used, &done)),
                FieldUse::Fill => automation(added(), &[], filling(&name, &used)),
                FieldUse::Write => SetCell {
                    block: t.clone(),
                    row: first.clone(),
                    field: used.clone(),
                    value: value.clone(),
                },
                FieldUse::Convert => SetFieldKind {
                    block: t.clone(),
                    field: used.clone(),
                    kind: match kind {
                        Kind::Text => Kind::Number,
                        _ => Kind::Text,
                    },
                    several: false,
                },
            };
            let total = (*wanted == FieldUse::Sum).then(|| SetTabTotal {
                page: page.clone(),
                view: view.clone(),
                tab: tab.clone(),
                field: used.clone(),
                total: Some(Total::Sum),
            });
            for mutation in [Some(mutation), total].into_iter().flatten() {
                let taken = apply(&mut w, mutation).err();
                let what = format!("{wanted:?} of {kind:?}: {taken:?}");
                match (wanted, kind) {
                    _ if kind.serves(*wanted) => {
                        assert!(matches!(taken, None | Some(Error::NoChange)), "{what}");
                    }
                    (FieldUse::Copy, Kind::Link)
                    | (FieldUse::Filter | FieldUse::Condition | FieldUse::Set, _) => {}
                    _ => assert_eq!(taken, Some(Error::WrongKind), "{what}"),
                }
            }
        }
    }
}
