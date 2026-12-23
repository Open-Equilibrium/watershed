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

fn with(app: &BlockId, rows: bool) -> Copied {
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
    let show = AddAppView {
        page: draft.clone(),
        after: None,
        app: app.clone(),
        title: String::new(),
    };
    apply(&mut w, show).unwrap();
    let report = save(&mut w, &draft, Copied::default());
    let views = w.views(&template, 0, usize::MAX).unwrap();
    let shown = |kind| views.iter().find(|view| view.kind == kind).unwrap();
    let own = shown(BlockKind::Database).block.clone();
    let step = Step::CreatePage {
        template: report.clone(),
        area: here.clone(),
        parent: None,
        title: None,
        row: true,
    };
    let setup = Box::new(AutomationSetup {
        name: "Begin the report".into(),
        trigger: Some(Trigger::RowAdded(own)),
        conditions: Vec::new(),
        steps: vec![step.into()],
    });
    apply(&mut w, CreateAutomation { setup }).unwrap();
    let from = CreatePageFrom {
        title: None,
        id: None,
        area: here.clone(),
        parent: None,
        template,
    };
    let made = page_of(created(&mut w, from));
    let views = w.views(&made, 0, usize::MAX).unwrap();
    let copy = views.into_iter().find(|view| view.kind == BlockKind::App);
    let brought = w.templates().unwrap().into_iter();
    let mut brought = brought.filter(|entry| entry.title == "Report 2");
    let brought = brought.next().expect("the template comes along").id;
    assert_eq!(self::shown(&mut w, &brought), copy.unwrap().block);
    assert_eq!(self::shown(&mut w, &report), app);
}
