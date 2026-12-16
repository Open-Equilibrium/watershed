#![allow(clippy::unwrap_used)]

mod common;

use common::{Workspace, apply, paragraphs, private_page, section, splice};
use liquid_core::{
    BlockId, BlockKind, Cell, ChartKind, ChartSetup, ChartSource, ChartValue, Code, Created, Error,
    FieldId, Mutation, PageId, Paragraph, RowId, SectionEdit, TextStyle, ViewId,
};

fn edit(page: &PageId, block: &BlockId, edits: Vec<SectionEdit>) -> Mutation {
    Mutation::EditSection {
        page: page.clone(),
        block: block.clone(),
        edits,
    }
}

fn views(workspace: &mut Workspace, page: &PageId) -> Vec<(BlockKind, BlockId, ViewId)> {
    workspace
        .views(page, 0, usize::MAX)
        .unwrap()
        .into_iter()
        .map(|view| (view.kind, view.block, view.id))
        .collect()
}

fn sections(workspace: &mut Workspace, page: &PageId) -> Vec<Vec<String>> {
    views(workspace, page)
        .into_iter()
        .map(|(kind, block, _)| match kind {
            BlockKind::Section => paragraphs(workspace, page, &block).unwrap(),
            _ => vec![format!("{kind:?}")],
        })
        .collect()
}

#[test]
fn a_paragraph_turns_into_code_splitting_its_section_and_back_joining_it() {
    let (mut workspace, _, api) = private_page("API design");
    let (_, view) = section(
        &mut workspace,
        &api,
        None,
        "Shares round:\nshare()\nReports",
    );
    let applied = apply(
        &mut workspace,
        Mutation::TurnIntoCode {
            id: None,
            page: api.clone(),
            view: view.clone(),
            at: 14,
        },
    )
    .unwrap();
    let Some(Created::Block { block: code, .. }) = applied.created else {
        panic!("a Code Block");
    };
    assert_eq!(
        sections(&mut workspace, &api),
        [
            vec!["Shares round:".to_string()],
            vec!["Code".into()],
            vec!["Reports".into()]
        ]
    );
    apply(
        &mut workspace,
        Mutation::EditText {
            page: api.clone(),
            block: code.clone(),
            at: 7,
            delete: 0,
            insert: " {\n  return 0;\n}".into(),
        },
    )
    .unwrap();
    apply(
        &mut workspace,
        Mutation::SetCodeLanguage {
            page: api.clone(),
            block: code.clone(),
            language: "typescript".into(),
        },
    )
    .unwrap();
    workspace.close_page(&api);
    assert_eq!(
        workspace.code(&api, &code).unwrap(),
        Some(Code {
            text: "share() {\n  return 0;\n}".into(),
            language: "typescript".into(),
        })
    );

    let code_view = views(&mut workspace, &api)[1].2.clone();
    for refused in [
        splice(&api, &code, 1, 0, "x"),
        Mutation::BreakSection {
            id: None,
            page: api.clone(),
            view: code_view.clone(),
            at: 1,
        },
        Mutation::JoinSection {
            page: api.clone(),
            view: code_view,
        },
    ] {
        assert!(
            matches!(
                apply(&mut workspace, refused.clone()),
                Err(Error::NotFound | Error::WrongKind)
            ),
            "{refused:?}"
        );
    }
    let applied = apply(
        &mut workspace,
        Mutation::TurnIntoText {
            page: api.clone(),
            block: code.clone(),
        },
    )
    .unwrap();
    assert_eq!(
        sections(&mut workspace, &api),
        [vec![
            "Shares round:".to_string(),
            "share() {".into(),
            "  return 0;".into(),
            "}".into(),
            "Reports".into()
        ]],
        "the Section around it joins again, one Paragraph per line"
    );
    assert!(matches!(applied.created, Some(Created::Block { .. })));
    assert_eq!(workspace.code(&api, &code).unwrap(), None);
}

