use liquid_core::{Cell, Error, FieldKind, Mutation, Place};

use super::entries;
use crate::common::*;

#[test]
fn titles_name_the_area_table_and_rows_that_changed() {
    let mut workspace = workspace();
    let area = area(&mut workspace, "Home");
    let page = page(&mut workspace, &area, "Budget");
    let mut expected = Vec::new();
    let mut step = |workspace: &mut Workspace, mutation: Mutation, title: &str| {
        let shown = format!("{mutation:?}");
        let applied =
            apply(workspace, mutation).unwrap_or_else(|error| panic!("{shown}: {error:?}"));
        expected.push((title.to_owned(), applied.action));
    };
    step(
        &mut workspace,
        Mutation::RenameArea {
            area: area.clone(),
            name: "House".into(),
        },
        "Renamed an area to “House”",
    );
    step(
        &mut workspace,
        Mutation::SetWorkspaceIcon {
            icon: "🏠".into()
        },
        "Changed the icon of the Workspace",
    );
    assert_eq!(
        apply(
            &mut workspace,
            Mutation::SetPageIcon {
                page: page.clone(),
                icon: "x".repeat(65),
            },
        ),
        Err(Error::TooLong)
    );
    step(
        &mut workspace,
        Mutation::SetPageIcon {
            page: page.clone(),
            icon: "💶".into(),
        },
        "Changed the icon of “Budget”",
    );
    let (table, view) = table(&mut workspace, &page, "Costs");
    let paid = field(&mut workspace, &table, "Paid", FieldKind::Checkbox);
    let due = field(&mut workspace, &table, "Due", FieldKind::Date);
    let (first, second) = (row(&mut workspace, &table), row(&mut workspace, &table));
    step(
        &mut workspace,
        Mutation::RenameDatabase {
            block: table.clone(),
            name: "Spend".into(),
        },
        "Renamed a Table to “Spend”",
    );
    step(
        &mut workspace,
        Mutation::SetTableIcon {
            block: table.clone(),
            icon: "🧾".into(),
        },
        "Changed the icon of “Spend”",
    );
    step(
        &mut workspace,
        Mutation::SetCells {
            block: table.clone(),
            row: second.clone(),
            cells: vec![
                (paid, Cell::Checkbox(true)),
                (due, Cell::Date("2026-12-01".into())),
            ],
        },
        "Changed cells of “Spend”",
    );
    step(
        &mut workspace,
        place_row(&table, &second, Place::First),
        "Moved a row of “Spend”",
    );
    let rows = workspace.rows(&table, &all()).unwrap().rows;
    assert_eq!(
        rows.iter().map(|row| &row.id).collect::<Vec<_>>(),
        [&second, &first]
    );
    step(
        &mut workspace,
        Mutation::DuplicateTable {
            page,
            after: Some(view),
            table,
            name: "Spend copy".into(),
            tabs: Vec::new(),
            id: None,
        },
        "Duplicated the Table “Spend”",
    );
    let changed = |workspace: &mut Workspace, title: &str| {
        let (_, action) = expected.iter().find(|(made, _)| made == title).unwrap();
        workspace
            .changes(std::slice::from_ref(action))
            .unwrap()
            .into_iter()
            .map(|change| (change.kind, change.before, change.place.row.is_some()))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        changed(&mut workspace, "Renamed an area to “House”"),
        [("Area".to_owned(), Some("Home".to_owned()), false)]
    );
    assert_eq!(
        changed(&mut workspace, "Renamed a Table to “Spend”"),
        [("Table".to_owned(), Some("Costs".to_owned()), false)]
    );
    assert!(
        changed(&mut workspace, "Changed cells of “Spend”")
            .iter()
            .all(|(_, _, in_row)| *in_row)
    );
    let mut titles: Vec<String> = entries(&mut workspace)
        .into_iter()
        .map(|entry| entry.title)
        .filter(|title| expected.iter().any(|(made, _)| made == title))
        .collect();
    titles.reverse();
    let expected: Vec<String> = expected.into_iter().map(|(title, _)| title).collect();
    assert_eq!(titles, expected);
}
