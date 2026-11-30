#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    Applied, AreaId, Attention, AutomationSetup, BlockId, Cell, Changed, ChartKind, ChartSetup,
    ChartSource, ChartValue, Created, Dependent, EntryQuery, Error, FieldKind, Filter, Layout,
    LineSetup, LineStyle, Match, Mutation, PageId, RowId, RowQuery, Sort, Step, TabSetup, Trigger,
    Value, View, ViewId,
};

struct Home {
    workspace: Workspace,
    area: AreaId,
    budget: PageId,
    review: PageId,
    table: BlockId,
}

impl Home {
    fn new() -> Self {
        let (mut workspace, area, budget) = private_page("Household budget");
        let review = page(&mut workspace, &area, "Monthly review");
        let (table, _) = table(&mut workspace, &budget, "Expenses");
        Self {
            workspace,
            area,
            budget,
            review,
            table,
        }
    }

    fn edit(&mut self, mutation: Mutation) -> Result<Applied, Error> {
        apply(&mut self.workspace, mutation)
    }

    fn create(&mut self, mutation: Mutation) -> Created {
        created(&mut self.workspace, mutation)
    }

    fn field(&mut self, name: &str, kind: FieldKind) -> liquid_core::FieldId {
        field(&mut self.workspace, &self.table, name, kind)
    }

    fn row(&mut self) -> RowId {
        row(&mut self.workspace, &self.table)
    }

    fn set_cell(&mut self, row: &RowId, field: &liquid_core::FieldId, value: Cell) -> Applied {
        self.edit(Mutation::SetCell {
            block: self.table.clone(),
            row: row.clone(),
            field: field.clone(),
            value,
        })
        .unwrap()
    }

    fn name_field(&mut self) -> liquid_core::FieldId {
        self.workspace
            .database(&self.table)
            .unwrap()
            .unwrap()
            .fields[0]
            .id
            .clone()
    }

    fn views(&mut self, page: &PageId) -> Vec<View> {
        self.workspace.views(page, 0, 10).unwrap()
    }

    fn first_view(&mut self, page: &PageId) -> View {
        self.views(page).remove(0)
    }

    fn show(&mut self, page: &PageId, title: &str) -> ViewId {
        let Created::Block { view, .. } = self.create(Mutation::AddTableView {
            page: page.clone(),
            after: None,
            table: self.table.clone(),
            title: title.into(),
            tabs: Vec::new(),
        }) else {
            panic!("a View")
        };
        view
    }

    fn names(&mut self) -> Vec<String> {
        self.workspace
            .tables()
            .unwrap()
            .into_iter()
            .map(|table| table.name)
            .collect()
    }
}

#[test]
fn a_table_s_icon_is_set_listed_bounded_and_removed() {
    let mut home = Home::new();
    let table = home.table.clone();
    let icon = |home: &mut Home| home.workspace.tables().unwrap()[0].icon.clone();
    let set = |icon: String| Mutation::SetTableIcon {
        block: table.clone(),
        icon,
    };
    home.edit(set("📊".into())).unwrap();
    assert_eq!(icon(&mut home), "📊");
    assert_eq!(home.edit(set("x".repeat(65))).unwrap_err(), Error::TooLong);
    home.edit(set(String::new())).unwrap();
    assert_eq!(icon(&mut home), "");
    let listed = home
        .workspace
        .entries(&EntryQuery {
            page: None,
            actor: None,
            origin: None,
            before: None,
            block: None,
            limit: 10,
        })
        .unwrap()
        .entries;
    assert!(
        listed
            .iter()
            .any(|entry| entry.title == "Changed the icon of “Expenses”")
    );
}

#[test]
fn a_table_is_listed_in_tables_and_read_without_its_page() {
    let mut home = Home::new();
    let tables = home.workspace.tables().unwrap();
    assert_eq!(tables.len(), 1);
    assert_eq!(
        (&tables[0].id, &tables[0].area, tables[0].name.as_str()),
        (&home.table, &home.area, "Expenses")
    );
    let budget = home.budget.clone();
    let view = home.first_view(&budget);
    assert_eq!(
        (&view.block, view.title.as_str()),
        (&home.table, "Expenses")
    );
    home.workspace.close_page(&budget);
    let database = home.workspace.database(&home.table).unwrap().unwrap();
    assert_eq!(database.name, "Expenses");
    assert!(
        !home.workspace.is_loaded(&budget),
        "reading a Table loads no Page"
    );
}

