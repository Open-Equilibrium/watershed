#![allow(clippy::unwrap_used)]

mod common;

use common::{Workspace, apply, owner, paragraphs, private_page, section, splice};
use liquid_core::{
    ActionId, BlockId, BlockKind, Cell, ChartKind, ChartSetup, ChartSource, ChartValue, Code,
    Created, Error, FieldId, Found, Mutation, PageId, Paragraph, RowId, SectionEdit, TextMark,
    TextStyle, ViewId,
};

fn edit(page: &PageId, block: &BlockId, edits: Vec<SectionEdit>) -> Mutation {
    Mutation::EditSection {
        page: page.clone(),
        block: block.clone(),
        edits,
    }
}

fn read(workspace: &mut Workspace, page: &PageId, block: &BlockId) -> Vec<Paragraph> {
    workspace.section(page, block).unwrap().expect("a Section")
}

fn views(workspace: &mut Workspace, page: &PageId) -> Vec<(BlockKind, BlockId, ViewId)> {
    workspace
        .views(page, 0, usize::MAX)
        .unwrap()
        .into_iter()
        .map(|view| (view.kind, view.block, view.id))
        .collect()
}

fn runs(paragraph: &Paragraph) -> Vec<(&str, &[TextMark])> {
    paragraph
        .runs
        .iter()
        .map(|run| (run.text.as_str(), run.marks.as_slice()))
        .collect()
}

