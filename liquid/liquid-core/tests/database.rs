use crate::common;

use Cell::{Checkbox, Date, Empty, Number, Select, Text};
use FieldKind as Kind;
use common::*;
use liquid_core::{
    BlockId, Cell, Error, FieldChange, FieldId, FieldKind, Filter, MAX_FILTER_TEXT, Match,
    Mutation::*, NumberStyle, OptionId, Origin, Place, RowChange, RowId, Sort, TableChange,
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
        .map(|value| filled_row(w, block, field, Text(value)))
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
        apply(&mut w, kind_change(&t, &f, Kind::Number)).unwrap();
        assert_eq!(cells(&mut w, &t, &f, vec![]), expected);
    }
}

#[test]
fn a_person_changes_a_field_to_what_its_texts_say_in_their_region() {
    let some =
        |texts: &[&str]| -> Vec<Cell> { texts.iter().map(|it| Text((*it).into())).collect() };
    let euro = NumberStyle::Currency("EUR".into());
    let day = |day: &str| Date(day.into());
    let plain = NumberStyle::Plain;
    let cases = [
        (
            Kind::Text,
            some(&["1.234,5", "1.234", "none", ""]),
            Kind::Number,
            (
                plain.clone(),
                vec![Number(1234.5), Number(1234.), Text("none".into()), Empty],
            ),
        ),
        (
            Kind::Text,
            some(&["€3,50", "€4,00"]),
            Kind::Number,
            (euro, vec![Number(3.5), Number(4.)]),
        ),
        (
            Kind::Text,
            some(&["€3,50", "$4", "5"]),
            Kind::Number,
            (
                plain.clone(),
                vec![Text("€3,50".into()), Text("$4".into()), Number(5.)],
            ),
        ),
        (
            Kind::Text,
            some(&["03.04.2026", "2026-04-05", "soon"]),
            Kind::Date,
            (
                plain.clone(),
                vec![day("2026-04-03"), day("2026-04-05"), Text("soon".into())],
            ),
        ),
        (
            Kind::Text,
            some(&["ja", "nein", "x", "maybe"]),
            Kind::Checkbox,
            (
                plain.clone(),
                vec![
                    Checkbox(true),
                    Checkbox(false),
                    Checkbox(true),
                    Text("maybe".into()),
                ],
            ),
        ),
        (
            Kind::Number,
            vec![Number(1.234), Number(0.)],
            Kind::Text,
            (plain.clone(), some(&["1,234", "0"])),
        ),
        (
            Kind::Number,
            vec![Number(3.), Number(0.)],
            Kind::Checkbox,
            (plain.clone(), vec![Checkbox(true), Checkbox(false)]),
        ),
        (
            Kind::Checkbox,
            vec![Checkbox(true), Checkbox(false)],
            Kind::Number,
            (plain, vec![Number(1.), Empty]),
        ),
    ];
    for (from, given, to, (style, wanted)) in cases {
        let (mut w, t) = sheet();
        let f = field(&mut w, &t, "Value", from);
        for value in &given {
            filled_row(&mut w, &t, &f, value.clone());
        }
        let told = w.conversion(&t, &f, (to, false), &german()).unwrap();
        w.convert_field(owner(), Origin::Ui, &t, &f, ((to, false), None), &german())
            .unwrap();
        let made = cells(&mut w, &t, &f, vec![]);
        assert_eq!(made, wanted, "{given:?} to {to:?}");
        let texts = made.iter().filter(|cell| matches!(cell, Text(_)));
        let texts = if to == Kind::Text { 0 } else { texts.count() };
        assert_eq!(told.values - told.fitting, texts, "{given:?} to {to:?}");
        let turned = w.database(&t).unwrap().unwrap().fields[1].clone();
        assert_eq!((turned.kind, turned.format.style), (to, style));
        let entry = entries(&mut w).remove(0);
        assert!(
            entry.title.starts_with("Changed the fields of "),
            "{}",
            entry.title
        );
        w.undo(&owner()).unwrap();
        let back = w.database(&t).unwrap().unwrap().fields[1].kind;
        assert_eq!((back, cells(&mut w, &t, &f, vec![])), (from, given));
    }
}

#[test]
fn a_field_changes_its_kind_only_with_every_value_it_holds() {
    let (mut w, t) = sheet();
    let f = field(&mut w, &t, "Value", Kind::Text);
    let rows = texts(&mut w, &t, &f, ["5", "6"].map(String::from));
    let turn = |rows: &[RowId]| ChangeTables {
        tables: vec![TableChange {
            fields: vec![FieldChange {
                found: false,
                ..field_change(&f, "Value", Kind::Number)
            }],
            rows: rows
                .iter()
                .map(|row| RowChange::of(row.clone(), vec![(f.clone(), Number(5.))]))
                .collect(),
            ..TableChange::of(t.clone())
        }],
    };
    assert_eq!(apply(&mut w, turn(&rows[..1])), Err(Error::WrongKind));
    assert_eq!(
        cells(&mut w, &t, &f, vec![]),
        [Text("5".into()), Text("6".into())]
    );
    apply(&mut w, turn(&rows)).unwrap();
    assert_eq!(cells(&mut w, &t, &f, vec![]), [Number(5.), Number(5.)]);
}