#[test]
fn views_on_two_pages_show_and_change_the_same_rows() {
    let mut home = Home::new();
    let (budget, review) = (home.budget.clone(), home.review.clone());
    let budget_view = home.first_view(&budget).id;
    let review_view = home.show(&review, "All costs");
    let name = home.name_field();
    let row = home.row();
    let set = home.set_cell(&row, &name, Cell::Text("Rent".into()));
    assert_eq!(set.changed, [Changed::Table(home.table.clone())]);
    let rows = home.workspace.rows(&home.table, &all()).unwrap().rows;
    assert_eq!(rows[0].cell(&name), Some(&Cell::Text("Rent".into())));
    let shown: Vec<_> = [budget.clone(), review.clone()]
        .iter()
        .map(|page| home.first_view(page).block)
        .collect();
    assert_eq!(shown, [home.table.clone(), home.table.clone()]);
    let mut where_shown = home.workspace.table_views(&home.table).unwrap();
    where_shown.sort();
    let mut expected = vec![(budget, budget_view), (review, review_view)];
    expected.sort();
    assert_eq!(where_shown, expected);
}

#[test]
fn a_view_s_title_is_its_own_and_the_first_one_names_an_unnamed_table() {
    let mut home = Home::new();
    let (budget, review) = (home.budget.clone(), home.review.clone());
    let all_costs = home.show(&review, "All costs");
    home.edit(Mutation::RenameView {
        page: review.clone(),
        view: all_costs,
        title: "Costs".into(),
    })
    .unwrap();
    assert_eq!(home.first_view(&review).title, "Costs");
    assert_eq!(home.first_view(&budget).title, "Expenses");
    assert_eq!(home.names(), ["Expenses"]);
    home.edit(Mutation::RenameDatabase {
        block: home.table.clone(),
        name: "Spending".into(),
    })
    .unwrap();
    assert_eq!(home.names(), ["Spending"]);
    assert_eq!(home.first_view(&budget).title, "Expenses");

    let Created::Block { view, .. } = home.create(Mutation::AddDatabaseBlock {
        page: budget.clone(),
        after: None,
        name: String::new(),
        layout: Layout::Table,
    }) else {
        panic!("a Table")
    };
    for title in ["Reading list", "Books"] {
        home.edit(Mutation::RenameView {
            page: budget.clone(),
            view: view.clone(),
            title: title.into(),
        })
        .unwrap();
    }
    let mut names = home.names();
    names.sort();
    assert_eq!(names, ["Reading list", "Spending"]);
}

#[test]
fn a_table_outlives_its_last_view_until_it_is_deleted_with_all_its_views() {
    let mut home = Home::new();
    let (budget, review) = (home.budget.clone(), home.review.clone());
    let budget_view = home.first_view(&budget).id;
    home.edit(Mutation::RemoveView {
        page: budget.clone(),
        view: budget_view,
    })
    .unwrap();
    assert!(home.views(&budget).is_empty());
    assert_eq!(home.names(), ["Expenses"]);
    assert!(home.workspace.table_views(&home.table).unwrap().is_empty());

    home.show(&budget, "October");
    home.show(&review, "All costs");
    let deleted = home
        .edit(Mutation::DeleteTable {
            block: home.table.clone(),
        })
        .unwrap();
    assert!(deleted.changed.contains(&Changed::Tables));
    assert!(home.names().is_empty());
    assert!(home.views(&budget).is_empty());
    home.workspace.close_page(&review);
    assert!(home.views(&review).is_empty());
    assert_eq!(home.workspace.database(&home.table).unwrap(), None);
}

