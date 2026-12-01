use std::sync::{Arc, Mutex};

use super::workspace::{Folder, lisbon, mutation, open, query, resource, views};
use crate::api::calculation::BridgeValueKind;
use crate::api::database::{
    BridgeCell, BridgeCellKind, BridgeFieldKind, BridgeFieldTotal, BridgeFilter, BridgeLayout,
    BridgeMatch, BridgeSort, BridgeTab, BridgeTotal,
};
use crate::api::replica::LiquidWorkspace;
use crate::api::workspace::{
    BridgeAnswer, BridgeBlockKind, BridgeMutation, BridgeMutationKind, BridgeQuery,
    BridgeQueryKind, BridgeResource, BridgeResourceKind, BridgeView,
};

fn cell(kind: BridgeCellKind) -> BridgeCell {
    BridgeCell {
        kind,
        text: None,
        number: 0.0,
        checked: false,
        files: Vec::new(),
        links: Vec::new(),
    }
}

fn text(value: &str) -> BridgeCell {
    BridgeCell {
        text: Some(value.into()),
        ..cell(BridgeCellKind::Text)
    }
}

fn number(value: f64) -> BridgeCell {
    BridgeCell {
        number: value,
        ..cell(BridgeCellKind::Number)
    }
}

struct Expenses {
    workspace: LiquidWorkspace,
    page: String,
    block: String,
    name: String,
    _folder: Folder,
}

impl Expenses {
    fn new(folder: &str) -> Self {
        let (folder, workspace) = open(folder);
        let (_, page, _, view) = lisbon(&workspace);
        let block = workspace
            .apply(BridgeMutation {
                page: Some(page.clone()),
                after: Some(view),
                text: Some("Expenses".into()),
                ..mutation(BridgeMutationKind::AddDatabaseBlock)
            })
            .unwrap()
            .block
            .unwrap();
        let mut expenses = Self {
            workspace,
            page,
            block,
            name: String::new(),
            _folder: folder,
        };
        expenses.name = expenses.database().database.unwrap().fields[0].id.clone();
        expenses
    }

    fn apply(&self, write: BridgeMutation) -> Result<String, String> {
        let applied = self.workspace.apply(BridgeMutation {
            page: Some(self.page.clone()),
            block: Some(self.block.clone()),
            ..write
        })?;
        Ok(applied
            .field
            .or(applied.row)
            .or(applied.option)
            .unwrap_or(applied.action))
    }

    fn field(&self, after: &str, name: &str, kind: BridgeFieldKind) -> String {
        self.apply(BridgeMutation {
            after: Some(after.into()),
            text: Some(name.into()),
            field_kind: Some(kind),
            ..mutation(BridgeMutationKind::AddField)
        })
        .unwrap()
    }

    fn row(&self, after: Option<&str>) -> String {
        self.apply(BridgeMutation {
            after: after.map(Into::into),
            ..mutation(BridgeMutationKind::AddRow)
        })
        .unwrap()
    }

    fn set(&self, row: &str, field: &str, value: BridgeCell) -> Result<String, String> {
        self.apply(BridgeMutation {
            row: Some(row.into()),
            field: Some(field.into()),
            cell: Some(value),
            ..mutation(BridgeMutationKind::SetCell)
        })
    }

    fn database(&self) -> BridgeAnswer {
        self.workspace
            .query(BridgeQuery {
                page: Some(self.page.clone()),
                block: Some(self.block.clone()),
                ..query(BridgeQueryKind::Database)
            })
            .unwrap()
    }

    fn views(&self) -> Vec<BridgeView> {
        views(&self.workspace, &self.page)
    }

    fn on_table(&self, read: BridgeQuery) -> BridgeAnswer {
        self.workspace
            .query(BridgeQuery {
                block: Some(self.block.clone()),
                ..read
            })
            .unwrap()
    }

    fn rows(&self, read: BridgeQuery) -> Result<BridgeAnswer, String> {
        self.workspace.query(BridgeQuery {
            kind: BridgeQueryKind::Rows,
            page: Some(self.page.clone()),
            block: Some(self.block.clone()),
            ..read
        })
    }

    fn names(&self, read: BridgeQuery) -> Vec<String> {
        self.rows(read)
            .unwrap()
            .rows
            .iter()
            .map(|row| {
                let name = row.cells.iter().find(|cell| cell.field == self.name);
                name.and_then(|cell| cell.value.text.clone())
                    .unwrap_or_default()
            })
            .collect()
    }
}

