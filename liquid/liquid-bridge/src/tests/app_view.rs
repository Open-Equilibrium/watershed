use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use liquid_core::{BlockId, Mutation, PageId};
use serde_json::{Value, json};

use super::role::{app_on_new_page, every_kind, test_app_runtime};
use super::workspace::{Folder, mutation, open};
use crate::api::replica::LiquidWorkspace;
use crate::api::role::{BridgeAllows, BridgeGrant, BridgeRoleSetup, BridgeTargetKind};
use crate::api::workspace::{BridgeMutation, BridgeMutationKind};
use crate::subscriptions::ViewOutcome;

pub(super) const TODO_APP: &str = r#"import { app, query, action, table, text } from "liquid:app";

const items = table("Items", { title: text() });

export default app({
  tables: { items },
  queries: {
    open: query((db) => db.table(items).list().map((row) => row.fields.title)),
  },
  actions: {
    addTask: action({ description: "Adds a task", args: { title: text() } }, (db, args) => {
      db.table(items).insert({ title: args.title });
      return "added";
    }),
  },
});
"#;

pub(super) const TODO_UI: &str = r#"import { Stack, Text, Button, TextField, useAction, useQuery, useState } from "liquid:app";

export default function Todos() {
  const rows = useQuery("open", {});
  const addTask = useAction("addTask");
  const [title, setTitle] = useState("");
  const [error, setError] = useState("");
  return (
    <Stack>
      {rows === undefined ? <Text>Loading</Text> : rows.map((row) => <Text>{row}</Text>)}
      <TextField value={title} onChange={setTitle} />
      <Button onPress={async () => {
        try {
          await addTask({ title });
          setTitle("");
        } catch (failure) {
          setError(failure.message);
        }
      }}>Add</Button>
      {error ? <Text>{error}</Text> : null}
    </Stack>
  );
}
"#;

const READ_ONLY: BridgeAllows = BridgeAllows {
    read: true,
    propose: false,
    apply: false,
    approve: false,
    manage: false,
};

const UNCAUGHT_UI: &str = r#"import { Stack, Text, Button, useAction } from "liquid:app";

export default function Uncaught() {
  const addTask = useAction("addTask");
  return (
    <Stack>
      <Text>Ready</Text>
      <Button onPress={async () => { await addTask({ title: "x" }); }}>Add</Button>
    </Stack>
  );
}
"#;

const BROKEN_UI: &str = r#"export default function Broken() {
  throw new Error("the render broke");
}
"#;

type Seen = Arc<Mutex<Vec<ViewOutcome>>>;

pub(super) fn todo_fixture(name: &str) -> (Folder, LiquidWorkspace, String, String) {
    app_with_ui(name, TODO_UI)
}

fn app_with_ui(name: &str, ui: &str) -> (Folder, LiquidWorkspace, String, String) {
    let (folder, workspace) = open(name);
    workspace
        .with_core(|core| core.set_app_runtime(test_app_runtime()))
        .unwrap();
    let (_, page, app) =
        app_on_new_page(&workspace, "Todos", &[("app.ts", TODO_APP), ("ui.tsx", ui)]);
    (folder, workspace, page, app)
}

fn watch(
    workspace: &LiquidWorkspace,
    view: i64,
    page: &str,
    app: &str,
    role: Option<String>,
) -> Seen {
    let seen: Seen = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    workspace
        .watch_app_view(view, page.into(), app.into(), role, move |item| {
            sink.lock().unwrap().push(item);
            true
        })
        .unwrap();
    seen
}

fn tree_of(seen: &Seen) -> Option<Value> {
    let seen = seen.lock().unwrap();
    let last = seen.iter().rev().find_map(|item| match item {
        ViewOutcome::Tree(text) => Some(text),
        _ => None,
    })?;
    serde_json::from_str(last).ok()
}

fn shown_loading(seen: &Seen) -> bool {
    seen.lock().unwrap().iter().any(|item| match item {
        ViewOutcome::Tree(text) => {
            serde_json::from_str::<Value>(text).is_ok_and(|tree| shows_text(&tree, "Loading"))
        }
        _ => false,
    })
}

