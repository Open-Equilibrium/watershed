#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    Applied, Attention, AutomationSetup, BlockId, Changed, ChartKind, ChartSetup, ChartSource,
    ChartValue, Created, Dependent, Error, FieldKind, LineSetup, LineStyle, Mutation, PageId, Step,
    Trigger, View, ViewId,
};

struct Home {
    workspace: Workspace,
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
fn a_chart_on_a_capabilities_page_is_listed_as_a_dependent_of_its_table() {
    let (mut workspace, _, page) = private_page("Household budget");
    let (expenses, _) = table(&mut workspace, &page, "Expenses");
    apply(&mut workspace, Mutation::CreateCapabilities { id: None }).unwrap();
    let Created::Page(instruction) = created(&mut workspace, Mutation::NewInstruction { id: None })
    else {
        panic!("a Page")
    };
    let (chart, view) = block(
        &mut workspace,
        Mutation::AddChartBlock {
            id: None,
            page: instruction.clone(),
            after: None,
        },
    );
    apply(
        &mut workspace,
        Mutation::RenameView {
            page: instruction.clone(),
            view,
            title: "Spending".into(),
        },
    )
    .unwrap();
    apply(
        &mut workspace,
        Mutation::SetChart {
            page: instruction,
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
    assert_eq!(
        workspace.table_dependents(&expenses).unwrap(),
        vec![Dependent::Chart("Spending".into())]
    );
}

#[test]
fn a_table_lists_its_charts_calculations_and_automations_and_revert_brings_them_back() {
    let (mut workspace, _, page) = private_page("Household budget");
    let (expenses, _) = table(&mut workspace, &page, "Expenses");
    let amount = field(&mut workspace, &expenses, "Amount", FieldKind::Number);
    let (chart, chart_view) = block(
        &mut workspace,
        Mutation::AddChartBlock {
            id: None,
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
            id: None,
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