#[test]
fn a_lone_paragraph_turns_into_math_and_back_into_a_section() {
    let (mut workspace, _, physics) = private_page("Physics notes");
    let (roots, view) = section(&mut workspace, &physics, None, "x = ");
    let applied = apply(
        &mut workspace,
        Mutation::TurnIntoMath {
            id: None,
            page: physics.clone(),
            view,
            at: 0,
        },
    )
    .unwrap();
    let Some(Created::Block { block: math, .. }) = applied.created else {
        panic!("a Math Block");
    };
    assert_eq!(
        sections(&mut workspace, &physics),
        [vec!["Math".to_string()]]
    );
    assert_eq!(paragraphs(&mut workspace, &physics, &roots), None);
    assert_eq!(
        workspace.math(&physics, &math).unwrap().as_deref(),
        Some("x = ")
    );
    apply(
        &mut workspace,
        Mutation::TurnIntoText {
            page: physics.clone(),
            block: math.clone(),
        },
    )
    .unwrap();
    assert_eq!(
        sections(&mut workspace, &physics),
        [vec!["x = ".to_string()]]
    );
    assert_eq!(workspace.math(&physics, &math).unwrap(), None);
}

struct Expenses {
    table: BlockId,
    amount: FieldId,
    rent: RowId,
}

impl Expenses {
    fn on(workspace: &mut Workspace, page: &PageId) -> Self {
        let (table, _) = common::table(workspace, page, "Expenses");
        let amount = common::field(workspace, &table, "Amount", liquid_core::FieldKind::Number);
        let rent = common::row(workspace, &table);
        let expenses = Self {
            table,
            amount,
            rent,
        };
        expenses.set(workspace, 900.0);
        expenses
    }

    fn set(&self, workspace: &mut Workspace, value: f64) {
        common::set_cell(
            workspace,
            &self.table,
            &self.rent,
            &self.amount,
            Cell::Number(value),
        );
    }
}

#[test]
fn a_section_value_reading_a_chart_follows_the_table_the_chart_draws() {
    let (mut workspace, _, budget) = private_page("Budget");
    let expenses = Expenses::on(&mut workspace, &budget);
    let (chart, _) = common::block(
        &mut workspace,
        Mutation::AddChartBlock {
            id: None,
            page: budget.clone(),
            after: None,
        },
    );
    apply(
        &mut workspace,
        Mutation::SetChart {
            page: budget.clone(),
            block: chart.clone(),
            setup: ChartSetup {
                kind: ChartKind::Bar,
                source: Some(ChartSource::Table(expenses.table.clone())),
                group: None,
                value: ChartValue::Sum(expenses.amount.clone()),
            },
        },
    )
    .unwrap();
    let (block, _) = section(&mut workspace, &budget, None, "Spent: ");
    apply(
        &mut workspace,
        edit(
            &budget,
            &block,
            vec![SectionEdit::Value {
                at: 8,
                formula: format!("SUM({{{budget}.{chart}}})"),
            }],
        ),
    )
    .unwrap();
    assert_eq!(
        paragraphs(&mut workspace, &budget, &block).unwrap(),
        ["Spent: 900"]
    );
    expenses.set(&mut workspace, 50.0);
    assert_eq!(
        paragraphs(&mut workspace, &budget, &block).unwrap(),
        ["Spent: 50"],
        "a chart the value reads follows the Table the chart draws"
    );
}

#[test]
fn an_append_adds_a_top_level_paragraph_after_an_indented_tail() {
    let (mut workspace, _, api) = private_page("API design");
    let (block, _) = section(&mut workspace, &api, None, "Days\nMonday");
    apply(
        &mut workspace,
        edit(&api, &block, vec![SectionEdit::Indent { at: 5, level: 2 }]),
    )
    .unwrap();
    apply(
        &mut workspace,
        edit(
            &api,
            &block,
            vec![SectionEdit::Append {
                style: TextStyle::Quote,
            }],
        ),
    )
    .unwrap();
    let appended = workspace.section(&api, &block).unwrap().unwrap();
    assert_eq!(
        appended.iter().map(Paragraph::text).collect::<Vec<_>>(),
        ["Days", "Monday", ""]
    );
    assert_eq!(
        appended
            .iter()
            .map(|paragraph| paragraph.indent)
            .collect::<Vec<_>>(),
        [0, 2, 0],
        "the appended paragraph is top-level, not nested in the indented one"
    );
    assert_eq!(appended[2].style, TextStyle::Quote);
}