fn outcome_where(seen: &Seen, condition: impl Fn(&ViewOutcome) -> bool) -> ViewOutcome {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(found) = seen.lock().unwrap().iter().find(|item| condition(item)) {
            return found.clone();
        }
        assert!(Instant::now() < deadline, "the expected outcome never came");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn wait_for(
    workspace: &LiquidWorkspace,
    view: i64,
    seen: &Seen,
    condition: impl Fn(&Value) -> bool,
) -> Value {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        workspace.settle_reruns();
        let delivered = seen.lock().unwrap().len();
        workspace.confirm_app_view(view, delivered as i64);
        if let Some(tree) = tree_of(seen)
            && condition(&tree)
        {
            return tree;
        }
        assert!(
            Instant::now() < deadline,
            "the view never showed what was expected: {:?}",
            seen.lock().unwrap()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn handler(tree: &Value, kind: &str, prop: &str) -> i64 {
    find_node(tree, kind)
        .and_then(|node| node["props"][prop]["handler"].as_i64())
        .unwrap_or_else(|| panic!("no {kind} with a {prop} handler in {tree}"))
}

fn find_node<'a>(tree: &'a Value, kind: &str) -> Option<&'a Value> {
    if tree["type"] == kind {
        return Some(tree);
    }
    tree["children"]
        .as_array()?
        .iter()
        .find_map(|child| find_node(child, kind))
}

fn shows_text(tree: &Value, text: &str) -> bool {
    tree["children"].as_array().is_some_and(|children| {
        children
            .iter()
            .any(|child| child == text || shows_text(child, text))
    })
}

fn field_value(tree: &Value) -> Option<&str> {
    find_node(tree, "TextField")?["props"]["value"].as_str()
}

#[test]
fn a_todo_view_reads_its_rows_and_its_action_updates_them_through_the_live_query() {
    let (_folder, workspace, page, app) = todo_fixture("app-view-todo");
    let seen = watch(&workspace, 1, &page, &app, None);
    let tree = wait_for(&workspace, 1, &seen, |tree| !shows_text(tree, "Loading"));
    assert!(
        shown_loading(&seen),
        "the view never showed Loading before its rows"
    );

    workspace
        .send_app_event(
            1,
            handler(&tree, "TextField", "onChange"),
            json!("Walk").to_string(),
        )
        .unwrap();
    let typed = wait_for(&workspace, 1, &seen, |tree| {
        field_value(tree) == Some("Walk")
    });

    workspace
        .send_app_event(1, handler(&typed, "Button", "onPress"), "null".into())
        .unwrap();
    wait_for(&workspace, 1, &seen, |tree| {
        shows_text(tree, "Walk") && field_value(tree) == Some("")
    });
    workspace.close_app_view(1);
}

#[test]
fn a_viewer_whose_role_only_reads_gets_the_refusal_of_its_action() {
    let (_folder, workspace, page, app) = todo_fixture("app-view-reader");
    let reader = workspace
        .apply(BridgeMutation {
            role_setup: Some(BridgeRoleSetup {
                name: "Reader".into(),
                sensitive: every_kind(),
                grants: vec![BridgeGrant {
                    kind: BridgeTargetKind::App,
                    id: Some(app.clone()),
                    allows: READ_ONLY,
                    actions: None,
                }],
            }),
            ..mutation(BridgeMutationKind::CreateRole)
        })
        .unwrap()
        .role
        .unwrap();
    let seen = watch(&workspace, 2, &page, &app, Some(reader));
    let tree = wait_for(&workspace, 2, &seen, |tree| !shows_text(tree, "Loading"));
    workspace
        .send_app_event(2, handler(&tree, "Button", "onPress"), "null".into())
        .unwrap();
    wait_for(&workspace, 2, &seen, |tree| {
        shows_text(tree, "the caller's Role does not allow running addTask")
    });
    workspace.close_app_view(2);
}

#[test]
fn a_view_and_its_app_calls_recover_with_current_data_after_the_app_worker_stops() {
    let (_folder, workspace, page, app) = todo_fixture("app-view-restart");
    let seen = watch(&workspace, 9, &page, &app, None);
    wait_for(&workspace, 9, &seen, |tree| !shows_text(tree, "Loading"));
    workspace.crash_app_view_worker(9);
    workspace
        .run_app_action(
            page,
            app,
            "addTask".into(),
            json!({"title": "Walk"}).to_string(),
        )
        .unwrap();
    wait_for(&workspace, 9, &seen, |tree| shows_text(tree, "Walk"));
    workspace.close_app_view(9);
}

#[test]
fn the_code_view_lists_the_files_of_the_app() {
    let (_folder, workspace, page, app) = todo_fixture("app-view-code");
    let listed: Value = serde_json::from_str(&workspace.app_files(page, app).unwrap()).unwrap();
    assert_eq!(listed["entry"], "app.ts");
    assert_eq!(listed["files"]["ui.tsx"], TODO_UI);
}

fn first_error(seen: &Seen) -> Option<String> {
    seen.lock().unwrap().iter().find_map(|item| match item {
        ViewOutcome::Refused(message) | ViewOutcome::Crashed(message) => Some(message.clone()),
        ViewOutcome::Tree(_) => None,
    })
}

#[test]
fn an_uncaught_refusal_in_a_view_is_a_refusal_and_the_view_keeps_its_tree() {
    let (_folder, workspace, page, app) = app_with_ui("app-view-refusal", UNCAUGHT_UI);
    let reader = workspace
        .apply(BridgeMutation {
            role_setup: Some(BridgeRoleSetup {
                name: "Reader".into(),
                sensitive: every_kind(),
                grants: vec![BridgeGrant {
                    kind: BridgeTargetKind::App,
                    id: Some(app.clone()),
                    allows: READ_ONLY,
                    actions: None,
                }],
            }),
            ..mutation(BridgeMutationKind::CreateRole)
        })
        .unwrap()
        .role
        .unwrap();
    let seen = watch(&workspace, 6, &page, &app, Some(reader));
    let tree = wait_for(&workspace, 6, &seen, |tree| shows_text(tree, "Ready"));
    workspace
        .send_app_event(6, handler(&tree, "Button", "onPress"), "null".into())
        .unwrap();
    let refusal = outcome_where(&seen, |item| matches!(item, ViewOutcome::Refused(_)));
    assert!(
        matches!(&refusal, ViewOutcome::Refused(message) if message.contains("does not allow running addTask")),
        "{refusal:?}"
    );
    assert!(shows_text(&tree_of(&seen).unwrap(), "Ready"));
    workspace.close_app_view(6);
}

#[test]
fn a_render_that_throws_is_a_crash_that_names_its_message() {
    let (_folder, workspace, page, app) = app_with_ui("app-view-crash", BROKEN_UI);
    let seen = watch(&workspace, 7, &page, &app, None);
    let crash = outcome_where(&seen, |item| matches!(item, ViewOutcome::Crashed(_)));
    assert!(
        matches!(&crash, ViewOutcome::Crashed(message) if message.contains("the render broke")),
        "{crash:?}"
    );
    workspace.close_app_view(7);
}

#[test]
fn a_view_is_refused_for_a_role_that_cannot_read_the_app() {
    let (_folder, workspace, page, app) = todo_fixture("app-view-no-read");
    let outsider = workspace
        .apply(BridgeMutation {
            role_setup: Some(BridgeRoleSetup {
                name: "Outsider".into(),
                sensitive: every_kind(),
                grants: Vec::new(),
            }),
            ..mutation(BridgeMutationKind::CreateRole)
        })
        .unwrap()
        .role
        .unwrap();
    let seen = watch(&workspace, 4, &page, &app, Some(outsider));
    let deadline = Instant::now() + Duration::from_secs(20);
    let refusal = loop {
        if let Some(error) = first_error(&seen) {
            break error;
        }
        assert!(Instant::now() < deadline, "the view was never refused");
        std::thread::sleep(Duration::from_millis(5));
    };
    assert!(
        refusal.contains("does not allow reading the App"),
        "{refusal}"
    );
    workspace.close_app_view(4);
}

#[test]
fn an_open_view_keeps_the_files_in_use_while_a_draft_exists() {
    let (_folder, workspace, page, app) = todo_fixture("app-view-draft");
    let seen = watch(&workspace, 8, &page, &app, None);
    wait_for(&workspace, 8, &seen, |tree| !shows_text(tree, "Loading"));
    let shown = seen.lock().unwrap().len();

    let ui = TODO_UI.replace("Add</Button>", "Save</Button>");
    workspace
        .apply_core(Mutation::SetAppDraftFile {
            page: PageId::parse(&page).unwrap(),
            block: BlockId::parse(&app).unwrap(),
            path: "ui.tsx".into(),
            text: ui,
        })
        .unwrap();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(
        seen.lock().unwrap().len(),
        shown,
        "the draft reopened the view"
    );

    workspace
        .apply_core(Mutation::SetAppDraftSummary {
            page: PageId::parse(&page).unwrap(),
            block: BlockId::parse(&app).unwrap(),
            summary: "Saves instead of adds".into(),
        })
        .unwrap();
    workspace
        .apply_core(Mutation::SetAppDraftCheck {
            page: PageId::parse(&page).unwrap(),
            block: BlockId::parse(&app).unwrap(),
            summary: "Checked".into(),
        })
        .unwrap();
    workspace
        .apply_core(Mutation::ApplyAppDraft {
            page: PageId::parse(&page).unwrap(),
            block: BlockId::parse(&app).unwrap(),
            number: 2,
            confirm: false,
        })
        .unwrap();
    wait_for(&workspace, 8, &seen, |tree| shows_text(tree, "Save"));
    workspace.close_app_view(8);
}

#[test]
fn an_open_view_reopens_with_a_fresh_session_when_its_app_files_change() {
    let (_folder, workspace, page, app) = todo_fixture("app-view-reopen");
    let seen = watch(&workspace, 5, &page, &app, None);
    let initial = wait_for(&workspace, 5, &seen, |tree| !shows_text(tree, "Loading"));
    workspace
        .send_app_event(
            5,
            handler(&initial, "TextField", "onChange"),
            json!("Before").to_string(),
        )
        .unwrap();
    wait_for(&workspace, 5, &seen, |tree| {
        field_value(tree) == Some("Before")
    });

    let ui = TODO_UI.replace("Add</Button>", "Save</Button>");
    let (page_id, app_id) = (PageId::parse(&page).unwrap(), BlockId::parse(&app).unwrap());
    workspace
        .apply_core(Mutation::SetAppDraftFile {
            page: page_id.clone(),
            block: app_id.clone(),
            path: "ui.tsx".into(),
            text: ui,
        })
        .unwrap();
    workspace
        .apply_core(Mutation::SetAppDraftSummary {
            page: page_id.clone(),
            block: app_id.clone(),
            summary: "Saves instead of adds".into(),
        })
        .unwrap();
    workspace
        .apply_core(Mutation::SetAppDraftCheck {
            page: page_id.clone(),
            block: app_id.clone(),
            summary: "Checked".into(),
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
    let tree = wait_for(&workspace, 5, &seen, |tree| {
        shows_text(tree, "Save") && !shows_text(tree, "Loading")
    });
    assert_eq!(first_error(&seen), None, "the view failed on the change");
    assert_eq!(field_value(&tree), Some(""));

    workspace
        .send_app_event(
            5,
            handler(&tree, "TextField", "onChange"),
            json!("Walk").to_string(),
        )
        .unwrap();
    wait_for(&workspace, 5, &seen, |tree| {
        field_value(tree) == Some("Walk")
    });
    workspace.close_app_view(5);
}

#[test]
fn a_copied_page_shows_the_same_app_through_its_own_view() {
    let (_folder, workspace, page, app) = todo_fixture("app-view-other-page");
    let copy = workspace
        .apply(BridgeMutation {
            page: Some(page.clone()),
            ..mutation(BridgeMutationKind::DuplicatePage)
        })
        .unwrap()
        .page
        .unwrap();
    let shown = workspace
        .query(super::workspace::query_on(
            &copy,
            &app,
            crate::api::workspace::BridgeQueryKind::App,
        ))
        .unwrap()
        .app
        .unwrap();
    assert_eq!(shown.versions.len(), 1);
    let seen = watch(&workspace, 6, &copy, &app, None);
    wait_for(&workspace, 6, &seen, |tree| shows_text(tree, "Add"));
    workspace.close_app_view(6);
}

#[test]
fn the_last_closed_view_ends_its_view_driver_and_releases_the_app_document() {
    let (_folder, workspace, page, app) = todo_fixture("app-view-release");
    let block = BlockId::parse(&app).unwrap();
    let seen = watch(&workspace, 12, &page, &app, None);
    wait_for(&workspace, 12, &seen, |tree| !shows_text(tree, "Loading"));
    assert_eq!(workspace.view_drivers(), 1);
    assert!(
        workspace
            .with_core(|core| core.is_app_loaded(&block))
            .unwrap()
    );
    workspace.close_app_view(12);
    assert_eq!(workspace.view_drivers(), 0);
    let deadline = Instant::now() + Duration::from_secs(20);
    while workspace
        .with_core(|core| core.is_app_loaded(&block))
        .unwrap()
    {
        assert!(Instant::now() < deadline, "the App document stays loaded");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn views_of_two_apps_keep_their_own_worker_sessions() {
    let (_folder, workspace, page, app) = todo_fixture("app-view-two-apps");
    let (_, other_page, other_app) = app_on_new_page(
        &workspace,
        "Other",
        &[("app.ts", TODO_APP), ("ui.tsx", TODO_UI)],
    );
    let first = watch(&workspace, 13, &page, &app, None);
    let second = watch(&workspace, 14, &other_page, &other_app, None);
    let first_tree = wait_for(&workspace, 13, &first, |tree| !shows_text(tree, "Loading"));
    let second_tree = wait_for(&workspace, 14, &second, |tree| !shows_text(tree, "Loading"));
    workspace
        .send_app_event(
            13,
            handler(&first_tree, "TextField", "onChange"),
            json!("Walk").to_string(),
        )
        .unwrap();
    let walked = wait_for(&workspace, 13, &first, |tree| {
        field_value(tree) == Some("Walk")
    });
    workspace
        .send_app_event(
            14,
            handler(&second_tree, "TextField", "onChange"),
            json!("Run").to_string(),
        )
        .unwrap();
    wait_for(&workspace, 14, &second, |tree| {
        field_value(tree) == Some("Run")
    });
    workspace
        .send_app_event(
            13,
            handler(&walked, "TextField", "onChange"),
            json!("Swim").to_string(),
        )
        .unwrap();
    wait_for(&workspace, 13, &first, |tree| {
        field_value(tree) == Some("Swim")
    });
    workspace.close_app_view(13);
    workspace.close_app_view(14);
}

#[test]
fn dropping_the_workspace_ends_its_view_before_the_drop_returns() {
    let (_folder, workspace, page, app) = todo_fixture("app-view-drop");
    let seen = watch(&workspace, 10, &page, &app, None);
    wait_for(&workspace, 10, &seen, |tree| !shows_text(tree, "Loading"));
    let replica = Arc::clone(&workspace.inner);
    drop(workspace);
    assert_eq!(
        Arc::weak_count(&replica),
        0,
        "a view driver still holds the replica"
    );
    assert_eq!(
        Arc::strong_count(&replica),
        1,
        "a background thread still holds the replica"
    );
}

#[test]
fn closing_the_last_view_then_dropping_the_workspace_leaves_no_thread_holding_the_replica() {
    let (_folder, workspace, page, app) = todo_fixture("app-view-close-drop");
    let seen = watch(&workspace, 11, &page, &app, None);
    wait_for(&workspace, 11, &seen, |tree| !shows_text(tree, "Loading"));
    workspace.close_app_view(11);
    let replica = Arc::clone(&workspace.inner);
    drop(workspace);
    assert_eq!(
        Arc::weak_count(&replica),
        0,
        "a view driver still holds the replica"
    );
    assert_eq!(
        Arc::strong_count(&replica),
        1,
        "a background thread still holds the replica"
    );
}

#[test]
fn a_replica_held_after_its_workspace_drops_fails_its_database_use() {
    let (_folder, workspace, _page, _app) = todo_fixture("app-view-closed-database");
    let replica = Arc::clone(&workspace.inner);
    drop(workspace);
    let mut inner = replica
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    assert!(
        inner.workspace.remembered("probe").is_err(),
        "the database still answers after its Workspace dropped"
    );
}

const PRESS_UI: &str = r#"import { Stack, Text, Button, useAction, useQuery } from "liquid:app";

export default function Press() {
  const rows = useQuery("open", {});
  const addTask = useAction("addTask");
  return (
    <Stack>
      {rows === undefined ? <Text>Loading</Text> : rows.map((row) => <Text>{row}</Text>)}
      <Button onPress={async () => { await addTask({ title: "pressed" }); }}>Add</Button>
    </Stack>
  );
}
"#;

fn count_text(tree: &Value, text: &str) -> usize {
    tree["children"].as_array().map_or(0, |children| {
        children
            .iter()
            .map(|child| usize::from(child == text) + count_text(child, text))
            .sum()
    })
}

#[test]
fn a_refused_open_leaves_the_worker_serving_the_views_already_open() {
    let (_folder, workspace, page, app) = app_with_ui("app-view-refused-open", PRESS_UI);
    let outsider = workspace
        .apply(BridgeMutation {
            role_setup: Some(BridgeRoleSetup {
                name: "Outsider".into(),
                sensitive: every_kind(),
                grants: Vec::new(),
            }),
            ..mutation(BridgeMutationKind::CreateRole)
        })
        .unwrap()
        .role
        .unwrap();
    let owner_seen = watch(&workspace, 2, &page, &app, None);
    let tree = wait_for(&workspace, 2, &owner_seen, |tree| {
        !shows_text(tree, "Loading")
    });
    let refused = watch(&workspace, 3, &page, &app, Some(outsider));
    outcome_where(&refused, |item| matches!(item, ViewOutcome::Refused(_)));
    workspace
        .send_app_event(2, handler(&tree, "Button", "onPress"), "null".into())
        .unwrap();
    wait_for(&workspace, 2, &owner_seen, |tree| {
        shows_text(tree, "pressed")
    });
    workspace.settle_reruns();
    assert_eq!(count_text(&tree_of(&owner_seen).unwrap(), "pressed"), 1);
    workspace.close_app_view(2);
    workspace.close_app_view(3);
}

const STATIC_UI: &str = r#"import { Stack, Text } from "liquid:app";

export default function Static() {
  return (
    <Stack>
      <Text>Ready</Text>
    </Stack>
  );
}
"#;

#[test]
fn a_view_without_query_watches_fails_when_a_change_removes_its_app() {
    let (_folder, workspace, page, app) = app_with_ui("app-view-removed", STATIC_UI);
    let seen = watch(&workspace, 2, &page, &app, None);
    wait_for(&workspace, 2, &seen, |tree| shows_text(tree, "Ready"));
    workspace
        .apply_core(Mutation::DeletePage {
            page: PageId::parse(&page).unwrap(),
        })
        .unwrap();
    outcome_where(&seen, |item| {
        matches!(item, ViewOutcome::Refused(_) | ViewOutcome::Crashed(_))
    });
    workspace.close_app_view(2);
}
