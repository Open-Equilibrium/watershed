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
    BridgeAllows, BridgeGrant, BridgeRoleSetup, BridgeSensitive, BridgeTargetKind, BridgeTemplate,
};
use crate::api::workspace::{
    BridgeApp, BridgeAppAction, BridgeAppConnection, BridgeAppEntry, BridgeMutation,
    BridgeMutationKind, BridgeQuery, BridgeQueryKind, BridgeResource, BridgeResourceKind,
};

pub(super) fn every_kind() -> Vec<BridgeSensitive> {
    vec![
        BridgeSensitive::Deletion,
        BridgeSensitive::Permission,
        BridgeSensitive::Grant,
        BridgeSensitive::Automation,
    ]
}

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
        sensitive: every_kind(),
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

pub(super) fn test_app_runtime() -> AppRuntime {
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
                    name: String::new(),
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
            name: String::new(),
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
                        name: String::new(),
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
    let mut current = summary(&workspace);
    let versions = std::mem::take(&mut current.versions);
    assert_eq!(
        current,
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
            draft: None,
            versions: Vec::new(),
        }
    );
    assert_eq!(
        versions
            .iter()
            .map(|version| (version.number, version.summary.as_str(), version.in_use))
            .collect::<Vec<_>>(),
        [(1, "First version", true)]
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
        sensitive: every_kind(),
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
        sensitive: every_kind(),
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
    strict: query((db) => {
      const rows = db.table("tasks").list().length;
      if (rows === 1) throw new Error("one task");
      return rows;
    }),
    any: query((db) => db.table("tasks").list().length > 0),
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

type Seen = Arc<Mutex<Vec<Result<String, String>>>>;

fn live_results(
    workspace: &LiquidWorkspace,
    subscription: i64,
    page: &str,
    app: &str,
    query: &str,
) -> Seen {
    let seen: Seen = Arc::new(Mutex::new(Vec::new()));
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

fn delivered(seen: &Seen) -> usize {
    seen.lock().unwrap().len()
}

fn sync(workspace: &LiquidWorkspace, subscriptions: &[(i64, &Seen)]) {
    let total = |subscriptions: &[(i64, &Seen)]| {
        subscriptions
            .iter()
            .map(|(_, seen)| delivered(seen))
            .sum::<usize>()
    };
    let mut before = total(subscriptions);
    loop {
        workspace.settle_reruns();
        for (subscription, seen) in subscriptions {
            workspace.confirm_app_query(*subscription, delivered(seen) as i64);
        }
        workspace.settle_reruns();
        let after = total(subscriptions);
        if after == before {
            return;
        }
        before = after;
    }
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
            name: String::new(),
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
    sync(&workspace, &[(1, &names), (2, &rows)]);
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
    sync(&workspace, &[(1, &names), (2, &rows)]);
    assert_eq!(
        names.lock().unwrap().last(),
        Some(&Ok(r#"["Run"]"#.to_owned())),
        "an action that adds a row reruns the query over its Table"
    );

    add_row(&workspace, &tasks);
    sync(&workspace, &[(1, &names), (2, &rows)]);
    assert_eq!(rows.lock().unwrap().last(), Some(&Ok("1".to_owned())));
    let before = (delivered(&names), delivered(&rows));
    add_row(&workspace, &other);
    sync(&workspace, &[(1, &names), (2, &rows)]);
    assert_eq!(
        (delivered(&names), delivered(&rows)),
        before,
        "an unrelated Table reruns nothing"
    );

    add_row(&workspace, &other);
    bind(&workspace, &page, &app, "tasks", &other);
    sync(&workspace, &[(1, &names), (2, &rows)]);
    assert_eq!(
        delivered(&rows),
        before.1 + 1,
        "rebinding the alias reruns the query"
    );
    assert_eq!(rows.lock().unwrap().last(), Some(&Ok("2".to_owned())));

    assert!(workspace.app_hosted(&BlockId::parse(&app).unwrap()));
    workspace.close(1);
    workspace.close(2);
    let closed = (delivered(&names), delivered(&rows));
    workspace
        .run_app_action(
            page.clone(),
            app.clone(),
            "addHabit".into(),
            r#"{"name":"Walk"}"#.into(),
        )
        .unwrap();
    add_row(&workspace, &other);
    sync(&workspace, &[(1, &names), (2, &rows)]);
    assert_eq!(
        (delivered(&names), delivered(&rows)),
        closed,
        "a closed subscription hears nothing more"
    );
    assert!(!workspace.is_loaded(&PageId::parse(&page).unwrap()));
    assert!(!workspace.is_table_loaded(&BlockId::parse(&other).unwrap()));
    assert!(!workspace.app_hosted(&BlockId::parse(&app).unwrap()));
}

#[test]
fn a_live_query_reruns_when_its_app_block_gets_new_files() {
    let (_folder, workspace) = open("app-live-files");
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
            name: String::new(),
            entry: "app.ts".into(),
            files: BTreeMap::from([("app.ts".to_owned(), LIVE.to_owned())]),
        })
        .unwrap()
        .block
        .unwrap();
    let tasks = new_table(&workspace, &area, "Tasks");
    bind(&workspace, &page, &app, "tasks", &tasks);
    let rows = live_results(&workspace, 1, &page, &app, "rows");
    sync(&workspace, &[(1, &rows)]);
    let edited = LIVE.replace(
        "db.table(\"tasks\").list().length",
        "db.table(\"tasks\").list().length + 10",
    );
    let (page_id, app_id) = (PageId::parse(&page).unwrap(), BlockId::parse(&app).unwrap());
    workspace
        .apply_core(Mutation::SetAppDraftFile {
            page: page_id.clone(),
            block: app_id.clone(),
            path: "app.ts".into(),
            text: edited,
        })
        .unwrap();
    workspace
        .apply_core(Mutation::SetAppDraftSummary {
            page: page_id.clone(),
            block: app_id.clone(),
            summary: "Counts ten more tasks".into(),
        })
        .unwrap();
    workspace
        .apply_core(Mutation::ApplyAppDraft {
            page: page_id,
            block: app_id,
            number: 2,
            confirm: false,
        })
        .unwrap();
    sync(&workspace, &[(1, &rows)]);
    assert_eq!(rows.lock().unwrap().last(), Some(&Ok("10".to_owned())));
    workspace.close(1);
}

#[test]
fn a_live_query_result_waits_for_its_confirmation_and_only_the_latest_is_sent() {
    let (_folder, workspace, page, app, tasks) = live_fixture("app-live-window");
    let rows = live_results(&workspace, 1, &page, &app, "rows");
    workspace.settle_reruns();
    assert_eq!(*rows.lock().unwrap(), [Ok("0".to_owned())]);
    for _ in 0..3 {
        add_row(&workspace, &tasks);
    }
    workspace.settle_reruns();
    assert_eq!(
        delivered(&rows),
        1,
        "a result waits until the consumer has applied the one before"
    );
    workspace.confirm_app_query(1, 1);
    workspace.settle_reruns();
    assert_eq!(
        *rows.lock().unwrap(),
        [Ok("0".to_owned()), Ok("3".to_owned())],
        "the intermediate results are never sent"
    );
    workspace.close(1);
}

#[test]
fn a_result_equal_to_the_previous_one_is_not_sent_again() {
    let (_folder, workspace, page, app, tasks) = live_fixture("app-live-equal");
    let any = live_results(&workspace, 1, &page, &app, "any");
    sync(&workspace, &[(1, &any)]);
    add_row(&workspace, &tasks);
    sync(&workspace, &[(1, &any)]);
    add_row(&workspace, &tasks);
    sync(&workspace, &[(1, &any)]);
    assert_eq!(
        *any.lock().unwrap(),
        [Ok("false".to_owned()), Ok("true".to_owned())],
        "a rerun that yields the same result sends nothing"
    );
    workspace.close(1);
}

#[test]
fn a_failed_rerun_sends_its_error_and_the_next_change_reruns_the_query() {
    let (_folder, workspace, page, app, tasks) = live_fixture("app-live-error");
    let strict = live_results(&workspace, 1, &page, &app, "strict");
    sync(&workspace, &[(1, &strict)]);
    add_row(&workspace, &tasks);
    sync(&workspace, &[(1, &strict)]);
    add_row(&workspace, &tasks);
    sync(&workspace, &[(1, &strict)]);
    let seen = strict.lock().unwrap().clone();
    assert_eq!(seen.len(), 3, "{seen:?}");
    assert_eq!(seen[0], Ok("0".to_owned()));
    assert!(
        matches!(&seen[1], Err(message) if message.contains("one task")),
        "{seen:?}"
    );
    assert_eq!(seen[2], Ok("2".to_owned()));
    workspace.close(1);
}

#[test]
fn a_slow_live_query_never_holds_up_a_write() {
    let (_folder, workspace, page, app, tasks) = live_fixture_with(
        "app-live-slow",
        r#"import { app, query, table, text, connection } from "liquid:app";

const habits = table("Habits", { name: text() });

export default app({
  tables: { habits },
  connections: { tasks: connection() },
  queries: {
    slow: query((db) => {
      const end = Date.now() + 600;
      while (Date.now() < end) {}
      return db.table("tasks").list().length;
    }),
  },
  actions: {},
});
"#,
    );
    let slow = live_results(&workspace, 1, &page, &app, "slow");
    add_row(&workspace, &tasks);
    assert_eq!(
        delivered(&slow),
        0,
        "the write returns before the query's first result is ready"
    );
    workspace.settle_reruns();
    assert_eq!(
        *slow.lock().unwrap(),
        [Ok("1".to_owned())],
        "the query reads its Table after its spin, so the write made during it counts"
    );
    sync(&workspace, &[(1, &slow)]);
    add_row(&workspace, &tasks);
    assert_eq!(
        delivered(&slow),
        1,
        "a write made while the query runs returns without its result"
    );
    sync(&workspace, &[(1, &slow)]);
    assert_eq!(slow.lock().unwrap().last(), Some(&Ok("2".to_owned())));
    workspace.close(1);
}

fn live_fixture(name: &str) -> (Folder, LiquidWorkspace, String, String, String) {
    live_fixture_with(name, LIVE)
}

fn live_fixture_with(
    name: &str,
    source: &str,
) -> (Folder, LiquidWorkspace, String, String, String) {
    let (folder, workspace) = open(name);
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
            name: String::new(),
            entry: "app.ts".into(),
            files: BTreeMap::from([("app.ts".to_owned(), source.to_owned())]),
        })
        .unwrap()
        .block
        .unwrap();
    let tasks = new_table(&workspace, &area, "Tasks");
    bind(&workspace, &page, &app, "tasks", &tasks);
    (folder, workspace, page, app, tasks)
}
