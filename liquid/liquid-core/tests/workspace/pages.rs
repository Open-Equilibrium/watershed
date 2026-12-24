use std::slice::from_ref;

use liquid_core::{
    Attention, AutomationSetup, Cell, ChartKind, ChartSetup, ChartSource, ChartValue, Code,
    Created, Dependent, Error, FieldKind, Found, Layout, MAX_ATTACHMENT, MAX_TABS, Media, Mutation,
    PART, PageId, PersonId, SectionEdit, Step, TabSetup, TextStyle, Tile, Trigger, ViewId,
};

use super::{kinds, texts};
use crate::common::*;

#[test]
fn a_paragraph_turns_into_code_or_math_and_back_into_its_section() {
    let (mut workspace, _, api) = private_page("API design");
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

    let (_, view) = section(&mut workspace, &api, None, "x = ");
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
        Some("x = ")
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
        [["x = ", "Shares round:", "share() {}", "Reports"]]
    );
}

#[test]
fn a_section_value_follows_the_table_a_chart_draws() {
    let (mut workspace, _, budget) = private_page("Budget");
    let (expenses, _) = table(&mut workspace, &budget, "Expenses");
    let amount = field(&mut workspace, &expenses, "Amount", FieldKind::Number);
    let rent = row(&mut workspace, &expenses);
    set_cell(
        &mut workspace,
        &expenses,
        &rent,
        &amount,
        Cell::Number(900.0),
    );
    let (chart, _) = block(
        &mut workspace,
        Mutation::AddChartBlock {
            id: None,
            page: budget.clone(),
            after: None,
        },
    );
    let setup = ChartSetup {
        kind: ChartKind::Bar,
        source: Some(ChartSource::Table(expenses.clone())),
        value: ChartValue::Sum(amount.clone()),
        ..Default::default()
    };
    apply(
        &mut workspace,
        Mutation::SetChart {
            page: budget.clone(),
            block: chart.clone(),
            setup,
        },
    )
    .unwrap();
    let (text, _) = section(&mut workspace, &budget, None, "Spent: ");
    let value = SectionEdit::Value {
        at: 8,
        formula: format!("SUM({{{budget}.{chart}}})"),
    };
    let edit = Mutation::EditSection {
        page: budget.clone(),
        block: text.clone(),
        edits: vec![value],
    };
    apply(&mut workspace, edit).unwrap();
    assert_eq!(
        paragraphs(&mut workspace, &budget, &text).unwrap(),
        ["Spent: 900"]
    );
    set_cell(
        &mut workspace,
        &expenses,
        &rent,
        &amount,
        Cell::Number(50.0),
    );
    assert_eq!(
        paragraphs(&mut workspace, &budget, &text).unwrap(),
        ["Spent: 50"]
    );

    let indent = SectionEdit::Indent { at: 0, level: 2 };
    let append = SectionEdit::Append {
        style: TextStyle::Quote,
    };
    let edit = Mutation::EditSection {
        page: budget.clone(),
        block: text.clone(),
        edits: vec![indent, append],
    };
    apply(&mut workspace, edit).unwrap();
    let appended = workspace.section(&budget, &text).unwrap().unwrap();
    let shape: Vec<_> = appended
        .iter()
        .map(|paragraph| (paragraph.indent, paragraph.style))
        .collect();
    assert_eq!(shape, [(2, TextStyle::Paragraph), (0, TextStyle::Quote)]);
}

#[test]
fn a_split_takes_the_indent_of_its_own_paragraph_not_of_the_next() {
    let (mut workspace, _, page) = private_page("Page");
    let (block, _) = section(&mut workspace, &page, None, "one");
    let style = TextStyle::Bullet;
    let edits = vec![
        SectionEdit::Append { style },
        SectionEdit::Indent { at: 4, level: 2 },
        SectionEdit::Split { at: 4, style },
        SectionEdit::Split { at: 5, style },
        SectionEdit::Split { at: 7, style },
    ];
    let edit = Mutation::EditSection {
        page: page.clone(),
        block: block.clone(),
        edits,
    };
    apply(&mut workspace, edit).unwrap();
    let stored = workspace.section(&page, &block).unwrap().unwrap();
    let indents: Vec<_> = stored.iter().map(|paragraph| paragraph.indent).collect();
    assert_eq!(indents, [0, 0, 0, 2, 2]);
}

#[test]
fn a_table_outlives_its_last_view_and_its_deletion_takes_its_views_and_dependents_until_reverted() {
    let (mut workspace, area, page) = private_page("Budget");
    let review = crate::common::page(&mut workspace, &area, "Review");
    let (expenses, shown) = table(&mut workspace, &review, "Expenses");
    apply(
        &mut workspace,
        Mutation::RemoveView {
            page: review.clone(),
            view: shown,
        },
    )
    .unwrap();
    assert_eq!(workspace.tables().unwrap()[0].name, "Expenses");
    assert!(workspace.table_views(&expenses).unwrap().is_empty());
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
    let line = liquid_core::LineSetup {
        label: "Spent".into(),
        formula: format!("{{{expenses}.{amount}}}"),
        style: liquid_core::LineStyle::Plain,
    };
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
    let automation = |name: &str, trigger, steps| Mutation::CreateAutomation {
        setup: Box::new(AutomationSetup {
            name: name.into(),
            trigger: Some(trigger),
            conditions: Vec::new(),
            steps,
            outside: false,
        }),
    };
    created(
        &mut workspace,
        automation("Flag", Trigger::RowAdded(expenses.clone()), Vec::new()),
    );
    let (months, _) = table(&mut workspace, &review, "Months");
    let summary = vec![
        Step::AddRow {
            table: expenses.clone(),
            cells: Vec::new(),
        }
        .into(),
    ];
    created(
        &mut workspace,
        automation("Summary", Trigger::RowAdded(months), summary),
    );
    apply(&mut workspace, Mutation::CreateCapabilities { id: None }).unwrap();
    let Created::Page(instruction) = created(&mut workspace, Mutation::NewInstruction { id: None })
    else {
        panic!("a Page")
    };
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
    let set_chart = Mutation::SetChart {
        page: instruction,
        block: chart,
        setup,
    };
    apply(&mut workspace, set_chart).unwrap();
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
    assert_eq!(texts(&mut workspace, &page), [["Plan", "Ideas"]]);
    assert!(!workspace.arranged(&page).unwrap());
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
    let template = created_page(
        &mut workspace,
        Mutation::DuplicatePage {
            id: None,
            page: weekly,
            template: true,
            with: Default::default(),
        },
    );
    let standup = created_page(
        &mut workspace,
        Mutation::CreatePage {
            table: None,
            id: None,
            area: area.clone(),
            parent: Some(monday),
            title: "Standup".into(),
        },
    );
    let nested = created_page(
        &mut workspace,
        Mutation::DuplicatePage {
            id: None,
            page: standup,
            template: true,
            with: Default::default(),
        },
    );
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

    let made = created_page(
        &mut workspace,
        Mutation::CreatePageFrom {
            title: None,
            id: None,
            area: area.clone(),
            parent: None,
            template: template.clone(),
        },
    );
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
        page: page.clone(),
        view: view.clone(),
        tab: only,
    };
    assert_eq!(apply(&mut workspace, remove), Err(Error::NotAllowed));
    let add = || Mutation::AddTab {
        page: page.clone(),
        view: view.clone(),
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
    apply(
        &mut workspace,
        Mutation::RemoveView {
            page: page.clone(),
            view,
        },
    )
    .unwrap();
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