#[test]
fn a_table_made_in_tables_belongs_to_its_area_and_a_new_view_may_copy_a_setup() {
    let mut home = Home::new();
    let review = home.review.clone();
    let made = home
        .edit(Mutation::CreateTable {
            area: home.area.clone(),
            name: "Customers".into(),
        })
        .unwrap();
    let Some(Created::Table(customers)) = made.created else {
        panic!("a Table")
    };
    assert_eq!(made.changed, [Changed::Tables]);
    assert!(home.workspace.table_views(&customers).unwrap().is_empty());

    let amount = home.field("Amount", FieldKind::Number);
    let setup = TabSetup {
        sorts: vec![Sort {
            field: amount.clone(),
            descending: true,
        }],
        filters: vec![Filter {
            field: amount,
            matches: Match::Is(Cell::Number(5.0)),
        }],
        ..TabSetup::of(Layout::Table)
    };
    home.edit(Mutation::AddTableView {
        page: review.clone(),
        after: None,
        table: home.table.clone(),
        title: "Big costs".into(),
        tabs: vec![setup.clone()],
    })
    .unwrap();
    assert_eq!(home.first_view(&review).tabs[0].setup, setup);

    home.edit(Mutation::AddTableView {
        page: review.clone(),
        after: None,
        table: customers,
        title: "Customers".into(),
        tabs: vec![setup],
    })
    .unwrap();
    assert_eq!(
        home.first_view(&review).tabs[0].setup,
        TabSetup::of(Layout::Table),
        "another Table's fields are not this one's"
    );
}

#[test]
fn a_view_changes_its_table_and_keeps_its_tabs_where_the_table_has_their_fields() {
    let mut home = Home::new();
    let (budget, review) = (home.budget.clone(), home.review.clone());
    let budget_view = home.first_view(&budget).id;
    let amount = home.field("Amount", FieldKind::Number);
    let category = home.field("Category", FieldKind::Select);
    let home_option = option(&mut home.workspace, &home.table, &category, "Home");
    let by_amount = TabSetup {
        name: "By amount".into(),
        sorts: vec![Sort {
            field: amount.clone(),
            descending: true,
        }],
        filters: vec![Filter {
            field: amount,
            matches: Match::Is(Cell::Number(5.0)),
        }],
        ..TabSetup::of(Layout::Table)
    };
    let by_category = TabSetup {
        name: "By category".into(),
        group: Some(category),
        folded: vec![Cell::Select(home_option)],
        ..TabSetup::of(Layout::Board)
    };
    let setups = vec![by_amount.clone(), by_category.clone()];
    let Created::Block { view, .. } = home.create(Mutation::AddTableView {
        page: review.clone(),
        after: None,
        table: home.table.clone(),
        title: "All costs".into(),
        tabs: vec![by_amount, by_category],
    }) else {
        panic!("a View")
    };
    let Created::Block {
        block: copy,
        view: copy_view,
    } = home.create(Mutation::DuplicateTable {
        page: review.clone(),
        after: None,
        table: home.table.clone(),
        name: "Expenses (copy)".into(),
        tabs: Vec::new(),
    })
    else {
        panic!("a Table")
    };
    let Some(Created::Table(trips)) = home
        .edit(Mutation::CreateTable {
            area: home.area.clone(),
            name: "Trips".into(),
        })
        .unwrap()
        .created
    else {
        panic!("a Table")
    };
    let retarget = |home: &mut Home, table: &BlockId| {
        home.edit(Mutation::SetViewTable {
            page: review.clone(),
            view: view.clone(),
            table: table.clone(),
        })
    };
    let shown = |home: &mut Home| {
        home.views(&review)
            .into_iter()
            .find(|shown| shown.id == view)
            .unwrap()
    };

    retarget(&mut home, &copy).unwrap();
    let kept = shown(&mut home);
    assert_eq!((&kept.block, kept.title.as_str()), (&copy, "All costs"));
    assert_eq!(
        kept.tabs
            .iter()
            .map(|tab| tab.setup.clone())
            .collect::<Vec<_>>(),
        setups,
        "the copy has the same fields"
    );

    retarget(&mut home, &trips).unwrap();
    let moved = shown(&mut home);
    assert_eq!(moved.block, trips);
    assert_eq!(
        moved.tabs.iter().map(|tab| &tab.setup).collect::<Vec<_>>(),
        [
            &TabSetup {
                name: "By amount".into(),
                ..TabSetup::of(Layout::Table)
            },
            &TabSetup {
                name: "By category".into(),
                ..TabSetup::of(Layout::Board)
            },
        ],
        "Trips lacks the fields, so the tabs keep their names and layouts only"
    );
    let listed = |home: &mut Home, table: &BlockId| -> Vec<(PageId, ViewId)> {
        home.workspace.table_views(table).unwrap()
    };
    let expenses = home.table.clone();
    assert_eq!(listed(&mut home, &expenses), [(budget, budget_view)]);
    assert_eq!(listed(&mut home, &trips), [(review.clone(), view.clone())]);
    assert_eq!(listed(&mut home, &copy), [(review.clone(), copy_view)]);
    assert_eq!(
        retarget(&mut home, &trips).unwrap_err(),
        Error::NoChange,
        "the same Table changes nothing"
    );
    let listed = home
        .workspace
        .entries(&EntryQuery {
            page: None,
            actor: None,
            origin: None,
            before: None,
            block: None,
            limit: 20,
        })
        .unwrap()
        .entries;
    assert!(listed.iter().any(|entry| {
        entry.title == "Changed the Table of a View on “Monthly review” to “Trips”"
    }));
}

