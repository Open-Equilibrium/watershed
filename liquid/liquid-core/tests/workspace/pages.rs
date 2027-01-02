use std::slice::from_ref;

use liquid_core::{
    Attention, ChartKind, ChartSetup, ChartSource, ChartValue, Code, Created, Dependent, Error,
    FieldKind, Found, Layout, MAX_ATTACHMENT, MAX_TABS, Media, Mutation, PART, PageId, PersonId,
    Step, TabSetup, Tile, Trigger, ViewId,
};

use super::{kinds, texts};
use crate::common::*;

#[test]
fn a_paragraph_turns_into_code_or_math_and_back_into_its_section() {
    let (mut workspace, area, api) = private_page("API design");
    let (_, view) = section(
        &mut workspace,
        &api,
        None,
        "Shares round:\nshare()\nReports",
    );
    let turn = Mutation::TurnIntoCode {
        id: None,
        page: api.clone(),
        view,
        at: 14,
    };
    let (code, code_view) = block(&mut workspace, turn);
    assert_eq!(
        texts(&mut workspace, &api),
        [vec!["Shares round:"], vec!["Code"], vec!["Reports"]]
    );
    assert_eq!(
        workspace.search("reports", Found::Text, 10).unwrap().len(),
        1
    );
    let edit = Mutation::EditText {
        page: api.clone(),
        block: code.clone(),
        at: 7,
        delete: 0,
        insert: " {}".into(),
    };
    apply(&mut workspace, edit).unwrap();
    let language = Mutation::SetCodeLanguage {
        page: api.clone(),
        block: code.clone(),
        language: "rust".into(),
    };
    apply(&mut workspace, language).unwrap();
    workspace.close_page(&api);
    let stored = Code {
        text: "share() {}".into(),
        language: "rust".into(),
    };
    assert_eq!(workspace.code(&api, &code).unwrap(), Some(stored));
    let refused = Mutation::JoinSection {
        page: api.clone(),
        view: code_view,
    };
    assert!(matches!(
        apply(&mut workspace, refused),
        Err(Error::NotFound | Error::WrongKind)
    ));
    apply(
        &mut workspace,
        Mutation::TurnIntoText {
            page: api.clone(),
            block: code.clone(),
        },
    )
    .unwrap();
    assert_eq!(
        texts(&mut workspace, &api),
        [["Shares round:", "share() {}", "Reports"]]
    );

    let target = page(&mut workspace, &area, "Rate");
    let (source, view) = section(&mut workspace, &api, None, "x = ");
    let mention = liquid_core::SectionEdit::Insert {
        at: 5,
        text: "\u{fffc}".into(),
        marks: vec![liquid_core::TextMark::Mention {
            target: format!("page:{target}"),
            shown: String::new(),
        }],
    };
    apply(
        &mut workspace,
        Mutation::EditSection {
            page: api.clone(),
            block: source,
            edits: vec![mention],
        },
    )
    .unwrap();
    apply(
        &mut workspace,
        Mutation::RenamePage {
            page: target,
            title: "Price".into(),
        },
    )
    .unwrap();
    let (math, _) = block(
        &mut workspace,
        Mutation::TurnIntoMath {
            id: None,
            page: api.clone(),
            view,
            at: 0,
        },
    );
    assert_eq!(
        workspace.math(&api, &math).unwrap().as_deref(),
        Some("x = Price")
    );
    apply(
        &mut workspace,
        Mutation::TurnIntoText {
            page: api.clone(),
            block: math.clone(),
        },
    )
    .unwrap();
    assert_eq!(
        texts(&mut workspace, &api),
        [["x = Price", "Shares round:", "share() {}", "Reports"]]
    );
}