#[test]
fn a_database_s_fields_options_and_cells_cross_the_bridge() {
    let expenses = Expenses::new("database-fields");
    let amount = expenses.field(&expenses.name, "Amount", BridgeFieldKind::Number);
    let category = expenses.field(&amount, "Category", BridgeFieldKind::Select);
    let date = expenses.field(&category, "Date", BridgeFieldKind::Date);
    let paid = expenses.field(&date, "Paid", BridgeFieldKind::Checkbox);
    let home = expenses
        .apply(BridgeMutation {
            field: Some(category.clone()),
            text: Some("Home".into()),
            color: 2,
            ..mutation(BridgeMutationKind::AddOption)
        })
        .unwrap();
    let rent = expenses.row(None);
    expenses.set(&rent, &expenses.name, text("Rent")).unwrap();
    expenses.set(&rent, &amount, number(950.5)).unwrap();
    let select = BridgeCell {
        text: Some(home.clone()),
        ..cell(BridgeCellKind::Select)
    };
    expenses.set(&rent, &category, select.clone()).unwrap();
    let day = BridgeCell {
        text: Some("2026-10-28".into()),
        ..cell(BridgeCellKind::Date)
    };
    expenses.set(&rent, &date, day.clone()).unwrap();
    let ticked = BridgeCell {
        checked: true,
        ..cell(BridgeCellKind::Checkbox)
    };
    expenses.set(&rent, &paid, ticked.clone()).unwrap();

    let database = expenses.database().database.unwrap();
    assert_eq!(database.name, "Expenses");
    let fields: Vec<_> = database
        .fields
        .iter()
        .map(|field| (field.name.as_str(), field.kind))
        .collect();
    assert_eq!(
        fields,
        [
            ("Name", BridgeFieldKind::Text),
            ("Amount", BridgeFieldKind::Number),
            ("Category", BridgeFieldKind::Select),
            ("Date", BridgeFieldKind::Date),
            ("Paid", BridgeFieldKind::Checkbox),
        ]
    );
    let options = &database.fields[2].options;
    assert_eq!(
        (
            options[0].id.as_str(),
            options[0].name.as_str(),
            options[0].color
        ),
        (home.as_str(), "Home", 2)
    );

    let window = expenses.rows(query(BridgeQueryKind::Rows)).unwrap();
    assert_eq!((window.count, window.rows.len()), (1, 1));
    let row = &window.rows[0];
    assert_eq!(row.id, rent);
    let value = |field: &str| {
        row.cells
            .iter()
            .find(|cell| cell.field == field)
            .map(|cell| cell.value.clone())
    };
    assert_eq!(value(&expenses.name), Some(text("Rent")));
    assert_eq!(value(&amount), Some(number(950.5)));
    assert_eq!(value(&category), Some(select));
    assert_eq!(value(&date), Some(day));
    assert_eq!(value(&paid), Some(ticked));

    expenses
        .set(&rent, &amount, cell(BridgeCellKind::Empty))
        .unwrap();
    let window = expenses.rows(query(BridgeQueryKind::Rows)).unwrap();
    assert!(window.rows[0].cells.iter().all(|cell| cell.field != amount));
}