#[test]
fn a_search_keeps_rows_whose_text_or_option_holds_it() {
    let mut home = Home::new();
    let table = home.table.clone();
    let name = home.name_field();
    let category = home.field("Category", FieldKind::Select);
    let Created::Option(home_option) = home.create(Mutation::AddOption {
        block: table.clone(),
        field: category.clone(),
        name: "Home".into(),
        color: 0,
    }) else {
        panic!("an option")
    };
    for (item, option) in [
        ("Rent", Some(&home_option)),
        ("Groceries", None),
        ("Train", None),
    ] {
        let row = home.row();
        home.set_cell(&row, &name, Cell::Text(item.into()));
        if let Some(option) = option {
            home.set_cell(&row, &category, Cell::Select(option.clone()));
        }
    }
    let found = |home: &mut Home, search: &str| -> Vec<Cell> {
        let query = RowQuery {
            search: Some(search.into()),
            ..all()
        };
        home.workspace
            .rows(&table, &query)
            .unwrap()
            .rows
            .into_iter()
            .map(|row| row.cell(&name).cloned().unwrap_or(Cell::Empty))
            .collect()
    };
    assert_eq!(
        found(&mut home, "O"),
        [Cell::Text("Rent".into()), Cell::Text("Groceries".into())]
    );
    assert_eq!(found(&mut home, "home"), [Cell::Text("Rent".into())]);
    assert_eq!(found(&mut home, "plane"), Vec::<Cell>::new());
}

#[test]
fn a_link_field_holds_rows_of_its_table_named_by_their_first_field() {
    let (mut workspace, _, page) = private_page("Trips");
    let (people, _) = table(&mut workspace, &page, "People");
    let (trips, _) = table(&mut workspace, &page, "Trips");
    let people_name = workspace.database(&people).unwrap().unwrap().fields[0]
        .id
        .clone();
    let ana = row(&mut workspace, &people);
    set_cell(
        &mut workspace,
        &people,
        &ana,
        &people_name,
        Cell::Text("Ana".into()),
    );
    let host = field(&mut workspace, &trips, "Host", FieldKind::Link);
    let trip = row(&mut workspace, &trips);
    let refused = apply(
        &mut workspace,
        Mutation::SetCell {
            block: trips.clone(),
            row: trip.clone(),
            field: host.clone(),
            value: Cell::Links(vec![ana.clone()]),
        },
    );
    assert_eq!(refused.unwrap_err(), Error::WrongKind);

    apply(
        &mut workspace,
        Mutation::SetFieldLink {
            block: trips.clone(),
            field: host.clone(),
            table: Some(people.clone()),
        },
    )
    .unwrap();
    set_cell(
        &mut workspace,
        &trips,
        &trip,
        &host,
        Cell::Links(vec![ana.clone()]),
    );
    let shown = workspace.rows(&trips, &all()).unwrap().rows;
    assert_eq!(
        shown[0].links,
        [(host.clone(), vec![(ana.clone(), "Ana".to_string())])]
    );

    let other = row(&mut workspace, &trips);
    let refused = apply(
        &mut workspace,
        Mutation::SetCell {
            block: trips.clone(),
            row: other,
            field: host.clone(),
            value: Cell::Links(vec![trip.clone()]),
        },
    );
    assert_eq!(refused.unwrap_err(), Error::NotFound);
}