#[test]
fn a_table_outlives_its_last_view_and_its_deletion_takes_its_views_and_dependents_until_reverted() {
    let (mut workspace, area, page) = private_page("Budget");
    let review = crate::common::page(&mut workspace, &area, "Review");
    let (expenses, shown) = table(&mut workspace, &review, "Expenses");
    apply(&mut workspace, remove_view(&review, &shown)).unwrap();
    assert_eq!(workspace.tables().unwrap()[0].name, "Expenses");
    assert!(workspace.table_views(&expenses).unwrap().is_empty());
    apply(
        &mut workspace,
        Mutation::MoveTable {
            block: expenses.clone(),
            parent: Some(page.clone()),
            place: liquid_core::Place::Last,
        },
    )
    .unwrap();
    let (_, above) = section(&mut workspace, &page, None, "Plan");
    let show = Mutation::AddTableView {
        page: page.clone(),
        after: Some(above),
        table: expenses.clone(),
        title: "Costs".into(),
        tabs: Vec::new(),
    };
    let (_, view) = block(&mut workspace, show);
    let (_, below) = section(&mut workspace, &page, Some(&view), "Ideas");
    let tile = Some(Tile {
        column: 6,
        span: 6,
        rows: None,
    });
    apply(
        &mut workspace,
        Mutation::SetTile {
            page: page.clone(),
            view: below,
            tile,
        },
    )
    .unwrap();
    let amount = field(&mut workspace, &expenses, "Amount", FieldKind::Number);
    let (calculation, _) = block(
        &mut workspace,
        Mutation::AddCalculationBlock {
            id: None,
            page: review.clone(),
            after: None,
        },
    );
    let line = plain_line("Spent", &format!("{{{expenses}.{amount}}}"));
    apply(
        &mut workspace,
        Mutation::AddLine {
            page: review.clone(),
            block: calculation,
            after: None,
            line,
        },
    )
    .unwrap();
    let added = Trigger::RowAdded(expenses.clone());
    automate(&mut workspace, rule("Flag", added, Vec::<Step>::new()));
    let (months, _) = table(&mut workspace, &review, "Months");
    let summary = Step::AddRow {
        table: expenses.clone(),
        cells: Vec::new(),
    };
    let added = Trigger::RowAdded(months);
    automate(&mut workspace, rule("Summary", added, vec![summary]));
    apply(&mut workspace, Mutation::CreateCapabilities { id: None }).unwrap();
    let create = Mutation::NewInstruction { id: None };
    let instruction = id_of!(Page, created(&mut workspace, create));
    let (chart, chart_view) = block(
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
            view: chart_view,
            title: "Spending".into(),
        },
    )
    .unwrap();
    let setup = ChartSetup {
        kind: ChartKind::Bar,
        source: Some(ChartSource::Table(expenses.clone())),
        value: ChartValue::Count,
        ..Default::default()
    };
    apply(&mut workspace, chart_change(&instruction, &chart, setup)).unwrap();
    let dependents = vec![
        Dependent::Calculation(String::new()),
        Dependent::Chart("Spending".into()),
        Dependent::OwnAutomation("Flag".into()),
        Dependent::WorkspaceAutomation("Summary".into()),
    ];
    assert_eq!(workspace.table_dependents(&expenses).unwrap(), dependents);

    let deleted = apply(&mut workspace, table_deletion(&expenses)).unwrap();
    let lost = workspace.table_dependents(&expenses).unwrap();
    assert!(lost.contains(&dependents[0]) && lost.contains(&dependents[1]));
    assert_eq!(texts(&mut workspace, &page), [["Plan"], ["Ideas"]]);
    assert!(workspace.arranged(&page).unwrap());
    assert_eq!(workspace.tables().unwrap()[0].name, "Months");
    let left = workspace.automations().unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(
        (left[0].on, &left[0].attention),
        (
            false,
            &Some(Attention::TableDeleted {
                name: "Expenses".into()
            })
        )
    );
    workspace
        .revert(&owner(), from_ref(&deleted.action))
        .unwrap();
    assert_eq!(workspace.table_dependents(&expenses).unwrap(), dependents);
    assert!(
        workspace
            .automations()
            .unwrap()
            .iter()
            .all(|automation| automation.on && automation.attention.is_none())
    );
}

