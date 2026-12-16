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
}

fn weekly() -> Weekly {
    let (mut workspace, area, page) = private_page("Weekly review");
    section(&mut workspace, &page, None, "Wins\nWorries");
    table(&mut workspace, &page, "Tasks");
    let (calc, _) = block(
        &mut workspace,
        Mutation::AddCalculationBlock {
            id: None,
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
    }
}

fn created_page(created: Option<Created>) -> PageId {
    match created {
        Some(Created::Page(page)) => page,
        other => panic!("a Page, not {other:?}"),
    }
}

#[test]
fn a_template_makes_new_pages_and_inserts_its_blocks_into_one() {
    let mut weekly = weekly();
    let workspace = &mut weekly.workspace;
    let template = created_page(
        apply(
            workspace,
            Mutation::DuplicatePage {
                id: None,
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
                id: None,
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
            id: None,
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
                id: None,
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
