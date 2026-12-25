#![allow(clippy::unwrap_used)]

#[path = "common/before.rs"]
mod before;
mod common;

use std::collections::BTreeMap;
use std::slice::from_ref;

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjType, ROOT};
use common::*;
use liquid_core::{
    ActionId, Actor, AgentProfileId, Allows, AppCall, AreaId, Assign, Assignee, AutomationSetup,
    BlockId, Cell, Changed, ChartSource, ChartValue, Created, Document, Error, FieldKind, Fill,
    Found, Grant, Mutation, NamedAgent, Operation, Origin, PageId, Permission, PersonId, Purge,
    SectionEdit, Sensitive, Step, Store, Target, Template, Trigger, Unsure, Write,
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
    w.run_query(page, app, &owner_call(), name).unwrap().value
}

fn app_error(result: Result<impl std::fmt::Debug, Error>) -> String {
    match result {
        Err(Error::App(message)) => message,
        other => panic!("expected an App refusal, got {other:?}"),
    }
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
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(open(&mut w), json!([]));
}

const MANY: &str = r#"import { app, query, action, table, text, checkbox } from "liquid:app";

const habits = table("Habits", { name: text(), done: checkbox() });

export default app({
  tables: { habits },
  queries: {
    open: query((db) => db.table(habits).list({ filter: { done: false }, limit: 500 }).length),
    all: query((db) => db.table(habits).list({ limit: 500 }).length),
  },
  actions: {
    add: action({ description: "Add rows", args: { rows: text() } }, (db, args) => {
      for (const row of JSON.parse(args.rows)) db.table(habits).insert(row);
    }),
    finish: action({ description: "Mark all done", args: {} }, (db) => {
      for (const row of db.table(habits).list({ filter: { done: false }, limit: 500 })) db.table(habits).update(row.id, { done: true });
    }),
  },
});
"#;

#[test]
fn one_action_changes_hundreds_of_rows_in_one_undo_step_or_none_when_one_is_refused() {
    let (mut w, _, p) = app_workspace();
    let (app, _) = create_app(&mut w, &p, MANY);
    let row = |at: usize| json!({"name": format!("Habit {at}"), "done": false});
    let mut rows: Vec<Value> = (0..200).map(row).collect();
    let run =
        |w: &mut Workspace, action: &str, args| w.run_action(&p, &app, &owner_call(), action, args);
    let add = |rows: &[Value]| json!({"rows": json!(rows).to_string()});
    let counts = |w: &mut Workspace| ["open", "all"].map(|name| query_value(w, &p, &app, name));
    run(&mut w, "add", add(&rows)).unwrap();
    assert_eq!(counts(&mut w), [json!(200), json!(200)]);
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(counts(&mut w), [json!(0), json!(0)]);
    run(&mut w, "add", add(&rows)).unwrap();
    run(&mut w, "finish", json!({})).unwrap();
    assert_eq!(counts(&mut w), [json!(0), json!(200)]);
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(counts(&mut w), [json!(200), json!(200)]);
    rows[199] = json!({"name": "Habit 199", "done": "no"});
    app_error(run(&mut w, "add", add(&rows)));
    assert_eq!(counts(&mut w), [json!(200), json!(200)]);
}

#[test]
fn connections_need_both_app_and_table_access_and_denials_only_disclose_the_alias() {
    let (mut w, _, p) = app_workspace();
    let (app, _) = create_app(&mut w, &p, HABITS);
    let payroll = table(&mut w, &p, "Payroll").0;
    field(&mut w, &payroll, "title", FieldKind::Text);
    let peek = |w: &mut Workspace, call: &AppCall| w.run_query(&p, &app, call, "peek");
    assert!(app_error(peek(&mut w, &owner_call())).contains("tasks"));
    apply(
        &mut w,
        Mutation::BindAppConnection {
            page: p.clone(),
            block: app.clone(),
            alias: "tasks".into(),
            table: payroll.clone(),
        },
    )
    .unwrap();
    assert!(app_error(w.run_query(&p, &app, &owner_call(), "write")).contains("write"));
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
    let bind = Mutation::BindAppConnection {
        page: p.clone(),
        block: app.clone(),
        alias: "tasks".into(),
        table: epics.clone(),
    };
    let target = Mutation::SetFieldLink {
        block: epics.clone(),
        field: link.clone(),
        table: Some(tickets.clone()),
    };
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
    let grants = reads.into_iter().chain([own]).map(|target| Grant {
        target,
        allows: Allows {
            read: true,
            ..Allows::default()
        },
    });
    let role = role(&mut w, grants.collect(), Vec::new());
    let call = AppCall {
        permission: Permission::Role(role),
        ..owner_call()
    };
    let read = |w: &mut Workspace| w.run_query(&p, &app, &call, "peek").unwrap().value;
    let before = read(&mut w);
    let moving = Mutation::MoveRows {
        from: tickets.clone(),
        rows: vec![ticket.clone()],
        to: requests,
        fields: Vec::new(),
        apart: false,
    };
    let action = apply(&mut w, moving).unwrap().action;
    let moved = read(&mut w);
    assert_ne!(moved, before);
    w.revert(&owner(), &[action]).unwrap();
    let removing = Mutation::RemoveRow {
        block: tickets,
        row: ticket,
    };
    apply(&mut w, removing).unwrap();
    assert_eq!(moved, read(&mut w));
}

