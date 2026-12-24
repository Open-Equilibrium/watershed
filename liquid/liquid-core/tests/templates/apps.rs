use super::rows::links;
use super::*;
use liquid_core::{
    AgentProfileId, AppCall, AutomationSetup, Origin, Permission, Request, Step, Template as Role,
};
use serde_json::json;

pub(super) const HABITS: &str = r#"import { app, query, action, table, text } from "liquid:app";

const habits = table("Habits", { name: text() });

export default app({
  tables: { habits },
  queries: {
    names: query((db) => db.table(habits).list().map((row) => row.fields.name)),
  },
  actions: {
    add: action({ description: "Add a habit", args: { name: text() } }, (db, args) => { db.table(habits).insert({ name: args.name }); return "added"; }),
  },
});
"#;

pub(super) const PLAIN: &str = r#"import { app } from "liquid:app";

export default app({ queries: {}, actions: {} });
"#;

fn call() -> AppCall {
    AppCall {
        actor: owner(),
        permission: Permission::Owner,
        origin: Origin::Ui,
    }
}

fn shown(w: &mut Workspace, page: &PageId) -> BlockId {
    let views = w.views(page, 0, usize::MAX).unwrap();
    views[0].block.clone()
}

pub(super) fn with(app: &BlockId, rows: bool) -> Copied {
    Copied {
        pages: false,
        tables: Vec::new(),
        apps: vec![CopiedPart {
            part: app.clone(),
            rows,
        }],
    }
}

fn save(w: &mut Workspace, page: &PageId, with: Copied) -> PageId {
    let save = DuplicatePage {
        id: None,
        page: page.clone(),
        template: true,
        with,
    };
    page_of(created(w, save))
}

#[test]
fn an_app_comes_along_with_tables_of_its_own() {
    let (mut w, area, page) = app_workspace();
    let (app, _) = create_app(&mut w, &page, HABITS);
    let add = |w: &mut Workspace, page: &PageId, app: &BlockId, name: &str| {
        w.run_action(page, app, &call(), "add", json!({"name": name}))
            .unwrap();
    };
    add(&mut w, &page, &app, "Run");
    let choices = w.template_choices(&page).unwrap().parts;
    assert_eq!(
        (choices.len(), choices[0].app, choices[0].rows),
        (1, true, 1)
    );
    let empty = save(&mut w, &page, with(&app, false));
    let filled = save(&mut w, &page, with(&app, true));
    assert_eq!(w.template_choices(&filled).unwrap().parts, []);
    assert_eq!(w.tables().unwrap().len(), 1);
    let names = |w: &mut Workspace, page: &PageId| {
        let app = shown(w, page);
        w.run_query(page, &app, &call(), "names").unwrap().value
    };
    for (template, brought) in [(empty, json!([])), (filled, json!(["Run"]))] {
        let from = CreatePageFrom {
            title: None,
            id: None,
            area: area.clone(),
            parent: None,
            template: template.clone(),
        };
        let made = page_of(created(&mut w, from));
        assert_eq!(names(&mut w, &made), brought);
        let own = shown(&mut w, &made);
        assert_ne!(own, app);
        assert_ne!(own, shown(&mut w, &template));
        add(&mut w, &made, &own, "Walk");
        assert_eq!(names(&mut w, &template), brought);
    }
    assert_eq!(names(&mut w, &page), json!(["Run"]));
}

