#![allow(clippy::unwrap_used)]

mod common;

use std::collections::BTreeMap;

use common::*;
use liquid_core::{
    Actor, AgentProfileId, Allows, AppCall, BlockId, Created, Document, Error, FieldKind, Grant,
    Mutation, Origin, PageId, Permission, PersonId, Purge, RoleSetup, Sensitive, Store, Target,
    ViewId,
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
            id: None,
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
