use super::space::{Space, cell, mutation, number, query, written};
use crate::api::calculation::BridgeValueKind;
use crate::api::database::{
    BridgeCell, BridgeCellKind, BridgeEmptyGroups, BridgeFieldKind, BridgeFieldTotal, BridgeFilter,
    BridgeGroupLimit, BridgeGroupUnit, BridgeHiddenGroup, BridgeLayout, BridgeLinkedRow,
    BridgeMatch, BridgeMovingDate, BridgeNewValue, BridgeNumberFormat, BridgeNumberStyle,
    BridgeSort, BridgeTab, BridgeTotal, values_that_stay,
};
use crate::api::media::BridgeMedia;
use crate::api::workspace::{BridgeQuery, BridgeResourceKind, BridgeView};

fn text(value: &str) -> BridgeCell {
    written(BridgeCellKind::Text, value)
}

pub(super) fn first_field(space: &Space, table: &str) -> String {
    let database = space.find(query!(Database, block = table)).database;
    database.unwrap().fields[0].id.clone()
}

#[test]
fn every_kind_of_cell_comes_back_as_it_was_set() {
    let space = Space::new("cells");
    let table = space.table("Expenses");
    let trips = space.table("Trips");
    let name = first_field(&space, &table);
    let field = |name: &str, kind| space.field(&table, name, kind);
    let amount = field("Amount", BridgeFieldKind::Number);
    let category = field("Category", BridgeFieldKind::Select);
    let date = field("Date", BridgeFieldKind::Date);
    let paid = field("Paid", BridgeFieldKind::Checkbox);
    let receipt = field("Receipt", BridgeFieldKind::File);
    let trip = field("Trip", BridgeFieldKind::Link);
    let half = field("Half", BridgeFieldKind::Formula);
    let on = |field: &str| mutation!(SetFieldFormula, block = &table, field = field);
    let formula = format!("{{{amount}}} / 2");
    space.make(mutation!(
        SetFieldFormula,
        block = &table,
        field = &half,
        text = &formula
    ));
    assert!(space.apply(on(&half)).is_err(), "a formula needs its text");
    let option = |name: &str| {
        let option = mutation!(AddOption, block = &table, field = &category, text = name);
        space.make(option).option.unwrap()
    };
    let (home, gone) = (option("Home"), option("Gone"));
    space.make(mutation!(
        SetOption,
        block = &table,
        field = &category,
        option = &home,
        text = "House",
        color = 2
    ));
    space.make(mutation!(
        RemoveOption,
        block = &table,
        field = &category,
        option = &gone
    ));
    space.make(mutation!(
        SetFieldLink,
        block = &table,
        field = &trip,
        link = &trips
    ));
    let format = BridgeNumberFormat {
        style: BridgeNumberStyle::Currency,
        currency: "EUR".into(),
        decimals: Some(2),
        thousands: true,
    };
    space.make(mutation!(
        SetFieldFormat,
        block = &table,
        field = &amount,
        format = format.clone()
    ));

    let lisbon = space.row(&trips);
    let trip_name = first_field(&space, &trips);
    space.fill(&trips, &lisbon, &trip_name, text("Lisbon"));
    let file = |size| BridgeMedia {
        name: "Hotel.eml".into(),
        media_type: "message/rfc822".into(),
        attachment: space.add_bytes(b"booking".to_vec()).unwrap(),
        size,
    };
    let files = |size| BridgeCell {
        files: vec![file(size)],
        ..cell(BridgeCellKind::Files)
    };
    let links = |name: &str| BridgeCell {
        links: vec![BridgeLinkedRow {
            id: lisbon.clone(),
            name: name.into(),
            page: false,
            shown_id: None,
            table: None,
            moved: None,
        }],
        ..cell(BridgeCellKind::Links)
    };
    let ticked = BridgeCell {
        checked: true,
        ..cell(BridgeCellKind::Checkbox)
    };
    let row = space.row(&table);
    for (field, value, shown) in [
        (&name, text("Rent"), text("Rent")),
        (&amount, number(950.5), number(950.5)),
        (
            &category,
            written(BridgeCellKind::Select, &home),
            written(BridgeCellKind::Select, &home),
        ),
        (
            &date,
            written(BridgeCellKind::Date, "2026-10-28"),
            written(BridgeCellKind::Date, "2026-10-28"),
        ),
        (&paid, ticked.clone(), ticked),
        (&receipt, files(0), files(7)),
        (&trip, links(""), links("Lisbon")),
    ] {
        space.fill(&table, &row, field, value);
        let rows = space.find(query!(Rows, block = &table)).rows;
        let cell = rows[0].cells.iter().find(|cell| cell.field == *field);
        assert_eq!(cell.map(|cell| &cell.value), Some(&shown));
    }
    let computed = space
        .find(query!(Rows, block = &table))
        .rows
        .remove(0)
        .computed;
    let computed = computed.iter().find(|value| value.field == half).unwrap();
    assert_eq!(computed.kind, BridgeValueKind::Number);
    assert_eq!(
        (computed.value.as_str(), computed.number),
        ("475.25", 475.25)
    );
    space.fill(&table, &row, &amount, cell(BridgeCellKind::Empty));
    let rows = space.find(query!(Rows, block = &table)).rows;
    assert!(rows[0].cells.iter().all(|cell| cell.field != amount));

    let fields = space.find(query!(Database, block = &table)).database;
    let fields = fields.unwrap().fields;
    let field = |id: &str| fields.iter().find(|field| field.id == id).unwrap();
    assert_eq!(field(&amount).format, Some(format));
    assert_eq!(field(&trip).link, Some(trips));
    assert_eq!(field(&half).formula, formula);
    let options = &field(&category).options;
    assert_eq!(options.len(), 1);
    assert_eq!((options[0].name.as_str(), options[0].color), ("House", 2));
}