#[test]
fn rows_read_in_sorted_windows_and_filter_by_each_match_kind() {
    let expenses = Expenses::new("database-rows");
    let amount = expenses.field(&expenses.name, "Amount", BridgeFieldKind::Number);
    let mut last = None;
    for (item, euros) in [
        ("Rent", Some(950.0)),
        ("groceries", Some(84.2)),
        ("Gift", None),
        ("Train", Some(42.5)),
    ] {
        let row = expenses.row(last.as_deref());
        expenses.set(&row, &expenses.name, text(item)).unwrap();
        if let Some(euros) = euros {
            expenses.set(&row, &amount, number(euros)).unwrap();
        }
        last = Some(row);
    }
    assert_eq!(
        expenses.names(query(BridgeQueryKind::Rows)),
        ["Rent", "groceries", "Gift", "Train"]
    );
    let by_amount = BridgeQuery {
        sorts: vec![BridgeSort {
            field: amount.clone(),
            descending: false,
        }],
        ..query(BridgeQueryKind::Rows)
    };
    assert_eq!(
        expenses.names(by_amount.clone()),
        ["Train", "groceries", "Rent", "Gift"]
    );
    assert_eq!(
        expenses.names(BridgeQuery {
            start: 1,
            limit: 2,
            ..by_amount.clone()
        }),
        ["groceries", "Rent"]
    );
    let filtered = |matches: BridgeMatch, field: &str, value: Option<BridgeCell>| BridgeQuery {
        filters: vec![BridgeFilter {
            field: field.into(),
            matches,
            value,
            until: None,
        }],
        ..by_amount.clone()
    };
    assert_eq!(
        expenses.names(filtered(BridgeMatch::Empty, &amount, None)),
        ["Gift"]
    );
    assert_eq!(
        expenses.names(filtered(BridgeMatch::NotEmpty, &amount, None)),
        ["Train", "groceries", "Rent"]
    );
    assert_eq!(
        expenses.names(filtered(BridgeMatch::Is, &amount, Some(number(84.2)))),
        ["groceries"]
    );
    assert_eq!(
        expenses.names(filtered(
            BridgeMatch::Contains,
            &expenses.name,
            Some(text("E"))
        )),
        ["groceries", "Rent"]
    );
}

#[test]
fn a_table_write_reaches_its_subscribers_until_it_closes() {
    let expenses = Expenses::new("database-notify");
    let seen = Arc::new(Mutex::new(Vec::new()));
    let block = BridgeResource {
        block: Some(expenses.block.clone()),
        ..resource(BridgeResourceKind::Table)
    };
    let sink = seen.clone();
    expenses
        .workspace
        .watch(1, block, move |change| {
            sink.lock().unwrap().push(change.seq);
            true
        })
        .unwrap();
    let rent = expenses.row(None);
    expenses.set(&rent, &expenses.name, text("Rent")).unwrap();
    assert_eq!(*seen.lock().unwrap(), [0, 1, 2]);

    expenses.workspace.close(1);
    expenses.set(&rent, &expenses.name, text("Flat")).unwrap();
    assert_eq!(
        *seen.lock().unwrap(),
        [0, 1, 2],
        "a closed subscription hears nothing more"
    );
    let refused = expenses.set(&rent, &expenses.name, number(1.0));
    assert_eq!(
        refused.unwrap_err(),
        "the value is not of its kind or not valid"
    );
}

#[test]
fn malformed_database_requests_are_refused() {
    let expenses = Expenses::new("database-refuse");
    let rent = expenses.row(None);
    let kindless = expenses.apply(BridgeMutation {
        text: Some("Amount".into()),
        ..mutation(BridgeMutationKind::AddField)
    });
    assert_eq!(kindless.unwrap_err(), "field kind is missing");
    let valueless = expenses.apply(BridgeMutation {
        row: Some(rent.clone()),
        field: Some(expenses.name.clone()),
        ..mutation(BridgeMutationKind::SetCell)
    });
    assert_eq!(valueless.unwrap_err(), "cell is missing");
    let textless = expenses.set(&rent, &expenses.name, cell(BridgeCellKind::Text));
    assert_eq!(textless.unwrap_err(), "the cell's text is missing");
    let unknown = expenses.set(
        &rent,
        &expenses.name,
        BridgeCell {
            text: Some("home".into()),
            ..cell(BridgeCellKind::Select)
        },
    );
    assert_eq!(unknown.unwrap_err(), "option is missing or no identity");
    for color in [-1, 256] {
        let colored = expenses.apply(BridgeMutation {
            field: Some(expenses.name.clone()),
            text: Some("Home".into()),
            color,
            ..mutation(BridgeMutationKind::AddOption)
        });
        assert_eq!(colored.unwrap_err(), "color is out of range", "{color}");
    }
    let unmatched = expenses.rows(BridgeQuery {
        filters: vec![BridgeFilter {
            field: expenses.name.clone(),
            matches: BridgeMatch::Contains,
            value: None,
            until: None,
        }],
        ..query(BridgeQueryKind::Rows)
    });
    assert_eq!(unmatched.unwrap_err(), "the filter's value is missing");
    let both = expenses.apply(BridgeMutation {
        after: Some(rent),
        last: true,
        ..mutation(BridgeMutationKind::AddRow)
    });
    assert_eq!(both.unwrap_err(), "after and last cannot both be set");
}