#[test]
fn a_copied_block_brings_no_template_an_agent_may_not_read() {
    let (mut w, here, page) = app_workspace();
    let (app, view) = create_app(&mut w, &page, HABITS);
    let habits = w.tables().unwrap().remove(0).id;
    let secret = area(&mut w, "Secret");
    let draft = common::page(&mut w, &secret, "Private report");
    let show = AddAppView {
        page: draft.clone(),
        after: None,
        app: app.clone(),
        title: String::new(),
    };
    apply(&mut w, show).unwrap();
    let hidden = save(&mut w, &draft, Copied::default());
    let step = Step::CreatePage {
        template: hidden,
        area: here.clone(),
        parent: None,
        title: None,
        row: true,
    };
    let setup = Box::new(AutomationSetup {
        outside: false,
        name: "Begin the report".into(),
        trigger: Some(Trigger::RowAdded(habits)),
        conditions: Vec::new(),
        steps: vec![step.into()],
    });
    apply(&mut w, CreateAutomation { setup }).unwrap();
    allow_grant(&mut w, "t", Role::CanEdit, Some(here.clone()), None);
    let profile = AgentProfileId::new("scribe");
    let agent = w
        .agent_actor("desk", "t", Some(&profile), &mut vec![])
        .unwrap();
    let to = common::page(&mut w, &here, "Notes");
    for actor in [agent, owner()] {
        let copy = CopyBlock {
            page: to.clone(),
            after: None,
            source: page.clone(),
            view: view.clone(),
        };
        let request = Request {
            actor,
            origin: Origin::Ui,
            mutation: copy,
        };
        w.apply(request).unwrap();
        let titles = w.pages(&here).unwrap().into_iter().map(|entry| entry.title);
        assert_eq!(titles.collect::<Vec<_>>(), ["Habits", "Notes"]);
    }
}

#[test]
fn an_app_on_a_template_and_on_one_below_it_belongs_to_the_outer_one() {
    let (mut w, here, page) = app_workspace();
    let (app, _) = create_app(&mut w, &page, HABITS);
    let habits = w.tables().unwrap().remove(0).id;
    let draft = common::page(&mut w, &here, "Report");
    let show = AddAppView {
        page: draft.clone(),
        after: None,
        app: app.clone(),
        title: String::new(),
    };
    apply(&mut w, show).unwrap();
    let report = save(&mut w, &draft, Copied::default());
    apply(&mut w, DeletePage { page: draft }).unwrap();
    let step = Step::CreatePage {
        template: report,
        area: here.clone(),
        parent: None,
        title: None,
        row: true,
    };
    let setup = Box::new(AutomationSetup {
        outside: false,
        name: "Begin the report".into(),
        trigger: Some(Trigger::RowAdded(habits)),
        conditions: Vec::new(),
        steps: vec![step.into()],
    });
    apply(&mut w, CreateAutomation { setup }).unwrap();
    let template = save(&mut w, &page, with(&app, true));
    let own = shown(&mut w, &template);
    let pages = w.pages(&here).unwrap();
    let below = pages
        .iter()
        .find(|page| page.parent.as_ref() == Some(&template));
    assert_eq!(shown(&mut w, &below.unwrap().id), own);

    let ideas = table_in_area(&mut w, &here, "Ideas");
    let idea = row(&mut w, &ideas);
    let idea = w.row_page(&ideas, &idea).unwrap();
    let start = InsertTemplate {
        page: idea.clone(),
        after: None,
        template,
    };
    apply(&mut w, start).unwrap();
    let made = shown(&mut w, &idea);
    assert!(made != own && made != app);
}

pub(super) fn app_on(w: &mut Workspace, page: &PageId) -> BlockId {
    let views = w.views(page, 0, usize::MAX).unwrap().into_iter();
    let mut apps = views.filter(|view| view.kind == BlockKind::App);
    apps.next().unwrap().block
}

fn own_table(w: &mut Workspace, template: &PageId, name: &str) -> BlockId {
    let tables = w.every_table().unwrap().into_iter();
    let mut own = tables.filter(|table| table.template.as_ref() == Some(template));
    own.find(|table| table.name == name).unwrap().id
}

pub(super) fn show_app(w: &mut Workspace, page: &PageId, app: &BlockId) {
    let show = AddAppView {
        page: page.clone(),
        after: None,
        app: app.clone(),
        title: String::new(),
    };
    apply(w, show).unwrap();
}

fn on_new_row(w: &mut Workspace, table: BlockId, template: &PageId, area: &AreaId) {
    let step = Step::CreatePage {
        template: template.clone(),
        area: area.clone(),
        parent: None,
        title: None,
        row: false,
    };
    let setup = Box::new(AutomationSetup {
        outside: false,
        name: "Begin".into(),
        trigger: Some(Trigger::RowAdded(table)),
        conditions: Vec::new(),
        steps: vec![step.into()],
    });
    apply(w, CreateAutomation { setup }).unwrap();
}

