use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use liquid_app_runtime::Confinement;
use liquid_core::{Actor, AppRuntime, BlockId, Error, Mutation, Origin, PageId, Request};

use super::workspace::{Folder, Memory, mutation, open, query};
use crate::api::automation::{
    BridgeAutomationSetup, BridgeStep, BridgeStepKind, BridgeTrigger, BridgeTriggerKind,
};
use crate::api::database::{BridgeCell, BridgeCellKind, BridgeFieldKind};
use crate::api::replica::{LiquidWorkspace, app_runtime_beside};
use crate::api::role::{
    BridgeAllows, BridgeGrant, BridgeRoleSetup, BridgeTargetKind, BridgeTemplate,
};
use crate::api::workspace::{
    BridgeApp, BridgeAppAction, BridgeAppConnection, BridgeAppEntry, BridgeMutation,
    BridgeMutationKind, BridgeQuery, BridgeQueryKind, BridgeResource, BridgeResourceKind,
};

const EDIT: BridgeAllows = BridgeAllows {
    read: true,
    propose: false,
    apply: true,
    approve: false,
    manage: false,
};

#[test]
fn roles_protection_and_refused_runs_cross_the_bridge() {
    let (_folder, workspace) = open("roles");
    let area = workspace
        .apply(BridgeMutation {
            text: Some("Private".into()),
            ..mutation(BridgeMutationKind::CreateArea)
        })
        .unwrap()
        .area
        .unwrap();
    let table = workspace
        .apply(BridgeMutation {
            area: Some(area.clone()),
            text: Some("Expenses".into()),
            ..mutation(BridgeMutationKind::CreateTable)
        })
        .unwrap()
        .block
        .unwrap();
    let amount = workspace
        .apply(BridgeMutation {
            block: Some(table.clone()),
            last: true,
            text: Some("Amount".into()),
            field_kind: Some(BridgeFieldKind::Number),
            ..mutation(BridgeMutationKind::AddField)
        })
        .unwrap()
        .field
        .unwrap();

    let roles = workspace
        .query(query(BridgeQueryKind::Roles))
        .unwrap()
        .roles;
    assert_eq!(
        roles.iter().map(|role| role.template).collect::<Vec<_>>(),
        [
            Some(BridgeTemplate::CanManage),
            Some(BridgeTemplate::CanEdit),
            Some(BridgeTemplate::CanView),
        ]
    );
    let setup = BridgeRoleSetup {
        name: "Budget editor".into(),
        grants: vec![BridgeGrant {
            kind: BridgeTargetKind::Area,
            id: Some(area.clone()),
            allows: EDIT,
            actions: None,
        }],
    };
    let editor = workspace
        .apply(BridgeMutation {
            role_setup: Some(setup.clone()),
            ..mutation(BridgeMutationKind::CreateRole)
        })
        .unwrap()
        .role
        .unwrap();
    let roles = workspace
        .query(query(BridgeQueryKind::Roles))
        .unwrap()
        .roles;
    assert_eq!(roles[3].id, editor);
    assert_eq!(roles[3].setup, setup);
    let allows = |workspace: &LiquidWorkspace| {
        workspace
            .query(BridgeQuery {
                block: Some(table.clone()),
                ..query(BridgeQueryKind::Allows)
            })
            .unwrap()
            .allows
    };
    let on_table = allows(&workspace);
    assert_eq!(on_table.len(), 4);
    assert_eq!(on_table[3].role, editor);
    assert_eq!(on_table[3].allows, EDIT);

    let flag = BridgeAutomationSetup {
        name: "Round".into(),
        trigger: Some(BridgeTrigger {
            kind: BridgeTriggerKind::RowAdded,
            table: table.clone(),
            field: None,
        }),
        conditions: Vec::new(),
        steps: vec![BridgeStep {
            kind: BridgeStepKind::Set,
            field: Some(amount),
            value: Some(BridgeCell {
                kind: BridgeCellKind::Number,
                text: None,
                number: 1.0,
                checked: false,
                files: Vec::new(),
                links: Vec::new(),
            }),
            table: None,
            cells: Vec::new(),
            message: None,
            template: None,
            area: None,
            parent: None,
        }],
    };
    let automation = workspace
        .apply(BridgeMutation {
            automation_setup: Some(flag),
            ..mutation(BridgeMutationKind::CreateAutomation)
        })
        .unwrap()
        .automation
        .unwrap();
    workspace
        .apply(BridgeMutation {
            automation: Some(automation),
            role: Some(editor.clone()),
            ..mutation(BridgeMutationKind::SetAutomationRole)
        })
        .unwrap();
    let listed = workspace
        .query(query(BridgeQueryKind::Automations))
        .unwrap()
        .automations;
    assert_eq!(listed[0].role, editor);

    workspace
        .apply(BridgeMutation {
            block: Some(table.clone()),
            roles: Vec::new(),
            ..mutation(BridgeMutationKind::ProtectTable)
        })
        .unwrap();
    let tables = workspace
        .query(query(BridgeQueryKind::Tables))
        .unwrap()
        .tables;
    assert!(tables[0].protected);
    assert!(!allows(&workspace)[3].allows.apply);
    let added = workspace
        .apply(BridgeMutation {
            block: Some(table.clone()),
            last: true,
            ..mutation(BridgeMutationKind::AddRow)
        })
        .unwrap();
    assert_eq!(
        added.ran[0].failure.as_deref(),
        Some("its Role allows no Apply on “Expenses”")
    );

    workspace
        .apply(BridgeMutation {
            block: Some(table.clone()),
            ..mutation(BridgeMutationKind::UnprotectTable)
        })
        .unwrap();
    assert!(allows(&workspace)[3].allows.apply);
    assert!(
        workspace
            .apply(BridgeMutation {
                role: Some(editor),
                ..mutation(BridgeMutationKind::RemoveRole)
            })
            .is_err()
    );
}

