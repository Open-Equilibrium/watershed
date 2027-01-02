use crate::common;

use std::collections::BTreeMap;
use std::slice::from_ref;

use common::*;
use liquid_core::{
    ActionId, Actor, AgentProfileId, Allows, AppCall, AreaId, Assign, Assignee, AutomationSetup,
    BlockId, Cell, ChartSource, ChartValue, Created, Document, Error, FieldKind, Found, Grant,
    Mutation, NamedAgent, Origin, PageId, Permission, PersonId, Purge, SectionEdit, Sensitive,
    Step, Store, Target, Template, Trigger,
};
use serde_json::{Value, json};

const HABITS: &str = r#"import { app, query, action, table, text, checkbox, connection } from "liquid:app";

const habits = table("Habits", { name: text(), done: checkbox() });

export default app({
  tables: { habits },
  connections: { tasks: connection() },
  queries: {
    open: query((db) => db.table(habits).list({ filter: { done: false }, sort: { field: "name" } }).map((row) => row.fields.name)),
    peek: query((db) => db.table("tasks").list().length),
    write: query((db) => { db.table(habits).insert({ name: "x", done: false }); return 1; }),
    names: query((db) => db.table(habits).list().map((row) => Object.keys(row.fields))),
  },
  actions: {
    addHabit: action({ description: "Add a habit", args: { name: text() } }, (db, args) => { db.table(habits).insert({ name: args.name, done: false }); return "added"; }),
    addTask: action({ description: "Add a task", args: { title: text() } }, (db, args) => { db.table("tasks").insert({ title: args.title }); return "task"; }),
    hello: action({ description: "Say hi", args: {} }, () => "hi"),
  },
});
"#;

const NAMES_ONLY: &str = r#"import { app, query, table, text } from "liquid:app";

const habits = table("Habits", { name: text() });

export default app({
  tables: { habits },
  queries: {
    names: query((db) => db.table(habits).list().map((row) => Object.keys(row.fields))),
  },
  actions: {},
});
"#;

const NO_TABLES: &str = "import { app } from \"liquid:app\";\n\nexport default app({ tables: {}, queries: {}, actions: {} });\n";

fn owner_call() -> AppCall {
    AppCall {
        actor: owner(),
        permission: Permission::Owner,
        origin: Origin::Ui,
    }
}

fn role_call(
    w: &mut Workspace,
    app: &BlockId,
    table: Option<(&BlockId, bool)>,
    actions: Option<Vec<String>>,
) -> AppCall {
    let grant = |target, apply| Grant {
        target,
        allows: Allows {
            read: true,
            apply,
            ..Allows::default()
        },
    };
    let mut grants = vec![grant(
        Target::App {
            app: app.clone(),
            actions,
        },
        true,
    )];
    if let Some((id, apply)) = table {
        grants.push(grant(Target::Table(id.clone()), apply));
    }
    let role = role(w, grants, Sensitive::ALL.into());
    AppCall {
        actor: Actor::Person(PersonId::new("maria")),
        permission: Permission::Role(role),
        origin: Origin::Api,
    }
}

fn query_value(w: &mut Workspace, page: &PageId, app: &BlockId, name: &str) -> Value {
    w.run_query_with(page, app, &owner_call(), name, Value::Null)
        .unwrap()
        .value
}

fn app_error(result: Result<impl std::fmt::Debug, Error>) -> String {
    match result {
        Err(Error::App(message)) => message,
        other => panic!("expected an App refusal, got {other:?}"),
    }
}

#[test]
fn a_week_change_invalidates_an_in_flight_action() {
    let (mut w, _, page) = app_workspace();
    let (app, _) = create_app(&mut w, &page, HABITS);
    let lease = w
        .lease_action(&page, &app, &owner_call(), "addHabit", json!({}), None)
        .unwrap();
    assert!(w.still_holds(&lease));
    w.begin_weeks(w.week_begins() + 1);
    assert!(!w.still_holds(&lease));
}

#[test]
fn typed_actions_are_atomic_and_undoable() {
    let (mut w, _, p) = app_workspace();
    let (app, _) = create_app(&mut w, &p, HABITS);
    let add = |w: &mut Workspace, args| w.run_action(&p, &app, &owner_call(), "addHabit", args);
    for (args, named) in [
        (json!({"name":3}), "name"),
        (json!({}), "name"),
        (json!({"name":"x","extra":true}), "extra"),
    ] {
        assert!(app_error(add(&mut w, args)).contains(named));
    }
    let open = |w: &mut Workspace| query_value(w, &p, &app, "open");
    assert_eq!(open(&mut w), json!([]));
    let run = add(&mut w, json!({"name":"Run"})).unwrap();
    assert_eq!(run.value, "added");
    assert!(run.applied.is_some());
    assert_eq!(open(&mut w), json!(["Run"]));
    let undone = w.undo(&owner()).unwrap().unwrap();
    assert_eq!(open(&mut w), json!([]));
    let places = w.revised_places(&undone.action).unwrap();
    assert!(places.iter().any(|place| place.pages.contains(&p)));
}

#[test]
fn an_app_keeps_its_own_name_field_when_another_is_added() {
    let (mut w, _, page) = app_workspace();
    let (app, _) = create_app(&mut w, &page, HABITS);
    let habits = table_id(&mut w, "Habits");
    let other = field(&mut w, &habits, "name", FieldKind::Text);
    w.run_action(
        &page,
        &app,
        &owner_call(),
        "addHabit",
        json!({"name":"Walk"}),
    )
    .unwrap();
    assert_eq!(query_value(&mut w, &page, &app, "open"), json!(["Walk"]));
    assert_eq!(w.rows(&habits, &all()).unwrap().rows[0].cell(&other), None);
}

#[test]
fn saving_the_displayed_phone_never_overwrites_another_phone() {
    let source = r#"import {app,connection,action} from "liquid:app";
export default app({connections:{tasks:connection()},actions:{
  save:action({description:"Save phone"},db=>{
    const people=db.table("tasks");
    const row=people.list()[0];
    people.update(row.id,{Phone:row.fields.Phone});
    return row.fields.Phone;
  })
}});"#;
    let (mut w, area, page) = app_workspace();
    let (app, _) = create_app(&mut w, &page, source);
    let people = table_in_area(&mut w, &area, "Contacts");
    let phone = field(&mut w, &people, "Phone", FieldKind::Text);
    let work = field(&mut w, &people, "Work", FieldKind::Text);
    let person = filled_row(&mut w, &people, &phone, Cell::Text("111".into()));
    set_cell(&mut w, &people, &person, &work, Cell::Text("222".into()));
    bind_tasks(&mut w, &page, &app, Some(&people));
    let save = |w: &mut Workspace| w.run_action(&page, &app, &owner_call(), "save", json!({}));
    assert_eq!(save(&mut w).unwrap().value, "111");
    apply(
        &mut w,
        Mutation::RenameField {
            block: people.clone(),
            field: work.clone(),
            name: "Phone".into(),
        },
    )
    .unwrap();
    let before = w.rows(&people, &all()).unwrap().rows.remove(0);
    assert!(matches!(save(&mut w), Err(Error::App(_))));
    let after = w.rows(&people, &all()).unwrap().rows.remove(0);
    assert_eq!(after.cell(&work), before.cell(&work));
    assert_eq!(after.cell(&phone), before.cell(&phone));
}

#[test]
fn connections_need_both_app_and_table_access_and_denials_only_disclose_the_alias() {
    let (mut w, _, p) = app_workspace();
    let (app, _) = create_app(&mut w, &p, HABITS);
    let payroll = table(&mut w, &p, "Payroll").0;
    field(&mut w, &payroll, "title", FieldKind::Text);
    let peek =
        |w: &mut Workspace, call: &AppCall| w.run_query_with(&p, &app, call, "peek", Value::Null);
    assert!(app_error(peek(&mut w, &owner_call())).contains("tasks"));
    apply(&mut w, bind_app(&p, &app, "tasks", &payroll)).unwrap();
    assert!(
        app_error(w.run_query_with(&p, &app, &owner_call(), "write", Value::Null))
            .contains("write")
    );
    assert_eq!(query_value(&mut w, &p, &app, "names"), json!([]));
    let add = |w: &mut Workspace, call: &AppCall| {
        w.run_action(&p, &app, call, "addTask", json!({"title":"t"}))
    };
    let app_only = role_call(&mut w, &app, None, None);
    for msg in [
        app_error(peek(&mut w, &app_only)),
        app_error(add(&mut w, &app_only)),
    ] {
        assert!(msg.contains("tasks") && !msg.contains("Payroll"), "{msg}");
    }
    let read_only = role_call(&mut w, &app, Some((&payroll, false)), None);
    app_error(add(&mut w, &read_only));
    let restricted = role_call(
        &mut w,
        &app,
        Some((&payroll, true)),
        Some(vec!["hello".into()]),
    );
    app_error(add(&mut w, &restricted));
    assert_eq!(peek(&mut w, &read_only).unwrap().value, 0);
    let editor = role_call(
        &mut w,
        &app,
        Some((&payroll, true)),
        Some(vec!["addTask".into()]),
    );
    add(&mut w, &editor).unwrap();
    assert_eq!(peek(&mut w, &read_only).unwrap().value, 1);
    let id = w.rows(&payroll, &all()).unwrap().rows.remove(0).id;
    let href = format!("row:tasks/{id}");
    let open = |w: &mut Workspace, call: &AppCall, link: &str| {
        w.app_row(&call.permission, &p, &app, link).unwrap()
    };
    assert!(open(&mut w, &app_only, &href).is_none());
    assert!(open(&mut w, &owner_call(), &format!("row:Payroll/{id}")).is_none());
    assert_eq!(open(&mut w, &read_only, &href).unwrap().row, id);
    let other = table(&mut w, &p, "Other").0;
    let moved = apply(&mut w, moved_rows(&payroll, vec![id.clone()], &other)).unwrap();
    assert!(open(&mut w, &owner_call(), &href).is_none());
    w.revert(&owner(), &[moved.action]).unwrap();
    apply(&mut w, row_removal(&payroll, &id)).unwrap();
    assert!(open(&mut w, &read_only, &href).is_none());
}

#[test]
fn an_app_reads_a_row_moved_out_of_its_reach_like_a_deleted_one() {
    let source = HABITS.replace(
        r#"db.table("tasks").list().length"#,
        r#"[db.table("tasks").list(), db.table("tasks").list({ filter: { Ticket: null } })]"#,
    );
    let (mut w, area, p) = app_workspace();
    let (app, _) = create_app(&mut w, &p, &source);
    let [epics, tickets, requests] =
        ["Epics", "Tickets", "Requests"].map(|name| table_in_area(&mut w, &area, name));
    let link = field(&mut w, &epics, "Ticket", FieldKind::Link);
    let bind = bind_app(&p, &app, "tasks", &epics);
    let target = link_change(&epics, &link, &tickets);
    for step in [bind, target] {
        apply(&mut w, step).unwrap();
    }
    let ticket = row(&mut w, &tickets);
    let epic = row(&mut w, &epics);
    let held = liquid_core::Cell::Links(vec![ticket.clone()]);
    set_cell(&mut w, &epics, &epic, &link, held);
    let reads = [&epics, &tickets].map(|table| Target::Table(table.clone()));
    let own = Target::App {
        app: app.clone(),
        actions: None,
    };
    let on = reads.into_iter().chain([own]);
    let grants = on.map(|target| grant(target, READ));
    let role = role(&mut w, grants.collect(), Vec::new());
    let call = AppCall {
        permission: Permission::Role(role),
        ..owner_call()
    };
    let read = |w: &mut Workspace| {
        w.run_query_with(&p, &app, &call, "peek", Value::Null)
            .unwrap()
            .value
    };
    let before = read(&mut w);
    let moving = moved_rows(&tickets, vec![ticket.clone()], &requests);
    let action = apply(&mut w, moving).unwrap().action;
    let moved = read(&mut w);
    assert_ne!(moved, before);
    w.revert(&owner(), &[action]).unwrap();
    apply(&mut w, row_removal(&tickets, &ticket)).unwrap();
    assert_eq!(moved, read(&mut w));
}

#[test]
fn deleting_an_app_for_good_leaves_nothing_of_it_in_the_store() {
    let (mut w, _, page) = app_workspace();
    let (app, view) = create_app(&mut w, &page, HABITS);
    w.run_action(
        &page,
        &app,
        &owner_call(),
        "addHabit",
        json!({"name": "Zebra"}),
    )
    .unwrap();
    draft_file(
        &mut w,
        &page,
        &app,
        "notes.ts",
        "export const note = \"pelican\";\n",
    );
    apply_draft(&mut w, &page, &app, 2, "Adds notes", false).unwrap();
    let habits = table_id(&mut w, "Habits");
    assert_eq!(
        w.purge(&owner(), &Purge::App(app.clone())).unwrap_err(),
        Error::NotFound
    );
    apply(
        &mut w,
        Mutation::RemoveViews {
            page,
            first: view.clone(),
            last: view,
        },
    )
    .unwrap();
    let deleted = w.trash().unwrap();
    assert_eq!(deleted.len(), 1);
    assert_eq!(deleted[0].item.target, Purge::App(app.clone()));
    w.restore_trash(&owner(), &deleted[0].action).unwrap();
    assert!(w.database(&habits).unwrap().is_some());
    w.undo(&owner()).unwrap().unwrap();
    let deleted = w.trash().unwrap();
    w.purge_trash(&owner(), &deleted[0].action).unwrap();
    let mut store = w.into_store();
    assert!(store.chunks(&Document::App(app)).unwrap().is_empty());
    assert!(store.chunks(&Document::Table(habits)).unwrap().is_empty());
    let kept = serde_json::to_string(&store.history(None, 100).unwrap()).unwrap();
    assert!(!kept.contains("Zebra") && !kept.contains("pelican"));
}