fn titled(w: &mut Workspace, area: &AreaId, title: &str) -> PageId {
    let pages = w.pages(area).unwrap().into_iter();
    let mut pages = pages.filter(|page| page.title == title);
    pages.next().expect(title).id
}

#[test]
fn a_template_that_shows_the_first_app_comes_along_with_the_copy() {
    let (mut w, here, page) = app_workspace();
    let (app, _) = create_app(&mut w, &page, HABITS);
    let (tasks, _) = table(&mut w, &page, "Tasks");
    let mut whole = with(&app, true);
    whole.pages = true;
    whole.tables = copied(&[(&tasks, true)], true).tables;
    let template = save(&mut w, &page, whole);
    let draft = common::page(&mut w, &here, "Report");
    show_app(&mut w, &draft, &app);
    let report = save(&mut w, &draft, Copied::default());
    let own = own_table(&mut w, &template, "Tasks");
    on_new_row(&mut w, own, &report, &here);
    let from = CreatePageFrom {
        title: None,
        id: None,
        area: here.clone(),
        parent: None,
        template,
    };
    let made = page_of(created(&mut w, from));
    let brought = titled(&mut w, &here, "Report 2");
    assert_eq!(app_on(&mut w, &brought), app_on(&mut w, &made));
    assert_eq!(app_on(&mut w, &report), app);
}

#[test]
fn an_app_that_a_template_takes_in_again_still_stands_for_the_first_one() {
    let (mut w, here, page) = app_workspace();
    let (app, _) = create_app(&mut w, &page, PLAIN);
    let (tasks, _) = table(&mut w, &page, "Tasks");
    let mut whole = with(&app, true);
    whole.pages = true;
    let template = save(&mut w, &page, whole);
    let copy = app_on(&mut w, &template);
    let draft = common::page(&mut w, &here, "Draft");
    show_app(&mut w, &draft, &app);
    let report = save(&mut w, &draft, Copied::default());
    let elsewhere = common::page(&mut w, &here, "Elsewhere");
    show_app(&mut w, &elsewhere, &copy);
    on_new_row(&mut w, tasks.clone(), &report, &here);
    let mut later = with(&copy, true);
    later.tables = copied(&[(&tasks, true)], true).tables;
    let along = w.template_along(&template, &later).unwrap();
    assert_eq!(along.templates, ["Draft"]);
    let set = SetTemplateTables {
        page: template.clone(),
        with: later,
    };
    apply(&mut w, set).unwrap();
    let below = w.pages(&here).unwrap().into_iter();
    let mut brought = below.filter(|entry| entry.parent.as_ref() == Some(&template));
    let brought = brought.next().expect("the template comes along").id;
    let own = app_on(&mut w, &template);
    assert_ne!(own, copy);
    assert_eq!(app_on(&mut w, &brought), own);
}

#[test]
fn a_table_that_a_template_takes_in_again_stands_for_the_one_taken_last() {
    for _ in 0..8 {
        let (mut w, here, page) = app_workspace();
        let (app, _) = create_app(&mut w, &page, HABITS);
        let habits = common::table_id(&mut w, "Habits");
        let draft = common::page(&mut w, &here, "Report");
        super::show(&mut w, &draft, &habits);
        let report = save(&mut w, &draft, Copied::default());
        let board = common::page(&mut w, &here, "Board");
        super::show(&mut w, &board, &habits);
        let template = save(&mut w, &board, copied(&[(&habits, true)], true));
        show_app(&mut w, &template, &app);
        let set = SetTemplateTables {
            page: template.clone(),
            with: with(&app, true),
        };
        apply(&mut w, set).unwrap();
        let views = w.views(&template, 0, usize::MAX).unwrap().into_iter();
        let mut first = views.filter(|view| view.kind == BlockKind::Database);
        let first = first.next().unwrap().block;
        let rename = RenameDatabase {
            block: first.clone(),
            name: "First".into(),
        };
        apply(&mut w, rename).unwrap();
        on_new_row(&mut w, first, &report, &here);
        let create = CreatePageFrom {
            area: here.clone(),
            parent: None,
            template,
            title: None,
            id: None,
        };
        created(&mut w, create);
        let brought = titled(&mut w, &here, "Report 2");
        let shown = shown(&mut w, &brought);
        let mut tables = w.every_table().unwrap().into_iter();
        let shown = tables.find(|table| table.id == shown).unwrap();
        assert_eq!(shown.name, "Habits");
        assert_ne!(shown.id, habits);
    }
}