#[test]
fn a_link_changes_only_itself_in_the_stored_cell() {
    let space = Space::new("links");
    let (table, trips) = (space.table("Expenses"), space.table("Trips"));
    let trip = space.field(&table, "Trip", BridgeFieldKind::Link);
    space.make(mutation!(
        SetFieldLink,
        block = &table,
        field = &trip,
        link = &trips
    ));
    let (row, lisbon, porto) = (space.row(&table), space.row(&trips), space.row(&trips));
    let link = |to: &str, on| {
        space.make(mutation!(
            LinkRow,
            block = &table,
            row = &row,
            field = &trip,
            link = to,
            on = on
        ));
        let rows = space.find(query!(Rows, block = &table)).rows;
        let cell = rows[0].cells.iter().find(|cell| cell.field == trip);
        cell.map_or_else(Vec::new, |cell| {
            cell.value
                .links
                .iter()
                .map(|link| link.id.clone())
                .collect()
        })
    };
    assert_eq!(link(&lisbon, true), [&*lisbon]);
    assert_eq!(link(&porto, true), [&*lisbon, &*porto]);
    assert_eq!(link(&lisbon, false), [&*porto]);
    assert_eq!(link(&porto, false), Vec::<String>::new());
}

#[test]
fn a_cell_that_links_removed_or_foreign_rows_still_changes() {
    let space = Space::new("dead-links");
    let (table, trips) = (space.table("Expenses"), space.table("Trips"));
    let hotels = space.table("Hotels");
    let trip = space.field(&table, "Trip", BridgeFieldKind::Link);
    let point_at = |to: &str| {
        space.make(mutation!(
            SetFieldLink,
            block = &table,
            field = &trip,
            link = to
        ));
    };
    point_at(&trips);
    let (changed, left) = (space.row(&table), space.row(&table));
    let (lisbon, porto, ritz) = (space.row(&trips), space.row(&trips), space.row(&hotels));
    let link = |row: &str, to: &str, on| {
        space.make(mutation!(
            LinkRow,
            block = &table,
            row = row,
            field = &trip,
            link = to,
            on = on
        ));
    };
    let links = |of: &str| -> Vec<String> {
        let rows = space.find(query!(Rows, block = &table)).rows;
        let row = rows.into_iter().find(|row| row.id == of).unwrap();
        let cell = row.cells.into_iter().find(|cell| cell.field == trip);
        cell.map_or_else(Vec::new, |cell| {
            cell.value.links.into_iter().map(|link| link.id).collect()
        })
    };
    for row in [&changed, &left] {
        link(row, &lisbon, true);
        link(row, &porto, true);
    }
    link(&changed, &lisbon, true);
    assert_eq!(links(&changed), [&*lisbon, &*porto]);
    assert!(space.undo().unwrap().is_some());
    space.make(mutation!(RemoveRow, block = &trips, row = &lisbon));
    link(&changed, &porto, false);
    assert!(links(&changed).is_empty());
    assert!(space.undo().unwrap().is_some() && space.undo().unwrap().is_some());
    assert_eq!(links(&changed), [&*lisbon, &*porto]);

    let removed = space.make(mutation!(RemoveRow, block = &trips, row = &lisbon));
    link(&changed, &porto, false);
    link(&changed, &porto, true);
    assert_eq!(links(&changed), [&*porto]);
    assert_eq!(links(&left), [&*porto]);
    assert!(!space.revert(vec![removed.action], None).unwrap().conflict);
    for row in [&changed, &left] {
        assert_eq!(links(row), [&*lisbon, &*porto]);
    }

    point_at(&hotels);
    link(&changed, &ritz, true);
    assert_eq!(links(&changed), [&*ritz]);
    assert!(links(&left).is_empty());
    point_at(&trips);
    assert_eq!(links(&left), [&*lisbon, &*porto]);
}

