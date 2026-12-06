#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{BlockId, BlockKind, Created, LineSetup, LineStyle, Mutation, PageId};

fn kinds(workspace: &mut Workspace, page: &PageId) -> Vec<BlockKind> {
    workspace
        .views(page, 0, 100)
        .unwrap()
        .into_iter()
        .map(|view| view.kind)
        .collect()
}

fn texts(workspace: &mut Workspace, page: &PageId) -> Vec<Vec<String>> {
    workspace
        .views(page, 0, 100)
        .unwrap()
        .into_iter()
        .filter(|view| view.kind == BlockKind::Section)
        .map(|view| paragraphs(workspace, page, &view.block).unwrap())
        .collect()
}

fn line(workspace: &mut Workspace, page: &PageId, block: &BlockId, label: &str, formula: &str) {
    apply(
        workspace,
        Mutation::AddLine {
            page: page.clone(),
            block: block.clone(),
            after: None,
            line: LineSetup {
                label: label.into(),
                formula: formula.into(),
                style: LineStyle::Plain,
            },
        },
    )
    .unwrap();
}

struct Weekly {
    workspace: Workspace,
    area: liquid_core::AreaId,
    page: PageId,
    table: BlockId,
}

fn weekly() -> Weekly {
    let (mut workspace, area, page) = private_page("Weekly review");
    section(&mut workspace, &page, None, "Wins\nWorries");
    let (table, _) = table(&mut workspace, &page, "Tasks");
    let (calc, _) = block(
        &mut workspace,
        Mutation::AddCalculationBlock {
            page: page.clone(),
            after: None,
        },
    );
    line(&mut workspace, &page, &calc, "Hours", "40");
    let hours = workspace.calculation(&page, &calc).unwrap().unwrap().lines[0]
        .id
        .clone();
    assert_eq!(
        workspace.calculation(&page, &calc).unwrap().unwrap().lines[0].label,
        "Hours"
    );
    line(
        &mut workspace,
        &page,
        &calc,
        "Overtime",
        &format!("{{{page}.{calc}.{hours}}} - 38"),
    );
    Weekly {
        workspace,
        area,
        page,
        table,
    }
}

fn created_page(created: Option<Created>) -> PageId {
    match created {
        Some(Created::Page(page)) => page,
        other => panic!("a Page, not {other:?}"),
    }
}

#[test]
fn a_duplicated_page_copies_its_blocks_and_shows_the_same_tables() {
    let mut weekly = weekly();
    let workspace = &mut weekly.workspace;
    let copy = created_page(
        apply(
            workspace,
            Mutation::DuplicatePage {
                page: weekly.page.clone(),
                template: false,
            },
        )
        .unwrap()
        .created,
    );
    let pages = workspace.pages(&weekly.area).unwrap();
    let titles: Vec<_> = pages.iter().map(|page| page.title.as_str()).collect();
    assert_eq!(titles, ["Weekly review", "Weekly review copy"]);
    assert!(!pages[1].template);
    assert_eq!(kinds(workspace, &copy), kinds(workspace, &weekly.page));
    assert_eq!(texts(workspace, &copy), [vec!["Wins", "Worries"]]);
    let views = workspace.views(&copy, 0, 100).unwrap();
    let shown_table = views
        .iter()
        .find(|view| view.kind == BlockKind::Database)
        .unwrap();
    assert_eq!(
        shown_table.block, weekly.table,
        "the same Table, synchronized"
    );
    let calc = views
        .iter()
        .find(|view| view.kind == BlockKind::Calculation)
        .unwrap()
        .block
        .clone();
    let lines = workspace.calculation(&copy, &calc).unwrap().unwrap().lines;
    let overtime = lines.iter().find(|line| line.label == "Overtime").unwrap();
    assert!(
        overtime.formula.contains(copy.as_str()) && overtime.formula.contains(calc.as_str()),
        "a reference to the Page's own lines follows the copy: {}",
        overtime.formula
    );
    assert_eq!(overtime.value.to_string(), "2");

    let first = views
        .iter()
        .find(|view| view.kind == BlockKind::Section)
        .unwrap()
        .block
        .clone();
    apply(workspace, splice(&copy, &first, 1, 4, "Done")).unwrap();
    assert_eq!(texts(workspace, &weekly.page), [vec!["Wins", "Worries"]]);

    workspace.undo(&owner()).unwrap();
    workspace.undo(&owner()).unwrap();
    assert_eq!(workspace.pages(&weekly.area).unwrap().len(), 1);
}

