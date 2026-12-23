use liquid_core::{
    Cell, FieldKind, FieldTotal, Filter, Match, Mutation, RowQuery, Sort, Total, Value,
};

use crate::common::*;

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