#[test]
fn a_row_moved_with_a_cell_takes_that_value_in_the_same_move() {
    let expenses = Expenses::new("database-move-cell");
    let category = expenses.field(&expenses.name, "Category", BridgeFieldKind::Text);
    let first = expenses.row(None);
    let second = expenses.row(Some(&first));
    expenses.set(&first, &category, text("Food")).unwrap();
    expenses
        .apply(BridgeMutation {
            row: Some(first.clone()),
            after: Some(second.clone()),
            field: Some(category.clone()),
            cell: Some(text("Home")),
            ..mutation(BridgeMutationKind::MoveRow)
        })
        .unwrap();
    let rows = expenses.rows(query(BridgeQueryKind::Rows)).unwrap().rows;
    assert_eq!(
        rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
        [second.as_str(), first.as_str()]
    );
    assert_eq!(rows[1].cells[0].value.text.as_deref(), Some("Home"));
}

#[test]
fn field_row_and_code_changes_map_to_their_core_mutations() {
    let expenses = Expenses::new("database-mapping");
    let cost = expenses.field(&expenses.name, "Cost", BridgeFieldKind::Number);
    let row = expenses.row(None);
    assert_eq!(
        expenses.rows(query(BridgeQueryKind::Rows)).unwrap().rows[0].id,
        row
    );

    expenses
        .apply(BridgeMutation {
            field: Some(cost.clone()),
            text: Some("Price".into()),
            ..mutation(BridgeMutationKind::RenameField)
        })
        .unwrap();
    let fields = || expenses.database().database.unwrap().fields;
    assert_eq!(
        fields().iter().find(|field| field.id == cost).unwrap().name,
        "Price"
    );

    expenses
        .apply(BridgeMutation {
            field: Some(cost.clone()),
            ..mutation(BridgeMutationKind::RemoveField)
        })
        .unwrap();
    assert!(fields().iter().all(|field| field.id != cost));

    expenses
        .apply(BridgeMutation {
            row: Some(row),
            ..mutation(BridgeMutationKind::RemoveRow)
        })
        .unwrap();
    assert!(
        expenses
            .rows(query(BridgeQueryKind::Rows))
            .unwrap()
            .rows
            .is_empty()
    );

    let paragraph = expenses.views()[0].id.clone();
    let code = expenses
        .workspace
        .apply(BridgeMutation {
            page: Some(expenses.page.clone()),
            view: Some(paragraph),
            ..mutation(BridgeMutationKind::TurnIntoCode)
        })
        .unwrap()
        .block
        .unwrap();
    expenses
        .workspace
        .apply(BridgeMutation {
            page: Some(expenses.page.clone()),
            block: Some(code.clone()),
            text: Some("rust".into()),
            ..mutation(BridgeMutationKind::SetCodeLanguage)
        })
        .unwrap();
    let code = expenses
        .workspace
        .query(BridgeQuery {
            page: Some(expenses.page.clone()),
            block: Some(code),
            ..query(BridgeQueryKind::Code)
        })
        .unwrap();
    assert_eq!(code.language.as_deref(), Some("rust"));
    assert_eq!(
        expenses
            .views()
            .iter()
            .map(|view| view.kind)
            .collect::<Vec<_>>(),
        [BridgeBlockKind::Code, BridgeBlockKind::Database],
    );
}