#[test]
fn a_formula_reads_a_field_of_the_rows_a_link_field_holds() {
    let (mut workspace, _, page) = private_page("Trips");
    let (people, _) = table(&mut workspace, &page, "People");
    let (trips, _) = table(&mut workspace, &page, "Trips");
    let name = workspace.database(&people).unwrap().unwrap().fields[0]
        .id
        .clone();
    let age = field(&mut workspace, &people, "Age", FieldKind::Number);
    let ana = row(&mut workspace, &people);
    set_cell(
        &mut workspace,
        &people,
        &ana,
        &name,
        Cell::Text("Ana".into()),
    );
    set_cell(&mut workspace, &people, &ana, &age, Cell::Number(31.0));
    let ben = row(&mut workspace, &people);
    set_cell(
        &mut workspace,
        &people,
        &ben,
        &name,
        Cell::Text("Ben".into()),
    );
    set_cell(&mut workspace, &people, &ben, &age, Cell::Number(45.0));
    let host = field(&mut workspace, &trips, "Hosts", FieldKind::Link);
    apply(
        &mut workspace,
        Mutation::SetFieldLink {
            block: trips.clone(),
            field: host.clone(),
            table: Some(people.clone()),
        },
    )
    .unwrap();
    let both = row(&mut workspace, &trips);
    set_cell(
        &mut workspace,
        &trips,
        &both,
        &host,
        Cell::Links(vec![ana.clone(), ben.clone()]),
    );
    let one = row(&mut workspace, &trips);
    set_cell(
        &mut workspace,
        &trips,
        &one,
        &host,
        Cell::Links(vec![ana.clone()]),
    );
    let names = field(&mut workspace, &trips, "Names", FieldKind::Formula);
    let years = field(&mut workspace, &trips, "Years", FieldKind::Formula);
    let everyone = field(&mut workspace, &trips, "Everyone", FieldKind::Formula);
    for (field, formula) in [
        (&names, format!("CONCAT({{{host}}}.{{{name}}})")),
        (&years, format!("SUM({{{host}}}.{{{age}}})")),
        (&everyone, format!("COUNTA({{{trips}.{host}}}.{{{name}}})")),
    ] {
        apply(
            &mut workspace,
            Mutation::SetFieldFormula {
                block: trips.clone(),
                field: field.clone(),
                formula,
            },
        )
        .unwrap();
    }
    let computed = |workspace: &mut Workspace, row: &RowId| -> Vec<(String, String)> {
        let rows = workspace.rows(&trips, &all()).unwrap().rows;
        let found = rows.iter().find(|shown| shown.id == *row).unwrap();
        [&names, &years, &everyone]
            .into_iter()
            .map(|field| {
                let value = found
                    .computed
                    .iter()
                    .find(|(id, _)| id == field)
                    .unwrap()
                    .1
                    .to_string();
                (field.to_string(), value)
            })
            .collect()
    };
    let shown = |values: Vec<(String, String)>| -> Vec<String> {
        values.into_iter().map(|(_, value)| value).collect()
    };
    assert_eq!(
        shown(computed(&mut workspace, &both)),
        ["AnaBen", "76", "3"]
    );
    assert_eq!(shown(computed(&mut workspace, &one)), ["Ana", "31", "3"]);

    apply(
        &mut workspace,
        Mutation::RemoveRow {
            block: people.clone(),
            row: ben.clone(),
        },
    )
    .unwrap();
    assert_eq!(shown(computed(&mut workspace, &both)), ["Ana", "31", "2"]);
}