fn draft_file(w: &mut Workspace, page: &PageId, app: &BlockId, path: &str, text: &str) {
    apply(
        w,
        Mutation::SetAppDraftFile {
            page: page.clone(),
            block: app.clone(),
            path: path.into(),
            text: text.into(),
        },
    )
    .unwrap();
}

fn drafts_of_two_devices(
    mut w: Workspace,
    area: AreaId,
    page: &PageId,
    app: &BlockId,
    mut write: impl FnMut(&mut Workspace, usize),
) -> Workspace {
    let mut documents = vec![
        Document::App(app.clone()),
        Document::Workspace,
        Document::Area(area),
        Document::Page(page.clone()),
    ];
    let tables = w.tables().unwrap().into_iter();
    documents.extend(tables.map(|table| Document::Table(table.id)));
    let mut start = w.into_store();
    let mut held: Vec<(Document, Vec<u8>)> = documents
        .into_iter()
        .map(|document| {
            let bytes = start.chunks(&document).unwrap().concat();
            (document, bytes)
        })
        .collect();
    for at in 0..2 {
        let mut device = Workspace::open(start.clone()).unwrap();
        run_apps(&mut device);
        write(&mut device, at);
        let mut store = device.into_store();
        let made = store.chunks(&held[0].0).unwrap().concat();
        held[0].1.extend(made);
    }
    let mut w = Workspace::open(liquid_core::MemoryStore::holding(held)).unwrap();
    run_apps(&mut w);
    w
}

fn draft_of(w: &mut Workspace, page: &PageId, app: &BlockId) -> liquid_core::AppDraft {
    w.app_summary(page, app).unwrap().draft.unwrap()
}

fn draft_binding(w: &mut Workspace, page: &PageId, app: &BlockId) -> Vec<Option<BlockId>> {
    let changed = draft_of(w, page, app).connections;
    changed.into_iter().map(|change| change.table).collect()
}

fn discard_draft(w: &mut Workspace, page: &PageId, app: &BlockId) {
    let discard = Mutation::DiscardAppDraft {
        page: page.clone(),
        block: app.clone(),
        draft: draft_of(w, page, app).content,
    };
    apply(w, discard).unwrap();
}

fn check_draft(w: &mut Workspace, page: &PageId, app: &BlockId) {
    let check = Mutation::SetAppDraftCheck {
        page: page.clone(),
        block: app.clone(),
        summary: "Good".into(),
    };
    apply(w, check).unwrap();
}

fn bind_tasks(w: &mut Workspace, page: &PageId, app: &BlockId, table: Option<&BlockId>) {
    let (page, block, alias) = (page.clone(), app.clone(), "tasks".to_owned());
    let mutation = match table.cloned() {
        Some(table) => bind_app(&page, &block, &alias, &table),
        None => Mutation::UnbindAppConnection { page, block, alias },
    };
    apply(w, mutation).unwrap();
}

fn bind_draft_tasks(w: &mut Workspace, page: &PageId, app: &BlockId, table: Option<&BlockId>) {
    let (page, block, alias) = (page.clone(), app.clone(), "tasks".to_owned());
    let mutation = match table.cloned() {
        Some(table) => Mutation::SetAppDraftConnection {
            page,
            block,
            alias,
            table,
        },
        None => Mutation::RemoveAppDraftConnection { page, block, alias },
    };
    apply(w, mutation).unwrap();
}

#[test]
fn the_drafts_two_devices_start_at_once_both_stay() {
    let (mut w, area, page) = app_workspace();
    let (app, _) = create_app(&mut w, &page, HABITS);
    let mut w = drafts_of_two_devices(w, area, &page, &app, |device, at| {
        draft_file(device, &page, &app, "notes.ts", ["here", "there"][at]);
    });
    let mut texts = Vec::new();
    for _ in 0..2 {
        texts.push(draft_of(&mut w, &page, &app).files.texts["notes.ts"].clone());
        discard_draft(&mut w, &page, &app);
    }
    texts.sort();
    assert_eq!(texts, ["here", "there"]);
    assert_eq!(w.app_summary(&page, &app).unwrap().draft, None);
}

#[test]
fn a_changed_connection_of_the_app_reaches_every_waiting_draft() {
    let (mut w, area, page) = app_workspace();
    let (app, _) = create_app(&mut w, &page, HABITS);
    let tasks = table(&mut w, &page, "Tasks").0;
    let other = table(&mut w, &page, "Other").0;
    bind_tasks(&mut w, &page, &app, Some(&tasks));
    let start = w.into_store();
    let open = |own: bool| {
        let w = Workspace::open(start.clone()).unwrap();
        drafts_of_two_devices(w, area.clone(), &page, &app, |device, at| {
            draft_file(device, &page, &app, "notes.ts", ["here", "there"][at]);
            if own {
                bind_draft_tasks(device, &page, &app, Some(&other));
            }
            check_draft(device, &page, &app);
        })
    };

    let mut w = open(false);
    bind_tasks(&mut w, &page, &app, None);
    assert!(draft_of(&mut w, &page, &app).check.is_none());
    apply_draft(&mut w, &page, &app, 2, "First", false).unwrap();
    let later = draft_of(&mut w, &page, &app);
    assert!(later.check.is_none() && later.connections.is_empty());
    apply_draft(&mut w, &page, &app, 3, "Second", false).unwrap();
    assert!(w.app(&page, &app).unwrap().connections.is_empty());

    let mut w = open(true);
    bind_tasks(&mut w, &page, &app, None);
    for _ in 0..2 {
        assert!(draft_of(&mut w, &page, &app).check.is_some());
        assert_eq!(
            draft_binding(&mut w, &page, &app),
            [Some(other.clone())],
            "a draft keeps its own choice"
        );
        discard_draft(&mut w, &page, &app);
    }
}

#[test]
fn a_check_comes_back_only_for_the_draft_it_was_made_for() {
    let (mut w, _, page) = app_workspace();
    let (app, _) = create_app(&mut w, &page, HABITS);
    draft_file(&mut w, &page, &app, "notes.ts", "one");
    check_draft(&mut w, &page, &app);
    draft_file(&mut w, &page, &app, "notes.ts", "two");
    let changed = w.history(None, 1).unwrap().remove(0).id;
    assert!(draft_of(&mut w, &page, &app).check.is_none());
    draft_file(&mut w, &page, &app, "other.ts", "new");
    w.revert(&owner(), &[changed]).unwrap();
    assert!(draft_of(&mut w, &page, &app).check.is_none());
    w.undo(&owner()).unwrap().unwrap();
    w.undo(&owner()).unwrap().unwrap();
    w.undo(&owner()).unwrap().unwrap();
    assert!(draft_of(&mut w, &page, &app).check.is_some());
}

#[test]
fn only_the_draft_that_was_shown_is_applied_or_discarded() {
    let (mut w, _, page) = app_workspace();
    let (app, _) = create_app(&mut w, &page, HABITS);
    let tasks = table(&mut w, &page, "Tasks").0;
    draft_file(&mut w, &page, &app, "notes.ts", "one");
    let live = w.app(&page, &app).unwrap();
    check_draft(&mut w, &page, &app);
    for change in ["code", "connection"] {
        let shown = draft_of(&mut w, &page, &app).content;
        match change {
            "code" => draft_file(&mut w, &page, &app, "notes.ts", "two"),
            _ => bind_draft_tasks(&mut w, &page, &app, Some(&tasks)),
        };
        check_draft(&mut w, &page, &app);
        let now = draft_of(&mut w, &page, &app);
        for settled in [
            Mutation::ApplyAppDraft {
                page: page.clone(),
                block: app.clone(),
                draft: shown.clone(),
                number: 2,
                confirm: true,
            },
            Mutation::DiscardAppDraft {
                page: page.clone(),
                block: app.clone(),
                draft: shown,
            },
        ] {
            assert_eq!(apply(&mut w, settled).unwrap_err(), Error::DraftChanged);
        }
        assert_eq!(draft_of(&mut w, &page, &app), now, "{change}");
        assert_eq!(w.app(&page, &app).unwrap(), live, "{change}");
    }
}

fn apply_draft(
    w: &mut Workspace,
    page: &PageId,
    app: &BlockId,
    number: u32,
    summary: &str,
    confirm: bool,
) -> Result<liquid_core::Applied, Error> {
    for mutation in [
        Mutation::SetAppDraftSummary {
            page: page.clone(),
            block: app.clone(),
            summary: summary.into(),
        },
        Mutation::SetAppDraftCheck {
            page: page.clone(),
            block: app.clone(),
            summary: "Checked".into(),
        },
    ] {
        match apply(w, mutation) {
            Ok(_) | Err(Error::NoChange) => {}
            Err(error) => return Err(error),
        }
    }
    let draft = draft_of(w, page, app).content;
    apply(
        w,
        Mutation::ApplyAppDraft {
            page: page.clone(),
            block: app.clone(),
            draft,
            number,
            confirm,
        },
    )
}

fn hello_of(w: &mut Workspace, page: &PageId, app: &BlockId) -> Value {
    w.run_action(page, app, &owner_call(), "hello", json!({}))
        .unwrap()
        .value
}

fn versions_of(w: &mut Workspace, page: &PageId, app: &BlockId) -> Vec<(u32, String, bool)> {
    w.app_summary(page, app)
        .unwrap()
        .versions
        .into_iter()
        .map(|version| (version.number, version.summary, version.in_use))
        .collect()
}

#[test]
fn an_applied_draft_is_v2_and_undo_returns_to_v1() {
    let (mut w, _, page) = app_workspace();
    let (app, _) = create_app(&mut w, &page, HABITS);
    assert_eq!(
        versions_of(&mut w, &page, &app),
        [(1, "First version".to_owned(), true)]
    );

    draft_file(
        &mut w,
        &page,
        &app,
        "app.ts",
        &HABITS.replace("\"hi\"", "\"hey\""),
    );
    assert_eq!(hello_of(&mut w, &page, &app), json!("hi"));
    let draft = draft_of(&mut w, &page, &app).content;
    let refused = apply(
        &mut w,
        Mutation::ApplyAppDraft {
            page: page.clone(),
            block: app.clone(),
            draft,
            number: 2,
            confirm: false,
        },
    )
    .unwrap_err();
    assert_eq!(refused, Error::NoCheck);
    assert_eq!(liquid_channel::Failure::from(refused).code, "no_check");
    let wrong = apply_draft(&mut w, &page, &app, 3, "Says hey", false);
    assert!(app_error(wrong).contains("v2"));

    let shown = w.app(&page, &app).unwrap();
    apply_draft(&mut w, &page, &app, 2, "Says hey", false).unwrap();
    let stale = w.lease_action(&page, &app, &owner_call(), "hello", json!({}), Some(&shown));
    assert!(app_error(stale.map(drop)).contains("App changed"));
    assert_eq!(hello_of(&mut w, &page, &app), json!("hey"));
    assert_eq!(
        versions_of(&mut w, &page, &app),
        [
            (1, "First version".to_owned(), false),
            (2, "Says hey".to_owned(), true)
        ]
    );
    assert!(w.app_summary(&page, &app).unwrap().draft.is_none());

    w.undo(&owner()).unwrap();
    assert_eq!(hello_of(&mut w, &page, &app), json!("hi"));
    assert_eq!(
        versions_of(&mut w, &page, &app),
        [(1, "First version".to_owned(), true)]
    );
    assert!(w.app_summary(&page, &app).unwrap().draft.is_some());
}

#[test]
fn a_draft_that_drops_stored_data_is_refused_until_confirmed() {
    let (mut w, _, page) = app_workspace();
    let (app, _) = create_app(&mut w, &page, HABITS);
    w.run_action(
        &page,
        &app,
        &owner_call(),
        "addHabit",
        json!({"name": "Run"}),
    )
    .unwrap();

    draft_file(&mut w, &page, &app, "app.ts", NAMES_ONLY);
    let message = app_error(apply_draft(&mut w, &page, &app, 2, "Drops done", false));
    assert!(message.contains("done"), "{message}");
    assert_eq!(query_value(&mut w, &page, &app, "open"), json!(["Run"]));
    assert_eq!(versions_of(&mut w, &page, &app).len(), 1);

    apply_draft(&mut w, &page, &app, 2, "Drops done", true).unwrap();
    assert_eq!(query_value(&mut w, &page, &app, "names"), json!([["name"]]));

    draft_file(&mut w, &page, &app, "app.ts", NO_TABLES);
    let message = app_error(apply_draft(&mut w, &page, &app, 3, "No tables", false));
    assert!(message.contains("Habits"), "{message}");
    assert!(table_id_of(&mut w, "Habits").is_some());

    apply_draft(&mut w, &page, &app, 3, "No tables", true).unwrap();
    assert!(table_id_of(&mut w, "Habits").is_none());
}