#[test]
fn a_row_an_app_adds_gets_the_next_number_and_the_app_reads_it() {
    let source = HABITS
        .replace(
            r#"db.table("tasks").insert({ title: args.title }); return "task";"#,
            r#"db.table("tasks").insert({ title: args.title }); db.table("tasks").insert({ title: args.title }); return "tasks";"#,
        )
        .replace(
            r#"db.table("tasks").list().length"#,
            r#"db.table("tasks").list({ filter: { ID: "TODO-3" } }).map((row) => row.fields.ID)"#,
        );
    let (mut w, _, p) = app_workspace();
    let (app, _) = create_app(&mut w, &p, &source);
    let tasks = table(&mut w, &p, "Tasks").0;
    field(&mut w, &tasks, "title", FieldKind::Text);
    let add_row = |w: &mut Workspace| {
        let add = Mutation::AddRow {
            block: tasks.clone(),
            place: liquid_core::Place::Last,
            cells: Vec::new(),
        };
        apply(w, add).unwrap();
    };
    add_row(&mut w);
    let ids = Mutation::AddIdField {
        block: tasks.clone(),
        place: liquid_core::Place::First,
        name: "ID".into(),
        prefix: "TODO".into(),
        numbers: None,
    };
    apply(&mut w, ids).unwrap();
    let bind = Mutation::BindAppConnection {
        page: p.clone(),
        block: app.clone(),
        alias: "tasks".into(),
        table: tasks.clone(),
    };
    apply(&mut w, bind).unwrap();
    w.run_action(&p, &app, &owner_call(), "addTask", json!({"title":"t"}))
        .unwrap();
    let given = |w: &mut Workspace| {
        let fields = w.database(&tasks).unwrap().unwrap().fields;
        let rows = w.rows(&tasks, &all()).unwrap().rows;
        rows.iter()
            .map(|row| {
                fields
                    .iter()
                    .filter_map(|field| match row.cell(&field.id)? {
                        liquid_core::Cell::Text(text) => Some(text.clone()),
                        liquid_core::Cell::Id(id) => Some(id.to_string()),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect::<Vec<_>>()
    };
    let three = ["TODO-1", "TODO-2 t", "TODO-3 t"];
    assert_eq!(given(&mut w), three);
    let id = w.database(&tasks).unwrap().unwrap().fields[0].id.clone();
    let renamed = Mutation::SetPrefix {
        block: tasks.clone(),
        field: id,
        prefix: "TASK".into(),
    };
    apply(&mut w, renamed).unwrap();
    assert_eq!(query_value(&mut w, &p, &app, "peek"), json!(["TASK-3"]));
    add_row(&mut w);
    assert_eq!(given(&mut w)[3], "TASK-4");
}

#[test]
fn an_app_cannot_declare_an_id_field() {
    let source = HABITS.replacen("text()", r#"{ kind: "id" }"#, 1);
    assert_ne!(source, HABITS);
    let (mut w, _, page) = app_workspace();
    let declared = Mutation::CreateApp {
        page,
        after: None,
        name: String::new(),
        entry: "app.ts".into(),
        files: std::collections::BTreeMap::from([("app.ts".into(), source)]),
    };
    let refused = app_error(apply(&mut w, declared));
    assert!(refused.contains("cannot declare an ID field"), "{refused}");
    assert!(w.tables().unwrap().is_empty());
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
    w.purge(&owner(), &Purge::App(app.clone())).unwrap();
    let mut store = w.into_store();
    assert!(store.chunks(&Document::App(app)).unwrap().is_empty());
    assert!(store.chunks(&Document::Table(habits)).unwrap().is_empty());
    let kept = serde_json::to_string(&store.history(None, 100).unwrap()).unwrap();
    assert!(!kept.contains("Zebra") && !kept.contains("pelican"));
}

#[test]
fn a_page_comes_back_without_the_app_that_was_deleted_for_good() {
    let (mut w, area, page) = app_workspace();
    section(&mut w, &page, None, "Drink water");
    let (app, _) = create_app(&mut w, &page, HABITS);
    let with_app = w.history(None, 1).unwrap()[0].id.clone();
    let habits = table_id(&mut w, "Habits");
    let setup = AutomationSetup {
        name: "Praise".into(),
        trigger: Some(Trigger::RowAdded(habits.clone())),
        outside: false,
        conditions: Vec::new(),
        steps: Vec::new(),
    };
    let automation = Mutation::CreateAutomation {
        setup: Box::new(setup),
    };
    apply(&mut w, automation).unwrap();
    let other = common::page(&mut w, &area, "Other");
    let shown = Mutation::AddTableView {
        page: other.clone(),
        after: None,
        table: habits.clone(),
        title: "Mine".into(),
        tabs: Vec::new(),
    };
    apply(&mut w, shown).unwrap();
    let delete = |page: &PageId| Mutation::DeletePage { page: page.clone() };
    let other_gone = apply(&mut w, delete(&other)).unwrap().action;
    let gone = apply(&mut w, delete(&page)).unwrap().action;
    w.purge(&owner(), &Purge::App(app.clone())).unwrap();
    for (id, held) in [(&gone, &page), (&other_gone, &other)] {
        let kept = format!("{:?}", w.changes(std::slice::from_ref(id)).unwrap());
        assert!(!kept.contains("Habits: "), "{kept}");
        let history = w.history(None, 100).unwrap();
        let action = history.iter().find(|action| action.id == *id).unwrap();
        assert_eq!(action.operation, Operation::Mutation(delete(held)));
        let kept = serde_json::to_string(action).unwrap();
        assert!(!kept.contains(app.as_str()) && !kept.contains(habits.as_str()));
        w.revert(&owner(), std::slice::from_ref(id)).unwrap();
    }
    for _ in 0..2 {
        assert_eq!(texts(&mut w, &page), [["Drink water"]]);
        assert!(texts(&mut w, &other).is_empty());
        assert!(w.tables().unwrap().is_empty());
        assert!(w.automations().unwrap().is_empty());
        w = Workspace::open(w.into_store()).unwrap();
    }
    splice_first(&mut w, &page);
    let mut then = w.preview(&page, &with_app).unwrap();
    assert_eq!(then.views(&page, 0, 9).unwrap().len(), 1);
    w.restore(&owner(), &page, &with_app).unwrap();
    assert_eq!(texts(&mut w, &page), [["Drink water"]]);
    assert!(w.tables().unwrap().is_empty());
}

fn splice_first(w: &mut Workspace, page: &PageId) {
    let text = w.views(page, 0, 1).unwrap()[0].block.clone();
    apply(w, splice(page, &text, 1, 0, "Always ")).unwrap();
}

fn add_habit(w: &mut Workspace, page: &PageId, app: &BlockId, name: &str) -> ActionId {
    let run = w.run_action(page, app, &owner_call(), "addHabit", json!({"name": name}));
    run.unwrap().applied.unwrap().action
}

fn delete(w: &mut Workspace, page: &PageId) -> ActionId {
    let gone = Mutation::DeletePage { page: page.clone() };
    apply(w, gone).unwrap().action
}

#[test]
fn undo_takes_back_a_revert_that_also_buried_an_app() {
    let (mut w, area, page) = app_workspace();
    section(&mut w, &page, None, "Drink water");
    let (app, _) = create_app(&mut w, &page, HABITS);
    let gone = delete(&mut w, &page);
    w.purge(&owner(), &Purge::App(app)).unwrap();
    w.revert(&owner(), from_ref(&gone)).unwrap();
    for _ in 0..2 {
        w.undo(&owner()).unwrap().unwrap();
        assert!(w.pages(&area).unwrap().is_empty());
        w = Workspace::open(w.into_store()).unwrap();
        w.redo(&owner()).unwrap().unwrap();
        assert_eq!(texts(&mut w, &page), [["Drink water"]]);
        assert!(w.tables().unwrap().is_empty());
    }
}

#[test]
fn creating_an_app_without_tables_can_be_undone() {
    let (mut w, _, page) = app_workspace();
    let (app, _) = create_app(&mut w, &page, NO_TABLES);
    for _ in 0..2 {
        w.undo(&owner()).unwrap().unwrap();
        assert!(texts(&mut w, &page).is_empty());
        w.redo(&owner()).unwrap().unwrap();
        assert_eq!(texts(&mut w, &page), [["App"]]);
        w.app(&page, &app).unwrap();
    }
}

#[test]
fn a_version_from_after_an_app_action_comes_back_without_the_app_deleted_for_good() {
    let (mut w, _, page) = app_workspace();
    section(&mut w, &page, None, "Drink water");
    let (app, _) = create_app(&mut w, &page, HABITS);
    let then = add_habit(&mut w, &page, &app, "Run");
    let gone = delete(&mut w, &page);
    w.purge(&owner(), &Purge::App(app)).unwrap();
    w.revert(&owner(), from_ref(&gone)).unwrap();
    splice_first(&mut w, &page);
    let marks = w.version_marks(&page, &then).unwrap();
    assert_eq!((marks.returning.len(), marks.changing.len()), (0, 1));
    let mut shown = w.preview(&page, &then).unwrap();
    assert_eq!(shown.views(&page, 0, 9).unwrap().len(), 1);
    w.restore(&owner(), &page, &then).unwrap();
    assert_eq!(texts(&mut w, &page), [["Drink water"]]);
}

#[test]
fn an_agents_app_action_waits_for_review_until_what_it_changed_is_gone() {
    let (mut w, area, page) = app_workspace();
    let (app, _) = create_app(&mut w, &page, HABITS);
    let habits = table_id(&mut w, "Habits");
    let count = chart(
        &mut w,
        &page,
        ChartSource::Table(habits.clone()),
        ChartValue::Count,
    );
    let report = common::page(&mut w, &area, "Report");
    let (text, _) = section(&mut w, &report, None, "Habits: ");
    let shows = Mutation::EditSection {
        page: report.clone(),
        block: text,
        edits: vec![SectionEdit::Value {
            at: 9,
            formula: format!("SUM({{{page}.{count}}})"),
        }],
    };
    apply(&mut w, shows).unwrap();
    let scribe = scribe(&mut w, Template::CanManage);
    let add = json!({"app": app.to_string(), "action": "addHabit", "args": {"name": "Run"}});
    w.cli(scribe, "app run", add).unwrap();
    let added = w.to_review().unwrap()[0].action.clone();
    let touched = |w: &mut Workspace, document: &Document| {
        let history = w.history(None, 100).unwrap();
        let action = history.iter().find(|action| action.id == added).unwrap();
        action.changes.iter().any(|(held, _)| held == document)
    };
    let on_report = Document::Page(report.clone());
    assert!(touched(&mut w, &on_report));
    w.purge(&owner(), &Purge::Page(report)).unwrap();
    assert!(!touched(&mut w, &on_report));
    assert_eq!(w.to_review().unwrap()[0].action, added);

    w.purge(&owner(), &Purge::Table(habits)).unwrap();
    assert!(w.to_review().unwrap().is_empty());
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

#[test]
fn an_old_draft_step_is_not_reverted_over_a_newer_draft() {
    let (mut w, _, page) = app_workspace();
    let (app, _) = create_app(&mut w, &page, HABITS);
    let files = |w: &mut Workspace| {
        let draft = w.app_summary(&page, &app).unwrap().draft;
        draft.map(|draft| draft.files.texts["notes.ts"].clone())
    };
    draft_file(&mut w, &page, &app, "notes.ts", "old");
    let old = w.history(None, 1).unwrap().remove(0).id;
    let discard = Mutation::DiscardAppDraft {
        page: page.clone(),
        block: app.clone(),
    };
    apply(&mut w, discard.clone()).unwrap();
    w.undo(&owner()).unwrap().unwrap();
    w.redo(&owner()).unwrap().unwrap();
    draft_file(&mut w, &page, &app, "notes.ts", "new");
    assert_eq!(
        w.revert(&owner(), std::slice::from_ref(&old)),
        Err(Error::Conflict)
    );
    assert_eq!(files(&mut w).as_deref(), Some("new"));
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(files(&mut w), None);
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(files(&mut w).as_deref(), Some("old"));
    w.revert(&owner(), &[old]).unwrap();
    assert_eq!(files(&mut w), None);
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
        Some(table) => Mutation::BindAppConnection {
            page,
            block,
            alias,
            table,
        },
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
fn a_restored_version_ends_the_check_of_a_draft_only_when_it_changes_its_connections() {
    let (mut w, _, page) = app_workspace();
    let (app, _) = create_app(&mut w, &page, HABITS);
    let tasks = table(&mut w, &page, "Tasks").0;
    let other = table(&mut w, &page, "Other").0;
    bind_draft_tasks(&mut w, &page, &app, Some(&tasks));
    apply_draft(&mut w, &page, &app, 2, "Reads Tasks", false).unwrap();
    let restore = |w: &mut Workspace, number| {
        let restore = Mutation::RestoreAppVersion {
            page: page.clone(),
            block: app.clone(),
            number,
            confirm: false,
        };
        apply(w, restore).unwrap();
    };

    draft_file(&mut w, &page, &app, "notes.ts", "export const note = 1;");
    check_draft(&mut w, &page, &app);
    restore(&mut w, 1);
    let draft = draft_of(&mut w, &page, &app);
    assert!(draft.check.is_none() && draft.connections.is_empty());
    let unchecked = Mutation::ApplyAppDraft {
        page: page.clone(),
        block: app.clone(),
        number: 3,
        confirm: false,
    };
    assert_eq!(apply(&mut w, unchecked), Err(Error::NoCheck));

    bind_draft_tasks(&mut w, &page, &app, Some(&other));
    check_draft(&mut w, &page, &app);
    restore(&mut w, 2);
    assert!(draft_of(&mut w, &page, &app).check.is_some());
    assert_eq!(draft_binding(&mut w, &page, &app), [Some(other)]);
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

fn with_draft_from_before(
    w: Workspace,
    app: &BlockId,
    connections: Option<&[(&str, &BlockId)]>,
) -> Workspace {
    let document = Document::App(app.clone());
    let mut store = w.into_store();
    let bytes = store.chunks(&document).unwrap().concat();
    let mut doc = AutoCommit::load(&before::from_before(&bytes, &["drafts"])).unwrap();
    let draft = doc.put_object(ROOT, "draft", ObjType::Map).unwrap();
    let files = doc.put_object(&draft, "files", ObjType::Map).unwrap();
    for (path, text) in [("app.ts", HABITS), ("notes.ts", "old")] {
        let file = doc.put_object(&files, path, ObjType::Text).unwrap();
        doc.splice_text(&file, 0, 0, text).unwrap();
    }
    if let Some(connections) = connections {
        let map = doc.put_object(&draft, "connections", ObjType::Map).unwrap();
        for (alias, table) in connections {
            doc.put(&map, *alias, table.as_str()).unwrap();
        }
    }
    let snapshot = doc.save();
    store
        .migrate(&[Write::Replace { document, snapshot }])
        .unwrap();
    let mut w = Workspace::open(store).unwrap();
    run_apps(&mut w);
    w
}

#[test]
fn a_draft_from_before_moves_over_with_its_first_change_and_undo_brings_it_back() {
    let (mut w, _, page) = app_workspace();
    let (app, _) = create_app(&mut w, &page, HABITS);
    let mut w = with_draft_from_before(w, &app, None);
    let files = |w: &mut Workspace| draft_of(w, &page, &app).files.texts;
    let old = [("app.ts", HABITS), ("notes.ts", "old")];
    let old = BTreeMap::from(old.map(|(path, text)| (path.to_owned(), text.to_owned())));
    let mut changed = old.clone();
    changed.insert("other.ts".into(), "new".into());
    assert_eq!(files(&mut w), old);
    draft_file(&mut w, &page, &app, "other.ts", "new");
    assert_eq!(files(&mut w), changed);
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(files(&mut w), old);
    w.redo(&owner()).unwrap().unwrap();
    assert_eq!(files(&mut w), changed);
}

#[test]
fn a_draft_from_before_keeps_exactly_its_own_connections_when_it_moves() {
    let (mut w, _, page) = app_workspace();
    let (app, _) = create_app(&mut w, &page, HABITS);
    let tasks = table(&mut w, &page, "Tasks").0;
    let other = table(&mut w, &page, "Other").0;
    bind_tasks(&mut w, &page, &app, Some(&tasks));

    let mut w = with_draft_from_before(w, &app, Some(&[]));
    assert_eq!(draft_binding(&mut w, &page, &app), [None]);
    draft_file(&mut w, &page, &app, "other.ts", "new");
    assert_eq!(draft_binding(&mut w, &page, &app), [None]);
    discard_draft(&mut w, &page, &app);

    let mut w = with_draft_from_before(w, &app, Some(&[("tasks", &tasks)]));
    bind_tasks(&mut w, &page, &app, None);
    assert!(draft_binding(&mut w, &page, &app).is_empty());
    bind_tasks(&mut w, &page, &app, Some(&tasks));
    discard_draft(&mut w, &page, &app);

    let mut w = with_draft_from_before(w, &app, Some(&[("tasks", &other)]));
    bind_tasks(&mut w, &page, &app, None);
    assert_eq!(draft_binding(&mut w, &page, &app), [Some(other)]);
    discard_draft(&mut w, &page, &app);

    bind_tasks(&mut w, &page, &app, Some(&tasks));
    let mut w = with_draft_from_before(w, &app, Some(&[]));
    apply_draft(&mut w, &page, &app, 2, "Reads no Tasks", false).unwrap();
    assert!(w.app(&page, &app).unwrap().connections.is_empty());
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
    apply(
        w,
        Mutation::ApplyAppDraft {
            page: page.clone(),
            block: app.clone(),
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
    let refused = apply(
        &mut w,
        Mutation::ApplyAppDraft {
            page: page.clone(),
            block: app.clone(),
            number: 2,
            confirm: false,
        },
    )
    .unwrap_err();
    assert_eq!(refused, Error::NoCheck);
    assert_eq!(liquid_channel::Failure::from(refused).code, "no_check");
    let wrong = apply_draft(&mut w, &page, &app, 3, "Says hey", false);
    assert!(app_error(wrong).contains("v2"));

    apply_draft(&mut w, &page, &app, 2, "Says hey", false).unwrap();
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
    let setup = Box::new(AutomationSetup {
        name: "Hand over".into(),
        trigger: Some(Trigger::RowAdded(habits.clone())),
        conditions: Vec::new(),
        steps: vec![Step::Assign(Box::new(assign)).into()],
        outside: false,
    });
    let Created::Automation(automation) = created(&mut w, Mutation::CreateAutomation { setup })
    else {
        panic!("an Automation")
    };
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
    let link = Mutation::SetFieldLink {
        block: habits.clone(),
        field: own[8].clone(),
        table: Some(goals.clone()),
    };
    apply(&mut w, link).unwrap();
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
        let rename = Mutation::SetCell {
            block: goals.clone(),
            row: goal.clone(),
            field: title.clone(),
            value: Cell::Text(name.into()),
        };
        apply(w, rename).unwrap();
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
        Mutation::SetFieldFormula {
            block: tasks.clone(),
            field: double,
            formula: format!("SUM({{{secret}.{amount}}})"),
        },
    )
    .unwrap();
    w.run_action(&page, &app, &owner_call(), "add", json!({}))
        .unwrap();
    let reader = role_call(&mut w, &app, None, Some(vec![]));
    let rows = w.run_query(&page, &app, &reader, "rows").unwrap().value;
    assert!(rows[0]["fields"]["double"].is_null(), "{rows}");
    assert_eq!(rows[0]["hidden"], json!(["double"]), "{rows}");
    assert_eq!(rows[0]["fields"]["title"], json!("a"), "{rows}");
    let message = app_error(w.run_query(&page, &app, &reader, "sorted"));
    assert!(message.contains("sorted or filtered"), "{message}");
}

const TIES: &str = r#"import { app, query, action, table, text, connection } from "liquid:app";
export default app({tables:{notes:table("Notes",{name:text()})},connections:{orders:connection()},queries:{},
 actions:{tie:action({description:"Tie",args:{order:text(),buyer:text()}},(db,args)=>{
    db.table("orders").update(args.order,{Buyer:[args.buyer]});}),
  add:action({description:"Add",args:{buyer:text()}},(db,args)=>db.table("orders").insert({Buyer:[args.buyer]}))}});"#;

#[test]
fn an_app_links_no_row_of_a_table_its_caller_may_not_read() {
    let (mut w, area, page) = app_workspace();
    let buyers = table_in_area(&mut w, &area, "Secret buyers");
    let orders = table_in_area(&mut w, &area, "Orders");
    let buyer = field(&mut w, &orders, "Buyer", FieldKind::Link);
    apply(
        &mut w,
        Mutation::SetFieldLink {
            block: orders.clone(),
            field: buyer.clone(),
            table: Some(buyers.clone()),
        },
    )
    .unwrap();
    let (ada, order) = (row(&mut w, &buyers), row(&mut w, &orders));
    let (app, _) = create_app(&mut w, &page, TIES);
    apply(
        &mut w,
        Mutation::BindAppConnection {
            page: page.clone(),
            block: app.clone(),
            alias: "orders".into(),
            table: orders.clone(),
        },
    )
    .unwrap();
    let tie = json!({"order": order.as_str(), "buyer": ada.as_str()});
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
    setup.grants.push(Grant {
        target: Target::Table(buyers.clone()),
        allows: READ,
    });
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
    let copy = block(
        &mut w,
        Mutation::CopyBlock {
            page: p.clone(),
            source: p.clone(),
            view,
            after: None,
        },
    )
    .0;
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
    assert_eq!(
        w.app_drops(&p, &app, Some(1)).unwrap(),
        ["the option New of status"]
    );
    let restore = |w: &mut Workspace, number, confirm| {
        apply(
            w,
            Mutation::RestoreAppVersion {
                page: p.clone(),
                block: app.clone(),
                number,
                confirm,
            },
        )
    };
    assert!(app_error(restore(&mut w, 3, true)).contains("v3"));
    assert!(app_error(restore(&mut w, 1, false)).contains("New"));
    assert_eq!(
        query_value(&mut w, &p, &app, "all")[0]["fields"]["status"],
        "New"
    );
    restore(&mut w, 1, true).unwrap();
    assert!(versions_of(&mut w, &p, &app)[0].2);
    assert_eq!(restore(&mut w, 1, true), Err(Error::NoChange));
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
        assert!(w.query_read(&mut lease, &request).is_err());
    }
    let list = json!({"op":"list","table":"Habits"});
    assert_eq!(w.query_read(&mut lease, &list).unwrap()["rows"], json!([]));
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
fn changing_live_connections_invalidates_the_check_and_keeps_draft_bindings_current() {
    let (mut w, _, p) = app_workspace();
    let (app, _) = create_app(&mut w, &p, HABITS);
    let tasks = table(&mut w, &p, "Tasks").0;
    draft_file(&mut w, &p, &app, "note.ts", "export const note = 1;");
    let draft = |w: &mut Workspace| w.app_summary(&p, &app).unwrap().draft.unwrap();
    let bind = |alias: &str| Mutation::BindAppConnection {
        page: p.clone(),
        block: app.clone(),
        alias: alias.into(),
        table: tasks.clone(),
    };
    let unbind = || Mutation::UnbindAppConnection {
        page: p.clone(),
        block: app.clone(),
        alias: "tasks".into(),
    };
    apply(
        &mut w,
        Mutation::SetAppDraftCheck {
            page: p.clone(),
            block: app.clone(),
            summary: "Good".into(),
        },
    )
    .unwrap();
    assert!(app_error(apply(&mut w, bind("unknown"))).contains("unknown"));
    assert!(draft(&mut w).check.is_some());
    apply(&mut w, bind("tasks")).unwrap();
    let changed = draft(&mut w);
    assert!(changed.check.is_none() && changed.connections.is_empty());
    apply(
        &mut w,
        Mutation::RemoveAppDraftConnection {
            page: p.clone(),
            block: app.clone(),
            alias: "tasks".into(),
        },
    )
    .unwrap();
    assert_eq!(draft(&mut w).connections[0].table, None);
    assert_eq!(query_value(&mut w, &p, &app, "peek"), 0);
    apply(&mut w, unbind()).unwrap();
    assert!(draft(&mut w).connections.is_empty());
    assert_eq!(apply(&mut w, unbind()), Err(Error::NoChange));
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
    let misfit = w.run_query(&p, &app, &owner_call(), "soon");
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
    let drops = |w: &mut Workspace| w.app_drops(&p, &app, None).unwrap();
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
    let run = |w: &mut Workspace, action: &str, labels: Value| {
        let labels = json!({ "labels": labels });
        w.run_action(&p, &app, &owner_call(), action, labels)
            .unwrap();
    };
    for labels in [
        json!(["Export", "Safari"]),
        json!(["Export"]),
        json!(["Safari"]),
        json!([]),
    ] {
        run(&mut w, "add", labels);
    }
    let all = |w: &mut Workspace| query_value(w, &p, &app, "all");
    run(&mut w, "drop", json!([]));
    assert_eq!(
        all(&mut w),
        json!([["Export", "Safari"], ["Export"], ["Safari"]])
    );
    let one = LABELLED.replacen(",{several:true}", "", 1).replacen(
        r#"["Export","Safari"]"#,
        r#"["Safari"]"#,
        1,
    );
    draft_file(&mut w, &p, &app, "app.ts", &one);
    let refused = app_error(apply_draft(&mut w, &p, &app, 2, "One label", false));
    assert!(refused.contains("the option Export of labels"), "{refused}");
    assert!(!refused.contains("all but one"), "{refused}");
    apply_draft(&mut w, &p, &app, 2, "One label", true).unwrap();
    assert_eq!(all(&mut w), json!(["Safari", null, "Safari"]));
}

#[test]
fn an_app_action_starts_an_automation_only_for_a_person() {
    let (mut w, _, page) = app_workspace();
    let (app, _) = create_app(&mut w, &page, HABITS);
    let setup = AutomationSetup {
        name: "Greet".into(),
        trigger: Some(Trigger::RowAdded(table_id(&mut w, "Habits"))),
        conditions: vec![],
        steps: vec![
            Step::Notify {
                message: "Hi".into(),
            }
            .into(),
        ],
        outside: false,
    };
    let setup = Box::new(setup);
    apply(&mut w, Mutation::CreateAutomation { setup }).unwrap();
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
fn an_app_that_removes_a_waiting_row_says_that_waiting_rows_changed() {
    let (mut w, _, page) = app_workspace();
    let source = HABITS.replace(
        r#"db.table("tasks").insert({ title: args.title }); return "task";"#,
        r#"for (const row of db.table("tasks").list()) db.table("tasks").remove(row.id); return "none";"#,
    );
    assert_ne!(source, HABITS);
    let (app, _) = create_app(&mut w, &page, &source);
    let tasks = table(&mut w, &page, "Tasks").0;
    let title = field(&mut w, &tasks, "title", FieldKind::Text);
    let sort = field(&mut w, &tasks, "Sort", FieldKind::Checkbox);
    let bind = Mutation::BindAppConnection {
        page: page.clone(),
        block: app.clone(),
        alias: "tasks".into(),
        table: tasks.clone(),
    };
    apply(&mut w, bind).unwrap();
    let fill = Fill {
        read: vec![title],
        fill: vec![sort],
        instruction: "Yes when it is urgent".into(),
        like: 10,
        unsure: Unsure::default(),
    };
    let setup = Box::new(AutomationSetup {
        name: "Triage".into(),
        trigger: Some(Trigger::RowAdded(tasks.clone())),
        conditions: vec![],
        steps: vec![Step::Fill(Box::new(fill)).into()],
        outside: false,
    });
    let Created::Automation(automation) = created(&mut w, Mutation::CreateAutomation { setup })
    else {
        panic!("an Automation")
    };
    apply(
        &mut w,
        Mutation::SetAutomationOn {
            automation,
            on: true,
        },
    )
    .unwrap();
    row(&mut w, &tasks);
    assert_eq!(w.asks().unwrap().len(), 1);
    let args = json!({"title": "x"});
    let run = w
        .run_action(&page, &app, &owner_call(), "addTask", args)
        .unwrap();
    assert!(run.applied.unwrap().changed.contains(&Changed::Asks));
}