#[test]
fn a_calculation_line_reads_a_link_field_s_rows_and_names_both_references() {
    let (mut workspace, _, page) = private_page("Trips");
    let (people, _) = table(&mut workspace, &page, "People");
    let (trips, _) = table(&mut workspace, &page, "Trips");
    let name = workspace.database(&people).unwrap().unwrap().fields[0]
        .id
        .clone();
    let age = field(&mut workspace, &people, "Age", FieldKind::Number);
    let ana = row(&mut workspace, &people);
    set_cell(
        &mut workspace,
        &people,
        &ana,
        &name,
        Cell::Text("Ana".into()),
    );
    set_cell(&mut workspace, &people, &ana, &age, Cell::Number(31.0));
    let host = field(&mut workspace, &trips, "Hosts", FieldKind::Link);
    apply(
        &mut workspace,
        Mutation::SetFieldLink {
            block: trips.clone(),
            field: host.clone(),
            table: Some(people.clone()),
        },
    )
    .unwrap();
    let trip = row(&mut workspace, &trips);
    set_cell(
        &mut workspace,
        &trips,
        &trip,
        &host,
        Cell::Links(vec![ana.clone()]),
    );
    let (report, _) = block(
        &mut workspace,
        Mutation::AddCalculationBlock {
            page: page.clone(),
            after: None,
        },
    );
    let lines = workspace
        .calculation(&page, &report)
        .unwrap()
        .unwrap()
        .lines;
    apply(
        &mut workspace,
        Mutation::SetLine {
            page: page.clone(),
            block: report.clone(),
            line: lines[0].id.clone(),
            setup: LineSetup {
                label: "Years".into(),
                formula: format!("SUM({{{trips}.{host}}}.{{{age}}})"),
                style: LineStyle::Plain,
            },
        },
    )
    .unwrap();
    let line = workspace
        .calculation(&page, &report)
        .unwrap()
        .unwrap()
        .lines
        .remove(0);
    assert_eq!(line.value, Value::Number(31.0));
    assert_eq!(
        line.references,
        [
            Some("Trips.Hosts".to_string()),
            Some("People.Age".to_string())
        ]
    );
}

#[test]
fn a_link_cell_exports_its_rows_names_joined_by_commas() {
    let (mut workspace, _, page) = private_page("Trips");
    let (people, _) = table(&mut workspace, &page, "People");
    let (trips, _) = table(&mut workspace, &page, "Trips");
    let name = workspace.database(&people).unwrap().unwrap().fields[0]
        .id
        .clone();
    let ana = row(&mut workspace, &people);
    set_cell(
        &mut workspace,
        &people,
        &ana,
        &name,
        Cell::Text("Ana".into()),
    );
    let ben = row(&mut workspace, &people);
    set_cell(
        &mut workspace,
        &people,
        &ben,
        &name,
        Cell::Text("Ben".into()),
    );
    let host = field(&mut workspace, &trips, "Hosts", FieldKind::Link);
    apply(
        &mut workspace,
        Mutation::SetFieldLink {
            block: trips.clone(),
            field: host.clone(),
            table: Some(people.clone()),
        },
    )
    .unwrap();
    let trip = row(&mut workspace, &trips);
    set_cell(
        &mut workspace,
        &trips,
        &trip,
        &host,
        Cell::Links(vec![ana.clone(), ben.clone()]),
    );
    let text = workspace.export_markdown(&page, false).unwrap().files[0]
        .text
        .clone();
    assert!(text.contains("| Ana, Ben |"), "{text}");
}