#[test]
fn a_draft_leaves_the_agent_field_of_an_assigning_automation() {
    let (mut w, _, page) = app_workspace();
    let (app, _) = create_app(&mut w, &page, NAMES_ONLY);
    let habits = table_id(&mut w, "Habits");
    let assign = Assign {
        host: "desk".into(),
        host_name: "This Mac".into(),
        to: Assignee::Agent(NamedAgent {
            id: "builder".into(),
            name: "Builder".into(),
        }),
        task: "Do it.".into(),
        field: None,
    };
    let steps = vec![Step::Assign(Box::new(assign))];
    let setup = rule("Hand over", Trigger::RowAdded(habits.clone()), steps);
    let automation = automate(&mut w, setup);
    let on = true;
    apply(&mut w, Mutation::SetAutomationOn { automation, on }).unwrap();
    let agent = |w: &mut Workspace| {
        let fields = w.database(&habits).unwrap().unwrap().fields;
        let mut agents = fields.into_iter();
        agents.find(|field| field.kind == FieldKind::Agent)
    };
    let before = agent(&mut w).unwrap();
    let worker = |w: &mut Workspace, thread: &str| {
        row(w, &habits);
        let start = w.starts().unwrap().remove(0).id;
        w.confirm_starts(std::slice::from_ref(&start), &[]).unwrap();
        w.send_start(&start, thread, None).unwrap();
        let ran = w.accept_start(&start, None, None).unwrap().unwrap();
        ran.outcome.unwrap().unwrap();
        let rows = w.rows(&habits, &all()).unwrap().rows;
        rows.last().unwrap().cell(&before.id).cloned()
    };

    let quieter = NAMES_ONLY.replace("Object.keys(row.fields)", "row.fields.name");
    draft_file(&mut w, &page, &app, "app.ts", &quieter);
    apply_draft(&mut w, &page, &app, 2, "Only names", false).unwrap();
    assert_eq!(agent(&mut w).as_ref(), Some(&before));
    assert!(w.automations().unwrap()[0].on);
    assert!(matches!(worker(&mut w, "t1"), Some(Cell::Agent(_))));

    let own = NAMES_ONLY
        .replace("name: text()", "name: text(), Agent: text()")
        .replace("Object.keys(row.fields)", "row.fields.Agent");
    draft_file(&mut w, &page, &app, "app.ts", &own);
    apply_draft(&mut w, &page, &app, 3, "Its own Agent", false).unwrap();
    assert_eq!(agent(&mut w).unwrap().id, before.id);
    let fields = w.database(&habits).unwrap().unwrap().fields;
    let declared = fields.iter().find(|field| field.name == "Agent").unwrap();
    assert_eq!(declared.kind, FieldKind::Text);
    let first = w.rows(&habits, &all()).unwrap().rows[0].id.clone();
    set_cell(
        &mut w,
        &habits,
        &first,
        &declared.id,
        Cell::Text("Mia".into()),
    );
    assert_eq!(query_value(&mut w, &page, &app, "names"), json!(["Mia"]));
    assert!(matches!(worker(&mut w, "t2"), Some(Cell::Agent(_))));
}

#[test]
fn a_draft_removing_a_trigger_field_marks_the_rule_for_repair() {
    let (mut w, _, page) = app_workspace();
    let (app, _) = create_app(&mut w, &page, HABITS);
    let table = table_id(&mut w, "Habits");
    let fields = w.database(&table).unwrap().unwrap().fields;
    let done = fields.iter().find(|f| f.name == "done").unwrap();
    let trigger = Trigger::FieldChanged(table.clone(), done.id.clone());
    automate(&mut w, rule("Finish", trigger, vec![notify("Done")]));
    assert!(w.automations().unwrap()[0].on);
    draft_file(&mut w, &page, &app, "app.ts", NAMES_ONLY);
    apply_draft(&mut w, &page, &app, 2, "Names only", false).unwrap();
    let mut w = Workspace::open(w.into_store()).unwrap();
    assert!(
        w.database(&table)
            .unwrap()
            .unwrap()
            .fields
            .iter()
            .all(|f| f.id != done.id)
    );
    let rule = w.automations().unwrap().remove(0);
    assert!(!rule.on && rule.attention.is_some());
}

#[test]
fn a_draft_leaves_every_column_a_person_added_whatever_its_kind() {
    let (mut w, _, page) = app_workspace();
    let (app, _) = create_app(&mut w, &page, HABITS);
    let habits = table_id(&mut w, "Habits");
    let first = row(&mut w, &habits);
    let kinds = [
        FieldKind::Text,
        FieldKind::Number,
        FieldKind::Select,
        FieldKind::Date,
        FieldKind::Checkbox,
        FieldKind::File,
        FieldKind::Formula,
        FieldKind::Button,
        FieldKind::Link,
        FieldKind::Agent,
    ];
    let mut own = Vec::new();
    for kind in kinds {
        own.push(field(&mut w, &habits, &format!("{kind:?}"), kind));
    }
    own.push(give_ids(&mut w, &habits, "HAB"));
    let mine = option(&mut w, &habits, &own[2], "Mine");
    let goals = table(&mut w, &page, "Goals").0;
    let goal = row(&mut w, &goals);
    let title = w.database(&goals).unwrap().unwrap().fields[0].id.clone();
    set_field_link(&mut w, &habits, &own[8], &goals);
    for (at, cell) in [
        (0, Cell::Text("kept".into())),
        (1, Cell::Number(7.0)),
        (2, Cell::Select(mine)),
        (8, Cell::Links(vec![goal.clone()])),
    ] {
        set_cell(&mut w, &habits, &first, &own[at], cell);
    }
    let fields = |w: &mut Workspace| w.database(&habits).unwrap().unwrap().fields;
    let added = |w: &mut Workspace| {
        let mut fields = fields(w);
        fields.retain(|field| own.contains(&field.id));
        fields
    };
    let cells = |w: &mut Workspace| {
        let rows = w.rows(&habits, &all()).unwrap().rows;
        let shown = own.iter().map(|field| rows[0].cell(field).cloned());
        shown.collect::<Vec<_>>()
    };
    let follows = |w: &mut Workspace, name: &str| {
        set_cell(w, &goals, &goal, &title, Cell::Text(name.into()));
        w.search(name, Found::Row, 9).unwrap().len() == 2
    };
    assert!(follows(&mut w, "Rest"));
    let (before, held) = (added(&mut w), cells(&mut w));
    assert_eq!(before.len(), kinds.len() + 1);

    draft_file(&mut w, &page, &app, "app.ts", NAMES_ONLY);
    apply_draft(&mut w, &page, &app, 2, "Only names", false).unwrap();
    assert_eq!(
        (added(&mut w), cells(&mut w)),
        (before.clone(), held.clone())
    );
    assert_eq!(fields(&mut w).len(), before.len() + 1);
    assert!(follows(&mut w, "Sleep"));

    let declared: Vec<_> = before
        .iter()
        .map(|field| match field.kind {
            FieldKind::Select => format!("{}: select([\"New\"])", field.name),
            _ => format!("{}: text()", field.name),
        })
        .collect();
    let same_names = NAMES_ONLY
        .replace("table, text }", "select, table, text }")
        .replace(
            "name: text()",
            &format!("name: text(), {}", declared.join(", ")),
        );
    draft_file(&mut w, &page, &app, "app.ts", &same_names);
    apply_draft(&mut w, &page, &app, 3, "The same names", false).unwrap();
    let mut renamed = before.clone();
    for field in &mut renamed {
        if !matches!(field.kind, FieldKind::Text | FieldKind::Select) {
            field.name = format!("{} 2", field.name);
        }
    }
    let mut now = added(&mut w);
    let select = now
        .iter()
        .position(|field| field.kind == FieldKind::Select)
        .unwrap();
    let options = now[select]
        .options
        .iter()
        .map(|option| option.name.as_str());
    assert_eq!(options.collect::<Vec<_>>(), ["Mine", "New"]);
    now[select].options = before[select].options.clone();
    assert_eq!((now, cells(&mut w)), (renamed.clone(), held.clone()));
    assert_eq!(fields(&mut w).len(), 1 + 2 * before.len() - 2);

    draft_file(&mut w, &page, &app, "app.ts", NAMES_ONLY);
    apply_draft(&mut w, &page, &app, 4, "Only names again", false).unwrap();
    let mut left = added(&mut w);
    left[select].options = before[select].options.clone();
    assert_eq!((left, cells(&mut w)), (renamed, held));
    assert_eq!(fields(&mut w).len(), before.len() + 1);
}

const LIST: &str = r#"import { action, app, query, table, text } from "liquid:app";

const items = table("Items", { name: text() });

export default app({
  tables: { items },
  queries: {
    ids: query((db) => db.table(items).list().map((row) => row.id)),
  },
  actions: {
    add: action({ description: "Add an item", args: { name: text() } }, (db, args) => { db.table(items).insert({ name: args.name }); return "added"; }),
    remove: action({ description: "Remove an item", args: { id: text() } }, (db, args) => { db.table(items).remove(args.id); return "removed"; }),
    addRemove: action({ description: "Add and remove an item", args: { name: text() } }, (db, args) => { const fresh = db.table(items).insert({ name: args.name }); db.table(items).remove(fresh); return "swapped"; }),
  },
});
"#;

fn agent_call(w: &mut Workspace, sensitive: Vec<Sensitive>, app: &BlockId) -> AppCall {
    let grant = Grant {
        target: Target::App {
            app: app.clone(),
            actions: None,
        },
        allows: EDIT,
    };
    let role = role(w, vec![grant], sensitive);
    AppCall {
        actor: Actor::Agent {
            profile: AgentProfileId::new("scribe"),
            for_person: PersonId::new("benni"),
            host: "desk".into(),
            host_name: String::new(),
            thread: "thread-scribe".into(),
        },
        permission: Permission::Agent {
            role: role.clone(),
            grant_role: role,
            area: None,
        },
        origin: Origin::Cli,
    }
}

fn listed_ids(w: &mut Workspace, page: &PageId, app: &BlockId) -> Vec<Value> {
    query_value(w, page, app, "ids").as_array().unwrap().clone()
}

fn held_proposal(applied: Option<liquid_core::Applied>) -> liquid_core::ProposalId {
    match applied.and_then(|applied| applied.created) {
        Some(Created::Proposal(proposal)) => proposal,
        other => panic!("a held Proposal, got {other:?}"),
    }
}

#[test]
fn an_agent_action_without_a_sensitive_change_applies_at_once() {
    let (mut w, _, page) = app_workspace();
    let (app, _) = create_app(&mut w, &page, LIST);
    w.run_action(&page, &app, &owner_call(), "add", json!({"name": "Mug"}))
        .unwrap();
    let id = listed_ids(&mut w, &page, &app)[0].clone();
    let scribe = agent_call(&mut w, Vec::new(), &app);
    let run = w
        .run_action(&page, &app, &scribe, "remove", json!({"id": id}))
        .unwrap();
    assert!(run.applied.is_some_and(|applied| applied.created.is_none()));
    assert!(listed_ids(&mut w, &page, &app).is_empty());
    assert!(w.proposals().unwrap().is_empty());
}

#[test]
fn a_protected_table_holds_back_the_actions_of_its_app_like_any_other_change() {
    let (mut w, _, page) = app_workspace();
    let (app, _) = create_app(&mut w, &page, LIST);
    let items = table_id(&mut w, "Items");
    let grants = |allows| {
        let app = Target::App {
            app: app.clone(),
            actions: None,
        };
        vec![
            grant(app, EDIT),
            grant(Target::Table(items.clone()), allows),
        ]
    };
    let mut call = agent_call(&mut w, Vec::new(), &app);
    let add = |w: &mut Workspace, call: &AppCall, name: &str| {
        w.run_action(&page, &app, call, "add", json!({"name": name}))
    };
    add(&mut w, &call, "Mug").unwrap();
    let protect = Mutation::ProtectTable {
        table: items.clone(),
        roles: vec![],
    };
    apply(&mut w, protect).unwrap();
    assert!(add(&mut w, &call, "Cup").is_err());
    for (allows, held) in [(SUGGEST, true), (EDIT, false)] {
        call.permission = Permission::Role(role(&mut w, grants(allows), Vec::new()));
        let created = add(&mut w, &call, "Cup").unwrap().applied.unwrap().created;
        assert_eq!(matches!(created, Some(Created::Proposal(_))), held);
    }
    assert_eq!(listed_ids(&mut w, &page, &app).len(), 2);
}

#[test]
fn one_proposal_holds_every_write_of_an_agent_action_and_approval_applies_them_together() {
    let (mut w, _, page) = app_workspace();
    let (app, _) = create_app(&mut w, &page, LIST);
    let scribe = agent_call(&mut w, vec![Sensitive::Deletion], &app);
    let run = w
        .run_action(&page, &app, &scribe, "addRemove", json!({"name": "Mug"}))
        .unwrap();
    let proposal = held_proposal(run.applied);
    assert!(listed_ids(&mut w, &page, &app).is_empty());
    assert_eq!(w.proposals().unwrap().len(), 1);
    let before = w.history(None, 200).unwrap().len();
    w.approve(&owner(), &Permission::Owner, &proposal).unwrap();
    assert!(listed_ids(&mut w, &page, &app).is_empty());
    assert_eq!(w.history(None, 200).unwrap().len(), before + 1);
}

const OWN_FORMULA: &str = r#"import { action, app, formula, query, table, text } from "liquid:app";

const tasks = table("Tasks", { title: text(), double: formula("2 * 2") });

export default app({
  tables: { tasks },
  queries: {
    rows: query((db) => db.table(tasks).list()),
    sorted: query((db) => db.table(tasks).list({ sort: { field: "double" } }).length),
  },
  actions: {
    add: action({ description: "Add a task", args: {} }, (db) => { db.table(tasks).insert({ title: "a" }); return "added"; }),
  },
});
"#;