fn two_copies(
    shows: impl FnOnce(&mut Workspace, &PageId, &BlockId, &BlockId),
) -> (Workspace, PageId, PageId) {
    let (mut w, here, board) = app_workspace();
    let (tasks, _) = table(&mut w, &board, "Tasks");
    let below = CreatePage {
        table: None,
        id: None,
        area: here.clone(),
        parent: Some(board.clone()),
        title: "Daily".into(),
    };
    let daily = page_of(created(&mut w, below));
    let (app, _) = create_app(&mut w, &daily, HABITS);
    let (moods, _) = table(&mut w, &daily, "Moods");
    let draft = common::page(&mut w, &here, "Report");
    let (notes, _) = table(&mut w, &draft, "Notes");
    super::show(&mut w, &draft, &tasks);
    shows(&mut w, &draft, &app, &moods);
    let report = save(&mut w, &draft, copied(&[(&notes, true)], true));
    let mut whole = with(&app, true);
    whole.pages = true;
    whole.tables = copied(&[(&tasks, true), (&moods, true)], true).tables;
    let template = save(&mut w, &board, whole);
    let own = own_table(&mut w, &template, "Tasks");
    on_new_row(&mut w, own, &report, &here);
    let own = own_table(&mut w, &report, "Notes");
    on_new_row(&mut w, own, &template, &here);
    let list = common::page(&mut w, &here, "List");
    let (list, _) = table(&mut w, &list, "Items");
    let start = common::row(&mut w, &list);
    let start = w.row_page(&list, &start).unwrap();
    let insert = InsertTemplate {
        page: start,
        after: None,
        template,
    };
    apply(&mut w, insert).unwrap();
    let report = titled(&mut w, &here, "Report 2");
    let board = titled(&mut w, &here, "Habits 2");
    (w, report, board)
}

#[test]
fn a_template_that_comes_along_twice_over_shows_nothing_of_the_other_copy() {
    let (mut w, report, board) = two_copies(|w, draft, app, moods| {
        super::show(w, draft, moods);
        show_app(w, draft, app);
    });
    let area = w.areas().unwrap()[0].id.clone();
    let pages = w.pages(&area).unwrap().into_iter();
    let mut below = pages.filter(|page| page.parent.as_ref() == Some(&board));
    let other = app_on(&mut w, &below.next().unwrap().id);
    assert_ne!(app_on(&mut w, &report), other);
    let tables = w.every_table().unwrap();
    for view in w.views(&report, 0, usize::MAX).unwrap() {
        let shown = tables.iter().find(|table| table.id == view.block);
        if let Some(own) = shown.and_then(|table| table.template.as_ref()) {
            assert_eq!(*own, report, "a Table of another template");
        }
    }
}

#[test]
fn a_table_copied_without_its_app_belongs_to_no_copy_of_that_app() {
    let (mut w, report, board) = two_copies(|w, draft, _, moods| {
        super::show(w, draft, moods);
        let habits = common::table_id(w, "Habits");
        super::show(w, draft, &habits);
    });
    let shown = |w: &mut Workspace| {
        let views = w.views(&report, 0, usize::MAX).unwrap().into_iter();
        let shown: Vec<BlockId> = views.map(|view| view.block).collect();
        let tables = w.every_table().unwrap().into_iter();
        let shown = tables.filter(|table| shown.contains(&table.id));
        shown.map(|table| table.name).collect::<Vec<_>>()
    };
    let before = shown(&mut w);
    assert_eq!(before.len(), 4);
    apply(&mut w, DeletePage { page: board }).unwrap();
    assert_eq!(shown(&mut w), before);
}

