use liquid_core::{
    Cell, FieldKind, FieldTotal, Filter, Match, MemoryStore, Mutation, RowQuery, Sort, Template,
    Total, Value,
};
use serde_json::json;

use crate::common::*;

#[test]
fn a_new_table_takes_the_whole_title_typed_into_its_view_and_later_keeps_its_name() {
    let (mut workspace, _, page) = private_page("Trips");
    let (table, view) = table(&mut workspace, &page, "");
    let named = |workspace: &mut Workspace, title: &str| {
        let rename = Mutation::RenameView {
            page: page.clone(),
            view: view.clone(),
            title: title.into(),
        };
        apply(workspace, rename).unwrap();
        workspace.database(&table).unwrap().unwrap().name
    };
    for title in ["O", "Oa", "Oak"] {
        assert_eq!(named(&mut workspace, title), title);
    }
    row(&mut workspace, &table);
    for title in ["Oa", "Oak", "Oaks"] {
        assert_eq!(named(&mut workspace, title), "Oak", "{title}");
    }
}

#[test]
fn a_table_renamed_by_hand_here_or_on_a_second_device_no_longer_follows_its_view() {
    for second_device in [false, true] {
        let (mut here, _, page) = private_page("Trips");
        let (table, view) = table(&mut here, &page, "");
        let titled = |title: &str| Mutation::RenameView {
            page: page.clone(),
            view: view.clone(),
            title: title.into(),
        };
        let forest = Mutation::RenameDatabase {
            block: table.clone(),
            name: "Forest".into(),
        };
        apply(&mut here, titled("Oak")).unwrap();
        if second_device {
            let store = here.replace_store(MemoryStore::default());
            let mut there = Workspace::open(store.clone()).unwrap();
            here.replace_store(store);
            apply(&mut there, forest).unwrap();
            receive(&mut here, &mut there, &liquid_core::Document::Workspace);
        } else {
            apply(&mut here, forest).unwrap();
        }
        apply(&mut here, titled("Oaks")).unwrap();
        let name = here.database(&table).unwrap().unwrap().name;
        assert_eq!(name, "Forest", "second device: {second_device}");
    }
}

#[test]
fn rows_sort_filter_group_and_total_by_a_formula_like_by_a_stored_field() {
    let (mut workspace, _, page) = private_page("Trips");
    let (table, _) = table(&mut workspace, &page, "Costs");
    let name = field(&mut workspace, &table, "Trip", FieldKind::Text);
    let cost = field(&mut workspace, &table, "Cost", FieldKind::Number);
    let double = field(&mut workspace, &table, "Double", FieldKind::Formula);
    let booked = field(&mut workspace, &table, "Booked", FieldKind::Checkbox);
    apply(
        &mut workspace,
        Mutation::SetFieldFormula {
            block: table.clone(),
            field: double.clone(),
            formula: format!("{{{cost}}} * 2"),
        },
    )
    .unwrap();
    for (trip, amount) in [("Lisbon", 300.0), ("Porto", 100.0), ("Faro", 200.0)] {
        let row = row(&mut workspace, &table);
        set_cell(&mut workspace, &table, &row, &name, Cell::Text(trip.into()));
        set_cell(&mut workspace, &table, &row, &cost, Cell::Number(amount));
        set_cell(
            &mut workspace,
            &table,
            &row,
            &booked,
            Cell::Checkbox(trip == "Lisbon"),
        );
    }
    let export = workspace.export_markdown(&page, false).unwrap().files[0]
        .text
        .clone();
    let lisbon = export.lines().find(|line| line.contains("Lisbon")).unwrap();
    assert!(lisbon.ends_with("| 300 | 600 | x |"), "{export}");
    let sum = |field: &liquid_core::FieldId| FieldTotal {
        field: field.clone(),
        total: Total::Sum,
    };
    let trips = |rows: &[liquid_core::Row]| -> Vec<String> {
        rows.iter()
            .map(|row| match row.cell(&name) {
                Some(Cell::Text(text)) => text.clone(),
                other => format!("{other:?}"),
            })
            .collect()
    };

    let by_double = RowQuery {
        sorts: vec![Sort {
            field: double.clone(),
            descending: false,
        }],
        totals: vec![sum(&double)],
        ..all()
    };
    let sorted = workspace.rows(&table, &by_double).unwrap();
    assert_eq!(trips(&sorted.rows), ["Porto", "Faro", "Lisbon"]);
    assert_eq!(sorted.totals, [(double.clone(), Value::Number(1200.0))]);

    let above = RowQuery {
        filters: vec![Filter {
            field: double.clone(),
            matches: Match::Above(Cell::Number(300.0)),
        }],
        start: 1,
        ..by_double.clone()
    };
    let filtered = workspace.rows(&table, &above).unwrap();
    assert_eq!(
        (filtered.count, trips(&filtered.rows)),
        (2, vec!["Lisbon".into()])
    );

    let stored = RowQuery {
        totals: vec![sum(&cost)],
        ..all()
    };
    assert_eq!(
        workspace.rows(&table, &stored).unwrap().totals,
        [(cost.clone(), Value::Number(600.0))]
    );
    for grouped_by in [&double, &name] {
        let groups = workspace
            .groups(&table, &stored, grouped_by)
            .unwrap()
            .groups;
        assert_eq!(groups.len(), 3);
        let mut totals: Vec<_> = groups
            .iter()
            .map(|group| (group.count, group.totals.clone()))
            .collect();
        totals.sort_by(|a, b| format!("{a:?}").cmp(&format!("{b:?}")));
        assert_eq!(
            totals,
            [100.0, 200.0, 300.0].map(|amount| (1, vec![(cost.clone(), Value::Number(amount))]))
        );
    }
}

#[test]
fn a_formula_counts_as_the_number_it_shows() {
    let (mut w, _, page) = private_page("Trips");
    let (table, _) = table(&mut w, &page, "Costs");
    let cost = field(&mut w, &table, "Cost", FieldKind::Number);
    let more = field(&mut w, &table, "More", FieldKind::Formula);
    let formula = Mutation::SetFieldFormula {
        block: table.clone(),
        field: more.clone(),
        formula: format!("{{{cost}}} + 0.1"),
    };
    apply(&mut w, formula).unwrap();
    for amount in [0.2, 0.2, 0.7] {
        let row = row(&mut w, &table);
        set_cell(&mut w, &table, &row, &cost, Cell::Number(amount));
    }
    let export = w.export_markdown(&page, false).unwrap().files.remove(0);
    let mut count = |matches: Match| {
        let filters = vec![Filter {
            field: more.clone(),
            matches,
        }];
        let query = RowQuery { filters, ..all() };
        w.rows(&table, &query).unwrap().count
    };
    let is = count(Match::Is(Cell::Number(0.3)));
    let above = count(Match::Above(Cell::Number(0.3)));
    let actor = scribe(&mut w, Template::CanView);
    let asked = json!({"table": table.to_string()});
    let (read, _) = w.cli(actor, "table rows", asked).unwrap();
    let markdown = export.text.contains("| 0.2 | 0.3 |");
    let told = &read["rows"][0]["cells"]["More"];
    assert_eq!(
        (markdown, is, above, told),
        (true, 2, 1, &json!(0.3)),
        "{}",
        export.text
    );
}