#[test]
fn rows_read_in_sorted_filtered_grouped_windows_with_their_totals() {
    let space = Space::new("rows");
    let table = space.table("Expenses");
    let name = first_field(&space, &table);
    let amount = space.field(&table, "Amount", BridgeFieldKind::Number);
    let due = space.field(&table, "Due", BridgeFieldKind::Date);
    let day = |day: &str| written(BridgeCellKind::Date, day);
    let mut ids = Vec::new();
    for (item, euros, date) in [
        ("Rent", Some(950.0), "2026-11-01"),
        ("groceries", Some(84.5), "2026-11-21"),
        ("Gift", None, "2026-12-05"),
        ("Train", Some(42.5), "2026-12-24"),
    ] {
        let row = space.row(&table);
        space.fill(&table, &row, &name, text(item));
        space.fill(&table, &row, &due, day(date));
        if let Some(euros) = euros {
            space.fill(&table, &row, &amount, number(euros));
        }
        ids.push(row);
    }
    let names = |asked: BridgeQuery| -> Vec<String> {
        let named = |cells: &[crate::api::database::BridgeFieldCell]| {
            let cell = cells.iter().find(|cell| cell.field == name);
            cell.and_then(|cell| cell.value.text.clone()).unwrap()
        };
        let rows = space.find(asked).rows;
        rows.iter().map(|row| named(&row.cells)).collect()
    };
    let by_amount = || {
        let sort = BridgeSort {
            field: amount.clone(),
            descending: false,
        };
        query!(Rows, block = &table, sorts = vec![sort])
    };
    let filter = |field: &str, matches, value| BridgeFilter {
        field: field.into(),
        matches,
        value,
        until: None,
        moving: None,
    };
    let filtered = |field: &str, matches, value| BridgeQuery {
        filters: vec![filter(field, matches, value)],
        ..by_amount()
    };
    let windowed = BridgeQuery {
        start: 1,
        limit: 2,
        ..by_amount()
    };
    let between = BridgeFilter {
        until: Some("2026-11-30".into()),
        ..filter(&due, BridgeMatch::Between, Some(text("2026-11-01")))
    };
    for (asked, expected) in [
        (
            query!(Rows, block = &table),
            &["Rent", "groceries", "Gift", "Train"][..],
        ),
        (by_amount(), &["Train", "groceries", "Rent", "Gift"]),
        (windowed, &["groceries", "Rent"]),
        (filtered(&amount, BridgeMatch::Empty, None), &["Gift"]),
        (
            filtered(&amount, BridgeMatch::NotEmpty, None),
            &["Train", "groceries", "Rent"],
        ),
        (
            filtered(&amount, BridgeMatch::Is, Some(number(84.5))),
            &["groceries"],
        ),
        (
            filtered(&amount, BridgeMatch::Above, Some(number(84.5))),
            &["Rent"],
        ),
        (
            filtered(&amount, BridgeMatch::Below, Some(number(84.5))),
            &["Train"],
        ),
        (
            filtered(&name, BridgeMatch::Contains, Some(text("E"))),
            &["groceries", "Rent"],
        ),
        (
            query!(Rows, block = &table, within = vec![between]),
            &["Rent", "groceries"],
        ),
    ] {
        assert_eq!(names(asked), expected);
    }

    let months = query!(
        Groups,
        block = &table,
        field = &due,
        group_unit = BridgeGroupUnit::Month
    );
    let months: Vec<_> = space
        .find(months)
        .groups
        .iter()
        .map(|group| group.count)
        .collect();
    assert_eq!(months, [2, 2]);

    let formula = format!("SUM({{{amount}}}) * 2");
    let totals = [
        (BridgeTotal::Sum, None, 1077.0),
        (BridgeTotal::Formula, Some(formula), 2154.0),
    ];
    for (total, formula, expected) in totals {
        let total = BridgeFieldTotal {
            field: amount.clone(),
            total,
            formula,
        };
        let read = space.find(query!(Rows, block = &table, totals = vec![total]));
        assert_eq!((read.totals[0].number, read.count), (expected, 4));
    }

    let moved = mutation!(
        MoveRow,
        block = &table,
        row = &ids[0],
        after = &ids[1],
        field = &name,
        cell = text("Flat")
    );
    space.make(moved);
    space.make(mutation!(RemoveRow, block = &table, row = &ids[2]));
    let left = names(query!(Rows, block = &table));
    assert_eq!(left, ["groceries", "Flat", "Train"]);
}