#[test]
fn a_template_makes_new_pages_and_inserts_its_blocks_into_one() {
    let (mut workspace, area, weekly) = private_page("Weekly review");
    section(&mut workspace, &weekly, None, "Wins\nWorries");
    table(&mut workspace, &weekly, "Tasks");
    let created_page =
        |workspace: &mut Workspace, mutation: Mutation| match created(workspace, mutation) {
            Created::Page(page) => page,
            other => panic!("a Page, not {other:?}"),
        };
    let monday = page(&mut workspace, &area, "Monday");
    let template = created_page(&mut workspace, duplicate_page(&weekly, true));
    let standup = created_page(&mut workspace, new_page(&area, Some(&monday), "Standup"));
    let nested = created_page(&mut workspace, duplicate_page(&standup, true));
    let templates: Vec<_> = workspace
        .pages(&area)
        .unwrap()
        .into_iter()
        .filter(|page| page.template)
        .map(|page| (page.id, page.title, page.parent))
        .collect();
    assert_eq!(
        templates,
        [
            (template.clone(), "Weekly review".into(), None),
            (nested, "Standup".into(), None)
        ]
    );

    let made = created_page(&mut workspace, page_from(&area, &template));
    let entry = workspace
        .pages(&area)
        .unwrap()
        .into_iter()
        .find(|page| page.id == made)
        .unwrap();
    assert_eq!(
        (entry.title.as_str(), entry.template),
        ("Weekly review", false)
    );
    assert_eq!(
        kinds(&mut workspace, &made),
        kinds(&mut workspace, &template)
    );
    let notes = page(&mut workspace, &area, "Notes");
    let (_, first) = section(&mut workspace, &notes, None, "Monday");
    apply(
        &mut workspace,
        Mutation::InsertTemplate {
            page: notes.clone(),
            after: Some(first),
            template,
        },
    )
    .unwrap();
    assert_eq!(
        texts(&mut workspace, &notes),
        [vec!["Monday"], vec!["Database"], vec!["Wins", "Worries"]]
    );
}

#[test]
fn a_page_with_a_new_table_is_made_and_taken_back_as_one_action() {
    let (mut workspace, area, trips) = private_page("Trips");
    let (page, view) = (PageId::new().unwrap(), ViewId::new().unwrap());
    let create = |title: &str| Mutation::CreatePage {
        area: area.clone(),
        parent: Some(trips.clone()),
        title: title.into(),
        id: Some(page.clone()),
        table: Some(view.clone()),
    };
    let made = apply(&mut workspace, create("Budget")).unwrap();
    assert_eq!(made.created, Some(Created::Page(page.clone())));
    let views = workspace.views(&page, 0, 10).unwrap();
    assert_eq!(
        views.iter().map(|view| &view.id).collect::<Vec<_>>(),
        [&view]
    );
    let tables = workspace.tables().unwrap();
    assert_eq!((tables.len(), &tables[0].id), (1, &views[0].block));
    assert_eq!(tables[0].area, area);
    assert_eq!(
        workspace.search("budget", Found::Page, 10).unwrap().len(),
        1
    );

    workspace.revert(&owner(), from_ref(&made.action)).unwrap();
    assert!(workspace.tables().unwrap().is_empty());
    assert_eq!(workspace.pages(&area).unwrap().len(), 1);
    assert!(apply(&mut workspace, create("Again")).is_err());
    assert!(workspace.tables().unwrap().is_empty());
}