#[test]
fn a_formula_of_an_apps_own_table_that_reads_a_table_the_caller_cannot_read_stays_hidden() {
    let (mut w, area, page) = app_workspace();
    let secret = table_in_area(&mut w, &area, "Secret");
    let amount = field(&mut w, &secret, "Amount", FieldKind::Number);
    let (app, _) = create_app(&mut w, &page, OWN_FORMULA);
    let tasks = table_id(&mut w, "Tasks");
    let double = w
        .database(&tasks)
        .unwrap()
        .unwrap()
        .fields
        .iter()
        .find(|known| known.name == "double")
        .unwrap()
        .id
        .clone();
    apply(
        &mut w,
        formula_change(&tasks, &double, &format!("SUM({{{secret}.{amount}}})")),
    )
    .unwrap();
    w.run_action(&page, &app, &owner_call(), "add", json!({}))
        .unwrap();
    let reader = role_call(&mut w, &app, None, Some(vec![]));
    let rows = w
        .run_query_with(&page, &app, &reader, "rows", Value::Null)
        .unwrap()
        .value;
    assert!(rows[0]["fields"]["double"].is_null(), "{rows}");
    assert_eq!(rows[0]["hidden"], json!(["double"]), "{rows}");
    assert_eq!(rows[0]["fields"]["title"], json!("a"), "{rows}");
    let message = app_error(w.run_query_with(&page, &app, &reader, "sorted", Value::Null));
    assert!(message.contains("sorted or filtered"), "{message}");
}

const TIES: &str = r#"import { app, query, action, table, text, connection } from "liquid:app";
export default app({tables:{notes:table("Notes",{name:text()})},connections:{orders:connection()},queries:{},
 actions:{tie:action({description:"Tie",args:{order:text(),buyer:text()}},(db,args)=>{
    db.table("orders").update(args.order,{Buyer:args.buyer});}),
  add:action({description:"Add",args:{buyer:text()}},(db,args)=>db.table("orders").insert({Buyer:[args.buyer]}))}});"#;

#[test]
fn an_app_links_no_row_of_a_table_its_caller_may_not_read() {
    let (mut w, area, page) = app_workspace();
    let buyers = table_in_area(&mut w, &area, "Secret buyers");
    let orders = table_in_area(&mut w, &area, "Orders");
    let buyer = field(&mut w, &orders, "Buyer", FieldKind::Link);
    set_field_link(&mut w, &orders, &buyer, &buyers);
    let (ada, order) = (row(&mut w, &buyers), row(&mut w, &orders));
    let (app, _) = create_app(&mut w, &page, TIES);
    apply(&mut w, bind_app(&page, &app, "orders", &orders)).unwrap();
    let tie = json!({"order": order.as_str(), "buyer": ada.as_str()});
    let wrong = app_error(w.run_action(&page, &app, &owner_call(), "tie", tie.clone()));
    assert!(
        wrong.contains("Buyer") && wrong.contains("list") && wrong.contains("row"),
        "{wrong}"
    );
    apply(&mut w, several_change(&orders, &buyer, false)).unwrap();
    let blind = role_call(&mut w, &app, Some((&orders, true)), None);
    for (action, args) in [
        ("tie", tie.clone()),
        ("add", json!({"buyer": ada.as_str()})),
    ] {
        let told = app_error(w.run_action(&page, &app, &blind, action, args));
        assert!(told.contains("read on what Buyer links to"), "{told}");
        assert!(!told.contains("Secret"), "{told}");
    }
    let known = w.rows(&orders, &all()).unwrap().rows;
    assert!(
        known.len() == 1 && known[0].cell(&buyer).is_none(),
        "{known:?}"
    );

    let Permission::Role(role) = blind.permission.clone() else {
        panic!("a Role")
    };
    let known = w.roles().unwrap().into_iter().find(|it| it.id == role);
    let mut setup = known.unwrap().setup;
    setup
        .grants
        .push(grant(Target::Table(buyers.clone()), READ));
    apply(&mut w, Mutation::SetRole { role, setup }).unwrap();
    w.run_action(&page, &app, &blind, "tie", tie).unwrap();
    let linked = w.rows(&orders, &all()).unwrap().rows[0]
        .cell(&buyer)
        .cloned();
    assert_eq!(linked, Some(Cell::Links(vec![ada])));
}

const ORDERS: &str = r#"import { app, query, action, table, text, date, number, select, link, formula } from "liquid:app";
const buyers = table("Buyers", {name:text()});
const orders = table("Orders", {buyer:link(buyers),status:select(["New","Sent"]),day:date(),qty:number(),fee:formula("2+1")});
export default app({tables:{buyers,orders},
 queries:{all:query(db=>db.table(orders).list()), one:query((db,id)=>db.table(orders).get(id))},
 actions:{place:action({description:"Place order"},db=>{
    const buyer=db.table(buyers).insert({name:"Ada"});
    return db.table(orders).insert({buyer:[buyer],status:"New",qty:2,day:"2024-02-29"});
 }), ship:action({description:"Ship",args:{id:text(),status:text()}},(db,args)=>{
    db.table(orders).update(args.id,{qty:4});
    db.table(orders).update(args.id,{status:args.status});
    return true;
 })}});"#;

#[test]
fn an_unchanged_status_in_an_app_does_not_trigger_a_rule() {
    for source in [
        ORDERS.to_owned(),
        ORDERS.replace("qty:4", "qty:4,status:'Sent'"),
    ] {
        let (mut w, _, page) = app_workspace();
        let (app, _) = create_app(&mut w, &page, &source);
        let id = w
            .run_action(&page, &app, &owner_call(), "place", json!({}))
            .unwrap()
            .value;
        let table = table_id(&mut w, "Orders");
        let fields = w.database(&table).unwrap().unwrap().fields;
        let status = fields.into_iter().find(|f| f.name == "status").unwrap();
        let trigger = Trigger::FieldChanged(table, status.id);
        automate(&mut w, rule("Dispatch", trigger, vec![notify("Shipped")]));
        for (status, runs) in [("New", 0), ("Sent", 1)] {
            let args = json!({"id": id, "status": status});
            let run = w
                .run_action(&page, &app, &owner_call(), "ship", args)
                .unwrap();
            assert_eq!(run.applied.unwrap().ran.len(), runs);
        }
    }
}

#[test]
fn copies_have_independent_rows_and_failed_updates_roll_back_the_whole_action() {
    let (mut w, _, p) = app_workspace();
    let (app, view) = create_app(&mut w, &p, ORDERS);
    let id = w
        .run_action(&p, &app, &owner_call(), "place", json!({}))
        .unwrap()
        .value;
    let get = |w: &mut Workspace| {
        w.run_query_with(&p, &app, &owner_call(), "one", id.clone())
            .unwrap()
            .value
    };
    let placed = get(&mut w);
    assert_eq!(placed["fields"]["status"], "New");
    assert_eq!(placed["fields"]["day"], "2024-02-29");
    assert_eq!(placed["fields"]["qty"], 2.0);
    assert_eq!(placed["fields"]["fee"], 3.0);
    assert!(placed["fields"]["buyer"][0].is_string());
    let copy = block(&mut w, copy_block(&p, &p, &view)).0;
    let ship = |w: &mut Workspace, status: &str| {
        w.run_action(
            &p,
            &app,
            &owner_call(),
            "ship",
            json!({"id":id,"status":status}),
        )
    };
    assert!(app_error(ship(&mut w, "Lost")).contains("Lost"));
    assert_eq!(get(&mut w), placed);
    ship(&mut w, "Sent").unwrap();
    assert_eq!(get(&mut w)["fields"]["qty"], 4.0);
    assert_eq!(get(&mut w)["fields"]["status"], "Sent");
    let copied = query_value(&mut w, &p, &copy, "all");
    assert_eq!(copied[0]["fields"]["status"], "New");
    assert_eq!(copied[0]["fields"]["qty"], 2.0);
}

#[test]
fn restoring_an_earlier_schema_requires_confirmation_for_used_options() {
    let (mut w, _, p) = app_workspace();
    let (app, _) = create_app(&mut w, &p, &ORDERS.replace("\"New\"", "\"Draft\""));
    draft_file(&mut w, &p, &app, "app.ts", ORDERS);
    apply_draft(&mut w, &p, &app, 2, "Accept new orders", false).unwrap();
    w.run_action(&p, &app, &owner_call(), "place", json!({}))
        .unwrap();
    let version = |w: &mut Workspace, at: usize| {
        let mut versions = w.app_summary(&p, &app).unwrap().versions;
        versions.remove(at).action
    };
    let first = version(&mut w, 0);
    assert_eq!(
        w.app_drops(&p, &app, Some(&first)).unwrap().lost,
        ["the option New of status"]
    );
    let restore = |w: &mut Workspace, action: &ActionId, confirm| {
        apply(
            w,
            Mutation::RestoreAppVersion {
                page: p.clone(),
                block: app.clone(),
                action: Some(action.clone()),
                number: 1,
                confirm,
            },
        )
    };
    let other = w.history(None, 1).unwrap().remove(0).id;
    assert_eq!(restore(&mut w, &other, true), Err(Error::NotFound));
    assert!(app_error(restore(&mut w, &first, false)).contains("New"));
    assert_eq!(
        query_value(&mut w, &p, &app, "all")[0]["fields"]["status"],
        "New"
    );
    restore(&mut w, &first, true).unwrap();
    assert!(versions_of(&mut w, &p, &app)[0].2);
    assert_eq!(restore(&mut w, &first, true), Err(Error::NoChange));
    let rows = query_value(&mut w, &p, &app, "all");
    assert_eq!(rows[0]["fields"]["status"], Value::Null);
    assert_eq!(rows[0]["fields"]["qty"], 2.0);
}

#[test]
fn leased_queries_cannot_write_or_read_undeclared_tables_or_revive_released_hosts() {
    let (mut w, _, p) = app_workspace();
    let (app, _) = create_app(&mut w, &p, HABITS);
    table(&mut w, &p, "Private");
    let mut lease = w
        .lease_query(&p, &app, &owner_call(), "open", Value::Null)
        .unwrap();
    let worker = lease.prepare().unwrap();
    for request in [
        json!({"op":"insert","table":"Habits","values":{"name":"x"}}),
        json!({"op":"list","table":"Private"}),
        json!({"op":"list","table":"tasks"}),
    ] {
        assert!(w.answer_app(&mut lease, &request).is_err());
    }
    let list = json!({"op":"list","table":"Habits"});
    assert_eq!(w.answer_app(&mut lease, &list).unwrap()["rows"], json!([]));
    w.release_app(&app);
    let run = w.finish_query(lease, Some(worker), Ok(json!([]))).unwrap();
    assert!(!w.app_hosted(&app));
    let applied = w
        .run_action(&p, &app, &owner_call(), "addHabit", json!({"name":"walk"}))
        .unwrap()
        .applied
        .unwrap();
    assert!(liquid_core::read_set_touched(&run.reads, &applied.changed));
    assert_eq!(query_value(&mut w, &p, &app, "open"), json!(["walk"]));
}

#[test]
fn an_app_left_out_while_its_query_runs_stays_out_and_the_others_keep_their_worker() {
    let (mut w, _, p) = app_workspace();
    let [left_out, kept] = ["One", "Two"].map(|_| create_app(&mut w, &p, HABITS).0);
    let mut leases = [&left_out, &kept].map(|app| {
        w.lease_query(&p, app, &owner_call(), "open", Value::Null)
            .unwrap()
    });
    let workers = leases.each_mut().map(|lease| lease.prepare().unwrap());
    w.retain_apps(|app| *app == kept);
    for (lease, worker) in leases.into_iter().zip(workers) {
        w.finish_query(lease, Some(worker), Ok(json!([]))).unwrap();
    }
    assert!(!w.app_hosted(&left_out));
    assert!(w.app_hosted(&kept));
}

#[test]
fn ambiguous_or_out_of_scope_declarations_create_no_app_or_tables() {
    let (mut w, _, p) = app_workspace();
    let mut create = |files| {
        apply(
            &mut w,
            Mutation::CreateApp {
                page: p.clone(),
                after: None,
                name: "Unsafe".into(),
                entry: "app.ts".into(),
                files,
            },
        )
    };
    assert!(app_error(create(BTreeMap::new())).contains("app.ts"));
    assert!(matches!(
        create(BTreeMap::from([(
            "app.ts".into(),
            "x".repeat(liquid_core::MAX_APP_BYTES + 1)
        )])),
        Err(Error::Limit(_))
    ));
    for (spec, reason) in [
        ("tables:{a:items,b:items}", "two Tables"),
        (
            "tables:{a:items},connections:{Items:connection()}",
            "connection",
        ),
        ("tables:{a:table('Other',{ref:link(items)})}", "no Table"),
        (
            "actions:{f:action({description:'Run',args:{ref:link(items)}},()=>1)}",
            "argument",
        ),
        ("tables:{a:table('Other',{n:{kind:'id'}})}", "ID field"),
    ] {
        let source = format!(
            r#"import {{app, action, connection, table, text, link}} from "liquid:app";
        const items=table("Items",{{name:text()}});
        export default app({{{spec}}});"#
        );
        let message = app_error(create(BTreeMap::from([("app.ts".into(), source)])));
        assert!(message.contains(reason), "{message}");
    }
    assert!(w.apps().unwrap().is_empty());
    assert!(w.tables().unwrap().is_empty());
}

