use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use liquid_core::{BlockId, Mutation, PageId};
use serde_json::{Value, json};

use super::role::test_app_runtime;
use super::workspace::{Folder, mutation, open};
use crate::api::replica::LiquidWorkspace;
use crate::api::role::{BridgeAllows, BridgeGrant, BridgeRoleSetup, BridgeTargetKind};
use crate::api::workspace::{BridgeMutation, BridgeMutationKind};

const TODO_APP: &str = r#"import { app, query, action, table, text } from "liquid:app";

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

const TODO_UI: &str = r#"import { Stack, Text, Button, TextField, useAction, useQuery, useState } from "liquid:app";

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

type Seen = Arc<Mutex<Vec<Result<String, String>>>>;

fn todo_fixture(name: &str) -> (Folder, LiquidWorkspace, String, String) {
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
            area: Some(area),
            text: Some("Todos".into()),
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
            files: BTreeMap::from([
                ("app.ts".to_owned(), TODO_APP.to_owned()),
                ("ui.tsx".to_owned(), TODO_UI.to_owned()),
            ]),
        })
        .unwrap()
        .block
        .unwrap();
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
    let last = seen.iter().rev().find_map(|item| item.as_ref().ok())?;
    serde_json::from_str(last).ok()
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
    wait_for(&workspace, 1, &seen, |tree| shows_text(tree, "Loading"));
    let tree = wait_for(&workspace, 1, &seen, |tree| !shows_text(tree, "Loading"));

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
fn the_code_view_lists_the_files_of_the_app() {
    let (_folder, workspace, page, app) = todo_fixture("app-view-code");
    let listed: Value = serde_json::from_str(&workspace.app_files(page, app).unwrap()).unwrap();
    assert_eq!(listed["entry"], "app.ts");
    assert_eq!(listed["files"]["ui.tsx"], TODO_UI);
}

fn first_error(seen: &Seen) -> Option<String> {
    seen.lock()
        .unwrap()
        .iter()
        .find_map(|item| item.as_ref().err().cloned())
}

#[test]
fn a_view_is_refused_for_a_role_that_cannot_read_the_app() {
    let (_folder, workspace, page, app) = todo_fixture("app-view-no-read");
    let outsider = workspace
        .apply(BridgeMutation {
            role_setup: Some(BridgeRoleSetup {
                name: "Outsider".into(),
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
fn an_open_view_reopens_with_a_fresh_session_when_its_app_files_change() {
    let (_folder, workspace, page, app) = todo_fixture("app-view-reopen");
    let seen = watch(&workspace, 5, &page, &app, None);
    wait_for(&workspace, 5, &seen, |tree| !shows_text(tree, "Loading"));

    let ui = TODO_UI.replace("Add</Button>", "Save</Button>");
    workspace
        .apply_core(Mutation::SetAppFiles {
            page: PageId::parse(&page).unwrap(),
            block: BlockId::parse(&app).unwrap(),
            entry: "app.ts".into(),
            files: BTreeMap::from([
                ("app.ts".to_owned(), TODO_APP.to_owned()),
                ("ui.tsx".to_owned(), ui),
            ]),
            confirm: false,
        })
        .unwrap();
    let tree = wait_for(&workspace, 5, &seen, |tree| {
        shows_text(tree, "Save") && !shows_text(tree, "Loading")
    });
    assert_eq!(first_error(&seen), None, "the view failed on the change");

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