#[test]
fn a_copied_block_is_an_independent_copy_below_it_and_pastes_into_another_page() {
    let mut weekly = weekly();
    let area = weekly.area.clone();
    let notes = page(&mut weekly.workspace, &area, "Notes");
    let workspace = &mut weekly.workspace;
    let views = workspace.views(&weekly.page, 0, 100).unwrap();
    let section = views
        .iter()
        .find(|view| view.kind == BlockKind::Section)
        .unwrap()
        .clone();
    let calc = views
        .iter()
        .find(|view| view.kind == BlockKind::Calculation)
        .unwrap()
        .clone();
    apply(
        workspace,
        Mutation::RenameView {
            page: weekly.page.clone(),
            view: calc.id.clone(),
            title: "Week".into(),
        },
    )
    .unwrap();

    let copied = apply(
        workspace,
        Mutation::CopyBlock {
            page: weekly.page.clone(),
            after: Some(section.id.clone()),
            source: weekly.page.clone(),
            view: section.id.clone(),
        },
    )
    .unwrap();
    let Some(Created::Block { block: made, .. }) = copied.created else {
        panic!("a Block")
    };
    assert_eq!(
        kinds(workspace, &weekly.page),
        [
            BlockKind::Calculation,
            BlockKind::Database,
            BlockKind::Section,
            BlockKind::Section
        ]
    );
    assert_eq!(
        texts(workspace, &weekly.page),
        [vec!["Wins", "Worries"], vec!["Wins", "Worries"]]
    );
    apply(workspace, splice(&weekly.page, &made, 1, 4, "Done")).unwrap();
    assert_eq!(
        texts(workspace, &weekly.page),
        [vec!["Wins", "Worries"], vec!["Done", "Worries"]]
    );

    apply(
        workspace,
        Mutation::CopyBlock {
            page: notes.clone(),
            after: None,
            source: weekly.page.clone(),
            view: calc.id.clone(),
        },
    )
    .unwrap();
    let pasted = workspace.views(&notes, 0, 100).unwrap();
    assert_eq!(pasted.len(), 1);
    assert_eq!(pasted[0].kind, BlockKind::Calculation);
    assert_eq!(pasted[0].title, "Week copy");
    let lines = workspace
        .calculation(&notes, &pasted[0].block)
        .unwrap()
        .unwrap()
        .lines;
    let overtime = lines.iter().find(|line| line.label == "Overtime").unwrap();
    assert!(
        overtime.formula.contains(notes.as_str())
            && overtime.formula.contains(pasted[0].block.as_str()),
        "a reference to the copied Page's own lines follows the paste: {}",
        overtime.formula
    );
    assert_eq!(overtime.value.to_string(), "2");
    assert_eq!(kinds(workspace, &weekly.page)[0], BlockKind::Calculation);
    assert_eq!(
        workspace.views(&weekly.page, 0, 100).unwrap()[0].title,
        "Week"
    );
}

#[test]
fn a_copied_block_puts_its_markdown_on_the_clipboard_or_else_its_title() {
    let mut weekly = weekly();
    let workspace = &mut weekly.workspace;
    let views = workspace.views(&weekly.page, 0, 100).unwrap();
    let section = views
        .iter()
        .find(|view| view.kind == BlockKind::Section)
        .unwrap()
        .block
        .clone();
    let calc = views
        .iter()
        .find(|view| view.kind == BlockKind::Calculation)
        .unwrap()
        .block
        .clone();
    assert_eq!(
        workspace.block_markdown(&weekly.page, &section).unwrap(),
        "Wins\n\nWorries\n"
    );
    assert_eq!(workspace.block_markdown(&weekly.page, &calc).unwrap(), "");
}

#[test]
fn a_template_makes_new_pages_and_inserts_its_blocks_into_one() {
    let mut weekly = weekly();
    let workspace = &mut weekly.workspace;
    let template = created_page(
        apply(
            workspace,
            Mutation::DuplicatePage {
                page: weekly.page.clone(),
                template: true,
            },
        )
        .unwrap()
        .created,
    );
    let child = page(workspace, &weekly.area, "Monday");
    let nested = created_page(
        apply(
            workspace,
            Mutation::CreatePage {
                area: weekly.area.clone(),
                parent: Some(child),
                title: "Standup".into(),
            },
        )
        .unwrap()
        .created,
    );
    apply(
        workspace,
        Mutation::DuplicatePage {
            page: nested,
            template: true,
        },
    )
    .unwrap();
    let pages = workspace.pages(&weekly.area).unwrap();
    let templates: Vec<_> = pages.iter().filter(|page| page.template).collect();
    assert_eq!(templates[0].title, "Weekly review");
    assert!(
        templates.iter().all(|page| page.parent.is_none()),
        "templates sit at the top level"
    );
    assert!(
        templates
            .iter()
            .any(|page| page.title == "Standup" && page.parent.is_none()),
        "the duplicated Standup template sits at the top level too"
    );

    let made = created_page(
        apply(
            workspace,
            Mutation::CreatePageFrom {
                area: weekly.area.clone(),
                parent: None,
                template: template.clone(),
            },
        )
        .unwrap()
        .created,
    );
    let pages = workspace.pages(&weekly.area).unwrap();
    let entry = pages.iter().find(|page| page.id == made).unwrap();
    assert_eq!(entry.title, "Weekly review");
    assert!(!entry.template);
    assert_eq!(kinds(workspace, &made), kinds(workspace, &template));

    let other = page(workspace, &weekly.area, "Notes");
    let (_, notes) = section(workspace, &other, None, "Monday");
    apply(
        workspace,
        Mutation::InsertTemplate {
            page: other.clone(),
            after: Some(notes),
            template,
        },
    )
    .unwrap();
    assert_eq!(
        texts(workspace, &other),
        [vec!["Monday"], vec!["Wins", "Worries"]]
    );
    assert_eq!(kinds(workspace, &other).len(), 4);
}