#[test]
fn additional_views_share_app_data_but_do_not_confer_owner_access() {
    let (mut w, area, p) = app_workspace();
    let (app, _) = create_app(&mut w, &p, HABITS);
    let other = page(&mut w, &area, "Also here");
    let call = owner_call();
    assert!(w.check_app_read(&call, &other, &app).is_err());
    apply(
        &mut w,
        Mutation::AddAppView {
            page: other.clone(),
            after: None,
            app: app.clone(),
            title: "Daily".into(),
        },
    )
    .unwrap();
    w.check_app_read(&call, &other, &app).unwrap();
    let forged = AppCall {
        actor: Actor::Person(PersonId::new("other")),
        ..owner_call()
    };
    assert_eq!(
        w.check_app_read(&forged, &other, &app),
        Err(Error::NotAllowed)
    );
    w.run_action(&other, &app, &call, "addHabit", json!({"name":"Walk"}))
        .unwrap();
    assert_eq!(query_value(&mut w, &p, &app, "open"), json!(["Walk"]));
    assert_eq!(w.apps().unwrap().len(), 1);
}

const LABELLED: &str = r#"import { app, query, action, table, text, select, date } from "liquid:app";
const tickets = table("Tickets", {name:text(),labels:select(["Export","Safari"],{several:true}),due:date()});
export default app({tables:{tickets},
 queries:{all:query(db=>db.table(tickets).list().map(row=>row.fields.labels)),
  safari:query(db=>db.table(tickets).list({filter:{labels:"Safari"}}).length),
  either:query(db=>db.table(tickets).list({filter:{labels:["Export","Safari"]}}).length),
  soon:query(db=>db.table(tickets).list({filter:{due:"soon"}}).length)},
 actions:{drop:action({description:"Drop",args:{labels:select(["Export","Safari"],{several:true})}},(db,args)=>
   {for(const row of db.table(tickets).list({filter:{labels:args.labels}}))db.table(tickets).remove(row.id)}),
  add:action({description:"Add",args:{labels:select(["Export","Safari"],{several:true})}},(db,args)=>
   db.table(tickets).insert({name:"x",labels:args.labels}))}});"#;

#[test]
fn an_app_reads_and_writes_several_values_and_asks_before_it_keeps_only_one() {
    let (mut w, _, p) = app_workspace();
    let (app, _) = create_app(&mut w, &p, LABELLED);
    let add = |w: &mut Workspace, labels: Value| {
        w.run_action(&p, &app, &owner_call(), "add", json!({ "labels": labels }))
    };
    add(&mut w, json!(["Safari", "Export"])).unwrap();
    add(&mut w, json!(["Export"])).unwrap();
    add(&mut w, json!([])).unwrap();
    assert!(app_error(add(&mut w, json!(["Lost"]))).contains("labels"));
    let all = query_value(&mut w, &p, &app, "all");
    assert_eq!(all, json!([["Export", "Safari"], ["Export"], []]));
    assert_eq!(query_value(&mut w, &p, &app, "safari"), 1);
    assert_eq!(query_value(&mut w, &p, &app, "either"), 2);
    let misfit = w.run_query_with(&p, &app, &owner_call(), "soon", Value::Null);
    assert!(app_error(misfit).contains("due"));

    let one = LABELLED.replacen(",{several:true}", "", 1);
    draft_file(&mut w, &p, &app, "app.ts", &one);
    let refused = app_error(apply_draft(&mut w, &p, &app, 2, "One label", false));
    assert!(refused.contains("all but one value of labels"), "{refused}");
    apply_draft(&mut w, &p, &app, 2, "One label", true).unwrap();
    let all = query_value(&mut w, &p, &app, "all");
    assert_eq!(all, json!(["Export", "Export", null]));
}

const CONTACTS: &str = r#"import { app, query, action, table, text, number, link } from "liquid:app";
const people = table("People", {name:text()});
const teams = table("Teams", {name:text()});
const contacts = table("Contacts", {name:text(),phone:text(),boss:link(people)});
export default app({tables:{people,teams,contacts},
 queries:{all:query(db=>db.table(contacts).list().map(row=>row.fields.phone))},
 actions:{add:action({description:"Add",args:{phone:text()}},(db,args)=>
   db.table(contacts).insert({name:"x",phone:args.phone,boss:[db.table(people).insert({name:"Mara"})]}))}});"#;

#[test]
fn an_app_asks_before_a_new_type_or_a_new_link_target_loses_values() {
    let (mut w, _, p) = app_workspace();
    let (app, _) = create_app(&mut w, &p, CONTACTS);
    let source = CONTACTS
        .replacen("phone:text(),boss", "phone:number(),boss", 1)
        .replacen("link(people)", "link(teams)", 1);
    draft_file(&mut w, &p, &app, "app.ts", &source);
    let drops = |w: &mut Workspace| w.app_drops(&p, &app, None).unwrap().lost;
    assert_eq!(drops(&mut w), Vec::<String>::new());
    for phone in ["17", "0660", "0699"] {
        w.run_action(&p, &app, &owner_call(), "add", json!({ "phone": phone }))
            .unwrap();
    }
    let lost = [
        "2 values in phone of Contacts, such as “0660”",
        "the links in boss of Contacts on 3 rows",
    ];
    assert_eq!(drops(&mut w), lost);
    let refused = app_error(apply_draft(&mut w, &p, &app, 2, "Numbers", false));
    assert!(
        refused.contains(lost[0]) && refused.contains(lost[1]),
        "{refused}"
    );
    let all = query_value(&mut w, &p, &app, "all");
    assert_eq!(all, json!(["17", "0660", "0699"]));
    apply_draft(&mut w, &p, &app, 2, "Numbers", true).unwrap();
}

#[test]
fn an_app_that_drops_an_option_and_keeps_one_value_keeps_the_option_that_is_left() {
    let (mut w, _, p) = app_workspace();
    let (app, _) = create_app(&mut w, &p, LABELLED);
    let both = json!({"labels": ["Export", "Safari"]});
    w.run_action(&p, &app, &owner_call(), "add", both).unwrap();
    let one = LABELLED.replacen(",{several:true}", "", 1).replacen(
        r#"["Export","Safari"]"#,
        r#"["Safari"]"#,
        1,
    );
    draft_file(&mut w, &p, &app, "app.ts", &one);
    apply_draft(&mut w, &p, &app, 2, "One label", true).unwrap();
    assert_eq!(query_value(&mut w, &p, &app, "all"), json!(["Safari"]));
}

#[test]
fn an_app_action_starts_an_automation_only_for_a_person() {
    let (mut w, _, page) = app_workspace();
    let (app, _) = create_app(&mut w, &page, HABITS);
    let trigger = Trigger::RowAdded(table_id(&mut w, "Habits"));
    automate(&mut w, rule("Greet", trigger, vec![notify("Hi")]));
    let scribe = agent_call(&mut w, Vec::new(), &app);
    let mut ran = |call: &AppCall| {
        let args = json!({"name": "Run"});
        let run = w.run_action(&page, &app, call, "addHabit", args).unwrap();
        run.applied.unwrap().ran.len()
    };
    assert_eq!(ran(&scribe), 0);
    assert_eq!(ran(&owner_call()), 1);
}

#[test]
fn what_comes_back_after_an_app_was_deleted_for_good_comes_without_it() {
    let (mut w, _, page) = app_workspace();
    section(&mut w, &page, None, "Drink water");
    let (app, _) = create_app(&mut w, &page, HABITS);
    let add = json!({"name": "Run"});
    w.run_action(&page, &app, &owner_call(), "addHabit", add)
        .unwrap();
    let then = w.history(None, 1).unwrap().remove(0).id;
    let setup = Box::new(AutomationSetup {
        name: "Praise".into(),
        trigger: Some(Trigger::RowAdded(table_id(&mut w, "Habits"))),
        outside: false,
        conditions: Vec::new(),
        steps: Vec::new(),
    });
    apply(&mut w, Mutation::CreateAutomation { setup }).unwrap();
    let gone = delete_page(&mut w, &page);
    w.purge(&owner(), &Purge::App(app)).unwrap();
    w.revert(&owner(), from_ref(&gone)).unwrap();
    assert!(w.automations().unwrap().is_empty());
    w.preview(&page, &then).unwrap();
}

#[test]
fn an_agents_app_action_waits_for_review_after_a_page_it_changed_is_purged() {
    let (mut w, area, page) = app_workspace();
    let (app, _) = create_app(&mut w, &page, HABITS);
    let habits = ChartSource::Table(table_id(&mut w, "Habits"));
    let count = chart(&mut w, &page, habits, ChartValue::Count);
    let report = common::page(&mut w, &area, "Report");
    let (text, _) = section(&mut w, &report, None, "Habits: ");
    let formula = format!("SUM({{{page}.{count}}})");
    let edits = vec![SectionEdit::Value { at: 9, formula }];
    let shows = Mutation::EditSection {
        page: report.clone(),
        block: text,
        edits,
    };
    apply(&mut w, shows).unwrap();
    let scribe = scribe(&mut w, Template::CanManage);
    let add = json!({"app": app.to_string(), "action": "addHabit", "args": {"name": "Run"}});
    w.cli(scribe, "app run", add).unwrap();
    let added = w.to_review().unwrap()[0].action.clone();
    w.purge(&owner(), &Purge::Page(report)).unwrap();
    assert_eq!(w.to_review().unwrap()[0].action, added);
}

#[test]
fn restore_a_version_that_no_longer_uses_tasks() {
    let (mut w, _, page) = app_workspace();
    let (app, _) = create_app(&mut w, &page, HABITS);
    let tasks = table(&mut w, &page, "Tasks").0;
    bind_tasks(&mut w, &page, &app, Some(&tasks));
    draft_file(&mut w, &page, &app, "app.ts", NAMES_ONLY);
    let v2 = apply_draft(&mut w, &page, &app, 2, "Names only", false).unwrap();
    assert!(w.app(&page, &app).unwrap().connections.is_empty());
    draft_file(&mut w, &page, &app, "notes.ts", "export const n = 1;");
    apply_draft(&mut w, &page, &app, 3, "Notes", false).unwrap();
    delete_table(&mut w, &tasks);
    let restore = Mutation::RestoreAppVersion {
        page: page.clone(),
        block: app.clone(),
        action: Some(v2.action),
        number: 2,
        confirm: false,
    };
    apply(&mut w, restore).unwrap();
    assert_eq!(query_value(&mut w, &page, &app, "names"), json!([]));
}

#[test]
fn restoring_a_version_that_binds_nothing_disconnects_the_app() {
    let (mut w, _, page) = app_workspace();
    let (app, _) = create_app(&mut w, &page, HABITS);
    let tasks = table(&mut w, &page, "Tasks").0;
    draft_file(&mut w, &page, &app, "notes.ts", "one");
    apply_draft(&mut w, &page, &app, 2, "Adds notes", false).unwrap();
    bind_tasks(&mut w, &page, &app, Some(&tasks));
    let restore = Mutation::RestoreAppVersion {
        page: page.clone(),
        block: app.clone(),
        action: Some(
            w.app_summary(&page, &app)
                .unwrap()
                .versions
                .remove(0)
                .action,
        ),
        number: 1,
        confirm: false,
    };
    apply(&mut w, restore).unwrap();
    assert!(w.app(&page, &app).unwrap().connections.is_empty());
}

const LOSING: &str = r#"import { app, action, table, text, number, select, link } from "liquid:app";
const gone = table("Gone", {name:text()});
const people = table("People", {name:text()});
const teams = table("Teams", {name:text()});
const items = table("Items", {name:text(),note:text(),phone:text(),kind:select(["Old","New"]),labels:select(["A","B"],{several:true}),boss:link(people)});
export default app({tables:{gone,people,teams,items}, actions:{
 add:action({description:"Add"},db=>{
   db.table(gone).insert({name:"g"});
   const boss=[db.table(people).insert({name:"Mara"})];
   db.table(items).insert({name:"x",note:"n",phone:"0660",kind:"Old",labels:["A","B"],boss});
 }),
 rename:action({description:"Rename"},db=>{
   for(const row of db.table(items).list())db.table(items).update(row.id,{name:"y"});
 })}});"#;