#[test]
fn a_table_lists_its_charts_calculations_and_automations_and_revert_brings_them_back() {
    let (mut workspace, _, page) = private_page("Household budget");
    let (expenses, _) = table(&mut workspace, &page, "Expenses");
    let amount = field(&mut workspace, &expenses, "Amount", FieldKind::Number);
    let (chart, chart_view) = block(
        &mut workspace,
        Mutation::AddChartBlock {
            page: page.clone(),
            after: None,
        },
    );
    apply(
        &mut workspace,
        Mutation::RenameView {
            page: page.clone(),
            view: chart_view,
            title: "Spending".into(),
        },
    )
    .unwrap();
    apply(
        &mut workspace,
        Mutation::SetChart {
            page: page.clone(),
            block: chart,
            setup: ChartSetup {
                kind: ChartKind::Bar,
                source: Some(ChartSource::Table(expenses.clone())),
                group: None,
                value: ChartValue::Count,
            },
        },
    )
    .unwrap();
    let (calculation, _) = block(
        &mut workspace,
        Mutation::AddCalculationBlock {
            page: page.clone(),
            after: None,
        },
    );
    apply(
        &mut workspace,
        Mutation::AddLine {
            page: page.clone(),
            block: calculation,
            after: None,
            line: LineSetup {
                label: "Spent".into(),
                formula: format!("{{{expenses}.{amount}}}"),
                style: LineStyle::Plain,
            },
        },
    )
    .unwrap();
    let Created::Automation(flag) = created(
        &mut workspace,
        Mutation::CreateAutomation {
            setup: Box::new(AutomationSetup {
                name: "Flag".into(),
                trigger: Some(Trigger::RowAdded(expenses.clone())),
                conditions: Vec::new(),
                steps: Vec::new(),
            }),
        },
    ) else {
        panic!("an Automation")
    };
    let (months, _) = table(&mut workspace, &page, "Months");
    created(
        &mut workspace,
        Mutation::CreateAutomation {
            setup: Box::new(AutomationSetup {
                name: "Summary".into(),
                trigger: Some(Trigger::RowAdded(months)),
                conditions: Vec::new(),
                steps: vec![Step::AddRow {
                    table: expenses.clone(),
                    cells: Vec::new(),
                }],
            }),
        },
    );
    let dependents = vec![
        Dependent::Calculation(String::new()),
        Dependent::Chart("Spending".into()),
        Dependent::OwnAutomation("Flag".into()),
        Dependent::WorkspaceAutomation("Summary".into()),
    ];
    assert_eq!(workspace.table_dependents(&expenses).unwrap(), dependents);

    let deleted = apply(
        &mut workspace,
        Mutation::DeleteTable {
            block: expenses.clone(),
        },
    )
    .unwrap();
    let left = workspace.automations().unwrap();
    assert!(left.iter().all(|automation| automation.id != flag));
    let summary = left
        .iter()
        .find(|automation| automation.setup.name == "Summary")
        .unwrap();
    assert!(!summary.on);
    assert_eq!(
        summary.attention,
        Some(Attention::TableDeleted {
            name: "Expenses".into()
        })
    );

    workspace
        .revert(&owner(), std::slice::from_ref(&deleted.action))
        .unwrap();
    assert_eq!(workspace.table_dependents(&expenses).unwrap(), dependents);
    let summary = workspace
        .automations()
        .unwrap()
        .into_iter()
        .find(|automation| automation.setup.name == "Summary")
        .unwrap();
    assert!(summary.on);
    assert_eq!(summary.attention, None);
}

#[test]
fn a_copied_table_keeps_the_table_its_link_fields_point_to() {
    let mut home = Home::new();
    let (trips, _) = table(&mut home.workspace, &home.budget.clone(), "Trips");
    let link = home.field("Trip", FieldKind::Link);
    home.edit(Mutation::SetFieldLink {
        block: home.table.clone(),
        field: link.clone(),
        table: Some(trips.clone()),
    })
    .unwrap();
    let Created::Block { block: copy, .. } = home.create(Mutation::DuplicateTable {
        page: home.review.clone(),
        after: None,
        table: home.table.clone(),
        name: "Expenses copy".into(),
        tabs: Vec::new(),
    }) else {
        panic!("a Table")
    };
    let fields = home.workspace.database(&copy).unwrap().unwrap().fields;
    let copied = fields
        .iter()
        .find(|field| field.name == "Trip")
        .expect("the copied link field");
    assert_eq!(copied.link, Some(trips));
}