#[test]
fn a_view_keeps_between_one_and_max_tabs() {
    let (mut workspace, _, page) = private_page("Budget");
    let (_, view) = table(&mut workspace, &page, "Expenses");
    let only = workspace.view(&page, &view).unwrap().unwrap().tabs[0]
        .id
        .clone();
    let remove = Mutation::RemoveTab {
        target: (page.clone(), view.clone()).into(),
        tab: only,
    };
    assert_eq!(apply(&mut workspace, remove), Err(Error::NotAllowed));
    let add = || Mutation::AddTab {
        target: (page.clone(), view.clone()).into(),
        after: None,
        setup: Box::new(TabSetup::of(Layout::Board)),
    };
    for _ in 1..MAX_TABS {
        apply(&mut workspace, add()).unwrap();
    }
    assert_eq!(apply(&mut workspace, add()), Err(Error::TooMany));
}

#[test]
fn a_file_is_kept_in_checked_parts_and_a_media_block_shows_it() {
    let (mut workspace, _, page) = private_page("Trip");
    let content: Vec<u8> = (0..2 * PART + PART / 2)
        .map(|at| (at % 251) as u8)
        .collect();
    let mut upload = workspace
        .begin_upload(&owner(), content.len() as u64)
        .unwrap();
    for slice in content.chunks(PART / 3 + 7) {
        workspace.upload(&mut upload, slice).unwrap();
    }
    let attachment = workspace.finish_upload(upload).unwrap();
    assert_eq!(attachment.id.as_str().len(), 64);
    let mut read = Vec::new();
    for index in 0.. {
        let Some(part) = workspace.attachment_part(&attachment.id, index).unwrap() else {
            break;
        };
        assert!(part.len() <= PART);
        read.extend(part);
    }
    assert_eq!(read, content);
    let add = Mutation::AddMediaBlock {
        id: None,
        page: page.clone(),
        after: None,
        name: "Budget.pdf".into(),
        media_type: "application/pdf".into(),
        attachment: attachment.id.clone(),
    };
    let (block, view) = block(&mut workspace, add);
    workspace.close_page(&page);
    let shown = Media {
        name: "Budget.pdf".into(),
        media_type: "application/pdf".into(),
        attachment: attachment.id,
        size: content.len() as u64,
    };
    assert_eq!(workspace.media(&page, &block).unwrap(), Some(shown));
    apply(&mut workspace, remove_view(&page, &view)).unwrap();
    assert_eq!(workspace.media(&page, &block).unwrap(), None);

    assert_eq!(
        workspace.begin_upload(&owner(), MAX_ATTACHMENT + 1).err(),
        Some(Error::TooLarge)
    );
    let stranger = liquid_core::Actor::Person(PersonId::new("someone else"));
    assert_eq!(
        workspace.begin_upload(&stranger, 4).err(),
        Some(Error::NotAllowed)
    );
    let mut upload = workspace.begin_upload(&owner(), 4).unwrap();
    assert_eq!(workspace.upload(&mut upload, b"12345"), Err(Error::Changed));
    let mut upload = workspace.begin_upload(&owner(), 4).unwrap();
    workspace.upload(&mut upload, b"123").unwrap();
    assert_eq!(workspace.finish_upload(upload).err(), Some(Error::Changed));
    let mut upload = workspace.begin_upload(&owner(), 3).unwrap();
    workspace.upload(&mut upload, b"abc").unwrap();
    assert!(matches!(
        private_page("Other").0.finish_upload(upload),
        Err(Error::Storage(_))
    ));
}

#[test]
fn search_finds_a_word_across_a_long_code_line_boundary() {
    let (mut w, _, page) = private_page("Code");
    let text = format!("{}lighthouse", ".".repeat(997));
    let (_, view) = section(&mut w, &page, None, &text);
    let (code, _) = block(
        &mut w,
        Mutation::TurnIntoCode {
            id: None,
            page,
            view,
            at: 0,
        },
    );
    let hits = w.search("lighthouse", Found::Text, 10).unwrap();
    assert_eq!(
        hits.into_iter().map(|hit| hit.id).collect::<Vec<_>>(),
        [code.to_string()]
    );
}