#[test]
fn a_view_s_tabs_cross_the_bridge_with_their_layout_groups_folds_and_remembered_tab() {
    let expenses = Expenses::new("database-view-tabs");
    let table_view = || {
        expenses
            .views()
            .into_iter()
            .find(|view| view.kind == BridgeBlockKind::Database)
            .unwrap()
    };
    let view = table_view();
    assert_eq!(
        view.tabs.iter().map(|tab| tab.layout).collect::<Vec<_>>(),
        [BridgeLayout::Table]
    );
    let paid = expenses
        .apply(BridgeMutation {
            text: Some("Paid".into()),
            field_kind: Some(BridgeFieldKind::Checkbox),
            last: true,
            ..mutation(BridgeMutationKind::AddField)
        })
        .unwrap();
    let board = expenses
        .workspace
        .apply(BridgeMutation {
            page: Some(expenses.page.clone()),
            view: Some(view.id.clone()),
            after: Some(view.tabs[0].id.clone()),
            tabs: vec![BridgeTab {
                week: false,
                cards: None,
                group_unit: None,
                group: Some(paid.clone()),
                sorts: vec![BridgeSort {
                    field: expenses.name.clone(),
                    descending: true,
                }],
                ..view.tabs[0].clone()
            }],
            ..mutation(BridgeMutationKind::AddTab)
        })
        .unwrap()
        .tab
        .unwrap();
    expenses
        .apply(BridgeMutation {
            view: Some(view.id.clone()),
            tab: Some(board.clone()),
            layout: BridgeLayout::Board,
            ..mutation(BridgeMutationKind::SetTabLayout)
        })
        .unwrap();
    expenses
        .apply(BridgeMutation {
            view: Some(view.id.clone()),
            tab: Some(board.clone()),
            tabs: vec![BridgeTab {
                week: false,
                cards: None,
                group_unit: None,
                folded: vec![BridgeCell {
                    checked: true,
                    ..cell(BridgeCellKind::Checkbox)
                }],
                ..view.tabs[0].clone()
            }],
            ..mutation(BridgeMutationKind::SetTabFolded)
        })
        .unwrap();
    let tabs = table_view().tabs;
    assert_eq!(tabs[1].id, board);
    assert_eq!(
        (
            tabs[1].layout,
            tabs[1].group.as_deref(),
            !tabs[1].sorts.is_empty()
        ),
        (BridgeLayout::Board, Some(paid.as_str()), true)
    );
    assert_eq!(
        tabs[1].folded.iter().map(|c| c.checked).collect::<Vec<_>>(),
        [true]
    );
    let key = format!("tab/{}", view.id);
    expenses
        .workspace
        .remember(key.clone(), Some(board.clone()))
        .unwrap();
    assert_eq!(
        expenses.workspace.remembered(key).unwrap(),
        Some(board.clone())
    );

    let due = expenses
        .apply(BridgeMutation {
            text: Some("Due".into()),
            field_kind: Some(BridgeFieldKind::Date),
            last: true,
            ..mutation(BridgeMutationKind::AddField)
        })
        .unwrap();
    let row = expenses.row(None);
    let day = BridgeCell {
        text: Some("2026-11-21".into()),
        ..cell(BridgeCellKind::Date)
    };
    expenses.set(&row, &due, day).unwrap();
    expenses.row(None);
    let groups = expenses
        .on_table(BridgeQuery {
            field: Some(paid),
            ..query(BridgeQueryKind::Groups)
        })
        .groups;
    assert_eq!(
        groups.iter().map(|g| g.value.checked).collect::<Vec<_>>(),
        [false, true]
    );
    let november = expenses.on_table(BridgeQuery {
        within: Some(BridgeFilter {
            field: due,
            matches: BridgeMatch::Between,
            value: Some(text("2026-11-01")),
            until: Some("2026-11-30".into()),
        }),
        limit: 10,
        ..query(BridgeQueryKind::Rows)
    });
    assert_eq!(
        november.rows.iter().map(|r| &r.id).collect::<Vec<_>>(),
        [&row]
    );
    let last = expenses.row(None);
    expenses
        .apply(BridgeMutation {
            row: Some(last.clone()),
            last: true,
            ..mutation(BridgeMutationKind::MoveRow)
        })
        .unwrap();
    let all = expenses.on_table(BridgeQuery {
        limit: 10,
        ..query(BridgeQueryKind::Rows)
    });
    assert_eq!(all.rows.last().map(|r| &r.id), Some(&last));
}