fn row_page(w: &mut Workspace, table: &BlockId) -> PageId {
    let row = w.rows(table, &common::all()).unwrap().rows[0].id.clone();
    w.row_page(table, &row).unwrap()
}

#[test]
fn a_link_to_a_row_leads_to_the_copy_that_has_it() {
    let (mut w, report, board) = two_copies(|w, draft, _, moods| {
        common::row(w, moods);
        let row = row_page(w, moods);
        super::link_to(w, draft, &row);
    });
    let moods = own_table(&mut w, &board, "Moods");
    let row = row_page(&mut w, &moods);
    assert_eq!(links(&mut w, &report), [row.to_string()]);
}

#[test]
fn a_template_that_links_to_a_row_a_template_inside_copied_comes_along() {
    let (mut w, here, board) = app_workspace();
    let (tasks, _) = table(&mut w, &board, "Tasks");
    let draft = common::page(&mut w, &here, "Report");
    let (moods, _) = table(&mut w, &draft, "Moods");
    common::row(&mut w, &moods);
    super::show(&mut w, &draft, &tasks);
    let report = save(&mut w, &draft, copied(&[(&moods, true)], true));
    let moods = own_table(&mut w, &report, "Moods");
    on_new_row(&mut w, tasks.clone(), &report, &here);
    let template = save(&mut w, &board, copied(&[(&tasks, true)], true));
    let below = w.pages(&here).unwrap().into_iter();
    let mut inside = below.filter(|entry| entry.parent.as_ref() == Some(&template));
    let inside = inside.next().expect("the template comes along").id;
    let weekly = common::page(&mut w, &here, "Weekly");
    let row = row_page(&mut w, &moods);
    super::link_to(&mut w, &weekly, &row);
    let weekly = save(&mut w, &weekly, Copied::default());
    let own = own_table(&mut w, &inside, "Moods");
    on_new_row(&mut w, own, &weekly, &here);
    let create = CreatePageFrom {
        area: here.clone(),
        parent: None,
        template,
        title: None,
        id: None,
    };
    created(&mut w, create);
    let weekly = titled(&mut w, &here, "Weekly 2");
    let report = titled(&mut w, &here, "Report 2");
    let moods = own_table(&mut w, &report, "Moods");
    let row = row_page(&mut w, &moods);
    assert_eq!(links(&mut w, &weekly), [row.to_string()]);
}

#[test]
fn a_table_that_comes_along_in_another_template_is_not_shown_elsewhere() {
    let (mut w, here, board) = app_workspace();
    let (tasks, _) = table(&mut w, &board, "Tasks");
    let draft = common::page(&mut w, &here, "Daily");
    let (steps, _) = table(&mut w, &draft, "Steps");
    common::row(&mut w, &steps);
    super::show(&mut w, &draft, &tasks);
    let daily = save(&mut w, &draft, copied(&[(&steps, true)], true));
    on_new_row(&mut w, tasks.clone(), &daily, &here);
    let template = save(&mut w, &board, copied(&[(&tasks, true)], true));
    let below = w.pages(&here).unwrap().into_iter();
    let mut inside = below.filter(|entry| entry.parent.as_ref() == Some(&template));
    let inside = inside.next().expect("the template comes along").id;
    let steps = own_table(&mut w, &inside, "Steps");
    let draft = common::page(&mut w, &here, "Weekly");
    let (notes, _) = table(&mut w, &draft, "Notes");
    let row = row_page(&mut w, &steps);
    super::link_to(&mut w, &draft, &row);
    let weekly = save(&mut w, &draft, copied(&[(&notes, true)], true));
    let notes = own_table(&mut w, &weekly, "Notes");
    on_new_row(&mut w, notes, &template, &here);
    on_new_row(&mut w, steps, &weekly, &here);
    let own = own_table(&mut w, &template, "Tasks");
    on_new_row(&mut w, own, &weekly, &here);
    let create = CreatePageFrom {
        area: here,
        parent: None,
        template: inside,
        title: None,
        id: None,
    };
    assert_eq!(apply(&mut w, create).unwrap_err(), Error::NotAllowed);
}