#[test]
fn a_yes_to_lost_app_data_counts_only_for_what_was_shown() {
    for (from, to) in [
        ("{gone,", "{"),
        ("note:text(),", ""),
        ("phone:text()", "phone:number()"),
        (r#"["Old","New"]"#, r#"["New"]"#),
        (",{several:true}", ""),
        ("link(people)", "link(teams)"),
    ] {
        let (mut w, _, page) = app_workspace();
        let (app, _) = create_app(&mut w, &page, LOSING);
        let run = |w: &mut Workspace, action| {
            w.run_action(&page, &app, &owner_call(), action, json!({}))
                .unwrap();
        };
        run(&mut w, "add");
        draft_file(&mut w, &page, &app, "app.ts", &LOSING.replacen(from, to, 1));
        check_draft(&mut w, &page, &app);
        let shown = w.app_drops(&page, &app, None).unwrap();
        assert_eq!(shown.lost.len(), 1, "{from}");
        run(&mut w, "rename");
        assert_eq!(w.app_drops(&page, &app, None).unwrap(), shown, "{from}");
        run(&mut w, "add");
        let more = w.app_drops(&page, &app, None).unwrap();
        let settled = Mutation::ApplyAppDraft {
            page: page.clone(),
            block: app.clone(),
            draft: draft_of(&mut w, &page, &app).content,
            number: 2,
            confirm: true,
        };
        let mut agree = |mark| {
            let request = request_by(&owner(), Origin::Ui, settled.clone());
            w.apply_named(request, &[mark]).map(drop)
        };
        assert_eq!(agree(shown.mark), Err(Error::NoChange), "{from}");
        assert_eq!(agree(more.mark), Ok(()), "{from}");
    }
}

#[test]
fn restore_takes_the_version_shown_after_another_device_added_one() {
    let (mut w, _, page) = app_workspace();
    let (app, _) = create_app(&mut w, &page, HABITS);
    let device = |store, texts: &[&str]| {
        let mut w = Workspace::open(store).unwrap();
        run_apps(&mut w);
        for (number, text) in (2..).zip(texts) {
            draft_file(&mut w, &page, &app, "notes.ts", text);
            apply_draft(&mut w, &page, &app, number, text, false).unwrap();
        }
        w
    };
    let start = w.into_store();
    let mut there = device(start.clone(), &["there"]);
    let added = there.history(None, 1).unwrap().remove(0);
    std::thread::sleep(std::time::Duration::from_millis(2));
    let mut here = device(start, &["here", "later"]);
    let shown = here.app_summary(&page, &app).unwrap().versions.remove(1);
    let document = Document::App(app.clone());
    let chunk = there.into_store().chunks(&document).unwrap().concat();
    let mut store = here.into_store();
    let arrives = liquid_core::Commit {
        action: &added,
        writes: vec![liquid_core::Write::Append { document, chunk }],
        index: Vec::new(),
        redact: Vec::new(),
    };
    store.commit(&arrives).unwrap();
    let mut w = device(store, &[]);
    assert_eq!(versions_of(&mut w, &page, &app)[1].1, "there");
    let restore = Mutation::RestoreAppVersion {
        page: page.clone(),
        block: app.clone(),
        action: Some(shown.action),
        number: shown.number,
        confirm: false,
    };
    apply(&mut w, restore).unwrap();
    assert_eq!(w.app(&page, &app).unwrap().files.texts["notes.ts"], "here");
}

#[test]
fn an_apps_tables_follow_its_page_and_never_move_or_leave_alone() {
    use liquid_core::{LibraryItem, Place};
    let (mut w, area, home) = app_workspace();
    let (app, view) = create_app(&mut w, &home, HABITS);
    let id = table_id(&mut w, "Habits");
    let other = page(&mut w, &area, "Other");
    let under = |w: &mut Workspace| {
        w.library(&area)
            .unwrap()
            .into_iter()
            .find(|(item, _)| *item == LibraryItem::Table(id.clone()))
            .unwrap()
            .1
    };
    let opened = |w: &mut Workspace| w.table_view(&Permission::Owner, &id).unwrap().1.tabs;
    apply(
        &mut w,
        Mutation::AddTab {
            target: liquid_core::TabTarget::Table { block: id.clone() },
            after: None,
            setup: Box::new(liquid_core::TabSetup::of(liquid_core::Layout::Board)),
        },
    )
    .unwrap();
    let tabs = opened(&mut w);
    assert_eq!(tabs[0].setup.layout, liquid_core::Layout::Board);
    assert_eq!(under(&mut w), Some(home.clone()));
    for change in [
        Mutation::MoveTable {
            block: id.clone(),
            parent: None,
            place: Place::First,
        },
        Mutation::DeleteTable { block: id.clone() },
    ] {
        assert_eq!(apply(&mut w, change).unwrap_err(), Error::NotAllowed);
    }
    apply(
        &mut w,
        Mutation::AddAppView {
            page: other.clone(),
            after: None,
            app,
            title: String::new(),
        },
    )
    .unwrap();
    apply(&mut w, Mutation::RemoveView { page: home, view }).unwrap();
    assert_eq!(under(&mut w), Some(other));
    assert_eq!(opened(&mut w), tabs);
}

#[test]
fn an_apps_last_view_checks_and_names_tables_on_its_rows() {
    use liquid_core::{Origin, Request};
    let (mut w, area, page) = app_workspace();
    let (app, view) = create_app(&mut w, &page, HABITS);
    let habits = table_id(&mut w, "Habits");
    let r = row(&mut w, &habits);
    let day = w.row_page(&habits, &r).unwrap();
    let (inner, _) = table(&mut w, &day, "Salaries");
    let actor = scribe(&mut w, Template::CanEdit);
    let remove = |mutation| Request {
        actor: actor.clone(),
        origin: Origin::Cli,
        mutation,
    };
    let one = Mutation::RemoveView {
        page: page.clone(),
        view: view.clone(),
    };
    let several = Mutation::RemoveViews {
        page: page.clone(),
        first: view.clone(),
        last: view,
    };
    apply(
        &mut w,
        Mutation::ProtectTable {
            table: inner.clone(),
            roles: vec![],
        },
    )
    .unwrap();
    for change in [one.clone(), several] {
        assert!(matches!(w.apply(remove(change)), Err(Error::Denied { .. })));
    }
    assert!(w.database(&inner).unwrap().is_some());
    let [mut w, mut direct] = devices(w);
    apply(&mut direct, Mutation::UnprotectTable { table: inner }).unwrap();
    direct.apply(remove(one)).unwrap();
    assert!(told_in_proposals(&mut direct, &actor).contains("Salaries"));
    let last = crate::common::page(&mut w, &area, "Other");
    apply(
        &mut w,
        Mutation::AddAppView {
            page: last.clone(),
            after: None,
            app: app.clone(),
            title: String::new(),
        },
    )
    .unwrap();
    let [mut w, mut other] = devices(w);
    apply(&mut other, Mutation::DeletePage { page }).unwrap();
    for doc in [Document::Area(area.clone()), Document::App(app)] {
        receive(&mut w, &mut other, &doc);
    }
    assert!(
        w.library(&area)
            .unwrap()
            .contains(&(liquid_core::LibraryItem::Table(habits), Some(last.clone())))
    );
    let gone = Mutation::DeletePage { page: last };
    assert!(matches!(w.apply(remove(gone)), Err(Error::Denied { .. })));
}

#[test]
fn when_two_devices_delete_both_app_pages_the_table_stays_in_the_area() {
    let (mut w, area, first) = app_workspace();
    let (app, _) = create_app(&mut w, &first, HABITS);
    let id = table_id(&mut w, "Habits");
    let last = page(&mut w, &area, "Other");
    apply(
        &mut w,
        Mutation::AddAppView {
            page: last.clone(),
            after: None,
            app: app.clone(),
            title: String::new(),
        },
    )
    .unwrap();
    let [mut a, mut b] = devices(w);
    apply(
        &mut a,
        Mutation::DeletePage {
            page: first.clone(),
        },
    )
    .unwrap();
    apply(&mut b, Mutation::DeletePage { page: last.clone() }).unwrap();
    exchange(
        &mut a,
        &mut b,
        [
            Document::Workspace,
            Document::Area(area.clone()),
            Document::Page(first),
            Document::Page(last),
            Document::Table(id.clone()),
            Document::App(app),
        ],
    );
    for w in [&mut a, &mut b] {
        assert_eq!(
            w.library(&area).unwrap(),
            [(liquid_core::LibraryItem::Table(id.clone()), None)]
        );
        move_to_area(w, &id);
        apply(w, Mutation::DeleteTable { block: id.clone() }).unwrap();
    }
}

#[test]
fn deleting_the_rows_that_hold_every_view_of_an_app_names_its_tables() {
    let (mut w, _, home) = app_workspace();
    let (trips, _) = table(&mut w, &home, "Trips");
    let rows = [row(&mut w, &trips), row(&mut w, &trips)];
    let pages = rows.each_ref().map(|row| w.row_page(&trips, row).unwrap());
    let (app, _) = create_app(&mut w, &pages[0], HABITS);
    let habits = table_id(&mut w, "Habits");
    apply(
        &mut w,
        Mutation::AddAppView {
            page: pages[1].clone(),
            after: None,
            app,
            title: String::new(),
        },
    )
    .unwrap();
    let both = liquid_core::CellRange {
        tables: vec![liquid_core::RangeTable {
            table: trips.clone(),
            fields: Vec::new(),
        }],
        rows: rows
            .iter()
            .map(|row| liquid_core::RangeRow {
                table: 0,
                row: row.clone(),
            })
            .collect(),
    };
    let named = w.rows_dependents(&both).unwrap();
    let remove = Mutation::RemoveRows {
        block: trips,
        rows: rows.to_vec(),
    };
    let taken = w.tables_taken(&remove).unwrap();
    assert!(taken.len() == 1 && taken.contains(&habits));
    apply(&mut w, remove).unwrap();
    assert!(w.database(&habits).unwrap().is_none());
    assert_eq!(
        named,
        [liquid_core::Dependent::Table(habits, "Habits".into())]
    );
}

#[test]
fn trash_rehomes_an_app_only_after_its_page_is_gone_for_good() {
    let (mut w, area, home) = app_workspace();
    let (app, view) = create_app(&mut w, &home, HABITS);
    let name = "Fitness";
    apply(
        &mut w,
        Mutation::RenameView {
            page: home.clone(),
            view: view.clone(),
            title: name.into(),
        },
    )
    .unwrap();
    let table = table_id(&mut w, "Habits");
    let r = row(&mut w, &table);
    let p = w.row_page(&table, &r).unwrap();
    let (nested, _) = common::table(&mut w, &p, "Details");
    let other = page(&mut w, &area, "Other");
    block(&mut w, show_table(&other, &table));
    automate(
        &mut w,
        rule(
            "On add",
            liquid_core::Trigger::RowAdded(table.clone()),
            vec![notify("hi")],
        ),
    );
    let removed = apply(
        &mut w,
        Mutation::RemoveView {
            page: home.clone(),
            view,
        },
    )
    .unwrap()
    .action;
    let deleted = delete_page(&mut w, &home);
    assert!(w.restore_trash(&owner(), &removed).is_err());
    w.purge_trash(&owner(), &deleted).unwrap();
    let restore = w.restore_trash(&owner(), &removed).unwrap();
    let first = &w.pages(&area).unwrap()[0];
    assert_eq!(first.title, name);
    assert_ne!(first.id, home);
    w.check_app_read(&owner_call(), &first.id, &app).unwrap();
    assert_eq!(w.apps().unwrap()[0].page, first.id);
    assert!(w.database(&table).unwrap().is_some());
    assert!(w.database(&nested).unwrap().is_some());
    assert_eq!(w.views(&other, 0, 10).unwrap().len(), 1);
    assert_eq!(w.automations().unwrap().len(), 1);
    w.revert(&owner(), &[restore.action]).unwrap();
    assert!(w.automations().unwrap().is_empty());
    assert_eq!(w.pages(&area).unwrap().len(), 1);
    assert!(w.apps().unwrap().is_empty());
    assert!(w.database(&table).unwrap().is_none());
    assert!(w.database(&nested).unwrap().is_none());
    let trash = w.trash().unwrap();
    assert_eq!(trash.len(), 1);
    assert_eq!(trash[0].item.target, Purge::App(app));
    w.restore_trash(&owner(), &trash[0].action).unwrap();
    assert_eq!(w.pages(&area).unwrap().len(), 2);
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(w.pages(&area).unwrap().len(), 1);
    assert!(w.apps().unwrap().is_empty());
}

#[test]
fn trash_rehomes_all_apps_removed_together() {
    let (mut w, _, home) = app_workspace();
    create_app(&mut w, &home, NO_TABLES);
    create_app(&mut w, &home, NO_TABLES);
    let views = w.views(&home, 0, 2).unwrap();
    let removed = apply(
        &mut w,
        Mutation::RemoveViews {
            page: home.clone(),
            first: views[0].id.clone(),
            last: views[1].id.clone(),
        },
    )
    .unwrap()
    .action;
    let deleted = delete_page(&mut w, &home);
    w.purge_trash(&owner(), &deleted).unwrap();
    w.restore_trash(&owner(), &removed).unwrap();
    assert_eq!(w.apps().unwrap().len(), 2);
    assert!(w.trash().unwrap().is_empty());
    w.undo(&owner()).unwrap().unwrap();
    assert!(w.apps().unwrap().is_empty());
    assert_eq!(w.trash().unwrap()[0].below.len(), 1);
}

#[test]
fn trash_returns_views_to_a_live_row_page_and_isolates_a_damaged_app() {
    let (mut w, area, home) = app_workspace();
    let (t, _) = titled_table(&mut w, &area, "Trips");
    let r = row(&mut w, &t);
    let rp = w.row_page(&t, &r).unwrap();
    let (nested, _) = table(&mut w, &rp, "Costs");
    let (app, view) = create_app(&mut w, &rp, NO_TABLES);
    let removed = apply(&mut w, remove_view(&rp, &view)).unwrap().action;
    let deleted = delete_table(&mut w, &nested);
    let [mut w, broken] = devices(w);
    assert!(
        w.trash()
            .unwrap()
            .iter()
            .all(|e| !e.fallback && e.item.parent.as_ref() == Some(&rp))
    );
    w.restore_trash(&owner(), &deleted).unwrap();
    w.restore_trash(&owner(), &removed).unwrap();
    assert_eq!(w.views(&rp, 0, 10).unwrap().len(), 2);
    let (mut w, _) = unread_document(broken, &Document::App(app));
    assert_eq!(w.trash().unwrap().len(), 2);
    w.restore_trash(&owner(), &deleted).unwrap();
    w.purge_trash(&owner(), &removed).unwrap();
    assert!(w.trash().unwrap().is_empty());
    assert!(w.pages(&area).unwrap().iter().any(|page| page.id == home));
}

#[test]
fn trash_returns_an_app_after_its_living_page_lost_earlier_versions() {
    let (mut w, area, home) = app_workspace();
    let (app, view) = create_app(&mut w, &home, NO_TABLES);
    let deleted = apply(&mut w, remove_view(&home, &view)).unwrap().action;
    w.purge(&owner(), &Purge::Page(home.clone())).unwrap();
    w.restore_trash(&owner(), &deleted).unwrap();
    w.check_app_read(&owner_call(), &home, &app).unwrap();
    assert_eq!(w.views(&home, 0, 10).unwrap().len(), 1);
    assert_eq!(w.pages(&area).unwrap().len(), 1);
}

#[test]
fn trash_restores_an_app_after_its_row_page_is_purged() {
    let (mut w, area, _) = app_workspace();
    let (t, _) = titled_table(&mut w, &area, "Trips");
    let r = row(&mut w, &t);
    let p = w.row_page(&t, &r).unwrap();
    let (app, view) = create_app(&mut w, &p, HABITS);
    let removed = apply(&mut w, remove_view(&p, &view)).unwrap().action;
    remove_row(&mut w, &t, &r);
    w.purge(&owner(), &Purge::Table(t)).unwrap();
    let entry = w.trash().unwrap().remove(0);
    assert!(entry.fallback && entry.item.parent.is_none());
    w.restore_trash(&owner(), &removed).unwrap();
    let new = &w.pages(&area).unwrap()[0];
    assert_eq!(new.title, entry.item.name);
    w.check_app_read(&owner_call(), &new.id, &app).unwrap();
}

#[test]
fn earlier_versions_of_an_app_table_take_what_lies_under_removed_rows() {
    use liquid_core::Store;
    for damaged in [false, true] {
        let (mut w, _, home) = app_workspace();
        create_app(&mut w, &home, HABITS);
        let habits = table_id(&mut w, "Habits");
        let r = row(&mut w, &habits);
        let p = w.row_page(&habits, &r).unwrap();
        let (costs, _) = table(&mut w, &p, "Costs");
        remove_row(&mut w, &habits, &r);
        let other = area(&mut w, "Other");
        if damaged {
            w = unread(w, &other).0;
        }
        w.purge(&owner(), &Purge::Table(habits)).unwrap();
        let mut store = w.into_store();
        for doc in [Document::Page(p), Document::Table(costs)] {
            assert!(store.chunks(&doc).unwrap().is_empty(), "{doc:?}");
        }
    }
}

#[test]
fn a_version_from_before_an_app_sends_the_app_to_trash() {
    let (mut w, _, home) = app_workspace();
    let before = apply(&mut w, new_section(&home, "Plan")).unwrap().action;
    let (app, _) = create_app(&mut w, &home, HABITS);
    let habits = table_id(&mut w, "Habits");
    let restored = w.restore(&owner(), &home, &before).unwrap().action;
    assert_eq!((w.apps().unwrap(), w.tables().unwrap()), (vec![], vec![]));
    assert!(w.search("Habits", Found::Table, 5).unwrap().is_empty());
    let entry = w.trash().unwrap().remove(0);
    assert_eq!(entry.original, restored);
    assert_eq!(entry.item.target, Purge::App(app.clone()));
    w.restore_trash(&owner(), &entry.action).unwrap();
    w.check_app_read(&owner_call(), &home, &app).unwrap();
    assert_eq!(w.tables().unwrap()[0].id, habits);
    w.undo(&owner()).unwrap().unwrap();
    let entry = w.trash().unwrap().remove(0);
    w.purge_trash(&owner(), &entry.action).unwrap();
    assert!(w.trash().unwrap().is_empty());
    assert_eq!(w.views(&home, 0, 9).unwrap().len(), 1);
}

#[test]
fn an_app_a_version_brought_back_returns_to_trash_on_undo() {
    let (mut w, _, home) = app_workspace();
    let (app, view) = create_app(&mut w, &home, HABITS);
    let made = w.history(None, 1).unwrap()[0].id.clone();
    let deleted = apply(&mut w, remove_view(&home, &view)).unwrap().action;
    w.restore(&owner(), &home, &made).unwrap();
    assert!(w.trash().unwrap().is_empty());
    w.undo(&owner()).unwrap().unwrap();
    let entry = w.trash().unwrap().remove(0);
    assert_eq!(entry.original, deleted);
    w.restore_trash(&owner(), &entry.action).unwrap();
    w.check_app_read(&owner_call(), &home, &app).unwrap();
}

#[test]
fn an_app_reverted_from_trash_is_shown_after_its_page_lost_earlier_versions() {
    let (mut w, _, home) = app_workspace();
    let (app, view) = create_app(&mut w, &home, NO_TABLES);
    let deleted = apply(&mut w, remove_view(&home, &view)).unwrap().action;
    w.purge(&owner(), &Purge::Page(home.clone())).unwrap();
    let back = w.revert(&owner(), &[deleted]).unwrap().action;
    w.check_app_read(&owner_call(), &home, &app).unwrap();
    w.revert(&owner(), &[back]).unwrap();
    assert!(w.views(&home, 0, 9).unwrap().is_empty());
    assert_eq!(w.trash().unwrap().len(), 1);
    w.undo(&owner()).unwrap().unwrap();
    w.check_app_read(&owner_call(), &home, &app).unwrap();
}

#[test]
fn trash_refuses_to_guess_whether_an_unreadable_app_uses_a_file() {
    let (mut w, area, home) = app_workspace();
    let (app, view) = create_app(&mut w, &home, NO_TABLES);
    apply(
        &mut w,
        Mutation::RenameView {
            page: home,
            view,
            title: "Fitness".into(),
        },
    )
    .unwrap();
    let p = page(&mut w, &area, "Trip");
    let media = file(&mut w, "notes.txt");
    block(
        &mut w,
        Mutation::AddMediaBlock {
            id: None,
            page: p.clone(),
            after: None,
            name: media.name,
            media_type: media.media_type,
            attachment: media.attachment.clone(),
        },
    );
    let deleted = delete_page(&mut w, &p);
    let (mut w, _) = unread_document(w, &Document::App(app));
    assert!(matches!(
        w.forget_unused(vec![media.attachment]),
        Err(Error::Refused(text)) if !text.contains("Fitness")
    ));
    let error = w.purge_trash(&owner(), &deleted).unwrap_err();
    assert!(
        matches!(&error, Error::Refused(text) if text.contains("App") && text.contains("Fitness")),
        "{error:?}"
    );
    w.restore_trash(&owner(), &deleted).unwrap();
}

#[test]
fn an_app_deleted_with_its_page_stays_in_trash_after_a_version_that_showed_it_is_undone() {
    for purge_first in [false, true] {
        let (mut w, area, home) = app_workspace();
        let (app, _) = create_app(&mut w, &home, HABITS);
        let other = page(&mut w, &area, "Also here");
        let shown = apply(
            &mut w,
            Mutation::AddAppView {
                page: other.clone(),
                after: None,
                app: app.clone(),
                title: "Daily".into(),
            },
        )
        .unwrap();
        let Some(Created::Block { view, .. }) = &shown.created else {
            panic!("a View")
        };
        apply(&mut w, remove_view(&other, view)).unwrap();
        let deleted = delete_page(&mut w, &home);
        assert_eq!(
            w.trash().unwrap()[0].below[0].target,
            Purge::App(app.clone())
        );
        w.restore(&owner(), &other, &shown.action).unwrap();
        if purge_first {
            w.purge_trash(&owner(), &deleted).unwrap();
        }
        w.undo(&owner()).unwrap().unwrap();
        assert!(w.apps().unwrap().is_empty());
        let trash = w.trash().unwrap();
        let entry = trash.iter().find(|entry| {
            std::iter::once(&entry.item)
                .chain(&entry.below)
                .any(|item| item.target == Purge::App(app.clone()))
        });
        let entry = entry.unwrap_or_else(|| panic!("in Trash, Page purged {purge_first}"));
        let action = entry.action.clone();
        let [mut back, mut gone] = devices(w);
        back.restore_trash(&owner(), &action).unwrap();
        assert_eq!(back.apps().unwrap().len(), 1);
        gone.purge_trash(&owner(), &action).unwrap();
        let mut store = gone.into_store();
        assert!(store.chunks(&Document::App(app)).unwrap().is_empty());
    }
}

fn app_sent_to_trash_by_a_version() -> (Workspace, PageId, BlockId, [ActionId; 2]) {
    let (mut w, _, home) = app_workspace();
    let (plan, above) = block(&mut w, new_section(&home, "Plan"));
    let then = latest(&mut w);
    let (app, view) = create_app(&mut w, &home, HABITS);
    let down = Mutation::MoveViews {
        page: home.clone(),
        first: view.clone(),
        last: view.clone(),
        after: Some(above),
    };
    apply(&mut w, down).unwrap();
    let rename = Mutation::RenameView {
        page: home.clone(),
        view,
        title: "Fitness".into(),
    };
    apply(&mut w, rename).unwrap();
    let habits = table_id(&mut w, "Habits");
    row(&mut w, &habits);
    apply(&mut w, splice(&home, &plan, 5, 0, " B")).unwrap();
    let restored = w.restore(&owner(), &home, &then).unwrap().action;
    apply(&mut w, splice(&home, &plan, 5, 0, " C")).unwrap();
    let deleted = w.trash().unwrap().remove(0).action;
    (w, home, app, [restored, deleted])
}

#[test]
fn trash_restores_only_the_app_a_version_sent_there() {
    let (mut w, home, app, [restored, deleted]) = app_sent_to_trash_by_a_version();
    let shown = |w: &mut Workspace| {
        let titles = w
            .views(&home, 0, 9)
            .unwrap()
            .into_iter()
            .map(|view| view.title);
        (
            texts(w, &home).concat(),
            titles.collect::<Vec<_>>(),
            w.apps().unwrap().len(),
        )
    };
    let with_app = |text: &str| {
        let titles = vec![String::new(), "Fitness".into()];
        (vec![text.to_owned(), "App".into()], titles, 1)
    };
    let without = |text: &str| (vec![text.to_owned()], vec![String::new()], 0);
    let is_in_trash = |w: &mut Workspace| {
        let trash = w.trash().unwrap();
        assert_eq!(trash.len(), 1);
        assert!(!trash[0].fallback);
        assert_eq!(trash[0].original, restored);
        assert_eq!(trash[0].item.target, Purge::App(app.clone()));
        trash[0].action.clone()
    };
    assert_eq!(shown(&mut w), without("Plan C"));
    assert_eq!(is_in_trash(&mut w), deleted);
    let done = w.restore_trash(&owner(), &deleted).unwrap();
    assert_eq!((done.left, done.went), (Default::default(), Vec::new()));
    assert_eq!(shown(&mut w), with_app("Plan C"));
    w.check_app_read(&owner_call(), &home, &app).unwrap();
    let habits = table_id(&mut w, "Habits");
    assert_eq!(w.rows(&habits, &all()).unwrap().rows.len(), 1);
    assert!(w.trash().unwrap().is_empty());

    let [mut w, mut whole] = devices(w);
    whole.revert(&owner(), from_ref(&restored)).unwrap();
    let both = shown(&mut whole);
    assert!(both.0[0].contains(" B") && both.0[0].contains(" C"));
    assert_eq!((both.1, both.2), (with_app("").1, 1));
    whole.undo(&owner()).unwrap().unwrap();
    assert_eq!(shown(&mut whole), with_app("Plan C"));
    whole.undo(&owner()).unwrap().unwrap();
    is_in_trash(&mut whole);

    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(shown(&mut w), without("Plan C"));
    let again = is_in_trash(&mut w);
    let [w, whole] = devices(w);
    let [mut w, mut purged] = devices(w);
    let [mut whole, mut once_more] = devices(whole);
    whole.revert(&owner(), from_ref(&restored)).unwrap();
    assert_eq!(
        (shown(&mut whole).1, shown(&mut whole).2),
        (with_app("").1, 1)
    );
    assert!(whole.trash().unwrap().is_empty());
    once_more.redo(&owner()).unwrap().unwrap();
    assert_eq!(shown(&mut once_more), with_app("Plan C"));
    w.restore_trash(&owner(), &again).unwrap();
    assert_eq!(shown(&mut w), with_app("Plan C"));
    purged.purge_trash(&owner(), &again).unwrap();
    purged.revert(&owner(), from_ref(&restored)).unwrap();
    assert_eq!(
        (shown(&mut purged).1, shown(&mut purged).2),
        (without("").1, 0)
    );
    assert!(purged.trash().unwrap().is_empty());
}

#[test]
fn an_app_a_version_sent_to_trash_gets_a_new_page_once_its_place_is_gone() {
    for page_too in [false, true] {
        let (mut w, home, app, [_, deleted]) = app_sent_to_trash_by_a_version();
        let area = w.areas().unwrap()[0].id.clone();
        if page_too {
            let page = delete_page(&mut w, &home);
            assert!(matches!(
                w.restore_trash(&owner(), &deleted),
                Err(Error::Refused(_))
            ));
            w.purge_trash(&owner(), &page).unwrap();
        } else {
            w.purge(&owner(), &Purge::Page(home.clone())).unwrap();
        }
        let before = w.pages(&area).unwrap();
        let entry = w.trash().unwrap().remove(0);
        assert!(entry.fallback && entry.item.parent.is_none());
        w.restore_trash(&owner(), &entry.action).unwrap();
        let pages = w.pages(&area).unwrap();
        assert_eq!(
            (pages.len(), &pages[0].title[..]),
            (before.len() + 1, "Fitness")
        );
        w.check_app_read(&owner_call(), &pages[0].id, &app).unwrap();
        w.undo(&owner()).unwrap().unwrap();
        assert_eq!(w.pages(&area).unwrap(), before);
        let entry = w.trash().unwrap().remove(0);
        assert_eq!(entry.item.target, Purge::App(app.clone()));
        w.purge_trash(&owner(), &entry.action).unwrap();
        assert!(w.trash().unwrap().is_empty());
    }
}

#[test]
fn a_search_loses_and_finds_a_linked_row_with_the_page_table_or_app_that_holds_it() {
    let (mut w, area, _) = app_workspace();
    let orders = table_in_area(&mut w, &area, "Orders");
    for goes in ["page", "table", "app", "page of an app"] {
        let trip = page(&mut w, &area, "Trip");
        let mut made = latest(&mut w);
        let (goals, leaves) = if goes.ends_with("app") {
            let (_, view) = create_app(&mut w, &trip, HABITS);
            let leaves = match goes {
                "app" => remove_view(&trip, &view),
                _ => Mutation::DeletePage { page: trip.clone() },
            };
            (table_id(&mut w, "Habits"), leaves)
        } else {
            let goals = table(&mut w, &trip, "Goals").0;
            let leaves = match goes {
                "table" => table_deletion(&goals),
                _ => Mutation::DeletePage { page: trip.clone() },
            };
            (goals, leaves)
        };
        if matches!(goes, "table" | "app") {
            made = latest(&mut w);
        }
        let goal = titled(&mut w, &goals, "Fjord");
        let link = field(&mut w, &orders, goes, FieldKind::Link);
        set_field_link(&mut w, &orders, &link, &goals);
        let order = row(&mut w, &orders);
        set_cell(&mut w, &orders, &order, &link, Cell::Links(vec![goal]));
        let finds = |w: &mut Workspace| w.search("Fjord", Found::Row, 9).unwrap().len();
        assert_eq!(finds(&mut w), 2, "{goes}");
        let left = apply(&mut w, leaves).unwrap().action;
        assert_eq!(finds(&mut w), 0, "{goes} deleted");
        w.undo(&owner()).unwrap().unwrap();
        assert_eq!(finds(&mut w), 2, "{goes} undone");
        w.redo(&owner()).unwrap().unwrap();
        assert_eq!(finds(&mut w), 0, "{goes} redone");
        let entry = w.trash().unwrap().remove(0);
        assert_eq!(entry.original, left);
        w.restore_trash(&owner(), &entry.action).unwrap();
        assert_eq!(finds(&mut w), 2, "{goes} restored");
        w.revert(&owner(), &[made]).unwrap();
        assert_eq!(finds(&mut w), 0, "{goes} never made");
        w.undo(&owner()).unwrap().unwrap();
        assert_eq!(finds(&mut w), 2, "{goes} made again");
        apply(&mut w, Mutation::DeletePage { page: trip.clone() }).unwrap();
        let entry = w.trash().unwrap().remove(0);
        w.purge_trash(&owner(), &entry.action).unwrap();
        assert_eq!(finds(&mut w), 0, "{goes} deleted for good");
    }
}

#[test]
fn trash_accepts_a_page_after_undo_restores_a_join_to_a_purged_app_table() {
    let (mut w, area, home) = app_workspace();
    let (_, view) = create_app(&mut w, &home, HABITS);
    let habits = table_id(&mut w, "Habits");
    let other = page(&mut w, &area, "Other");
    let (t, v) = table(&mut w, &other, "A");
    apply(&mut w, view_tables(&other, &v, vec![t, habits])).unwrap();
    let deleted = apply(&mut w, remove_view(&home, &view)).unwrap().action;
    w.purge_trash(&owner(), &deleted).unwrap();
    w.undo(&owner()).unwrap().unwrap();
    let deleted = delete_page(&mut w, &other);
    w.purge_trash(&owner(), &deleted).unwrap();
}

#[test]
fn trash_keeps_the_last_app_with_its_damaged_page() {
    let (mut w, _, home) = app_workspace();
    create_app(&mut w, &home, HABITS);
    let (mut w, _) = unread_document(w, &Document::Page(home.clone()));
    let deleted = delete_page(&mut w, &home);
    assert!(w.apps().unwrap().is_empty() && w.tables().unwrap().is_empty());
    w.purge_trash(&owner(), &deleted).unwrap();
    assert!(w.trash().unwrap().is_empty());
}

#[test]
fn trash_keeps_an_app_shown_elsewhere_even_without_its_reverse_view() {
    let (mut w, area, home) = app_workspace();
    let (app, _) = create_app(&mut w, &home, HABITS);
    let habits = table_id(&mut w, "Habits");
    let r = row(&mut w, &habits);
    let note = w.row_page(&habits, &r).unwrap();
    section(&mut w, &note, None, "important");
    let other = page(&mut w, &area, "Other");
    let [mut w, mut peer] = devices(w);
    apply(
        &mut peer,
        Mutation::AddAppView {
            page: other.clone(),
            after: None,
            app: app.clone(),
            title: "Daily".into(),
        },
    )
    .unwrap();
    receive(&mut w, &mut peer, &Document::Page(other.clone()));
    let (mut w, _) = unread_document(w, &Document::Page(home.clone()));
    let deleted = delete_page(&mut w, &home);
    w.purge_trash(&owner(), &deleted).unwrap();
    let mut w = Workspace::open(w.into_store()).unwrap();
    assert!(w.app(&other, &app).is_ok());
    assert_eq!(texts(&mut w, &note), [["important"]]);
}

#[test]
fn trash_keeps_a_file_on_a_row_received_before_its_table() {
    let (mut w, area, home) = private_page("Home");
    let media = file(&mut w, "important.txt");
    let add = |page| Mutation::AddMediaBlock {
        id: None,
        page,
        after: None,
        name: media.name.clone(),
        media_type: media.media_type.clone(),
        attachment: media.attachment.clone(),
    };
    block(&mut w, add(home.clone()));
    let t = table_in_area(&mut w, &area, "Other");
    let r = row(&mut w, &t);
    let other = w.row_page(&t, &r).unwrap();
    let [mut w, mut peer] = devices(w);
    let (id, _) = block(&mut peer, add(other.clone()));
    receive(&mut w, &mut peer, &Document::Page(other.clone()));
    let del = delete_page(&mut w, &home);
    w.purge_trash(&owner(), &del).unwrap();
    let mut w = Workspace::open(w.into_store()).unwrap();
    assert_eq!(w.row_page(&t, &r).unwrap(), other);
    assert!(w.media(&other, &id).unwrap().is_some());
    assert!(w.attachment_part(&media.attachment, 0).unwrap().is_some());
}

#[test]
fn deleting_a_table_after_warning_about_an_unreadable_view() {
    let (mut w, area, home) = private_page("Home");
    let t = table_in_area(&mut w, &area, "Other");
    block(&mut w, show_table(&home, &t));
    let (mut w, _) = unread_document(w, &Document::Page(home));
    w.deletion(&table_deletion(&t)).unwrap();
    delete_table(&mut w, &t);
}

#[test]
fn one_app_action_triggers_each_rule_once_on_the_final_value() {
    let (mut w, _, page) = app_workspace();
    let source = LIST.replace(
        "db.table(items).insert({ name: args.name }); return",
        "const id = db.table(items).insert({ name: 'Pending' }); db.table(items).update(id, {name: args.name}); return",
    );
    let (app, _) = create_app(&mut w, &page, &source);
    let table = table_id(&mut w, "Items");
    let field = first_field(&mut w, &table);
    let added = Trigger::RowAdded(table.clone());
    automate(&mut w, rule("Added", added, vec![notify("New")]));
    let trigger = Trigger::FieldChanged(table, field.clone());
    let mut setup = rule("Order", trigger, vec![notify("Cup")]);
    setup.conditions.push(filter(
        &field,
        liquid_core::Match::Is(Cell::Text("Cup".into())),
    ));
    automate(&mut w, setup);
    for (name, runs) in [("Cup", 2), ("Mug", 1)] {
        let run = w
            .run_action(&page, &app, &owner_call(), "add", json!({"name":name}))
            .unwrap();
        assert_eq!(run.applied.unwrap().ran.len(), runs);
    }
}

#[cfg(feature = "test-clock")]
#[test]
fn only_a_persons_press_in_an_app_schedules_a_date() {
    let (mut w, _, page) = app_workspace();
    let later = jiff::Timestamp::now() + jiff::SignedDuration::from_hours(48);
    let date = jiff::tz::TimeZone::UTC.to_datetime(later).date();
    let source = LABELLED.replace("name:\"x\"", &format!("name:\"x\",due:\"{date}\""));
    let (app, _) = create_app(&mut w, &page, &source);
    let table = table_id(&mut w, "Tickets");
    let fields = w.database(&table).unwrap().unwrap().fields;
    let due = fields.into_iter().find(|f| f.name == "due").unwrap().id;
    let trigger = Trigger::DateComes(table.clone(), due, 540);
    let id = automate(&mut w, rule("Remind", trigger, vec![notify("Due")]));
    apply(&mut w, switch_on(&id)).unwrap();
    let args = json!({"labels":[]});
    let mut lease = w
        .lease_action(&page, &app, &owner_call(), "add", args.clone(), None)
        .unwrap();
    let worker = lease.prepare().unwrap();
    let insert = json!({"op":"insert","table":"Tickets","values":{"due":date.to_string()}});
    let result = w.answer_app(&mut lease, &insert);
    w.finish_action(lease, Some(worker), result, false).unwrap();
    let agent = agent_call(&mut w, Vec::new(), &app);
    for call in [agent, owner_call()] {
        w.run_action(&page, &app, &call, "add", args.clone())
            .unwrap();
    }
    assert_eq!(w.rows(&table, &all()).unwrap().count, 3);
    assert_eq!(w.due_after(4 * 24 * 60).unwrap().len(), 1);
}

#[test]
fn a_connected_app_is_named_before_and_after_trashing_its_table() {
    let (mut w, area, page) = app_workspace();
    let (app, view) = create_app(&mut w, &page, HABITS);
    apply(
        &mut w,
        Mutation::RenameView {
            page: page.clone(),
            view,
            title: "Agenda".into(),
        },
    )
    .unwrap();
    let tasks = table_in_area(&mut w, &area, "Tasks");
    apply(&mut w, bind_app(&page, &app, "tasks", &tasks)).unwrap();
    let deletion = table_deletion(&tasks);
    let loss = w.deletion(&deletion).unwrap().1.remove(0);
    assert_eq!(
        loss.dependents,
        [liquid_core::Dependent::App("Agenda".into())]
    );
    apply(&mut w, deletion).unwrap();
    assert_eq!(w.table_dependents(&tasks).unwrap(), loss.dependents);
    let error = app_error(w.run_query_with(&page, &app, &owner_call(), "peek", Value::Null));
    assert!(error.contains("Agenda"), "{error}");
}

#[test]
fn waiting_removals_watch_the_app_name_and_the_named_draft_file_or_connection() {
    let (mut w, _, page) = app_workspace();
    let agent = scribe(&mut w, Template::CanSuggest);
    let (app, view) = create_app(&mut w, &page, HABITS);
    let tasks = table(&mut w, &page, "Tasks").0;
    let other = table(&mut w, &page, "Other").0;
    bind_tasks(&mut w, &page, &app, Some(&tasks));
    draft_file(&mut w, &page, &app, "notes.ts", "old");
    let changes = [
        Mutation::RemoveAppDraftFile {
            page: page.clone(),
            block: app.clone(),
            path: "notes.ts".into(),
        },
        Mutation::RemoveAppDraftConnection {
            page: page.clone(),
            block: app.clone(),
            alias: "tasks".into(),
        },
    ];
    let ids = changes.map(|change| {
        id_of!(
            Proposal,
            apply_as(&mut w, &agent, change).unwrap().created.unwrap()
        )
    });
    let filed = w.into_store();
    w = Workspace::open(filed.clone()).unwrap();
    run_apps(&mut w);
    apply(
        &mut w,
        Mutation::RenameView {
            page: page.clone(),
            view,
            title: "Agenda".into(),
        },
    )
    .unwrap();
    for id in &ids {
        assert!(matches!(
            w.approve(&owner(), &Permission::Owner, id),
            Err(Error::Refused(_))
        ));
    }
    w = Workspace::open(filed).unwrap();
    run_apps(&mut w);
    draft_file(&mut w, &page, &app, "notes.ts", "new");
    bind_tasks(&mut w, &page, &app, Some(&other));
    for id in &ids {
        assert!(matches!(
            w.approve(&owner(), &Permission::Owner, id),
            Err(Error::Refused(_))
        ));
    }
    draft_file(&mut w, &page, &app, "notes.ts", "old");
    w.approve(&owner(), &Permission::Owner, &ids[0]).unwrap();
}

#[test]
fn reviews_follow_tables_removed_by_an_app() {
    let (mut w, _, page) = app_workspace();
    let (app, _) = create_app(&mut w, &page, LIST);
    let items = table_id(&mut w, "Items");
    let item = row(&mut w, &items);
    let parent = w.row_page(&items, &item).unwrap();
    let (child, home) = table(&mut w, &parent, "Costs");
    apply(&mut w, show_table(&page, &child)).unwrap();
    apply(&mut w, remove_view(&parent, &home)).unwrap();
    let agent = scribe(&mut w, Template::CanEdit);
    apply_as(&mut w, &agent, new_row(&child, vec![])).unwrap();
    let mut cursor = liquid_core::ReviewCursor::default();
    let (_, mut shown) = w.reviews_since(&mut cursor).unwrap();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].pages, from_ref(&page));
    w.run_action(
        &page,
        &app,
        &owner_call(),
        "remove",
        json!({"id": item.to_string()}),
    )
    .unwrap();
    assert!(w.database(&child).unwrap().is_none());
    let (prepend, mut next) = w.reviews_since(&mut cursor).unwrap();
    if prepend {
        next.append(&mut shown);
    }
    assert_eq!(next, w.to_review().unwrap());
}
