use liquid_core::{
    Cell, Created, Error, FieldKind, FieldTotal, GroupUnit, Layout, Mutation, Place, TabSetup,
    Total,
};

use super::entries;
use crate::common::*;

#[test]
fn each_change_is_recorded_under_a_title_naming_what_it_changed() {
    let mut workspace = workspace();
    let area = area(&mut workspace, "Home");
    let page = page(&mut workspace, &area, "Budget");
    let mut expected = Vec::new();
    let mut step = |workspace: &mut Workspace, mutation: Mutation, title: &str| {
        let shown = format!("{mutation:?}");
        let applied =
            apply(workspace, mutation).unwrap_or_else(|error| panic!("{shown}: {error:?}"));
        expected.push((title.to_owned(), applied.action));
        applied.created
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
                (paid.clone(), Cell::Checkbox(true)),
                (due.clone(), Cell::Date("2026-12-01".into())),
            ],
        },
        "Changed cells of “Spend”",
    );
    step(
        &mut workspace,
        Mutation::MoveRow {
            block: table.clone(),
            row: second.clone(),
            place: Place::First,
            group: None,
            from: None,
            sub: None,
        },
        "Moved a row of “Spend”",
    );
    let rows = workspace.rows(&table, &all()).unwrap().rows;
    assert_eq!(
        rows.iter().map(|row| &row.id).collect::<Vec<_>>(),
        [&second, &first]
    );
    let first_tab = workspace.views(&page, 0, usize::MAX).unwrap()[0].tabs[0]
        .id
        .clone();
    let Some(Created::Tab(tab)) = step(
        &mut workspace,
        Mutation::AddTab {
            page: page.clone(),
            view: view.clone(),
            after: None,
            setup: Box::new(TabSetup::of(Layout::Table)),
        },
        "Changed a Block on “Budget”",
    ) else {
        panic!("a tab")
    };
    let tab_changes = [
        Mutation::SetTab {
            page: page.clone(),
            view: view.clone(),
            tab: tab.clone(),
            change: tab_change(|it| it.name = Some("Due soon".into())),
        },
        Mutation::SetTab {
            page: page.clone(),
            view: view.clone(),
            tab: tab.clone(),
            change: tab_change(|it| it.layout = Some(Layout::Board)),
        },
        Mutation::SetTab {
            page: page.clone(),
            view: view.clone(),
            tab: tab.clone(),
            change: tab_change(|it| it.group = Some(Some(due.clone()))),
        },
        Mutation::SetTab {
            page: page.clone(),
            view: view.clone(),
            tab: tab.clone(),
            change: tab_change(|it| it.group_unit = Some(GroupUnit::Week)),
        },
        Mutation::SetTab {
            page: page.clone(),
            view: view.clone(),
            tab: tab.clone(),
            change: tab_change(|it| it.cards = Some(Some(vec![paid.clone()]))),
        },
        Mutation::SetTab {
            page: page.clone(),
            view: view.clone(),
            tab: tab.clone(),
            change: tab_change(|it| it.date = Some(Some(due.clone()))),
        },
        Mutation::SetTab {
            page: page.clone(),
            view: view.clone(),
            tab: tab.clone(),
            change: tab_change(|it| it.week = Some(true)),
        },
        Mutation::SetTab {
            page: page.clone(),
            view: view.clone(),
            tab: tab.clone(),
            change: tab_change(|it| {
                it.folded.set.push(Cell::Empty);
                it.totals.set.push(FieldTotal {
                    field: paid.clone(),
                    total: Total::Filled,
                });
            }),
        },
        Mutation::MoveTab {
            page: page.clone(),
            view: view.clone(),
            tab: tab.clone(),
            after: Some(first_tab.clone()),
        },
    ];
    for change in tab_changes {
        step(&mut workspace, change, "Changed a Block on “Budget”");
    }
    let shown = workspace.views(&page, 0, usize::MAX).unwrap();
    let tabs = &shown.iter().find(|shown| shown.id == view).unwrap().tabs;
    assert_eq!((&tabs[0].id, &tabs[1].id), (&first_tab, &tab));
    assert_eq!(
        tabs[1].setup,
        TabSetup {
            name: "Due soon".into(),
            group: Some(due.clone()),
            group_unit: GroupUnit::Week,
            cards: Some(vec![paid.clone()]),
            date: Some(due),
            week: true,
            totals: vec![FieldTotal {
                field: paid,
                total: Total::Filled,
            }],
            folded: vec![Cell::Empty],
            ..TabSetup::of(Layout::Board)
        }
    );
    step(
        &mut workspace,
        Mutation::DuplicateTable {
            page: page.clone(),
            after: Some(view.clone()),
            table: table.clone(),
            name: "Spend copy".into(),
            tabs: Vec::new(),
            id: None,
        },
        "Duplicated the Table “Spend”",
    );
    let (_, notes) = section(&mut workspace, &page, Some(&view), "Notes");
    let (_, plans) = section(&mut workspace, &page, Some(&notes), "Plans");
    step(
        &mut workspace,
        Mutation::MoveViews {
            page: page.clone(),
            first: plans.clone(),
            last: plans.clone(),
            after: None,
        },
        "Moved Blocks on “Budget”",
    );
    let Some(Created::Page(copy)) = step(
        &mut workspace,
        Mutation::DuplicatePage {
            page: page.clone(),
            template: false,
            id: None,
        },
        "Duplicated “Budget”",
    ) else {
        panic!("a Page")
    };
    step(
        &mut workspace,
        Mutation::DuplicatePage {
            page: page.clone(),
            template: true,
            id: None,
        },
        "Saved as template “Budget”",
    );
    step(
        &mut workspace,
        Mutation::MovePage {
            page: copy.clone(),
            parent: Some(page.clone()),
            place: Place::Last,
        },
        "Moved the Page “Budget copy”",
    );
    step(
        &mut workspace,
        Mutation::CopyBlock {
            page: copy,
            after: None,
            source: page.clone(),
            view: notes.clone(),
        },
        "Copied a Block into “Budget copy”",
    );
    step(
        &mut workspace,
        Mutation::RemoveViews {
            page: page.clone(),
            first: plans,
            last: notes.clone(),
        },
        "Removed Blocks from “Budget”",
    );
    let changed = |workspace: &mut Workspace, title: &str| {
        let (_, action) = expected.iter().find(|(made, _)| made == title).unwrap();
        workspace
            .changes(std::slice::from_ref(action))
            .unwrap()
            .into_iter()
            .map(|change| (change.kind, change.before))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        changed(&mut workspace, "Renamed an area to “House”"),
        [("Area".to_owned(), Some("Home".to_owned()))]
    );
    assert_eq!(
        changed(&mut workspace, "Renamed a Table to “Spend”"),
        [("Table".to_owned(), Some("Costs".to_owned()))]
    );
    assert!(
        changed(&mut workspace, "Changed cells of “Spend”")
            .iter()
            .all(|(kind, _)| kind == "Row")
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
