#![allow(clippy::unwrap_used)]

mod common;

use common::{Workspace, apply, created, owner, paragraphs, private_page, section, splice};
use liquid_core::{
    BlockId, BlockKind, Cell, ChartKind, ChartSetup, ChartSource, ChartValue, Code, Created, Error,
    FieldKind, Found, LineSetup, LineStyle, Mutation, PageId, Paragraph, SectionEdit, TextMark,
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
fn a_section_s_paragraphs_edit_in_utf16_units_around_their_markers() {
    let (mut workspace, _, trip) = private_page("Lisbon");
    let (plan, _) = section(&mut workspace, &trip, None, "Five days\nSintra 🌄");
    assert_eq!(
        paragraphs(&mut workspace, &trip, &plan).unwrap(),
        ["Five days", "Sintra 🌄"]
    );
    apply(&mut workspace, splice(&trip, &plan, 1, 4, "Six")).unwrap();
    apply(&mut workspace, splice(&trip, &plan, 19, 0, "!")).unwrap();
    assert_eq!(
        paragraphs(&mut workspace, &trip, &plan).unwrap(),
        ["Six days", "Sintra 🌄!"]
    );
    for (at, delete) in [(0, 1), (0, 0), (18, 0), (17, 1), (21, 0)] {
        assert_eq!(
            apply(&mut workspace, splice(&trip, &plan, at, delete, "x")).unwrap_err(),
            Error::OutOfRange,
            "at {at}, delete {delete}"
        );
    }
    let ids: Vec<_> = read(&mut workspace, &trip, &plan)
        .into_iter()
        .map(|paragraph| paragraph.id)
        .collect();
    assert_ne!(ids[0], ids[1]);
    workspace.close_page(&trip);
    let reopened: Vec<_> = read(&mut workspace, &trip, &plan)
        .into_iter()
        .map(|paragraph| paragraph.id)
        .collect();
    assert_eq!(reopened, ids, "stored, so read again after the Page closed");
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

#[test]
fn bold_grows_at_its_end_a_link_does_not_and_typed_text_takes_exact_marks() {
    let (mut workspace, _, trip) = private_page("Lisbon");
    let (note, _) = section(&mut workspace, &trip, None, "bold link");
    let link = TextMark::Link("https://example.com".into());
    let mark = |start, end, mark| SectionEdit::Mark { start, end, mark };
    apply(
        &mut workspace,
        edit(
            &trip,
            &note,
            vec![mark(1, 5, TextMark::Bold), mark(6, 10, link.clone())],
        ),
    )
    .unwrap();
    apply(&mut workspace, splice(&trip, &note, 10, 0, "!")).unwrap();
    apply(&mut workspace, splice(&trip, &note, 5, 0, "er")).unwrap();
    let typed = |at, text: &str, marks| SectionEdit::Insert {
        at,
        text: text.into(),
        marks,
    };
    apply(
        &mut workspace,
        edit(&trip, &note, vec![typed(7, ",", Vec::new())]),
    )
    .unwrap();
    let read_back = read(&mut workspace, &trip, &note);
    assert_eq!(
        runs(&read_back[0]),
        [
            ("bolder", &[TextMark::Bold][..]),
            (", ", &[][..]),
            ("link", &[link.clone()][..]),
            ("!", &[][..]),
        ]
    );

    apply(
        &mut workspace,
        edit(&trip, &note, vec![SectionEdit::Clear { start: 1, end: 14 }]),
    )
    .unwrap();
    assert_eq!(
        runs(&read(&mut workspace, &trip, &note)[0]),
        [("bolder, link!", &[][..])]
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
fn breaking_at_the_first_paragraph_removes_it_and_keeps_the_rest_in_place() {
    let (mut workspace, _, trip) = private_page("Lisbon");
    let (plan, view) = section(&mut workspace, &trip, None, "/table\nIdeas");
    let ideas = read(&mut workspace, &trip, &plan)[1].id.clone();
    let broken = |view: &ViewId| Mutation::BreakSection {
        page: trip.clone(),
        view: view.clone(),
        at: 0,
    };
    let applied = apply(&mut workspace, broken(&view)).unwrap();
    assert_eq!(applied.created, None);
    assert_eq!(sections(&mut workspace, &trip), [["Ideas"]]);
    assert_eq!(read(&mut workspace, &trip, &plan)[0].id, ideas);

    let (lone, alone) = section(&mut workspace, &trip, Some(&view), "/chart");
    apply(
        &mut workspace,
        edit(
            &trip,
            &lone,
            vec![SectionEdit::Style {
                at: 0,
                style: TextStyle::Heading(1),
            }],
        ),
    )
    .unwrap();
    apply(&mut workspace, broken(&alone)).unwrap();
    let left = read(&mut workspace, &trip, &lone);
    assert_eq!(
        (left.len(), left[0].text(), left[0].style),
        (1, String::new(), TextStyle::Paragraph),
        "a lone Paragraph leaves one empty Paragraph"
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
fn removing_a_block_between_sections_joins_them_and_removing_a_section_does_not() {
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
    let (_, notes) = section(&mut workspace, &trip, Some(&ideas), "Notes");
    section(&mut workspace, &trip, Some(&notes), "Tips");
    let remove = |view: &ViewId| Mutation::RemoveView {
        page: trip.clone(),
        view: view.clone(),
    };
    apply(&mut workspace, remove(&notes)).unwrap();
    assert_eq!(
        sections(&mut workspace, &trip),
        [
            vec!["Plan"],
            vec!["Whiteboard"],
            vec!["Ideas"],
            vec!["Tips"]
        ]
    );
    apply(&mut workspace, remove(&board)).unwrap();
    assert_eq!(
        sections(&mut workspace, &trip),
        [vec!["Plan", "Ideas"], vec!["Tips"]]
    );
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

#[test]
fn a_run_that_starts_at_a_section_keeps_the_section_below_it() {
    let (mut workspace, _, trip) = private_page("Lisbon");
    let (_, plan) = section(&mut workspace, &trip, None, "Plan");
    let (_, board) = common::block(
        &mut workspace,
        Mutation::AddWhiteboardBlock {
            page: trip.clone(),
            after: Some(plan.clone()),
        },
    );
    section(&mut workspace, &trip, Some(&board), "Ideas");
    apply(
        &mut workspace,
        Mutation::RemoveViews {
            page: trip.clone(),
            first: plan,
            last: board,
        },
    )
    .unwrap();
    assert_eq!(sections(&mut workspace, &trip), [vec!["Ideas"]]);
}

#[test]
fn a_run_inside_sections_joins_the_sections_around_it_once() {
    let (mut workspace, _, trip) = private_page("Lisbon");
    let (_, intro) = section(&mut workspace, &trip, None, "Intro");
    let (_, plan) = section(&mut workspace, &trip, Some(&intro), "Plan");
    let (_, board) = common::block(
        &mut workspace,
        Mutation::AddWhiteboardBlock {
            page: trip.clone(),
            after: Some(plan.clone()),
        },
    );
    section(&mut workspace, &trip, Some(&board), "Ideas");
    apply(
        &mut workspace,
        Mutation::RemoveViews {
            page: trip.clone(),
            first: plan,
            last: board,
        },
    )
    .unwrap();
    assert_eq!(sections(&mut workspace, &trip), [vec!["Intro", "Ideas"]]);
}

#[test]
fn undo_brings_back_marks_and_a_joined_paragraph_with_its_id_and_style() {
    let (mut workspace, _, trip) = private_page("Lisbon");
    let (plan, _) = section(&mut workspace, &trip, None, "Plan\nIdeas");
    apply(
        &mut workspace,
        edit(
            &trip,
            &plan,
            vec![
                SectionEdit::Style {
                    at: 5,
                    style: TextStyle::Bullet,
                },
                SectionEdit::Mark {
                    start: 6,
                    end: 11,
                    mark: TextMark::Bold,
                },
            ],
        ),
    )
    .unwrap();
    let before = read(&mut workspace, &trip, &plan);
    workspace.undo(&owner()).unwrap().expect("an undo");
    let plain = read(&mut workspace, &trip, &plan);
    assert_eq!(plain[1].style, TextStyle::Paragraph);
    assert_eq!(runs(&plain[1]), [("Ideas", &[][..])]);
    workspace.redo(&owner()).unwrap().expect("a redo");
    assert_eq!(read(&mut workspace, &trip, &plan), before);

    apply(&mut workspace, splice(&trip, &plan, 5, 6, "")).unwrap();
    assert_eq!(paragraphs(&mut workspace, &trip, &plan).unwrap(), ["Plan"]);
    workspace.undo(&owner()).unwrap().expect("an undo");
    assert_eq!(read(&mut workspace, &trip, &plan), before);
}

#[test]
fn pasted_markdown_puts_code_and_math_blocks_between_sections_in_one_action() {
    let (mut workspace, _, trip) = private_page("Lisbon");
    let (_, view) = section(&mut workspace, &trip, None, "Plan\nIdeas\nSintra");
    let pasted = "Intro\n```sh\nls\n```\nOutro\n$$\nx\n$$\n";
    let applied = apply(
        &mut workspace,
        Mutation::PasteMarkdown {
            page: trip.clone(),
            view: view.clone(),
            at: 5,
            text: pasted.into(),
        },
    )
    .unwrap();
    assert_eq!(
        sections(&mut workspace, &trip),
        [
            vec!["Plan".to_string()],
            vec!["Intro".into()],
            vec!["Code".into()],
            vec!["Outro".into()],
            vec!["Math".into()],
            vec!["Ideas".into(), "Sintra".into()],
        ]
    );
    let shown = views(&mut workspace, &trip);
    let Some(Created::Block { view: tail, .. }) = applied.created else {
        panic!("the Section after the paste");
    };
    assert_eq!(shown[5].2, tail, "the caret goes to the Section after it");
    assert_eq!(
        workspace
            .code(&trip, &shown[2].1)
            .unwrap()
            .map(|code| code.text),
        Some("ls".into())
    );
    workspace.undo(&owner()).unwrap().expect("an undo");
    assert_eq!(
        sections(&mut workspace, &trip),
        [vec!["Plan".to_string(), "Ideas".into(), "Sintra".into()]],
        "one Action"
    );

    apply(
        &mut workspace,
        Mutation::PasteMarkdown {
            page: trip.clone(),
            view,
            at: 0,
            text: "$$\ny\n$$".into(),
        },
    )
    .unwrap();
    assert_eq!(
        sections(&mut workspace, &trip),
        [
            vec!["Math".to_string()],
            vec!["Plan".into(), "Ideas".into(), "Sintra".into()],
        ]
    );
}

#[test]
fn a_formula_in_a_section_shows_its_value_and_follows_the_table_it_reads() {
    let (mut workspace, _, budget) = private_page("Budget");
    let (expenses, _) = common::table(&mut workspace, &budget, "Expenses");
    let amount = common::field(
        &mut workspace,
        &expenses,
        "Amount",
        liquid_core::FieldKind::Number,
    );
    let rent = common::row(&mut workspace, &expenses);
    common::set_cell(
        &mut workspace,
        &expenses,
        &rent,
        &amount,
        Cell::Number(900.0),
    );
    let food = common::row(&mut workspace, &expenses);
    common::set_cell(
        &mut workspace,
        &expenses,
        &food,
        &amount,
        Cell::Number(384.5),
    );
    let (block, _) = section(&mut workspace, &budget, None, "Spent: ");
    let formula = format!("SUM({{{expenses}.{amount}}})");
    apply(
        &mut workspace,
        edit(
            &budget,
            &block,
            vec![SectionEdit::Value {
                at: 8,
                formula: formula.clone(),
            }],
        ),
    )
    .unwrap();
    assert_eq!(
        paragraphs(&mut workspace, &budget, &block).unwrap(),
        ["Spent: 1284.5"]
    );
    let shown = &read(&mut workspace, &budget, &block)[0];
    assert_eq!(
        shown.runs[1].marks,
        [TextMark::Value {
            formula: formula.clone(),
            shown: "1284.5".into(),
        }],
        "the value is one run marked with its formula and result"
    );

    common::set_cell(
        &mut workspace,
        &expenses,
        &rent,
        &amount,
        Cell::Number(100.0),
    );
    assert_eq!(
        paragraphs(&mut workspace, &budget, &block).unwrap(),
        ["Spent: 484.5"],
        "a changed Table updates the value the Section stores"
    );
    let export = workspace.export_markdown(&budget, false).unwrap();
    assert!(export.files[0].text.contains("Spent: 484.5"));

    common::set_cell(&mut workspace, &expenses, &rent, &amount, Cell::Empty);
    apply(
        &mut workspace,
        Mutation::RemoveField {
            block: expenses.clone(),
            field: amount.clone(),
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
fn a_section_value_recalculates_without_moving_the_text_after_it() {
    let (mut workspace, _, budget) = private_page("Budget");
    let (expenses, _) = common::table(&mut workspace, &budget, "Expenses");
    let amount = common::field(
        &mut workspace,
        &expenses,
        "Amount",
        liquid_core::FieldKind::Number,
    );
    let rent = common::row(&mut workspace, &expenses);
    common::set_cell(
        &mut workspace,
        &expenses,
        &rent,
        &amount,
        Cell::Number(900.0),
    );
    let food = common::row(&mut workspace, &expenses);
    common::set_cell(
        &mut workspace,
        &expenses,
        &food,
        &amount,
        Cell::Number(384.5),
    );
    let (block, _) = section(&mut workspace, &budget, None, "Spent:  and more");
    apply(
        &mut workspace,
        edit(
            &budget,
            &block,
            vec![SectionEdit::Value {
                at: 8,
                formula: format!("SUM({{{expenses}.{amount}}})"),
            }],
        ),
    )
    .unwrap();
    assert_eq!(
        runs(&read(&mut workspace, &budget, &block)[0])[1].0,
        "\u{fffc}",
        "a value is one character in the text"
    );
    assert_eq!(
        paragraphs(&mut workspace, &budget, &block).unwrap(),
        ["Spent: 1284.5 and more"]
    );

    common::set_cell(
        &mut workspace,
        &expenses,
        &rent,
        &amount,
        Cell::Number(100.0),
    );
    assert_eq!(
        paragraphs(&mut workspace, &budget, &block).unwrap(),
        ["Spent: 484.5 and more"],
        "the value shows its new result"
    );
    apply(&mut workspace, splice(&budget, &block, 9, 0, "!")).unwrap();
    assert_eq!(
        paragraphs(&mut workspace, &budget, &block).unwrap(),
        ["Spent: 484.5! and more"],
        "text at the offset after the value lands after it"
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
fn a_value_in_a_paragraph_that_turns_into_code_keeps_its_result() {
    let (mut workspace, _, budget) = private_page("Budget");
    let (block, view) = section(&mut workspace, &budget, None, "Intro\nSpent:  now");
    apply(
        &mut workspace,
        edit(
            &budget,
            &block,
            vec![SectionEdit::Value {
                at: 14,
                formula: "1284.5".into(),
            }],
        ),
    )
    .unwrap();
    let applied = apply(
        &mut workspace,
        Mutation::TurnIntoCode {
            page: budget.clone(),
            view,
            at: 6,
        },
    )
    .unwrap();
    let Some(Created::Block { block: code, .. }) = applied.created else {
        panic!("a Code Block");
    };
    assert_eq!(
        workspace.code(&budget, &code).unwrap(),
        Some(Code {
            text: "Spent: 1284.5 now".into(),
            language: String::new(),
        })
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
fn a_section_value_follows_its_table_past_writes_to_other_blocks() {
    let (mut workspace, _, budget) = private_page("Budget");
    let (expenses, _) = common::table(&mut workspace, &budget, "Expenses");
    let amount = common::field(
        &mut workspace,
        &expenses,
        "Amount",
        liquid_core::FieldKind::Number,
    );
    let rent = common::row(&mut workspace, &expenses);
    common::set_cell(
        &mut workspace,
        &expenses,
        &rent,
        &amount,
        Cell::Number(900.0),
    );
    let (block, _) = section(&mut workspace, &budget, None, "Spent: ");
    apply(
        &mut workspace,
        edit(
            &budget,
            &block,
            vec![SectionEdit::Value {
                at: 8,
                formula: format!("SUM({{{expenses}.{amount}}})"),
            }],
        ),
    )
    .unwrap();
    let (note, _) = section(&mut workspace, &budget, None, "Plan");
    apply(&mut workspace, splice(&budget, &note, 1, 0, "Our ")).unwrap();
    common::set_cell(
        &mut workspace,
        &expenses,
        &rent,
        &amount,
        Cell::Number(50.0),
    );
    assert_eq!(
        paragraphs(&mut workspace, &budget, &block).unwrap(),
        ["Spent: 50"]
    );
}

#[test]
fn a_section_value_reading_a_chart_follows_the_table_the_chart_draws() {
    let (mut workspace, _, budget) = private_page("Budget");
    let (expenses, _) = common::table(&mut workspace, &budget, "Expenses");
    let amount = common::field(&mut workspace, &expenses, "Amount", FieldKind::Number);
    let rent = common::row(&mut workspace, &expenses);
    common::set_cell(
        &mut workspace,
        &expenses,
        &rent,
        &amount,
        Cell::Number(900.0),
    );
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
                source: Some(ChartSource::Table(expenses.clone())),
                group: None,
                value: ChartValue::Sum(amount.clone()),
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
    common::set_cell(
        &mut workspace,
        &expenses,
        &rent,
        &amount,
        Cell::Number(50.0),
    );
    assert_eq!(
        paragraphs(&mut workspace, &budget, &block).unwrap(),
        ["Spent: 50"],
        "a chart the value reads follows the Table the chart draws"
    );
}

#[test]
fn a_section_value_reading_a_chart_of_a_broken_calculation_shows_its_reference_error() {
    let (mut workspace, _, budget) = private_page("Budget");
    let (report, _) = common::block(
        &mut workspace,
        Mutation::AddCalculationBlock {
            page: budget.clone(),
            after: None,
        },
    );
    let first = workspace
        .calculation(&budget, &report)
        .unwrap()
        .unwrap()
        .lines[0]
        .id
        .clone();
    apply(
        &mut workspace,
        Mutation::SetLine {
            page: budget.clone(),
            block: report.clone(),
            line: first.clone(),
            setup: LineSetup {
                label: "Loop".into(),
                formula: format!("{{{budget}.{report}.{first}}} + 1"),
                style: LineStyle::Plain,
            },
        },
    )
    .unwrap();
    created(
        &mut workspace,
        Mutation::AddLine {
            page: budget.clone(),
            block: report.clone(),
            after: Some(first),
            line: LineSetup {
                label: "Rent".into(),
                formula: "5".into(),
                style: LineStyle::Plain,
            },
        },
    );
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
                source: Some(ChartSource::Calculation {
                    page: budget.clone(),
                    block: report.clone(),
                }),
                group: None,
                value: ChartValue::Count,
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
        ["Spent: #REF!"],
        "a chart of a calculation with a reference error is not a partial series"
    );
}

#[test]
fn a_section_value_keeps_following_its_table_after_undo_and_reopen() {
    let (mut workspace, _, budget) = private_page("Budget");
    let (expenses, _) = common::table(&mut workspace, &budget, "Expenses");
    let amount = common::field(
        &mut workspace,
        &expenses,
        "Amount",
        liquid_core::FieldKind::Number,
    );
    let rent = common::row(&mut workspace, &expenses);
    common::set_cell(
        &mut workspace,
        &expenses,
        &rent,
        &amount,
        Cell::Number(900.0),
    );
    let (block, view) = section(&mut workspace, &budget, None, "Spent: ");
    apply(
        &mut workspace,
        edit(
            &budget,
            &block,
            vec![SectionEdit::Value {
                at: 8,
                formula: format!("SUM({{{expenses}.{amount}}})"),
            }],
        ),
    )
    .unwrap();
    apply(
        &mut workspace,
        Mutation::RemoveView {
            page: budget.clone(),
            view,
        },
    )
    .unwrap();
    workspace.undo(&owner()).unwrap().expect("an undo");
    let mut workspace = Workspace::open(workspace.into_store()).unwrap();
    common::set_cell(
        &mut workspace,
        &expenses,
        &rent,
        &amount,
        Cell::Number(50.0),
    );
    assert_eq!(
        paragraphs(&mut workspace, &budget, &block).unwrap(),
        ["Spent: 50"]
    );
}

#[test]
fn a_copied_page_s_section_values_follow_the_table_they_read() {
    let (mut workspace, _, budget) = private_page("Budget");
    let (expenses, _) = common::table(&mut workspace, &budget, "Expenses");
    let amount = common::field(
        &mut workspace,
        &expenses,
        "Amount",
        liquid_core::FieldKind::Number,
    );
    let rent = common::row(&mut workspace, &expenses);
    common::set_cell(
        &mut workspace,
        &expenses,
        &rent,
        &amount,
        Cell::Number(900.0),
    );
    let (block, _) = section(&mut workspace, &budget, None, "Spent: ");
    apply(
        &mut workspace,
        edit(
            &budget,
            &block,
            vec![SectionEdit::Value {
                at: 8,
                formula: format!("SUM({{{expenses}.{amount}}})"),
            }],
        ),
    )
    .unwrap();
    let Some(Created::Page(copy)) = apply(
        &mut workspace,
        Mutation::DuplicatePage {
            page: budget.clone(),
            template: false,
        },
    )
    .unwrap()
    .created
    else {
        panic!("a Page")
    };
    let copied = workspace
        .views(&copy, 0, usize::MAX)
        .unwrap()
        .into_iter()
        .find(|view| view.kind == BlockKind::Section)
        .unwrap()
        .block;
    common::set_cell(
        &mut workspace,
        &expenses,
        &rent,
        &amount,
        Cell::Number(50.0),
    );
    assert_eq!(
        paragraphs(&mut workspace, &copy, &copied).unwrap(),
        ["Spent: 50"]
    );
    assert_eq!(
        paragraphs(&mut workspace, &budget, &block).unwrap(),
        ["Spent: 50"]
    );
}

#[test]
fn restoring_a_page_s_section_shows_the_table_it_reads_as_it_stands_now() {
    let (mut workspace, area, budget) = private_page("Budget");
    let ledger = common::page(&mut workspace, &area, "Ledger");
    let (expenses, _) = common::table(&mut workspace, &ledger, "Expenses");
    let amount = common::field(
        &mut workspace,
        &expenses,
        "Amount",
        liquid_core::FieldKind::Number,
    );
    let rent = common::row(&mut workspace, &expenses);
    common::set_cell(
        &mut workspace,
        &expenses,
        &rent,
        &amount,
        Cell::Number(900.0),
    );
    let (block, _) = section(&mut workspace, &budget, None, "Spent: ");
    let inserted = apply(
        &mut workspace,
        edit(
            &budget,
            &block,
            vec![SectionEdit::Value {
                at: 8,
                formula: format!("SUM({{{expenses}.{amount}}})"),
            }],
        ),
    )
    .unwrap()
    .action;
    common::set_cell(
        &mut workspace,
        &expenses,
        &rent,
        &amount,
        Cell::Number(50.0),
    );
    assert_eq!(
        paragraphs(&mut workspace, &budget, &block).unwrap(),
        ["Spent: 50"]
    );

    workspace.restore(&owner(), &budget, &inserted).unwrap();
    assert_eq!(
        paragraphs(&mut workspace, &budget, &block).unwrap(),
        ["Spent: 50"],
        "the restored Section reads the table as it stands, which the restore does not change"
    );
}

#[test]
fn an_empty_formula_result_keeps_its_chip_as_a_dash() {
    let (mut workspace, _, budget) = private_page("Budget");
    let (block, _) = section(&mut workspace, &budget, None, "Note: ");
    apply(
        &mut workspace,
        edit(
            &budget,
            &block,
            vec![SectionEdit::Value {
                at: 7,
                formula: "\"\"".into(),
            }],
        ),
    )
    .unwrap();
    let shown = read(&mut workspace, &budget, &block);
    assert_eq!(shown[0].text(), "Note: –");
    assert_eq!(
        runs(&shown[0])[1].1,
        [TextMark::Value {
            formula: "\"\"".into(),
            shown: "–".into(),
        }]
    );
    let (other, _) = section(&mut workspace, &budget, None, "Other");
    assert_eq!(read(&mut workspace, &budget, &block)[0].text(), "Note: –");
    assert_eq!(read(&mut workspace, &budget, &other)[0].text(), "Other");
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

#[test]
fn a_paragraph_indents_up_to_six_levels_and_enter_keeps_its_level() {
    let (mut workspace, _, trip) = private_page("Lisbon");
    let (plan, _) = section(&mut workspace, &trip, None, "Plan the trip");
    let indent = |at, level| SectionEdit::Indent { at, level };
    apply(&mut workspace, edit(&trip, &plan, vec![indent(0, 6)])).unwrap();
    assert_eq!(read(&mut workspace, &trip, &plan)[0].indent, 6);
    assert_eq!(
        apply(&mut workspace, edit(&trip, &plan, vec![indent(0, 7)])).unwrap_err(),
        Error::OutOfRange
    );
    apply(
        &mut workspace,
        edit(
            &trip,
            &plan,
            vec![SectionEdit::Split {
                at: 5,
                style: TextStyle::Bullet,
            }],
        ),
    )
    .unwrap();
    let levels: Vec<u8> = read(&mut workspace, &trip, &plan)
        .iter()
        .map(|paragraph| paragraph.indent)
        .collect();
    assert_eq!(levels, [6, 6]);
}

#[test]
fn a_toggle_is_a_paragraph_style_that_folds_and_is_not_a_block() {
    let (mut workspace, _, trip) = private_page("Lisbon");
    let (plan, _) = section(&mut workspace, &trip, None, "Days");
    let style = |style| SectionEdit::Style { at: 0, style };
    apply(
        &mut workspace,
        edit(&trip, &plan, vec![style(TextStyle::Toggle { open: true })]),
    )
    .unwrap();
    assert_eq!(
        read(&mut workspace, &trip, &plan)[0].style,
        TextStyle::Toggle { open: true }
    );
    apply(
        &mut workspace,
        edit(&trip, &plan, vec![style(TextStyle::Toggle { open: false })]),
    )
    .unwrap();
    assert_eq!(
        read(&mut workspace, &trip, &plan)[0].style,
        TextStyle::Toggle { open: false }
    );
    assert_eq!(views(&mut workspace, &trip).len(), 1);
}

#[test]
fn a_copied_section_keeps_its_levels_and_folds() {
    let (mut workspace, _, trip) = private_page("Lisbon");
    let (plan, _) = section(&mut workspace, &trip, None, "Plan");
    apply(
        &mut workspace,
        edit(
            &trip,
            &plan,
            vec![
                SectionEdit::Indent { at: 0, level: 2 },
                SectionEdit::Style {
                    at: 0,
                    style: TextStyle::Toggle { open: false },
                },
            ],
        ),
    )
    .unwrap();
    let Some(Created::Page(copy)) = apply(
        &mut workspace,
        Mutation::DuplicatePage {
            page: trip.clone(),
            template: false,
        },
    )
    .unwrap()
    .created
    else {
        panic!("a Page")
    };
    let copied = workspace
        .views(&copy, 0, usize::MAX)
        .unwrap()
        .into_iter()
        .find(|view| view.kind == BlockKind::Section)
        .unwrap()
        .block;
    let shown = read(&mut workspace, &copy, &copied);
    assert_eq!(
        (shown[0].indent, shown[0].style),
        (2, TextStyle::Toggle { open: false })
    );
}