#[test]
fn role_queries_return_only_the_requested_page() {
    let (_folder, workspace) = open("role-pages");
    let page = |start, limit| {
        workspace
            .query(BridgeQuery {
                start,
                limit,
                ..query(BridgeQueryKind::Roles)
            })
            .unwrap()
    };
    let all = page(0, 100).roles;
    let window = page(1, 1);
    assert_eq!(window.count, 3);
    assert_eq!(
        window.roles.iter().map(|role| &role.id).collect::<Vec<_>>(),
        [&all[1].id]
    );
    assert!(page(3, 1).roles.is_empty());
}

const APP: &str = r#"import { app, query, action, connection } from "liquid:app";

export default app({
  tables: {},
  connections: { workouts: connection() },
  queries: { count: query(() => 0) },
  actions: {
    addWorkout: action({ description: "Adds a workout", args: {} }, () => 1),
    hello: action({ description: "Says hi", args: {} }, () => "hi"),
  },
});
"#;

fn test_app_runtime() -> AppRuntime {
    let program = std::env::current_exe()
        .unwrap()
        .parent()
        .and_then(Path::parent)
        .unwrap()
        .join("liquid-app-worker");
    let confinement = if cfg!(target_os = "macos") {
        Confinement::Seatbelt
    } else {
        Confinement::UnconfinedForTests
    };
    AppRuntime {
        program,
        confinement,
    }
}

fn role_setup(workspace: &LiquidWorkspace, role: &str) -> BridgeRoleSetup {
    workspace
        .query(query(BridgeQueryKind::Roles))
        .unwrap()
        .roles
        .into_iter()
        .find(|listed| listed.id == role)
        .unwrap()
        .setup
}

#[test]
fn a_missing_app_worker_fails_only_app_use() {
    let folder = Folder::new("missing-worker");
    let executable = folder.0.join("Liquid.app/Contents/MacOS/Liquid");
    let workspace =
        LiquidWorkspace::open_at(&folder.0.join("replica"), &Memory::default(), move || {
            app_runtime_beside(&executable)
        })
        .expect("the Workspace opens without its App worker");
    let area = workspace
        .apply(BridgeMutation {
            text: Some("Private".into()),
            ..mutation(BridgeMutationKind::CreateArea)
        })
        .unwrap()
        .area
        .unwrap();
    let page = workspace
        .apply(BridgeMutation {
            area: Some(area.clone()),
            text: Some("Fitness".into()),
            ..mutation(BridgeMutationKind::CreatePage)
        })
        .unwrap()
        .page
        .unwrap();
    let created = workspace
        .with_core(|core| {
            core.apply(Request {
                actor: Actor::Person(core.owner().clone()),
                origin: Origin::Ui,
                mutation: Mutation::CreateApp {
                    page: PageId::parse(&page).unwrap(),
                    after: None,
                    entry: "app.ts".into(),
                    files: BTreeMap::from([("app.ts".to_owned(), APP.to_owned())]),
                },
            })
        })
        .unwrap();
    let expected = if cfg!(target_os = "macos") {
        "the App worker is missing from the app"
    } else {
        "Apps need macOS for now"
    };
    assert!(
        matches!(&created, Err(Error::App(text)) if text == expected),
        "an App needs its worker: {created:?}"
    );
    workspace
        .apply(BridgeMutation {
            area: Some(area),
            text: Some("Expenses".into()),
            ..mutation(BridgeMutationKind::CreateTable)
        })
        .expect("the rest of the Workspace still works");
}