#[test]
fn groups_and_totals_follow_the_tables_their_formulas_use() {
    let space = Space::new("grouped");
    let rates = space.table("Rates");
    let rate = space.field(&rates, "Rate", BridgeFieldKind::Number);
    let table = space.table("Expenses");
    let name = first_field(&space, &table);
    let cost = space.field(&table, "Cost", BridgeFieldKind::Formula);
    space.make(mutation!(
        SetFieldFormula,
        block = &table,
        field = &cost,
        text = &format!("SUM({{{rates}.{rate}}})")
    ));
    space.make(mutation!(AddRow, block = &table));
    let view = mutation!(
        AddTableView,
        page = &space.page,
        block = &table,
        text = "All"
    );
    let view = space.make(view).view.unwrap();
    let total = BridgeFieldTotal {
        field: cost.clone(),
        total: BridgeTotal::Sum,
        formula: None,
    };
    for asked in [
        query!(Groups, block = &table, field = &name),
        query!(Groups, block = &table, field = &cost),
        query!(
            Groups,
            block = &table,
            field = &name,
            totals = vec![total.clone()],
            limit = 0
        ),
        query!(Rows, block = &table, totals = vec![total], limit = 0),
    ] {
        let through = BridgeQuery {
            page: Some(space.page.clone()),
            view: Some(view.clone()),
            ..asked.clone()
        };
        for asked in [asked, through] {
            let told = format!("{asked:?}");
            let follows = space.find(asked).follows;
            let used = follows
                .iter()
                .map(|used| (used.kind, used.block.as_deref()));
            let rates = (BridgeResourceKind::Table, Some(rates.as_str()));
            assert_eq!(used.collect::<Vec<_>>(), [rates], "{told}");
        }
    }
}

fn shown(space: &Space, table: &str) -> BridgeView {
    let mut views = space.views().into_iter();
    views.find(|view| view.block == table).unwrap()
}