#[test]
fn enter_splits_a_paragraph_and_backspace_joins_it_keeping_the_upper_marker() {
    let (mut workspace, _, trip) = private_page("Lisbon");
    let (plan, _) = section(&mut workspace, &trip, None, "Plan the trip");
    let style = |at, style| SectionEdit::Style { at, style };
    apply(
        &mut workspace,
        edit(&trip, &plan, vec![style(0, TextStyle::Heading(2))]),
    )
    .unwrap();
    let split = |at, style| SectionEdit::Split { at, style };
    apply(
        &mut workspace,
        edit(&trip, &plan, vec![split(5, TextStyle::Paragraph)]),
    )
    .unwrap();
    let read_back = read(&mut workspace, &trip, &plan);
    let texts: Vec<_> = read_back.iter().map(Paragraph::text).collect();
    assert_eq!(texts, ["Plan", " the trip"]);
    assert_eq!(read_back[0].style, TextStyle::Heading(2));
    assert_eq!(read_back[1].style, TextStyle::Paragraph);
    let heading = read_back[0].id.clone();

    apply(
        &mut workspace,
        edit(&trip, &plan, vec![split(1, TextStyle::Paragraph)]),
    )
    .unwrap();
    let above = read(&mut workspace, &trip, &plan);
    assert_eq!(above[0].text(), "", "⏎ at a start adds the empty one above");
    assert_eq!(above[1].text(), "Plan");
    assert_eq!(above[1].id, heading, "the text keeps its Paragraph");
    assert_eq!(above[1].style, TextStyle::Heading(2));

    apply(&mut workspace, splice(&trip, &plan, 6, 1, "")).unwrap();
    let joined = read(&mut workspace, &trip, &plan);
    let texts: Vec<_> = joined.iter().map(Paragraph::text).collect();
    assert_eq!(texts, ["", "Plan the trip"]);
    assert_eq!(
        joined[1].style,
        TextStyle::Heading(2),
        "the upper keeps its style"
    );
    assert_eq!(
        apply(
            &mut workspace,
            edit(&trip, &plan, vec![style(3, TextStyle::Quote)])
        )
        .unwrap_err(),
        Error::OutOfRange,
        "a style goes on a marker only"
    );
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
fn three_dashes_break_a_section_and_backspace_joins_it_again() {
    let (mut workspace, _, trip) = private_page("Lisbon");
    let (plan, view) = section(&mut workspace, &trip, None, "Plan\n---\nIdeas\nSintra");
    apply(
        &mut workspace,
        edit(
            &trip,
            &plan,
            vec![SectionEdit::Mark {
                start: 10,
                end: 15,
                mark: TextMark::Italic,
            }],
        ),
    )
    .unwrap();
    let ideas = read(&mut workspace, &trip, &plan)[2].id.clone();
    let broken = |at| Mutation::BreakSection {
        page: trip.clone(),
        view: view.clone(),
        at,
    };
    assert_eq!(
        apply(&mut workspace, broken(6)).unwrap_err(),
        Error::OutOfRange
    );
    let applied = apply(&mut workspace, broken(5)).unwrap();
    let Some(Created::Block {
        block: below,
        view: below_view,
    }) = applied.created
    else {
        panic!("a new Section");
    };
    assert_eq!(
        sections(&mut workspace, &trip),
        [
            vec!["Plan".to_string()],
            vec!["Ideas".into(), "Sintra".into()]
        ]
    );
    let moved = read(&mut workspace, &trip, &below);
    assert_eq!(
        moved[0].id, ideas,
        "a Paragraph keeps its ID in its new Section"
    );
    assert_eq!(runs(&moved[0]), [("Ideas", &[TextMark::Italic][..])]);

    let (_, last) = section(&mut workspace, &trip, Some(&below_view), "Notes\n---");
    apply(
        &mut workspace,
        Mutation::BreakSection {
            page: trip.clone(),
            view: last,
            at: 6,
        },
    )
    .unwrap();
    assert_eq!(
        sections(&mut workspace, &trip).last().unwrap(),
        &[String::new()],
        "--- at the end leaves an empty Paragraph below"
    );

    apply(
        &mut workspace,
        Mutation::JoinSection {
            page: trip.clone(),
            view: below_view,
        },
    )
    .unwrap();
    assert_eq!(
        sections(&mut workspace, &trip)[0],
        ["Plan", "Ideas", "Sintra"]
    );
    let joined = read(&mut workspace, &trip, &plan);
    assert_eq!(joined[1].id, ideas);
    assert_eq!(runs(&joined[1]), [("Ideas", &[TextMark::Italic][..])]);
    assert_eq!(paragraphs(&mut workspace, &trip, &below), None);
    assert_eq!(
        apply(
            &mut workspace,
            Mutation::JoinSection {
                page: trip.clone(),
                view,
            },
        )
        .unwrap_err(),
        Error::SectionBoundary,
        "the first Section has nothing above"
    );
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

#[test]
fn a_run_of_blocks_is_removed_as_one_action_and_one_undo_brings_it_back() {
    let (mut workspace, _, trip) = private_page("Lisbon");
    let (_, plan) = section(&mut workspace, &trip, None, "Plan");
    let (_, board) = common::block(
        &mut workspace,
        Mutation::AddWhiteboardBlock {
            page: trip.clone(),
            after: Some(plan.clone()),
        },
    );
    let (_, ideas) = section(&mut workspace, &trip, Some(&board), "Ideas");
    section(&mut workspace, &trip, Some(&ideas), "Tips");
    apply(
        &mut workspace,
        Mutation::RemoveViews {
            page: trip.clone(),
            first: board,
            last: ideas,
        },
    )
    .unwrap();
    assert_eq!(sections(&mut workspace, &trip), [vec!["Plan", "Tips"]]);
    workspace.undo(&owner()).unwrap().unwrap();
    assert_eq!(
        sections(&mut workspace, &trip),
        [
            vec!["Plan"],
            vec!["Whiteboard"],
            vec!["Ideas"],
            vec!["Tips"]
        ]
    );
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

    fn sum(&self) -> String {
        format!("SUM({{{}.{}}})", self.table, self.amount)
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

fn spend(
    workspace: &mut Workspace,
    budget: &PageId,
    expenses: &Expenses,
    text: &str,
) -> (BlockId, ViewId, ActionId) {
    let (block, view) = section(workspace, budget, None, text);
    let applied = apply(
        workspace,
        edit(
            budget,
            &block,
            vec![SectionEdit::Value {
                at: 8,
                formula: expenses.sum(),
            }],
        ),
    )
    .unwrap();
    (block, view, applied.action)
}

#[test]
fn a_formula_in_a_section_shows_its_value_and_follows_the_table_it_reads() {
    let (mut workspace, _, budget) = private_page("Budget");
    let expenses = Expenses::on(&mut workspace, &budget);
    let food = common::row(&mut workspace, &expenses.table);
    common::set_cell(
        &mut workspace,
        &expenses.table,
        &food,
        &expenses.amount,
        Cell::Number(384.5),
    );
    let (block, _, _) = spend(&mut workspace, &budget, &expenses, "Spent: ");
    assert_eq!(
        paragraphs(&mut workspace, &budget, &block).unwrap(),
        ["Spent: 1284.5"]
    );
    let shown = &read(&mut workspace, &budget, &block)[0];
    assert_eq!(
        shown.runs[1].marks,
        [TextMark::Value {
            formula: expenses.sum(),
            shown: "1284.5".into(),
        }],
        "the value is one run marked with its formula and result"
    );

    expenses.set(&mut workspace, 100.0);
    assert_eq!(
        paragraphs(&mut workspace, &budget, &block).unwrap(),
        ["Spent: 484.5"],
        "a changed Table updates the value the Section stores"
    );
    let export = workspace.export_markdown(&budget, false).unwrap();
    assert!(export.files[0].text.contains("Spent: 484.5"));

    common::set_cell(
        &mut workspace,
        &expenses.table,
        &expenses.rent,
        &expenses.amount,
        Cell::Empty,
    );
    apply(
        &mut workspace,
        Mutation::RemoveField {
            block: expenses.table.clone(),
            field: expenses.amount.clone(),
        },
    )
    .unwrap();
    assert_eq!(
        paragraphs(&mut workspace, &budget, &block).unwrap(),
        ["Spent: #REF!"],
        "a reference the value loses shows the missing-reference state"
    );
}

#[test]
fn a_section_value_reading_a_chart_follows_the_table_the_chart_draws() {
    let (mut workspace, _, budget) = private_page("Budget");
    let expenses = Expenses::on(&mut workspace, &budget);
    let (chart, _) = common::block(
        &mut workspace,
        Mutation::AddChartBlock {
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
fn a_section_value_shows_its_result_in_export_and_search() {
    let (mut workspace, _, budget) = private_page("Budget");
    let (block, _) = section(&mut workspace, &budget, None, "Spent:  and more");
    apply(
        &mut workspace,
        edit(
            &budget,
            &block,
            vec![SectionEdit::Value {
                at: 8,
                formula: "1284.5".into(),
            }],
        ),
    )
    .unwrap();
    let export = workspace.export_markdown(&budget, false).unwrap();
    assert!(export.files[0].text.contains("Spent: 1284.5 and more"));
    assert!(!export.files[0].text.contains('\u{fffc}'));
    assert_eq!(
        workspace.search("1284", Found::Text, 10).unwrap().len(),
        1,
        "the search finds the result the value shows"
    );
}

#[test]
fn a_section_value_that_cannot_be_read_is_refused_and_inserts_nothing() {
    let (mut workspace, _, budget) = private_page("Budget");
    let (block, _) = section(&mut workspace, &budget, None, "Spent: ");
    assert_eq!(
        apply(
            &mut workspace,
            edit(
                &budget,
                &block,
                vec![SectionEdit::Value {
                    at: 8,
                    formula: "SUM(".into(),
                }],
            ),
        )
        .unwrap_err(),
        Error::Formula { at: 4 }
    );
    assert_eq!(
        paragraphs(&mut workspace, &budget, &block).unwrap(),
        ["Spent: "]
    );
}

#[test]
fn a_section_holds_at_most_200_values_and_refuses_the_201st() {
    let (mut workspace, _, budget) = private_page("Budget");
    let (block, _) = section(&mut workspace, &budget, None, "Values: ");
    let mut at = 8;
    for number in 0..200 {
        let formula = number.to_string();
        apply(
            &mut workspace,
            edit(
                &budget,
                &block,
                vec![SectionEdit::Value {
                    at,
                    formula: formula.clone(),
                }],
            ),
        )
        .unwrap();
        at += 1;
    }
    assert_eq!(
        apply(
            &mut workspace,
            edit(
                &budget,
                &block,
                vec![SectionEdit::Value {
                    at,
                    formula: "200".into(),
                }],
            ),
        )
        .unwrap_err(),
        Error::TooLarge
    );
    let values = runs(&read(&mut workspace, &budget, &block)[0])
        .iter()
        .filter(|(_, marks)| {
            marks
                .iter()
                .any(|mark| matches!(mark, TextMark::Value { .. }))
        })
        .count();
    assert_eq!(values, 200);
}