#[cfg(target_os = "macos")]
#[test]
fn the_bridge_opens_a_workspace_whose_app_worker_is_seatbelt_confined() {
    let (_folder, workspace) = open("app-runtime");
    let runtime = workspace
        .with_core(|core| core.app_runtime())
        .unwrap()
        .unwrap();
    assert_eq!(runtime.confinement, Confinement::Seatbelt);
    assert!(runtime.program.ends_with("liquid-app-worker"));
}

#[test]
fn an_app_change_notifies_the_apps_resource() {
    let (_folder, workspace) = open("apps-notify");
    workspace
        .with_core(|core| core.set_app_runtime(test_app_runtime()))
        .unwrap();
    let area = workspace
        .apply(BridgeMutation {
            text: Some("Private".into()),
            ..mutation(BridgeMutationKind::CreateArea)
        })
        .unwrap()
        .area
        .unwrap();
    let page = workspace
        .apply(BridgeMutation {
            area: Some(area),
            text: Some("Fitness".into()),
            ..mutation(BridgeMutationKind::CreatePage)
        })
        .unwrap()
        .page
        .unwrap();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    workspace
        .watch(
            1,
            BridgeResource {
                kind: BridgeResourceKind::Apps,
                area: None,
                page: None,
                block: None,
            },
            move |change| {
                sink.lock().unwrap().push(change.seq);
                true
            },
        )
        .unwrap();
    let created = workspace
        .apply_core(Mutation::CreateApp {
            page: PageId::parse(&page).unwrap(),
            after: None,
            entry: "app.ts".into(),
            files: BTreeMap::from([("app.ts".to_owned(), APP.to_owned())]),
        })
        .unwrap();
    workspace
        .apply_core(Mutation::RenameView {
            page: PageId::parse(&page).unwrap(),
            view: liquid_core::ViewId::parse(&created.view.unwrap()).unwrap(),
            title: "Fitness overview".into(),
        })
        .unwrap();
    assert_eq!(*seen.lock().unwrap(), [0, 1, 2]);
}