#[test]
fn a_table_is_listed_shown_on_a_second_page_and_deleted_with_all_its_views() {
    let expenses = Expenses::new("table-views");
    let tables = || {
        expenses
            .workspace
            .query(query(BridgeQueryKind::Tables))
            .unwrap()
            .tables
    };
    let listed = tables();
    assert_eq!(
        (listed.len(), listed[0].id.as_str(), listed[0].name.as_str()),
        (1, expenses.block.as_str(), "Expenses")
    );

    let review = expenses
        .workspace
        .apply(BridgeMutation {
            area: Some(listed[0].area.clone()),
            text: Some("Monthly review".into()),
            ..mutation(BridgeMutationKind::CreatePage)
        })
        .unwrap()
        .page
        .unwrap();
    let view = expenses
        .workspace
        .apply(BridgeMutation {
            page: Some(review.clone()),
            block: Some(expenses.block.clone()),
            text: Some("All costs".into()),
            tabs: vec![BridgeTab {
                week: false,
                cards: None,
                group_unit: None,
                id: String::new(),
                name: "Table".into(),
                layout: BridgeLayout::Table,
                group: None,
                date: None,
                sorts: vec![BridgeSort {
                    field: expenses.name.clone(),
                    descending: true,
                }],
                filters: Vec::new(),
                folded: Vec::new(),
                totals: Vec::new(),
            }],
            ..mutation(BridgeMutationKind::AddTableView)
        })
        .unwrap()
        .view
        .unwrap();
    expenses
        .workspace
        .apply(BridgeMutation {
            page: Some(review.clone()),
            view: Some(view.clone()),
            text: Some("Costs".into()),
            ..mutation(BridgeMutationKind::RenameView)
        })
        .unwrap();
    let shown = views(&expenses.workspace, &review).remove(0);
    assert_eq!(
        (
            shown.block.as_str(),
            shown.title.as_str(),
            !shown.tabs[0].sorts.is_empty()
        ),
        (expenses.block.as_str(), "Costs", true)
    );
    let mut pages: Vec<_> = expenses
        .on_table(query(BridgeQueryKind::TableViews))
        .shown
        .into_iter()
        .map(|shown| shown.page)
        .collect();
    pages.sort();
    let mut expected = vec![expenses.page.clone(), review.clone()];
    expected.sort();
    assert_eq!(pages, expected);

    expenses
        .workspace
        .apply(BridgeMutation {
            block: Some(expenses.block.clone()),
            ..mutation(BridgeMutationKind::DeleteTable)
        })
        .unwrap();
    assert!(tables().is_empty());
    let left = expenses
        .workspace
        .query(BridgeQuery {
            page: Some(review),
            ..query(BridgeQueryKind::Views)
        })
        .unwrap();
    assert_eq!(left.count, 0);
}

#[test]
fn a_workspace_s_name_and_icon_are_read_and_announced() {
    let expenses = Expenses::new("workspace-name");
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    expenses
        .workspace
        .watch(1, resource(BridgeResourceKind::Workspace), move |change| {
            sink.lock().unwrap().push(change.seq);
            true
        })
        .unwrap();
    for (kind, text) in [
        (BridgeMutationKind::RenameWorkspace, "Home"),
        (BridgeMutationKind::SetWorkspaceIcon, "🏡"),
    ] {
        expenses
            .workspace
            .apply(BridgeMutation {
                text: Some(text.into()),
                ..mutation(kind)
            })
            .unwrap();
    }
    let read = expenses
        .workspace
        .query(query(BridgeQueryKind::Workspace))
        .unwrap();
    assert_eq!(
        (read.text.as_deref(), read.icon.as_deref()),
        (Some("Home"), Some("🏡"))
    );
    assert_eq!(*seen.lock().unwrap(), [0, 1, 2]);
}

#[test]
fn a_table_s_icon_crosses_the_bridge_and_is_listed_with_it() {
    let expenses = Expenses::new("table-icon");
    expenses
        .workspace
        .apply(BridgeMutation {
            block: Some(expenses.block.clone()),
            text: Some("📊".into()),
            ..mutation(BridgeMutationKind::SetTableIcon)
        })
        .unwrap();
    let tables = expenses
        .workspace
        .query(query(BridgeQueryKind::Tables))
        .unwrap()
        .tables;
    assert_eq!(tables[0].icon, "📊");
}

#[test]
fn a_view_changes_its_table_across_the_bridge() {
    let expenses = Expenses::new("view-table");
    let shown = expenses
        .views()
        .into_iter()
        .find(|view| view.block == expenses.block)
        .unwrap();
    let area = expenses
        .workspace
        .query(query(BridgeQueryKind::Tables))
        .unwrap()
        .tables
        .remove(0)
        .area;
    let trips = expenses
        .workspace
        .apply(BridgeMutation {
            area: Some(area),
            text: Some("Trips".into()),
            ..mutation(BridgeMutationKind::CreateTable)
        })
        .unwrap()
        .block
        .unwrap();
    expenses
        .workspace
        .apply(BridgeMutation {
            page: Some(expenses.page.clone()),
            view: Some(shown.id.clone()),
            block: Some(trips.clone()),
            ..mutation(BridgeMutationKind::SetViewTable)
        })
        .unwrap();
    let moved = expenses
        .views()
        .into_iter()
        .find(|view| view.id == shown.id)
        .unwrap();
    assert_eq!(
        (moved.block.as_str(), moved.title.as_str()),
        (trips.as_str(), "Expenses")
    );
}

