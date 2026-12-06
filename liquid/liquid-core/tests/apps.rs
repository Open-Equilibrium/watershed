#![allow(clippy::unwrap_used)]

mod common;

use std::collections::BTreeMap;

use common::*;
use liquid_app_runtime::MAX_WRITES_PER_CALL;
use liquid_core::{
    Actor, AgentProfileId, Allows, AppCall, AutomationSetup, BlockId, BlockKind, Cell, Changed,
    Created, Document, EntryQuery, Error, FieldKind, Grant, Limit, MAX_APP_BYTES, Mutation, Origin,
    PageId, Permission, PersonId, Place, Purge, Request, RoleId, RoleSetup, RowId, Sensitive, Step,
    Store, Target, Trigger, ViewId, read_set_touched,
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
    fill: action({ description: "Add too many habits", args: {} }, (db) => { for (let i = 0; i < 501; i++) db.table(habits).insert({ name: "h", done: false }); return 0; }),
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

fn sources(source: &str) -> BTreeMap<String, String> {
    BTreeMap::from([("app.ts".to_owned(), source.to_owned())])
}

fn create_app(workspace: &mut Workspace, page: &PageId, source: &str) -> (BlockId, ViewId) {
    block(
        workspace,
        Mutation::CreateApp {
            page: page.clone(),
            after: None,
            name: String::new(),
            entry: "app.ts".into(),
            files: sources(source),
        },
    )
}

fn owner_call() -> AppCall {
    AppCall {
        actor: owner(),
        permission: Permission::Owner,
        origin: Origin::Ui,
    }
}

fn role_call(workspace: &mut Workspace, grants: Vec<Grant>) -> AppCall {
    let Created::Role(role) = created(
        workspace,
        Mutation::CreateRole {
            setup: RoleSetup {
                name: "Maria's role".into(),
                grants,
                sensitive: Sensitive::ALL.into(),
            },
        },
    ) else {
        panic!("a Role")
    };
    AppCall {
        actor: Actor::Person(PersonId::new("maria")),
        permission: Permission::Role(role),
        origin: Origin::Api,
    }
}

fn allow(read: bool, apply: bool) -> Allows {
    Allows {
        read,
        apply,
        ..Allows::default()
    }
}

fn query_value(workspace: &mut Workspace, page: &PageId, app: &BlockId, name: &str) -> Value {
    workspace
        .run_query(page, app, &owner_call(), name)
        .unwrap()
        .value
}

fn table_id(workspace: &mut Workspace, name: &str) -> BlockId {
    table_id_of(workspace, name).expect("a Table with that name")
}

fn app_error(result: Result<impl std::fmt::Debug, Error>) -> String {
    match result {
        Err(Error::App(message)) => message,
        other => panic!("expected an App refusal, got {other:?}"),
    }
}

#[test]
fn an_action_adds_one_row_as_one_history_action_that_undo_removes_and_a_query_sees_it() {
    let (mut workspace, _, page) = app_workspace();
    let (app, _) = create_app(&mut workspace, &page, HABITS);
    let run = workspace
        .run_action(
            &page,
            &app,
            &owner_call(),
            "addHabit",
            json!({"name": "Run"}),
        )
        .unwrap();
    assert_eq!(run.value, json!("added"));
    assert!(run.applied.is_some());
    assert_eq!(
        query_value(&mut workspace, &page, &app, "open"),
        json!(["Run"])
    );
    workspace
        .undo(&owner())
        .unwrap()
        .expect("the action is undoable");
    assert_eq!(query_value(&mut workspace, &page, &app, "open"), json!([]));
}

#[test]
fn an_argument_that_breaks_its_declared_type_is_refused_by_name_and_applies_nothing() {
    let (mut workspace, _, page) = app_workspace();
    let (app, _) = create_app(&mut workspace, &page, HABITS);
    for (args, named) in [
        (json!({"name": 3}), "name"),
        (json!({}), "name"),
        (json!({"name": "x", "extra": true}), "extra"),
    ] {
        let message = app_error(workspace.run_action(&page, &app, &owner_call(), "addHabit", args));
        assert!(message.contains(named), "{message}");
    }
    assert_eq!(query_value(&mut workspace, &page, &app, "open"), json!([]));
}

#[test]
fn an_action_over_the_write_limit_is_refused_and_applies_nothing() {
    let (mut workspace, _, page) = app_workspace();
    let (app, _) = create_app(&mut workspace, &page, HABITS);
    let message = app_error(workspace.run_action(&page, &app, &owner_call(), "fill", json!({})));
    assert!(
        message.contains(&MAX_WRITES_PER_CALL.to_string()),
        "{message}"
    );
    assert_eq!(query_value(&mut workspace, &page, &app, "open"), json!([]));
    assert_eq!(query_value(&mut workspace, &page, &app, "names"), json!([]));
}

#[test]
fn a_role_runs_only_the_actions_its_apply_grant_names_and_queries_need_read() {
    let (mut workspace, _, page) = app_workspace();
    let (app, _) = create_app(&mut workspace, &page, HABITS);
    let reader = role_call(
        &mut workspace,
        vec![Grant {
            target: Target::App {
                app: app.clone(),
                actions: None,
            },
            allows: allow(true, false),
        }],
    );
    let narrow = role_call(
        &mut workspace,
        vec![Grant {
            target: Target::App {
                app: app.clone(),
                actions: Some(vec!["hello".into()]),
            },
            allows: allow(true, true),
        }],
    );
    let all = role_call(
        &mut workspace,
        vec![Grant {
            target: Target::App {
                app: app.clone(),
                actions: None,
            },
            allows: allow(true, true),
        }],
    );
    assert_eq!(
        workspace
            .run_query(&page, &app, &reader, "open")
            .unwrap()
            .value,
        json!([])
    );
    app_error(workspace.run_action(&page, &app, &reader, "addHabit", json!({"name": "a"})));
    app_error(workspace.run_action(&page, &app, &narrow, "addHabit", json!({"name": "a"})));
    assert_eq!(
        workspace
            .run_action(&page, &app, &narrow, "hello", json!({}))
            .unwrap()
            .value,
        json!("hi")
    );
    workspace
        .run_action(&page, &app, &all, "addHabit", json!({"name": "b"}))
        .unwrap();
    assert_eq!(
        query_value(&mut workspace, &page, &app, "open"),
        json!(["b"])
    );
}

#[test]
fn a_query_reads_only_connected_tables_and_an_action_writes_a_connected_table_only_with_its_permission()
 {
    let (mut workspace, _, page) = app_workspace();
    let (app, _) = create_app(&mut workspace, &page, HABITS);
    let (tasks, _) = table(&mut workspace, &page, "Tasks");
    field(&mut workspace, &tasks, "title", FieldKind::Text);
    let message = app_error(workspace.run_query(&page, &app, &owner_call(), "peek"));
    assert!(message.contains("tasks"), "{message}");
    apply(
        &mut workspace,
        Mutation::BindAppConnection {
            page: page.clone(),
            block: app.clone(),
            alias: "tasks".into(),
            table: tasks.clone(),
        },
    )
    .unwrap();
    assert_eq!(query_value(&mut workspace, &page, &app, "peek"), json!(0));
    let message = app_error(workspace.run_query(&page, &app, &owner_call(), "write"));
    assert!(message.contains("write"), "{message}");
    assert_eq!(query_value(&mut workspace, &page, &app, "peek"), json!(0));
    assert_eq!(query_value(&mut workspace, &page, &app, "names"), json!([]));

    let apply_all = role_call(
        &mut workspace,
        vec![Grant {
            target: Target::App {
                app: app.clone(),
                actions: None,
            },
            allows: allow(true, true),
        }],
    );
    app_error(workspace.run_action(&page, &app, &apply_all, "addTask", json!({"title": "t"})));

    let read_tasks = role_call(
        &mut workspace,
        vec![
            Grant {
                target: Target::App {
                    app: app.clone(),
                    actions: None,
                },
                allows: allow(true, true),
            },
            Grant {
                target: Target::Table(tasks.clone()),
                allows: allow(true, false),
            },
        ],
    );
    app_error(workspace.run_action(&page, &app, &read_tasks, "addTask", json!({"title": "t"})));
    assert_eq!(query_value(&mut workspace, &page, &app, "peek"), json!(0));

    let with_table = role_call(
        &mut workspace,
        vec![
            Grant {
                target: Target::App {
                    app: app.clone(),
                    actions: None,
                },
                allows: allow(true, true),
            },
            Grant {
                target: Target::Table(tasks.clone()),
                allows: allow(true, true),
            },
        ],
    );
    workspace
        .run_action(&page, &app, &with_table, "addTask", json!({"title": "t"}))
        .unwrap();
    assert_eq!(query_value(&mut workspace, &page, &app, "peek"), json!(1));
}

#[test]
fn a_denied_connection_names_its_alias_and_never_the_table_the_caller_cannot_read() {
    let (mut workspace, _, page) = app_workspace();
    let (app, _) = create_app(&mut workspace, &page, HABITS);
    let (payroll, _) = table(&mut workspace, &page, "Payroll");
    field(&mut workspace, &payroll, "title", FieldKind::Text);
    apply(
        &mut workspace,
        Mutation::BindAppConnection {
            page: page.clone(),
            block: app.clone(),
            alias: "tasks".into(),
            table: payroll,
        },
    )
    .unwrap();
    let reader = role_call(
        &mut workspace,
        vec![Grant {
            target: Target::App {
                app: app.clone(),
                actions: None,
            },
            allows: allow(true, true),
        }],
    );
    let read = app_error(workspace.run_query(&page, &app, &reader, "peek"));
    assert!(
        read.contains("tasks") && !read.contains("Payroll"),
        "{read}"
    );
    let write =
        app_error(workspace.run_action(&page, &app, &reader, "addTask", json!({"title": "t"})));
    assert!(
        write.contains("tasks") && !write.contains("Payroll"),
        "{write}"
    );
}

fn table_id_of(workspace: &mut Workspace, name: &str) -> Option<BlockId> {
    workspace
        .tables()
        .unwrap()
        .into_iter()
        .find(|table| table.name == name)
        .map(|table| table.id)
}

#[test]
fn deleting_a_page_deletes_its_apps_tables_and_undo_restores_both() {
    let (mut workspace, _, page) = app_workspace();
    let (app, _) = create_app(&mut workspace, &page, HABITS);
    workspace
        .run_action(
            &page,
            &app,
            &owner_call(),
            "addHabit",
            json!({"name": "Run"}),
        )
        .unwrap();
    apply(&mut workspace, Mutation::DeletePage { page: page.clone() }).unwrap();
    assert!(table_id_of(&mut workspace, "Habits").is_none());
    workspace
        .undo(&owner())
        .unwrap()
        .expect("the deletion is undoable");
    assert!(table_id_of(&mut workspace, "Habits").is_some());
    assert_eq!(
        query_value(&mut workspace, &page, &app, "open"),
        json!(["Run"])
    );
}

#[test]
fn a_view_of_an_app_on_another_page_shows_the_same_app_and_either_view_changes_its_data() {
    let (mut workspace, area, page) = app_workspace();
    let other = common::page(&mut workspace, &area, "Other");
    let (app, _) = create_app(&mut workspace, &page, HABITS);
    let Created::Block { block, view } = created(
        &mut workspace,
        Mutation::AddAppView {
            page: other.clone(),
            after: None,
            app: app.clone(),
            title: "Habits".into(),
        },
    ) else {
        panic!("a View of the App")
    };
    assert_eq!(block, app);
    assert!(
        workspace
            .views(&other, 0, usize::MAX)
            .unwrap()
            .iter()
            .any(|shown| shown.id == view && shown.block == app && shown.kind == BlockKind::App)
    );
    workspace
        .run_action(
            &page,
            &app,
            &owner_call(),
            "addHabit",
            json!({"name": "Run"}),
        )
        .unwrap();
    workspace
        .run_action(
            &other,
            &app,
            &owner_call(),
            "addHabit",
            json!({"name": "Swim"}),
        )
        .unwrap();
    assert_eq!(
        query_value(&mut workspace, &page, &app, "open"),
        json!(["Run", "Swim"])
    );
    assert_eq!(
        query_value(&mut workspace, &other, &app, "open"),
        json!(["Run", "Swim"])
    );
}

#[test]
fn the_last_view_of_an_app_deletes_it_with_its_tables_and_undo_restores_both() {
    let (mut workspace, area, page) = app_workspace();
    let other = common::page(&mut workspace, &area, "Other");
    let (app, view) = create_app(&mut workspace, &page, HABITS);
    workspace
        .run_action(
            &page,
            &app,
            &owner_call(),
            "addHabit",
            json!({"name": "Run"}),
        )
        .unwrap();
    let Created::Block {
        view: shown_on_other,
        ..
    } = created(
        &mut workspace,
        Mutation::AddAppView {
            page: other.clone(),
            after: None,
            app: app.clone(),
            title: "Habits".into(),
        },
    )
    else {
        panic!("a View of the App")
    };
    apply(
        &mut workspace,
        Mutation::RemoveView {
            page: page.clone(),
            view,
        },
    )
    .unwrap();
    assert!(table_id_of(&mut workspace, "Habits").is_some());
    assert_eq!(
        query_value(&mut workspace, &other, &app, "open"),
        json!(["Run"])
    );

    apply(
        &mut workspace,
        Mutation::RemoveView {
            page: other.clone(),
            view: shown_on_other,
        },
    )
    .unwrap();
    assert!(table_id_of(&mut workspace, "Habits").is_none());
    assert!(workspace.apps().unwrap().is_empty());

    workspace
        .undo(&owner())
        .unwrap()
        .expect("the deletion is undoable");
    assert!(table_id_of(&mut workspace, "Habits").is_some());
    assert_eq!(
        query_value(&mut workspace, &other, &app, "open"),
        json!(["Run"])
    );
    assert_eq!(workspace.apps().unwrap().len(), 1);
}

#[test]
fn deleting_an_app_for_good_leaves_nothing_of_it_in_the_store() {
    let (mut workspace, _, page) = app_workspace();
    let (app, view) = create_app(&mut workspace, &page, HABITS);
    workspace
        .run_action(
            &page,
            &app,
            &owner_call(),
            "addHabit",
            json!({"name": "Zebra"}),
        )
        .unwrap();
    draft_file(
        &mut workspace,
        &page,
        &app,
        "notes.ts",
        "export const note = \"pelican\";\n",
    );
    apply_draft(&mut workspace, &page, &app, 2, "Adds notes", false).unwrap();
    let habits = table_id(&mut workspace, "Habits");
    assert_eq!(
        workspace
            .purge(&owner(), &Purge::App(app.clone()))
            .unwrap_err(),
        Error::NotFound
    );
    apply(
        &mut workspace,
        Mutation::RemoveViews {
            page,
            first: view.clone(),
            last: view,
        },
    )
    .unwrap();
    workspace.purge(&owner(), &Purge::App(app.clone())).unwrap();
    let mut store = workspace.into_store();
    assert!(store.chunks(&Document::App(app)).unwrap().is_empty());
    assert!(store.chunks(&Document::Table(habits)).unwrap().is_empty());
    let kept = serde_json::to_string(&store.history(None, 100).unwrap()).unwrap();
    assert!(!kept.contains("Zebra") && !kept.contains("pelican"));
}

#[test]
fn duplicating_an_app_block_copies_its_files_and_its_tables_into_a_new_app() {
    let (mut workspace, _, page) = app_workspace();
    let (app, view) = create_app(&mut workspace, &page, HABITS);
    workspace
        .run_action(
            &page,
            &app,
            &owner_call(),
            "addHabit",
            json!({"name": "Run"}),
        )
        .unwrap();
    let shown = workspace.views(&page, 0, usize::MAX).unwrap()[0].id.clone();
    let Created::Block { block: copy, .. } = created(
        &mut workspace,
        Mutation::CopyBlock {
            page: page.clone(),
            after: Some(view),
            source: page.clone(),
            view: shown,
        },
    ) else {
        panic!("a copied App Block")
    };
    assert_ne!(copy, app);
    assert_eq!(
        workspace.app(&page, &copy).unwrap().files,
        workspace.app(&page, &app).unwrap().files
    );
    assert_eq!(
        query_value(&mut workspace, &page, &copy, "open"),
        json!(["Run"])
    );
    workspace
        .run_action(
            &page,
            &copy,
            &owner_call(),
            "addHabit",
            json!({"name": "Swim"}),
        )
        .unwrap();
    assert_eq!(
        query_value(&mut workspace, &page, &app, "open"),
        json!(["Run"])
    );
    assert_eq!(
        query_value(&mut workspace, &page, &copy, "open"),
        json!(["Run", "Swim"])
    );
    assert_eq!(
        workspace
            .tables()
            .unwrap()
            .iter()
            .filter(|table| table.name == "Habits")
            .count(),
        2
    );
    assert_eq!(
        versions_of(&mut workspace, &page, &copy),
        [(1, "First version".to_owned(), true)]
    );
}

#[test]
fn a_change_touches_a_query_read_set_only_through_the_tables_it_read() {
    let (mut workspace, _, page) = app_workspace();
    let (app, _) = create_app(&mut workspace, &page, HABITS);
    let (other, _) = table(&mut workspace, &page, "Other");
    let habits = table_id(&mut workspace, "Habits");
    let run = workspace
        .run_query(&page, &app, &owner_call(), "open")
        .unwrap();
    assert_eq!(run.reads, vec![habits.clone()]);
    assert!(read_set_touched(
        &run.reads,
        &[Changed::Table(habits.clone())]
    ));
    assert!(!read_set_touched(&run.reads, &[Changed::Table(other)]));
    let added = workspace
        .run_action(
            &page,
            &app,
            &owner_call(),
            "addHabit",
            json!({"name": "Run"}),
        )
        .unwrap()
        .applied
        .expect("the action changed data");
    assert!(read_set_touched(&run.reads, &added.changed));
}

#[test]
fn an_app_holds_at_most_one_mebibyte_of_files() {
    let (mut workspace, _, page) = app_workspace();
    let padding = " ".repeat(MAX_APP_BYTES - HABITS.len());
    let fitting = format!("{HABITS}{padding}");
    assert_eq!(fitting.len(), MAX_APP_BYTES);
    create_app(&mut workspace, &page, &fitting);
    let oversize = format!("{fitting} ");
    let error = apply(
        &mut workspace,
        Mutation::CreateApp {
            page: page.clone(),
            after: None,
            name: String::new(),
            entry: "app.ts".into(),
            files: sources(&oversize),
        },
    )
    .unwrap_err();
    assert_eq!(
        error,
        Error::Limit(Limit {
            name: "MAX_APP_BYTES",
            value: MAX_APP_BYTES
        })
    );
}

fn role_of(call: &AppCall) -> RoleId {
    match &call.permission {
        Permission::Role(role) => role.clone(),
        Permission::Owner | Permission::Agent { .. } => panic!("a Role"),
    }
}

#[test]
fn an_app_table_follows_area_grants_and_an_app_grant_writes_it_only_through_an_action() {
    let (mut workspace, area, page) = app_workspace();
    let (app, _) = create_app(&mut workspace, &page, HABITS);
    let habits = table_id(&mut workspace, "Habits");
    let (tasks, _) = table(&mut workspace, &page, "Tasks");
    let by_area = role_call(
        &mut workspace,
        vec![Grant {
            target: Target::Area(area),
            allows: allow(true, true),
        }],
    );
    let by_app = role_call(
        &mut workspace,
        vec![Grant {
            target: Target::App {
                app: app.clone(),
                actions: None,
            },
            allows: allow(true, true),
        }],
    );
    assert!(workspace.allows(&role_of(&by_area), &habits).unwrap().apply);
    assert!(!workspace.allows(&role_of(&by_app), &habits).unwrap().apply);

    let Created::Automation(mirror) = created(
        &mut workspace,
        Mutation::CreateAutomation {
            setup: Box::new(AutomationSetup {
                name: "Mirror".into(),
                trigger: Some(Trigger::RowAdded(tasks.clone())),
                conditions: Vec::new(),
                steps: vec![Step::AddRow {
                    table: habits.clone(),
                    cells: Vec::new(),
                }],
            }),
        },
    ) else {
        panic!("an Automation")
    };
    apply(
        &mut workspace,
        Mutation::SetAutomationRole {
            automation: mirror,
            role: role_of(&by_area),
        },
    )
    .unwrap();
    let ran = apply(
        &mut workspace,
        Mutation::AddRow {
            block: tasks,
            place: Place::Last,
            cells: Vec::new(),
        },
    )
    .unwrap()
    .ran;
    assert!(ran[0].outcome.is_ok(), "{:?}", ran[0].outcome);
    assert_eq!(workspace.rows(&habits, &all()).unwrap().rows.len(), 1);

    workspace
        .run_action(&page, &app, &by_app, "addHabit", json!({"name": "a"}))
        .unwrap();
    assert_eq!(workspace.rows(&habits, &all()).unwrap().rows.len(), 2);
}

#[test]
fn an_action_a_person_runs_starts_the_automations_of_its_change_and_an_automation_run_starts_none()
{
    let (mut workspace, _, page) = app_workspace();
    let (app, _) = create_app(&mut workspace, &page, HABITS);
    let habits = table_id(&mut workspace, "Habits");
    let (tasks, _) = table(&mut workspace, &page, "Tasks");
    created(
        &mut workspace,
        Mutation::CreateAutomation {
            setup: Box::new(AutomationSetup {
                name: "Mirror".into(),
                trigger: Some(Trigger::RowAdded(habits.clone())),
                conditions: Vec::new(),
                steps: vec![Step::AddRow {
                    table: tasks.clone(),
                    cells: Vec::new(),
                }],
            }),
        },
    );
    let Created::Automation(chained) = created(
        &mut workspace,
        Mutation::CreateAutomation {
            setup: Box::new(AutomationSetup {
                name: "Chained".into(),
                trigger: Some(Trigger::RowAdded(tasks.clone())),
                conditions: Vec::new(),
                steps: vec![Step::Notify {
                    message: "chained".into(),
                }],
            }),
        },
    ) else {
        panic!("an Automation")
    };

    let applied = workspace
        .run_action(
            &page,
            &app,
            &owner_call(),
            "addHabit",
            json!({"name": "Run"}),
        )
        .unwrap()
        .applied
        .expect("the action changed data");
    assert_eq!(applied.ran.len(), 1);
    assert!(
        applied.ran[0].outcome.is_ok(),
        "{:?}",
        applied.ran[0].outcome
    );
    assert_eq!(workspace.rows(&tasks, &all()).unwrap().rows.len(), 1);
    let chained_runs = workspace
        .automations()
        .unwrap()
        .into_iter()
        .find(|automation| automation.id == chained)
        .unwrap()
        .last;
    assert!(chained_runs.is_none());
}

const CONNECTED: &str = r#"import { app, query, connection } from "liquid:app";

export default app({
  connections: { workouts: connection() },
  queries: {
    count: query((db) => db.table("workouts").list().length),
  },
  actions: {},
});
"#;

#[test]
fn an_app_reaches_a_connected_table_by_its_alias_and_a_rename_keeps_the_binding() {
    let (mut workspace, _, page) = app_workspace();
    let (app, _) = create_app(&mut workspace, &page, CONNECTED);
    let (workouts, _) = table(&mut workspace, &page, "Workouts");
    apply(
        &mut workspace,
        Mutation::AddRow {
            block: workouts.clone(),
            place: Place::Last,
            cells: Vec::new(),
        },
    )
    .unwrap();
    let message = app_error(workspace.run_query(&page, &app, &owner_call(), "count"));
    assert!(message.contains("workouts"), "{message}");

    apply(
        &mut workspace,
        Mutation::BindAppConnection {
            page: page.clone(),
            block: app.clone(),
            alias: "workouts".into(),
            table: workouts.clone(),
        },
    )
    .unwrap();
    assert_eq!(query_value(&mut workspace, &page, &app, "count"), json!(1));
    apply(
        &mut workspace,
        Mutation::RenameDatabase {
            block: workouts,
            name: "Sessions".into(),
        },
    )
    .unwrap();
    assert_eq!(query_value(&mut workspace, &page, &app, "count"), json!(1));

    let sessions = table_id(&mut workspace, "Sessions");
    let unknown = apply(
        &mut workspace,
        Mutation::BindAppConnection {
            page: page.clone(),
            block: app.clone(),
            alias: "tasks".into(),
            table: sessions,
        },
    );
    assert!(app_error(unknown).contains("tasks"));

    apply(
        &mut workspace,
        Mutation::UnbindAppConnection {
            page: page.clone(),
            block: app.clone(),
            alias: "workouts".into(),
        },
    )
    .unwrap();
    let message = app_error(workspace.run_query(&page, &app, &owner_call(), "count"));
    assert!(message.contains("workouts"), "{message}");
}

fn draft_file(workspace: &mut Workspace, page: &PageId, app: &BlockId, path: &str, text: &str) {
    apply(
        workspace,
        Mutation::SetAppDraftFile {
            page: page.clone(),
            block: app.clone(),
            path: path.into(),
            text: text.into(),
        },
    )
    .unwrap();
}

fn apply_draft(
    workspace: &mut Workspace,
    page: &PageId,
    app: &BlockId,
    number: u32,
    summary: &str,
    confirm: bool,
) -> Result<liquid_core::Applied, Error> {
    if !summary.is_empty() {
        match apply(
            workspace,
            Mutation::SetAppDraftSummary {
                page: page.clone(),
                block: app.clone(),
                summary: summary.into(),
            },
        ) {
            Ok(_) | Err(Error::NoChange) => {}
            Err(error) => panic!("{error:?}"),
        }
    }
    match apply(
        workspace,
        Mutation::SetAppDraftCheck {
            page: page.clone(),
            block: app.clone(),
            summary: "Checked".into(),
        },
    ) {
        Ok(_) | Err(Error::NoChange) => {}
        Err(error) => panic!("{error:?}"),
    }
    apply(
        workspace,
        Mutation::ApplyAppDraft {
            page: page.clone(),
            block: app.clone(),
            number,
            confirm,
        },
    )
}

#[test]
fn a_draft_applies_only_once_a_check_is_recorded_on_it() {
    let (mut workspace, _, page) = app_workspace();
    let (app, _) = create_app(&mut workspace, &page, HABITS);
    draft_file(
        &mut workspace,
        &page,
        &app,
        "app.ts",
        &HABITS.replace("\"hi\"", "\"hey\""),
    );
    let refused = apply(
        &mut workspace,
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
    assert_eq!(hello_of(&mut workspace, &page, &app), json!("hi"));

    apply(
        &mut workspace,
        Mutation::SetAppDraftCheck {
            page: page.clone(),
            block: app.clone(),
            summary: "Checked".into(),
        },
    )
    .unwrap();
    apply(
        &mut workspace,
        Mutation::ApplyAppDraft {
            page: page.clone(),
            block: app.clone(),
            number: 2,
            confirm: false,
        },
    )
    .unwrap();
    assert_eq!(hello_of(&mut workspace, &page, &app), json!("hey"));
}

fn restore_version(
    workspace: &mut Workspace,
    page: &PageId,
    app: &BlockId,
    number: u32,
    confirm: bool,
) -> Result<liquid_core::Applied, Error> {
    apply(
        workspace,
        Mutation::RestoreAppVersion {
            page: page.clone(),
            block: app.clone(),
            number,
            confirm,
        },
    )
}

fn hello_of(workspace: &mut Workspace, page: &PageId, app: &BlockId) -> Value {
    workspace
        .run_action(page, app, &owner_call(), "hello", json!({}))
        .unwrap()
        .value
}

fn versions_of(
    workspace: &mut Workspace,
    page: &PageId,
    app: &BlockId,
) -> Vec<(u32, String, bool)> {
    workspace
        .app_summary(page, app)
        .unwrap()
        .versions
        .into_iter()
        .map(|version| (version.number, version.summary, version.in_use))
        .collect()
}

#[test]
fn an_applied_draft_is_v2_and_undo_returns_to_v1() {
    let (mut workspace, _, page) = app_workspace();
    let (app, _) = create_app(&mut workspace, &page, HABITS);
    assert_eq!(
        versions_of(&mut workspace, &page, &app),
        [(1, "First version".to_owned(), true)]
    );

    draft_file(
        &mut workspace,
        &page,
        &app,
        "app.ts",
        &HABITS.replace("\"hi\"", "\"hey\""),
    );
    assert_eq!(hello_of(&mut workspace, &page, &app), json!("hi"));
    let wrong = apply_draft(&mut workspace, &page, &app, 3, "Says hey", false);
    assert!(app_error(wrong).contains("v2"));

    apply_draft(&mut workspace, &page, &app, 2, "Says hey", false).unwrap();
    assert_eq!(hello_of(&mut workspace, &page, &app), json!("hey"));
    assert_eq!(
        versions_of(&mut workspace, &page, &app),
        [
            (1, "First version".to_owned(), false),
            (2, "Says hey".to_owned(), true)
        ]
    );
    assert!(workspace.app_summary(&page, &app).unwrap().draft.is_none());

    workspace.undo(&owner()).unwrap();
    assert_eq!(hello_of(&mut workspace, &page, &app), json!("hi"));
    assert_eq!(
        versions_of(&mut workspace, &page, &app),
        [(1, "First version".to_owned(), true)]
    );
    assert!(workspace.app_summary(&page, &app).unwrap().draft.is_some());
}

#[test]
fn restoring_v1_after_v2_keeps_the_data_and_marks_v1_in_use() {
    let (mut workspace, _, page) = app_workspace();
    let (app, _) = create_app(&mut workspace, &page, HABITS);
    workspace
        .run_action(
            &page,
            &app,
            &owner_call(),
            "addHabit",
            json!({"name": "Run"}),
        )
        .unwrap();
    draft_file(
        &mut workspace,
        &page,
        &app,
        "app.ts",
        &HABITS.replace("\"hi\"", "\"hey\""),
    );
    apply_draft(&mut workspace, &page, &app, 2, "Says hey", false).unwrap();

    restore_version(&mut workspace, &page, &app, 1, false).unwrap();
    assert_eq!(hello_of(&mut workspace, &page, &app), json!("hi"));
    assert_eq!(
        query_value(&mut workspace, &page, &app, "open"),
        json!(["Run"])
    );
    assert_eq!(
        versions_of(&mut workspace, &page, &app),
        [
            (1, "First version".to_owned(), true),
            (2, "Says hey".to_owned(), false)
        ]
    );
}

#[test]
fn a_draft_edit_clears_its_check() {
    let (mut workspace, _, page) = app_workspace();
    let (app, _) = create_app(&mut workspace, &page, HABITS);
    draft_file(&mut workspace, &page, &app, "app.ts", HABITS);
    apply(
        &mut workspace,
        Mutation::SetAppDraftCheck {
            page: page.clone(),
            block: app.clone(),
            summary: "built, 1 action passed on test data".into(),
        },
    )
    .unwrap();
    let checked = workspace.app_summary(&page, &app).unwrap().draft.unwrap();
    assert_eq!(
        checked.check.as_deref(),
        Some("built, 1 action passed on test data")
    );

    draft_file(
        &mut workspace,
        &page,
        &app,
        "app.ts",
        &HABITS.replace("\"hi\"", "\"yo\""),
    );
    let edited = workspace.app_summary(&page, &app).unwrap().draft.unwrap();
    assert_eq!(edited.check, None);
}

#[test]
fn a_draft_that_drops_stored_data_is_refused_until_confirmed() {
    let (mut workspace, _, page) = app_workspace();
    let (app, _) = create_app(&mut workspace, &page, HABITS);
    workspace
        .run_action(
            &page,
            &app,
            &owner_call(),
            "addHabit",
            json!({"name": "Run"}),
        )
        .unwrap();

    draft_file(&mut workspace, &page, &app, "app.ts", NAMES_ONLY);
    let message = app_error(apply_draft(
        &mut workspace,
        &page,
        &app,
        2,
        "Drops done",
        false,
    ));
    assert!(message.contains("done"), "{message}");
    assert_eq!(
        query_value(&mut workspace, &page, &app, "open"),
        json!(["Run"])
    );
    assert_eq!(versions_of(&mut workspace, &page, &app).len(), 1);

    apply_draft(&mut workspace, &page, &app, 2, "Drops done", true).unwrap();
    assert_eq!(
        query_value(&mut workspace, &page, &app, "names"),
        json!([["name"]])
    );

    draft_file(&mut workspace, &page, &app, "app.ts", NO_TABLES);
    let message = app_error(apply_draft(
        &mut workspace,
        &page,
        &app,
        3,
        "No tables",
        false,
    ));
    assert!(message.contains("Habits"), "{message}");
    assert!(table_id_of(&mut workspace, "Habits").is_some());

    apply_draft(&mut workspace, &page, &app, 3, "No tables", true).unwrap();
    assert!(table_id_of(&mut workspace, "Habits").is_none());
}

#[test]
fn a_draft_names_each_changed_and_added_file_with_its_lines() {
    let (mut workspace, _, page) = app_workspace();
    let (app, _) = create_app(&mut workspace, &page, HABITS);
    draft_file(
        &mut workspace,
        &page,
        &app,
        "app.ts",
        &HABITS.replace("\"hi\"", "\"hey\""),
    );
    draft_file(
        &mut workspace,
        &page,
        &app,
        "notes.ts",
        "export const notes = 1;",
    );
    let draft = workspace.app_summary(&page, &app).unwrap().draft.unwrap();
    let changed = draft
        .changes
        .iter()
        .find(|change| change.path == "app.ts")
        .unwrap();
    assert_eq!(changed.kind, liquid_core::ChangeKind::Changed);
    assert!(changed.patch.starts_with("@@ "), "{}", changed.patch);
    assert!(
        changed.patch.lines().any(|line| line
            == "-    hello: action({ description: \"Say hi\", args: {} }, () => \"hi\"),")
    );
    assert!(
        changed.patch.lines().any(|line| line
            == "+    hello: action({ description: \"Say hi\", args: {} }, () => \"hey\"),")
    );
    let added = draft
        .changes
        .iter()
        .find(|change| change.path == "notes.ts")
        .unwrap();
    assert_eq!(added.kind, liquid_core::ChangeKind::Added);
    assert_eq!(
        added.patch,
        "@@ -0,0 +1,1 @@\n+export const notes = 1;\n\\ No newline at end of file\n"
    );
}

#[test]
fn an_applied_draft_keeps_its_summary_or_names_the_files_it_changed() {
    let (mut workspace, _, page) = app_workspace();
    let (app, _) = create_app(&mut workspace, &page, HABITS);
    draft_file(
        &mut workspace,
        &page,
        &app,
        "app.ts",
        &HABITS.replace("\"hi\"", "\"hey\""),
    );
    draft_file(
        &mut workspace,
        &page,
        &app,
        "notes.ts",
        "export const notes = 1;",
    );
    apply_draft(&mut workspace, &page, &app, 2, "", false).unwrap();
    draft_file(
        &mut workspace,
        &page,
        &app,
        "app.ts",
        &HABITS.replace("\"hi\"", "\"yo\""),
    );
    apply_draft(&mut workspace, &page, &app, 3, "", false).unwrap();
    draft_file(
        &mut workspace,
        &page,
        &app,
        "app.ts",
        &HABITS.replace("\"hi\"", "\"sup\""),
    );
    apply_draft(&mut workspace, &page, &app, 4, "Says sup", false).unwrap();
    assert_eq!(
        versions_of(&mut workspace, &page, &app),
        [
            (1, "First version".to_owned(), false),
            (2, "Changed 2 files".to_owned(), false),
            (3, "Changed app.ts".to_owned(), false),
            (4, "Says sup".to_owned(), true)
        ]
    );
}

#[test]
fn history_names_the_applied_and_restored_versions() {
    let (mut workspace, _, page) = app_workspace();
    let (app, _) = create_app(&mut workspace, &page, HABITS);
    draft_file(
        &mut workspace,
        &page,
        &app,
        "app.ts",
        &HABITS.replace("\"hi\"", "\"hey\""),
    );
    apply_draft(&mut workspace, &page, &app, 2, "Says hey", false).unwrap();
    restore_version(&mut workspace, &page, &app, 1, false).unwrap();

    let titles: Vec<String> = workspace
        .entries(&EntryQuery {
            page: Some(page.clone()),
            actor: None,
            origin: None,
            before: None,
            block: None,
            limit: 10,
        })
        .unwrap()
        .entries
        .into_iter()
        .map(|entry| entry.title)
        .collect();
    assert!(titles.contains(&"Applied v2".to_owned()), "{titles:?}");
    assert!(titles.contains(&"Restored v1".to_owned()), "{titles:?}");
}

#[test]
fn only_the_page_owner_changes_an_app_draft() {
    let (mut workspace, _, page) = app_workspace();
    let (app, _) = create_app(&mut workspace, &page, HABITS);
    let refused = workspace.apply(Request {
        actor: Actor::Person(PersonId::new("maria")),
        origin: Origin::Api,
        mutation: Mutation::SetAppDraftFile {
            page: page.clone(),
            block: app.clone(),
            path: "app.ts".into(),
            text: NO_TABLES.into(),
        },
    });
    assert_eq!(refused.unwrap_err(), Error::NotAllowed);
    assert!(workspace.app_summary(&page, &app).unwrap().draft.is_none());
}

const SPIN: &str = r#"import { app, query } from "liquid:app";

export default app({
  tables: {},
  queries: {
    spin: query(() => { while (true) {} }),
    ping: query(() => "pong"),
  },
  actions: {},
});
"#;

#[test]
fn a_call_that_hits_a_limit_leaves_the_next_call_working() {
    let (mut workspace, _, page) = app_workspace();
    let (app, _) = create_app(&mut workspace, &page, SPIN);
    let message = app_error(workspace.run_query(&page, &app, &owner_call(), "spin"));
    assert!(message.contains("CPU time"), "{message}");
    assert_eq!(
        query_value(&mut workspace, &page, &app, "ping"),
        json!("pong")
    );
}

#[test]
fn a_connection_alias_may_not_name_one_of_the_apps_tables() {
    let (mut workspace, _, page) = app_workspace();
    let source = HABITS.replace(
        "connections: { tasks: connection() }",
        "connections: { Habits: connection() }",
    );
    let message = app_error(apply(
        &mut workspace,
        Mutation::CreateApp {
            page: page.clone(),
            after: None,
            name: String::new(),
            entry: "app.ts".into(),
            files: sources(&source),
        },
    ));
    assert!(message.contains("Habits"), "{message}");
}

const FORMULA: &str = r#"import { app, query, action, table, text, formula } from "liquid:app";

const habits = table("Habits", { name: text(), double: formula("2 * 2") });

export default app({
  tables: { habits },
  queries: {
    probe: query((db) => {
      const habits_table = db.table(habits);
      const listed = habits_table.list()[0];
      return { listed: listed.fields.double, fetched: habits_table.get(listed.id).fields.double };
    }),
  },
  actions: {
    add: action({ description: "Add a habit", args: {} }, (db) => { db.table(habits).insert({ name: "a" }); return "added"; }),
  },
});
"#;

#[test]
fn a_single_row_read_carries_the_same_formula_value_as_a_listing() {
    let (mut workspace, _, page) = app_workspace();
    let (app, _) = create_app(&mut workspace, &page, FORMULA);
    workspace
        .run_action(&page, &app, &owner_call(), "add", json!({}))
        .unwrap();
    let value = query_value(&mut workspace, &page, &app, "probe");
    assert_eq!(value["listed"].as_f64(), Some(4.0), "{value}");
    assert_eq!(value["fetched"], value["listed"], "{value}");
}

fn listed_names(workspace: &mut Workspace) -> Vec<String> {
    workspace
        .apps()
        .unwrap()
        .into_iter()
        .map(|app| app.name)
        .collect()
}

#[test]
fn apps_are_listed_without_loading_their_pages() {
    let (mut workspace, _, page) = app_workspace();
    let (app, _) = create_app(&mut workspace, &page, HABITS);
    workspace.close_page(&page);
    let listed = workspace.apps().unwrap();
    assert_eq!(
        (listed.len(), &listed[0].id, &listed[0].page),
        (1, &app, &page)
    );
    assert!(
        !workspace.is_loaded(&page),
        "listing the Apps loads no Page"
    );
}

#[test]
fn the_app_listing_follows_a_rename_a_deletion_and_undo() {
    let (mut workspace, _, page) = app_workspace();
    let (_, view) = create_app(&mut workspace, &page, HABITS);
    apply(
        &mut workspace,
        Mutation::RenameView {
            page: page.clone(),
            view: view.clone(),
            title: "Habit tracker".into(),
        },
    )
    .unwrap();
    assert_eq!(listed_names(&mut workspace), ["Habit tracker"]);
    apply(
        &mut workspace,
        Mutation::RemoveViews {
            page: page.clone(),
            first: view.clone(),
            last: view,
        },
    )
    .unwrap();
    assert!(listed_names(&mut workspace).is_empty());
    workspace
        .undo(&owner())
        .unwrap()
        .expect("the deletion is undoable");
    assert_eq!(listed_names(&mut workspace), ["Habit tracker"]);
}

#[test]
fn restoring_a_page_restores_the_tables_its_apps_deleted_with_it() {
    let (mut workspace, _, page) = app_workspace();
    let (app, view) = create_app(&mut workspace, &page, HABITS);
    let added = workspace
        .run_action(
            &page,
            &app,
            &owner_call(),
            "addHabit",
            json!({"name": "Run"}),
        )
        .unwrap();
    let kept = added.applied.expect("the action applies").action;
    apply(
        &mut workspace,
        Mutation::RemoveViews {
            page: page.clone(),
            first: view.clone(),
            last: view,
        },
    )
    .unwrap();
    assert!(table_id_of(&mut workspace, "Habits").is_none());
    workspace
        .restore(&owner(), &page, &kept)
        .expect("the Page restores");
    assert!(table_id_of(&mut workspace, "Habits").is_some());
    assert_eq!(
        workspace
            .apps()
            .unwrap()
            .iter()
            .map(|app| &app.page)
            .collect::<Vec<_>>(),
        [&page]
    );
    assert_eq!(
        query_value(&mut workspace, &page, &app, "open"),
        json!(["Run"])
    );
}

#[test]
fn a_copied_page_shows_the_same_app_as_a_copied_table_view_shows_the_same_table() {
    let (mut workspace, _, page) = app_workspace();
    let (app, _) = create_app(&mut workspace, &page, HABITS);
    let Some(Created::Page(copy)) = apply(
        &mut workspace,
        Mutation::DuplicatePage {
            page: page.clone(),
            template: false,
        },
    )
    .unwrap()
    .created
    else {
        panic!("a copied Page")
    };
    assert_eq!(workspace.apps().unwrap().len(), 1);
    assert!(
        workspace
            .views(&copy, 0, usize::MAX)
            .unwrap()
            .iter()
            .any(|view| view.block == app && view.kind == BlockKind::App)
    );
    workspace
        .run_action(
            &copy,
            &app,
            &owner_call(),
            "addHabit",
            json!({"name": "Run"}),
        )
        .unwrap();
    assert_eq!(
        query_value(&mut workspace, &page, &app, "open"),
        json!(["Run"])
    );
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

fn agent_call(workspace: &mut Workspace, sensitive: Vec<Sensitive>, app: &BlockId) -> AppCall {
    let Created::Role(role) = created(
        workspace,
        Mutation::CreateRole {
            setup: RoleSetup {
                name: "Scribe's role".into(),
                grants: vec![Grant {
                    target: Target::App {
                        app: app.clone(),
                        actions: None,
                    },
                    allows: allow(true, true),
                }],
                sensitive,
            },
        },
    ) else {
        panic!("a Role")
    };
    AppCall {
        actor: Actor::Agent {
            profile: AgentProfileId::new("scribe"),
            for_person: PersonId::new("benni"),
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

fn listed_ids(workspace: &mut Workspace, page: &PageId, app: &BlockId) -> Vec<Value> {
    query_value(workspace, page, app, "ids")
        .as_array()
        .unwrap()
        .clone()
}

fn held_proposal(applied: Option<liquid_core::Applied>) -> liquid_core::ProposalId {
    match applied.and_then(|applied| applied.created) {
        Some(Created::Proposal(proposal)) => proposal,
        other => panic!("a held Proposal, got {other:?}"),
    }
}

#[test]
fn an_agent_action_that_deletes_a_row_is_held_as_one_proposal_until_approved_and_undo_restores_it()
{
    let (mut workspace, _, page) = app_workspace();
    let (app, _) = create_app(&mut workspace, &page, LIST);
    workspace
        .run_action(&page, &app, &owner_call(), "add", json!({"name": "Mug"}))
        .unwrap();
    let id = listed_ids(&mut workspace, &page, &app)[0].clone();
    let scribe = agent_call(&mut workspace, vec![Sensitive::Deletion], &app);

    let run = workspace
        .run_action(&page, &app, &scribe, "remove", json!({"id": id.clone()}))
        .unwrap();
    let proposal = held_proposal(run.applied);
    assert_eq!(
        listed_ids(&mut workspace, &page, &app),
        std::slice::from_ref(&id)
    );
    let listed = workspace.proposals().unwrap();
    assert_eq!(listed.len(), 1);
    assert!(
        listed[0].description.starts_with("Run remove of "),
        "{}",
        listed[0].description
    );

    workspace
        .approve(&owner(), &Permission::Owner, &proposal)
        .unwrap();
    assert!(listed_ids(&mut workspace, &page, &app).is_empty());
    assert!(workspace.proposals().unwrap().is_empty());

    workspace
        .undo(&owner())
        .unwrap()
        .expect("the approved action is undoable");
    assert_eq!(listed_ids(&mut workspace, &page, &app), [id]);
}

#[test]
fn denying_a_held_agent_action_leaves_its_data_as_it_was() {
    let (mut workspace, _, page) = app_workspace();
    let (app, _) = create_app(&mut workspace, &page, LIST);
    workspace
        .run_action(&page, &app, &owner_call(), "add", json!({"name": "Mug"}))
        .unwrap();
    let id = listed_ids(&mut workspace, &page, &app)[0].clone();
    let scribe = agent_call(&mut workspace, vec![Sensitive::Deletion], &app);
    let run = workspace
        .run_action(&page, &app, &scribe, "remove", json!({"id": id.clone()}))
        .unwrap();
    let proposal = held_proposal(run.applied);
    workspace
        .deny(&owner(), &Permission::Owner, &proposal)
        .unwrap();
    assert_eq!(listed_ids(&mut workspace, &page, &app), [id]);
    assert!(workspace.proposals().unwrap().is_empty());
}

#[test]
fn an_agent_action_without_a_sensitive_change_applies_at_once() {
    let (mut workspace, _, page) = app_workspace();
    let (app, _) = create_app(&mut workspace, &page, LIST);
    workspace
        .run_action(&page, &app, &owner_call(), "add", json!({"name": "Mug"}))
        .unwrap();
    let id = listed_ids(&mut workspace, &page, &app)[0].clone();
    let scribe = agent_call(&mut workspace, Vec::new(), &app);
    let run = workspace
        .run_action(&page, &app, &scribe, "remove", json!({"id": id}))
        .unwrap();
    assert!(run.applied.is_some_and(|applied| applied.created.is_none()));
    assert!(listed_ids(&mut workspace, &page, &app).is_empty());
    assert!(workspace.proposals().unwrap().is_empty());
}

#[test]
fn one_proposal_holds_every_write_of_an_agent_action_and_approval_applies_them_together() {
    let (mut workspace, _, page) = app_workspace();
    let (app, _) = create_app(&mut workspace, &page, LIST);
    let scribe = agent_call(&mut workspace, vec![Sensitive::Deletion], &app);
    let run = workspace
        .run_action(&page, &app, &scribe, "addRemove", json!({"name": "Mug"}))
        .unwrap();
    let proposal = held_proposal(run.applied);
    assert!(listed_ids(&mut workspace, &page, &app).is_empty());
    assert_eq!(workspace.proposals().unwrap().len(), 1);
    let before = workspace.history(None, 200).unwrap().len();
    workspace
        .approve(&owner(), &Permission::Owner, &proposal)
        .unwrap();
    assert!(listed_ids(&mut workspace, &page, &app).is_empty());
    assert_eq!(workspace.history(None, 200).unwrap().len(), before + 1);
}

const TASKS: &str = r#"import { app, query, connection } from "liquid:app";

export default app({
  connections: { tasks: connection() },
  queries: {
    byTitle: query((db) => db.table("tasks").list({ sort: { field: "title" } }).length),
    sorted: query((db) => db.table("tasks").list({ sort: { field: "Total" } }).length),
    filtered: query((db) => db.table("tasks").list({ filter: { Total: 1 } }).length),
  },
});
"#;

#[test]
fn a_sort_or_filter_on_a_field_the_caller_cannot_read_is_refused_in_an_app() {
    let (mut workspace, area, page) = app_workspace();
    let Created::Table(secret) = created(
        &mut workspace,
        Mutation::CreateTable {
            area: area.clone(),
            name: "Secret".into(),
        },
    ) else {
        panic!("a Table")
    };
    let amount = field(&mut workspace, &secret, "Amount", FieldKind::Number);
    let (app, _) = create_app(&mut workspace, &page, TASKS);
    let (tasks, _) = table(&mut workspace, &page, "Tasks");
    field(&mut workspace, &tasks, "title", FieldKind::Text);
    let total = field(&mut workspace, &tasks, "Total", FieldKind::Formula);
    apply(
        &mut workspace,
        Mutation::SetFieldFormula {
            block: tasks.clone(),
            field: total,
            formula: format!("SUM({{{secret}.{amount}}})"),
        },
    )
    .unwrap();
    apply(
        &mut workspace,
        Mutation::BindAppConnection {
            page: page.clone(),
            block: app.clone(),
            alias: "tasks".into(),
            table: tasks.clone(),
        },
    )
    .unwrap();
    let reader = role_call(
        &mut workspace,
        vec![
            Grant {
                target: Target::App {
                    app: app.clone(),
                    actions: None,
                },
                allows: allow(true, false),
            },
            Grant {
                target: Target::Table(tasks.clone()),
                allows: allow(true, false),
            },
        ],
    );
    for query in ["sorted", "filtered"] {
        let message = app_error(workspace.run_query(&page, &app, &reader, query));
        assert!(message.contains("sorted or filtered"), "{query}: {message}");
    }
    assert_eq!(
        workspace
            .run_query(&page, &app, &reader, "byTitle")
            .unwrap()
            .value,
        json!(0)
    );
}

const OWN_TABLES: &str = r#"import { action, app, formula, link, query, table, text } from "liquid:app";

const people = table("People", { name: text() });
const tasks = table("Tasks", { title: text(), double: formula("2 * 2"), host: link(people) });

export default app({
  tables: { people, tasks },
  queries: {
    rows: query((db) => db.table(tasks).list()),
    sorted: query((db) => db.table(tasks).list({ sort: { field: "double" } }).length),
    filtered: query((db) => db.table(tasks).list({ filter: { double: null } }).length),
  },
  actions: {
    hire: action({ description: "Add a task with its host", args: {} }, (db) => {
      const host = db.table(people).insert({ name: "Ann" });
      db.table(tasks).insert({ title: "a", host: [host] });
      return "hired";
    }),
  },
});
"#;

#[test]
fn an_app_only_role_reads_and_sorts_or_filters_its_own_formula_and_link_fields() {
    let (mut workspace, _, page) = app_workspace();
    let (app, _) = create_app(&mut workspace, &page, OWN_TABLES);
    workspace
        .run_action(&page, &app, &owner_call(), "hire", json!({}))
        .unwrap();
    let reader = role_call(
        &mut workspace,
        vec![Grant {
            target: Target::App {
                app: app.clone(),
                actions: None,
            },
            allows: allow(true, false),
        }],
    );
    let rows = workspace
        .run_query(&page, &app, &reader, "rows")
        .unwrap()
        .value;
    let row = &rows[0];
    assert!(row.get("hidden").is_none(), "{rows}");
    assert_eq!(row["fields"]["double"].as_f64(), Some(4.0), "{rows}");
    assert_eq!(
        row["fields"]["host"].as_array().map(Vec::len),
        Some(1),
        "{rows}"
    );
    for (query, count) in [("sorted", 1), ("filtered", 0)] {
        assert_eq!(
            workspace
                .run_query(&page, &app, &reader, query)
                .unwrap()
                .value,
            json!(count),
            "{query}"
        );
    }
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
    let (mut workspace, area, page) = app_workspace();
    let Created::Table(secret) = created(
        &mut workspace,
        Mutation::CreateTable {
            area,
            name: "Secret".into(),
        },
    ) else {
        panic!("a Table")
    };
    let amount = field(&mut workspace, &secret, "Amount", FieldKind::Number);
    let (app, _) = create_app(&mut workspace, &page, OWN_FORMULA);
    let tasks = table_id(&mut workspace, "Tasks");
    let double = workspace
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
        &mut workspace,
        Mutation::SetFieldFormula {
            block: tasks.clone(),
            field: double,
            formula: format!("SUM({{{secret}.{amount}}})"),
        },
    )
    .unwrap();
    workspace
        .run_action(&page, &app, &owner_call(), "add", json!({}))
        .unwrap();
    let reader = role_call(
        &mut workspace,
        vec![Grant {
            target: Target::App {
                app: app.clone(),
                actions: None,
            },
            allows: allow(true, false),
        }],
    );
    let rows = workspace
        .run_query(&page, &app, &reader, "rows")
        .unwrap()
        .value;
    assert!(rows[0]["fields"]["double"].is_null(), "{rows}");
    assert_eq!(rows[0]["hidden"], json!(["double"]), "{rows}");
    assert_eq!(rows[0]["fields"]["title"], json!("a"), "{rows}");
    let message = app_error(workspace.run_query(&page, &app, &reader, "sorted"));
    assert!(message.contains("sorted or filtered"), "{message}");
}

const HOSTS: &str = r#"import { action, app, link, query, table, text } from "liquid:app";

const people = table("People", { name: text() });
const trips = table("Trips", { title: text(), host: link(people) });

export default app({
  tables: { people, trips },
  queries: {
    trips: query((db) => db.table(trips).list().length),
  },
  actions: {
    addPerson: action({ description: "Add a person", args: { name: text() } }, (db, args) => { db.table(people).insert({ name: args.name }); return "added"; }),
    hostNew: action({ description: "Add a person and a trip they host", args: { name: text(), gone: text() } }, (db, args) => {
      const fresh = db.table(people).insert({ name: args.name });
      db.table(trips).insert({ title: "Trip", host: [fresh] });
      db.table(people).remove(args.gone);
      return "hosted";
    }),
  },
});
"#;

#[test]
fn an_approved_held_action_links_the_rows_it_inserted_to_the_rows_they_became() {
    let (mut workspace, _, page) = app_workspace();
    let (app, _) = create_app(&mut workspace, &page, HOSTS);
    workspace
        .run_action(
            &page,
            &app,
            &owner_call(),
            "addPerson",
            json!({"name": "Old"}),
        )
        .unwrap();
    let people = table_id(&mut workspace, "People");
    let trips = table_id(&mut workspace, "Trips");
    let gone = workspace.rows(&people, &all()).unwrap().rows[0].id.clone();
    let scribe = agent_call(&mut workspace, vec![Sensitive::Deletion], &app);
    let run = workspace
        .run_action(
            &page,
            &app,
            &scribe,
            "hostNew",
            json!({"name": "Ana", "gone": gone.as_str()}),
        )
        .unwrap();
    let proposal = held_proposal(run.applied);
    workspace
        .approve(&owner(), &Permission::Owner, &proposal)
        .unwrap();

    let host = workspace
        .database(&trips)
        .unwrap()
        .unwrap()
        .fields
        .iter()
        .find(|field| field.name == "host")
        .unwrap()
        .id
        .clone();
    let trip = workspace.rows(&trips, &all()).unwrap().rows[0].clone();
    let Some(Cell::Links(linked)) = trip.cell(&host).cloned() else {
        panic!("a Links cell")
    };
    let known: Vec<RowId> = workspace
        .rows(&people, &all())
        .unwrap()
        .rows
        .into_iter()
        .map(|row| row.id)
        .collect();
    assert_eq!(linked.len(), 1);
    assert!(known.contains(&linked[0]), "{linked:?} is not a People row");
}