#[test]
fn app_grants_summaries_and_connections_cross_the_bridge() {
    let (_folder, workspace) = open("app-grants");
    workspace
        .with_core(|core| core.set_app_runtime(test_app_runtime()))
        .unwrap();
    let area = workspace
        .apply(BridgeMutation {
            text: Some("Private".into()),
            ..mutation(BridgeMutationKind::CreateArea)
        })
        .unwrap()
        .area
        .unwrap();
    let page = workspace
        .apply(BridgeMutation {
            area: Some(area.clone()),
            text: Some("Fitness".into()),
            ..mutation(BridgeMutationKind::CreatePage)
        })
        .unwrap()
        .page
        .unwrap();
    let table = workspace
        .apply(BridgeMutation {
            area: Some(area),
            text: Some("Workouts".into()),
            ..mutation(BridgeMutationKind::CreateTable)
        })
        .unwrap()
        .block
        .unwrap();
    let (app, view) = workspace
        .with_core(|core| {
            let applied = core
                .apply(Request {
                    actor: Actor::Person(core.owner().clone()),
                    origin: Origin::Ui,
                    mutation: Mutation::CreateApp {
                        page: PageId::parse(&page).unwrap(),
                        after: None,
                        entry: "app.ts".into(),
                        files: BTreeMap::from([("app.ts".to_owned(), APP.to_owned())]),
                    },
                })
                .unwrap();
            match applied.created {
                Some(liquid_core::Created::Block { block, view }) => {
                    (block.to_string(), view.to_string())
                }
                _ => panic!("an App Block"),
            }
        })
        .unwrap();
    workspace
        .apply(BridgeMutation {
            page: Some(page.clone()),
            view: Some(view),
            text: Some("Fitness overview".into()),
            ..mutation(BridgeMutationKind::RenameView)
        })
        .unwrap();
    assert_eq!(
        workspace.query(query(BridgeQueryKind::Apps)).unwrap().apps,
        [BridgeAppEntry {
            id: app.clone(),
            page: page.clone(),
            name: "Fitness overview".into(),
        }]
    );

    let summary = |workspace: &LiquidWorkspace| {
        workspace
            .query(BridgeQuery {
                page: Some(page.clone()),
                block: Some(app.clone()),
                ..query(BridgeQueryKind::App)
            })
            .unwrap()
            .app
            .unwrap()
    };
    let unbound = BridgeAppConnection {
        alias: "workouts".into(),
        table: None,
    };
    assert_eq!(
        summary(&workspace),
        BridgeApp {
            actions: vec![
                BridgeAppAction {
                    name: "addWorkout".into(),
                    description: "Adds a workout".into(),
                },
                BridgeAppAction {
                    name: "hello".into(),
                    description: "Says hi".into(),
                },
            ],
            connections: vec![unbound.clone()],
        }
    );
    let bind = |alias: &str, table: Option<String>| BridgeMutation {
        page: Some(page.clone()),
        block: Some(app.clone()),
        text: Some(alias.into()),
        table,
        ..mutation(BridgeMutationKind::BindAppConnection)
    };
    assert!(workspace.apply(bind("tasks", Some(table.clone()))).is_err());
    workspace
        .apply(bind("workouts", Some(table.clone())))
        .unwrap();
    assert_eq!(
        summary(&workspace).connections,
        [BridgeAppConnection {
            alias: "workouts".into(),
            table: Some(table),
        }]
    );
    workspace
        .apply(BridgeMutation {
            page: Some(page.clone()),
            block: Some(app.clone()),
            text: Some("workouts".into()),
            ..mutation(BridgeMutationKind::UnbindAppConnection)
        })
        .unwrap();
    assert_eq!(summary(&workspace).connections, [unbound]);

    let grant = BridgeGrant {
        kind: BridgeTargetKind::App,
        id: Some(app.clone()),
        allows: EDIT,
        actions: Some(vec!["hello".into()]),
    };
    let setup = BridgeRoleSetup {
        name: "Coach".into(),
        grants: vec![grant.clone()],
    };
    let coach = workspace
        .apply(BridgeMutation {
            role_setup: Some(setup.clone()),
            ..mutation(BridgeMutationKind::CreateRole)
        })
        .unwrap()
        .role
        .unwrap();
    assert_eq!(role_setup(&workspace, &coach), setup);
    let every_action = BridgeRoleSetup {
        name: "Coach".into(),
        grants: vec![BridgeGrant {
            actions: None,
            ..grant
        }],
    };
    workspace
        .apply(BridgeMutation {
            role: Some(coach.clone()),
            role_setup: Some(every_action.clone()),
            ..mutation(BridgeMutationKind::SetRole)
        })
        .unwrap();
    assert_eq!(role_setup(&workspace, &coach), every_action);
}

const LIVE: &str = r#"import { app, query, action, table, text, connection } from "liquid:app";

const habits = table("Habits", { name: text() });

export default app({
  tables: { habits },
  connections: { tasks: connection() },
  queries: {
    names: query((db) => db.table(habits).list().map((row) => row.fields.name)),
    rows: query((db) => db.table("tasks").list().length),
  },
  actions: {
    addHabit: action({ description: "Adds a habit", args: { name: text() } }, (db, args) => { db.table(habits).insert({ name: args.name }); return "added"; }),
  },
});
"#;

fn new_table(workspace: &LiquidWorkspace, area: &str, name: &str) -> String {
    workspace
        .apply(BridgeMutation {
            area: Some(area.into()),
            text: Some(name.into()),
            ..mutation(BridgeMutationKind::CreateTable)
        })
        .unwrap()
        .block
        .unwrap()
}

fn bind(workspace: &LiquidWorkspace, page: &str, app: &str, alias: &str, table: &str) {
    workspace
        .apply(BridgeMutation {
            page: Some(page.into()),
            block: Some(app.into()),
            text: Some(alias.into()),
            table: Some(table.into()),
            ..mutation(BridgeMutationKind::BindAppConnection)
        })
        .unwrap();
}