#[test]
fn a_view_s_tabs_keep_their_layout_groups_filters_and_totals() {
    let space = Space::new("tabs");
    let page = &space.page;
    let table = mutation!(
        AddDatabaseBlock,
        page = page,
        after = &space.view,
        text = "Costs"
    );
    let table = space.make(table).block.unwrap();
    let name = first_field(&space, &table);
    let paid = space.field(&table, "Paid", BridgeFieldKind::Checkbox);
    let due = space.field(&table, "Due", BridgeFieldKind::Date);
    let view = shown(&space, &table);
    let first = view.tabs[0].clone();
    let sorts = vec![BridgeSort {
        field: name.clone(),
        descending: true,
    }];
    let unpaid = BridgeFilter {
        field: paid.clone(),
        matches: BridgeMatch::IsNot,
        value: Some(BridgeCell {
            checked: true,
            ..cell(BridgeCellKind::Checkbox)
        }),
        until: None,
        moving: None,
    };
    let soon = BridgeFilter {
        field: due.clone(),
        matches: BridgeMatch::Moving,
        value: None,
        until: None,
        moving: Some(BridgeMovingDate::NextSevenDays),
    };
    let filters = vec![unpaid, soon];
    let folded = vec![BridgeCell {
        checked: true,
        ..cell(BridgeCellKind::Checkbox)
    }];
    let tab = space.make(mutation!(
        AddTab,
        page = page,
        view = &view.id,
        after = &first.id,
        tabs = vec![BridgeTab {
            group: Some(paid.clone()),
            ..first.clone()
        }]
    ));
    let tab = tab.tab.unwrap();
    let day = BridgeCell {
        text: Some("2026-12-01".into()),
        ..cell(BridgeCellKind::Date)
    };
    let folding = BridgeTab {
        folded: folded.clone(),
        sub_folded: vec![day.clone()],
        ..first.clone()
    };
    for write in [
        mutation!(RenameTab, text = "Open"),
        mutation!(SetTabLayout, layout = BridgeLayout::Board),
        mutation!(SetTabCards, card_fields = vec![due.clone()]),
        mutation!(SetTabWeek, on = true),
        mutation!(SetTabGroup, field = &due),
        mutation!(SetTabGroupUnit, group_unit = BridgeGroupUnit::Week),
        mutation!(SetTabGroup, field = &paid),
        mutation!(SetTabDate, field = &due),
        mutation!(SetTabSort, sorts = sorts.clone()),
        mutation!(SetTabFilter, filters = filters.clone()),
        mutation!(SetTabTotal, field = &name, total = BridgeTotal::Filled),
        mutation!(SetTabFolded, tabs = vec![folding.clone()]),
        mutation!(SetTabSubGroup, field = &due),
        mutation!(SetTabSubFolded, tabs = vec![folding]),
        mutation!(
            SetTabLimit,
            field = &paid,
            cell = folded[0].clone(),
            limit = 3
        ),
        mutation!(SetTabEmptyGroups, field = &paid, on = true),
        mutation!(
            SetTabHidden,
            field = &paid,
            cell = folded[0].clone(),
            on = true
        ),
        mutation!(MoveTab),
    ] {
        space.make(crate::api::workspace::BridgeMutation {
            page: Some(page.clone()),
            view: Some(view.id.clone()),
            tab: Some(tab.clone()),
            ..write
        });
    }
    let tabs = shown(&space, &table).tabs;
    assert_eq!(tabs.len(), 2);
    let limits = vec![BridgeGroupLimit {
        field: paid.clone(),
        value: folded[0].clone(),
        rows: 3,
    }];
    let hidden = vec![BridgeHiddenGroup {
        field: paid.clone(),
        value: folded[0].clone(),
    }];
    let expected = BridgeTab {
        id: tab.clone(),
        name: "Open".into(),
        layout: BridgeLayout::Board,
        group: Some(paid.clone()),
        group_unit: tabs[0].group_unit,
        cards: Some(vec![due.clone()]),
        sub_group: Some(due.clone()),
        sub_folded: vec![day],
        limits,
        empty_groups: vec![BridgeEmptyGroups {
            field: paid.clone(),
            shown: true,
        }],
        hidden,
        date: Some(due),
        week: true,
        sorts,
        filters,
        folded,
        totals: vec![BridgeFieldTotal {
            field: name,
            total: BridgeTotal::Filled,
            formula: None,
        }],
    };
    assert_eq!(tabs[0], expected);
    let key = format!("tab/{}", view.id);
    space.remember(key.clone(), Some(tab.clone())).unwrap();
    assert_eq!(space.remembered(key).unwrap().as_ref(), Some(&tab));
    space.make(mutation!(
        RemoveTab,
        page = page,
        view = &view.id,
        tab = &tab
    ));
    assert_eq!(shown(&space, &table).tabs, [first]);
}