#[test]
fn a_formula_field_crosses_with_its_formula_and_each_row_s_value() {
    let expenses = Expenses::new("formula-field");
    let amount = expenses.field(&expenses.name, "Amount", BridgeFieldKind::Number);
    let half = expenses.field(&amount, "Half", BridgeFieldKind::Formula);
    let formula = format!("{{{amount}}} / 2");
    expenses
        .apply(BridgeMutation {
            field: Some(half.clone()),
            text: Some(formula.clone()),
            ..mutation(BridgeMutationKind::SetFieldFormula)
        })
        .unwrap();
    let rent = expenses.row(None);
    expenses.set(&rent, &amount, number(950.5)).unwrap();
    let field = &expenses.database().database.unwrap().fields[2];
    assert_eq!(
        (field.kind, field.formula.as_str()),
        (BridgeFieldKind::Formula, formula.as_str())
    );
    let rows = expenses.rows(query(BridgeQueryKind::Rows)).unwrap().rows;
    let computed: Vec<_> = rows[0]
        .computed
        .iter()
        .map(|value| {
            (
                value.field.as_str(),
                value.value.as_str(),
                value.kind,
                value.number,
            )
        })
        .collect();
    assert_eq!(
        computed,
        [(half.as_str(), "475.25", BridgeValueKind::Number, 475.25)]
    );
}

#[test]
fn a_tab_s_totals_cross_as_set_and_come_back_counted() {
    let expenses = Expenses::new("totals");
    let amount = expenses.field(&expenses.name, "Amount", BridgeFieldKind::Number);
    for value in [900.0, 384.5] {
        let row = expenses.row(None);
        expenses.set(&row, &amount, number(value)).unwrap();
    }
    let view = expenses
        .views()
        .into_iter()
        .find(|view| view.block == expenses.block)
        .unwrap();
    expenses
        .apply(BridgeMutation {
            view: Some(view.id.clone()),
            tab: Some(view.tabs[0].id.clone()),
            field: Some(amount.clone()),
            total: Some(BridgeTotal::Sum),
            ..mutation(BridgeMutationKind::SetTabTotal)
        })
        .unwrap();
    let totals = expenses
        .views()
        .into_iter()
        .find(|shown| shown.id == view.id)
        .unwrap()
        .tabs[0]
        .totals
        .clone();
    assert_eq!(
        totals,
        [BridgeFieldTotal {
            field: amount.clone(),
            total: BridgeTotal::Sum,
            formula: None,
        }]
    );
    let counted = expenses
        .rows(BridgeQuery {
            totals,
            limit: 1,
            ..query(BridgeQueryKind::Rows)
        })
        .unwrap()
        .totals;
    assert_eq!(
        counted
            .iter()
            .map(|total| (total.field.as_str(), total.value.as_str(), total.number))
            .collect::<Vec<_>>(),
        [(amount.as_str(), "1284.5", 1284.5)]
    );
    let formula = format!("SUM({{{amount}}}) * 2");
    expenses
        .apply(BridgeMutation {
            view: Some(view.id.clone()),
            tab: Some(view.tabs[0].id.clone()),
            field: Some(amount.clone()),
            total: Some(BridgeTotal::Formula),
            text: Some(formula.clone()),
            ..mutation(BridgeMutationKind::SetTabTotal)
        })
        .unwrap();
    let totals = expenses
        .views()
        .into_iter()
        .find(|shown| shown.id == view.id)
        .unwrap()
        .tabs[0]
        .totals
        .clone();
    assert_eq!(
        totals,
        [BridgeFieldTotal {
            field: amount.clone(),
            total: BridgeTotal::Formula,
            formula: Some(formula),
        }]
    );
    let doubled = expenses
        .rows(BridgeQuery {
            totals: totals.clone(),
            limit: 1,
            ..query(BridgeQueryKind::Rows)
        })
        .unwrap()
        .totals;
    assert_eq!(doubled[0].number, 2569.0);
}