fn add_row(workspace: &LiquidWorkspace, table: &str) {
    workspace
        .apply(BridgeMutation {
            block: Some(table.into()),
            ..mutation(BridgeMutationKind::AddRow)
        })
        .unwrap();
}

fn live_results(
    workspace: &LiquidWorkspace,
    subscription: i64,
    page: &str,
    app: &str,
    query: &str,
) -> Arc<Mutex<Vec<Result<String, String>>>> {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    workspace
        .watch_app_query(
            subscription,
            page.into(),
            app.into(),
            query.into(),
            move |item| {
                sink.lock().unwrap().push(item);
                true
            },
        )
        .unwrap();
    seen
}

#[test]
fn a_live_app_query_reruns_for_its_read_set_and_releases_everything_when_closed() {
    let (_folder, workspace) = open("app-live-query");
    workspace
        .with_core(|core| core.set_app_runtime(test_app_runtime()))
        .unwrap();
    let area = workspace
        .apply(BridgeMutation {
            text: Some("Private".into()),
            ..mutation(BridgeMutationKind::CreateArea)
        })
        .unwrap()
        .area
        .unwrap();
    let page = workspace
        .apply(BridgeMutation {
            area: Some(area.clone()),
            text: Some("Fitness".into()),
            ..mutation(BridgeMutationKind::CreatePage)
        })
        .unwrap()
        .page
        .unwrap();
    let app = workspace
        .apply_core(Mutation::CreateApp {
            page: PageId::parse(&page).unwrap(),
            after: None,
            entry: "app.ts".into(),
            files: BTreeMap::from([("app.ts".to_owned(), LIVE.to_owned())]),
        })
        .unwrap()
        .block
        .unwrap();
    let tasks = new_table(&workspace, &area, "Tasks");
    let other = new_table(&workspace, &area, "Other");
    bind(&workspace, &page, &app, "tasks", &tasks);

    let names = live_results(&workspace, 1, &page, &app, "names");
    let rows = live_results(&workspace, 2, &page, &app, "rows");
    assert_eq!(*names.lock().unwrap(), [Ok("[]".to_owned())]);
    assert_eq!(*rows.lock().unwrap(), [Ok("0".to_owned())]);

    workspace
        .run_app_action(
            page.clone(),
            app.clone(),
            "addHabit".into(),
            r#"{"name":"Run"}"#.into(),
        )
        .unwrap();
    assert_eq!(
        names.lock().unwrap().last(),
        Some(&Ok(r#"["Run"]"#.to_owned())),
        "an action that adds a row reruns the query over its Table"
    );

    add_row(&workspace, &tasks);
    assert_eq!(rows.lock().unwrap().last(), Some(&Ok("1".to_owned())));
    let before = (names.lock().unwrap().len(), rows.lock().unwrap().len());
    add_row(&workspace, &other);
    assert_eq!(
        (names.lock().unwrap().len(), rows.lock().unwrap().len()),
        before,
        "an unrelated Table reruns nothing"
    );

    add_row(&workspace, &other);
    bind(&workspace, &page, &app, "tasks", &other);
    assert_eq!(
        rows.lock().unwrap().len(),
        before.1 + 1,
        "rebinding the alias reruns the query"
    );
    assert_eq!(rows.lock().unwrap().last(), Some(&Ok("2".to_owned())));

    assert!(workspace.app_hosted(&BlockId::parse(&app).unwrap()));
    workspace.close(1);
    workspace.close(2);
    let closed = (names.lock().unwrap().len(), rows.lock().unwrap().len());
    workspace
        .run_app_action(
            page.clone(),
            app.clone(),
            "addHabit".into(),
            r#"{"name":"Walk"}"#.into(),
        )
        .unwrap();
    add_row(&workspace, &other);
    assert_eq!(
        (names.lock().unwrap().len(), rows.lock().unwrap().len()),
        closed,
        "a closed subscription hears nothing more"
    );
    assert!(!workspace.is_loaded(&PageId::parse(&page).unwrap()));
    assert!(!workspace.is_table_loaded(&BlockId::parse(&other).unwrap()));
    assert!(!workspace.app_hosted(&BlockId::parse(&app).unwrap()));
}