#[test]
fn a_table_is_listed_shown_on_a_second_page_and_deleted_with_all_its_views() {
    let space = Space::new("table-views");
    let (page, area) = (&space.page, &space.area);
    let table = space.table("Expenses");
    let cost = space.field(&table, "Cost", BridgeFieldKind::Number);
    let old = space.field(&table, "Old", BridgeFieldKind::Text);
    space.make(mutation!(SetTableIcon, block = &table, text = "📊"));
    space.make(mutation!(RenameDatabase, block = &table, text = "Costs"));
    space.make(mutation!(
        RenameField,
        block = &table,
        field = &cost,
        text = "Price"
    ));
    space.make(mutation!(
        SetFieldKind,
        block = &table,
        field = &cost,
        field_kind = BridgeFieldKind::Text
    ));
    space.make(mutation!(RemoveField, block = &table, field = &old));
    let database = space
        .find(query!(Database, block = &table))
        .database
        .unwrap();
    assert_eq!(database.name, "Costs");
    let fields: Vec<_> = database.fields[1..]
        .iter()
        .map(|field| (field.name.as_str(), field.kind))
        .collect();
    assert_eq!(fields, [("Price", BridgeFieldKind::Text)]);
    let tables = || space.find(query!(Tables)).tables;
    let listed = tables().remove(0);
    assert_eq!((listed.id.as_str(), listed.icon.as_str()), (&*table, "📊"));

    let review = space.make(mutation!(CreatePage, area = area, text = "Review"));
    let review = review.page.unwrap();
    let mut views = Vec::new();
    for page in [page, &review] {
        let view = mutation!(AddTableView, page = page, block = &table, text = "All");
        let view = space.make(view).view.unwrap();
        space.make(mutation!(
            RenameView,
            page = page,
            view = &view,
            text = "Every"
        ));
        views.push(view);
    }
    assert_eq!(shown(&space, &table).title, "Every");
    let pages = space.find(query!(TableViews, block = &table)).shown;
    let mut pages: Vec<_> = pages.into_iter().map(|shown| shown.page).collect();
    pages.sort();
    let mut expected = [page.clone(), review.clone()];
    expected.sort();
    assert_eq!(pages, expected);
    let trips = space.table("Trips");
    let (page, view) = (&review, &views[1]);
    space.make(mutation!(
        SetViewTable,
        page = page,
        view = view,
        block = &trips
    ));
    let copy = mutation!(DuplicateTable, page = page, block = &trips, text = "Copy");
    space.make(copy);
    assert_eq!(tables().len(), 3);
    space.make(mutation!(DeleteTable, block = &table));
    assert_eq!(tables().len(), 2);
    assert!(space.views().iter().all(|view| view.block != table));
    assert_eq!(space.find(query!(Views, page = &review)).count, 2);
}

#[test]
fn a_new_row_keeps_the_table_of_a_link_that_a_filter_names() {
    let [trip, due, row, trips] = ["a", "b", "c", "d"].map(|digit| digit.repeat(32));
    let link = BridgeLinkedRow {
        id: row,
        name: "Lisbon".into(),
        shown_id: None,
        page: false,
        table: Some(trips),
        moved: None,
    };
    let filter = |field: &String, matches, value| BridgeFilter {
        field: field.clone(),
        matches,
        value,
        until: None,
        moving: None,
    };
    let linked = BridgeCell {
        links: vec![link],
        ..cell(BridgeCellKind::Links)
    };
    let given = vec![
        filter(&trip, BridgeMatch::Is, Some(linked.clone())),
        filter(&due, BridgeMatch::Is, None),
        filter(&due, BridgeMatch::NotEmpty, None),
    ];
    let kept = BridgeNewValue {
        field: trip,
        values: vec![linked],
    };
    assert_eq!(values_that_stay(given, 0), [kept]);
}