#[test]
fn a_conversion_tells_which_values_do_not_fit_before_it_is_made() {
    let (mut w, t) = sheet();
    let f = field(&mut w, &t, "Points", Kind::Text);
    let points = ["1,200", "big", "3", "", "big", "2-3", "?", "many"].map(String::from);
    texts(&mut w, &t, &f, points.clone());
    let told = w
        .conversion(&t, &f, (Kind::Number, false), &german())
        .unwrap();
    assert_eq!((told.values, told.fitting), (7, 2));
    assert_eq!(told.kept, ["big", "2-3", "?"]);
    let told = w
        .conversion(&t, &f, (Kind::Select, false), &german())
        .unwrap();
    assert_eq!((told.values, told.fitting, told.kept.len()), (7, 7, 0));
    assert_eq!(
        w.conversion(&t, &f, (Kind::Link, false), &german())
            .unwrap_err(),
        Error::WrongKind
    );
    let kept = &w.database(&t).unwrap().unwrap().fields[1];
    assert_eq!(
        (&kept.id, kept.kind, kept.options.len()),
        (&f, Kind::Text, 0)
    );
    let held = cells(&mut w, &t, &f, vec![]);
    assert_eq!(held, points.map(Text));

    let turn = SetFieldKind {
        block: t.clone(),
        field: f.clone(),
        kind: Kind::Number,
        several: false,
    };
    apply(&mut w, turn).unwrap();
    assert_eq!(w.groups(&t, &all(), &f).unwrap().groups.len(), 3);

    let many = field(&mut w, &t, "Many", Kind::Text);
    let values = (0..=500).map(|nth| format!("value {nth}"));
    texts(&mut w, &t, &many, values);
    let told = w.conversion(&t, &many, (Kind::Select, false), &german());
    assert_eq!(told.unwrap_err(), Error::TooMany);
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
        let added = filled_row(&mut w, &t, &f, value);
        let clear = cell_change(&t, &added, &f, Empty);
        let cleared = apply(&mut w, clear).unwrap().action;
        apply(&mut w, kind_change(&t, &f, to)).unwrap();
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
fn select_options_preserve_identity_across_rename_and_convert_back_by_name() {
    let (mut w, t) = sheet();
    let label = field(&mut w, &t, "Label", Kind::Text);
    texts(
        &mut w,
        &t,
        &label,
        ["Home", "Food", "Home"].map(String::from),
    );
    let convert = |kind| kind_change(&t, &label, kind);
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
        let sort = SetTab {
            target: (page.clone(), view).into(),
            tab,
            change: tab_change(|it| {
                it.sorts = Some(vec![Sort {
                    field,
                    descending: false,
                }])
            }),
        };
        assert_eq!(apply(&mut w, sort), Err(Error::WrongKind));
    }
    let mut filter = |field: &FieldId, matches| {
        apply(
            &mut w,
            SetTab {
                target: (page.clone(), view.clone()).into(),
                tab: tab.clone(),
                change: tab_change(|it| {
                    it.filters = Some(vec![Filter {
                        field: field.clone(),
                        matches,
                    }])
                }),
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
fn rows_keep_their_cells_through_moves_deletion_and_conversion() {
    let (mut w, t) = sheet();
    let f = field(&mut w, &t, "Amount", Kind::Text);
    let ids = texts(&mut w, &t, &f, (0..200).map(|i| i.to_string()));
    apply(
        &mut w,
        place_row(&t, &ids[0], Place::After(ids[199].clone())),
    )
    .unwrap();
    apply(&mut w, row_removal(&t, &ids[100])).unwrap();
    apply(&mut w, kind_change(&t, &f, Kind::Number)).unwrap();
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
        formula_change(&t, &twice, &format!("{{{amount}}} * 2")),
    )
    .unwrap();
    let ids = [2., 4., 2., -1.].map(|n| filled_row(&mut w, &t, &amount, Number(n)));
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
    q.within = vec![filter(&twice, Match::Above(Number(0.)))];
    q.sorts = [twice.clone(), amount.clone()]
        .map(|field| sorted_by(&field, true))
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
    q.within = vec![filter(&amount, Match::Below(Number(-1.)))];
    assert_eq!(values(&w.rows(&t, &q).unwrap().totals), [Value::Blank]);

    let day = field(&mut w, &t, "Day", Kind::Date);
    for id in &ids {
        set_cell(&mut w, &t, id, &day, Date("2025-01-08".into()));
    }
    q.within = Vec::new();
    let groups = w.groups(&t, &q, &day).unwrap().groups;
    let dated = groups.iter().find(|g| g.value != Empty).unwrap();
    assert_eq!((dated.count, &dated.totals[0].1), (4, &Value::Number(14.)));
    q.limit = 0;
    let bare = w.groups(&t, &q, &day).unwrap().groups;
    assert!(
        bare.iter()
            .map(|g| &g.value)
            .eq(groups.iter().map(|g| &g.value))
    );
}

#[test]
fn untouched_checkboxes_are_false_in_rows_and_ranges() {
    use liquid_core::{FieldTotal, Total, Value};
    let (mut w, t) = sheet();
    let paid = field(&mut w, &t, "Paid", Kind::Checkbox);
    let due = field(&mut w, &t, "Due", Kind::Formula);
    set_formula(
        &mut w,
        &t,
        &due,
        &format!("AND({{{paid}}}=FALSE,NOT(AND(TRUE,{{{paid}}})))"),
    );
    row(&mut w, &t);
    let mut q = all();
    q.totals.push(FieldTotal {
        field: paid.clone(),
        total: Total::Formula(format!("COUNTIF({{{paid}}},FALSE)")),
    });
    let page = w.rows(&t, &q).unwrap();
    assert_eq!(page.rows[0].computed, [(due, Value::Bool(true))]);
    assert_eq!(page.totals[0].1, Value::Number(1.));
}

#[test]
fn footer_emptiness_agrees_with_formula_filters() {
    use liquid_core::{FieldTotal, Total, Value};
    let (mut w, t) = sheet();
    let n = field(&mut w, &t, "Number", Kind::Number);
    let f = field(&mut w, &t, "Result", Kind::Formula);
    set_formula(&mut w, &t, &f, &format!(r#"IF({{{n}}}<0,"",1/{{{n}}})"#));
    for x in [-1., 0., 1.] {
        filled_row(&mut w, &t, &n, Number(x));
    }
    for (total, wanted) in [
        (Total::Empty, Match::Empty),
        (Total::Filled, Match::NotEmpty),
    ] {
        let mut q = all();
        q.totals.push(FieldTotal {
            field: f.clone(),
            total,
        });
        assert_eq!(w.rows(&t, &q).unwrap().totals[0].1, Value::Number(1.));
        q.filters.push(filter(&f, wanted));
        assert_eq!(w.rows(&t, &q).unwrap().count, 1);
    }
}

#[test]
fn direct_links_follow_visible_titles_in_order() {
    use liquid_core::{FieldTotal, Total, Value};
    let (mut w, area, page) = private_page("Sales");
    let (people, title) = titled_table(&mut w, &area, "People");
    let [a, b] = ["Ada", "Bob, Jr."].map(|s| filled_row(&mut w, &people, &title, Text(s.into())));
    let t = table(&mut w, &page, "Orders").0;
    let link = field(&mut w, &t, "Buyers", Kind::Link);
    set_field_link(&mut w, &t, &link, &people);
    let names = field(&mut w, &t, "Names", Kind::Formula);
    set_formula(
        &mut w,
        &t,
        &names,
        &format!("IF(ISBLANK({{{link}}}),\"none\",{{{link}}})"),
    );
    filled_row(&mut w, &t, &link, Cell::Links(vec![b.clone(), a.clone()]));
    row(&mut w, &t);
    let mut q = all();
    q.totals.push(FieldTotal {
        field: link.clone(),
        total: Total::Formula(format!("COUNTA({{{link}}})")),
    });
    let read = |w: &mut Workspace| w.rows(&t, &q).unwrap();
    let first = read(&mut w);
    let used = liquid_core::Used::Table(people.clone());
    assert!(first.uses.contains(&used));
    let shown = |name: &str| [(names.clone(), Value::Text(name.into()))];
    assert_eq!(first.rows[0].computed, shown(r#""Bob, Jr.", Ada"#));
    assert_eq!(first.rows[1].computed, shown("none"));
    assert_eq!(first.totals[0].1, Value::Number(1.));
    let block = section(&mut w, &page, None, "").0;
    let value = liquid_core::SectionEdit::Value {
        at: 1,
        formula: format!("INDEX({{{t}.{link}}},1)"),
    };
    apply(&mut w, section_edit(&page, &block, value)).unwrap();
    set_cell(&mut w, &people, &a, &title, Text("Eve".into()));
    assert_eq!(
        paragraphs(&mut w, &page, &block).unwrap().concat(),
        r#""Bob, Jr.", Eve"#
    );
    apply(&mut w, row_removal(&people, &b)).unwrap();
    assert_eq!(read(&mut w).rows[0].computed, shown("Eve"));
}

#[test]
fn sort_keeps_unchecked_rows_together() {
    let (mut w, t) = sheet();
    let paid = field(&mut w, &t, "Paid", Kind::Checkbox);
    let a = filled_row(&mut w, &t, &paid, Checkbox(true));
    let b = filled_row(&mut w, &t, &paid, Checkbox(true));
    set_cell(&mut w, &t, &a, &paid, Checkbox(false));
    let mut q = all();
    q.sorts.push(sorted_by(&paid, false));
    assert_eq!(w.row_ids(&t, &q).unwrap(), [a.clone(), b.clone()]);
    let c = row(&mut w, &t);
    assert_eq!(w.row_ids(&t, &q).unwrap(), [a, c, b]);
}
