use std::collections::HashMap;
use std::os::unix::fs::PermissionsExt;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use liquid_app_runtime::{Asset, Confinement, FontFacts};
use liquid_core::{AppRuntime, BlockId, Mutation, PageId};
use serde_json::{Value, json};

use super::access::every_kind;
use super::app::{app_on_new_page, test_app_runtime};
use super::reach::Progress;
use super::tidy::end_tidying;
use super::workspace::{Folder, mutation, open};
use crate::api::replica::LiquidWorkspace;
use crate::api::role::{BridgeAllows, BridgeGrant, BridgeRoleSetup, BridgeTargetKind};
use crate::api::workspace::{BridgeAppPicture, BridgeMutation, BridgeMutationKind};
use crate::app_view::{joined, merged};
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
    addTasks: action({ description: "Adds many tasks", args: { titles: text() } }, (db, args) => {
      for (const title of JSON.parse(args.titles)) db.table(items).insert({ title });
      return "added";
    }),
  },
});
"#;

pub(super) const TODO_UI: &str = r#"import { useAction, useQuery, useState } from "liquid:app";

export default function Todos() {
  const rows = useQuery("open", {});
  const addTask = useAction("addTask");
  const [title, setTitle] = useState("");
  const [error, setError] = useState("");
  return (
    <main>
      {rows === undefined ? <p>Loading</p> : rows.map((row) => <p>{row}</p>)}
      <input aria-label="Title" value={title} onChange={(event) => setTitle(event.target.value)} />
      <button onClick={async () => {
        try {
          await addTask({ title });
          setTitle("");
        } catch (failure) {
          setError(failure.message);
        }
      }}>Add</button>
      {error ? <p>{error}</p> : null}
    </main>
  );
}
"#;

const READ_ONLY: BridgeAllows = BridgeAllows {
    read: true,
    comment: false,
    propose: false,
    apply: false,
    approve: false,
    manage: false,
};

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

fn reader_of(workspace: &LiquidWorkspace, app: &str) -> String {
    workspace
        .apply(BridgeMutation {
            role_setup: Some(BridgeRoleSetup {
                name: "Reader".into(),
                sensitive: every_kind(),
                grants: vec![BridgeGrant {
                    kind: BridgeTargetKind::App,
                    id: Some(app.into()),
                    allows: READ_ONLY,
                    actions: None,
                }],
            }),
            ..mutation(BridgeMutationKind::CreateRole)
        })
        .unwrap()
        .role
        .unwrap()
}

fn apply_ui(workspace: &LiquidWorkspace, page: &str, app: &str, ui: String) {
    let (page_id, app_id) = (PageId::parse(page).unwrap(), BlockId::parse(app).unwrap());
    workspace
        .done(Mutation::SetAppDraftFile {
            page: page_id.clone(),
            block: app_id.clone(),
            path: "ui.tsx".into(),
            text: ui,
        })
        .unwrap();
    workspace
        .done(Mutation::SetAppDraftSummary {
            page: page_id.clone(),
            block: app_id.clone(),
            summary: "Saves instead of adds".into(),
        })
        .unwrap();
    workspace
        .done(Mutation::SetAppDraftCheck {
            page: page_id.clone(),
            block: app_id.clone(),
            summary: "Checked".into(),
        })
        .unwrap();
    workspace
        .done(Mutation::ApplyAppDraft {
            page: page_id,
            block: app_id,
            number: 2,
            confirm: false,
        })
        .unwrap();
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
    seen.iter().rev().find_map(|item| match item {
        ViewOutcome::Tree(tree) => Some(Value::clone(tree)),
        _ => None,
    })
}

fn shown_loading(seen: &Seen) -> bool {
    seen.lock().unwrap().iter().any(|item| match item {
        ViewOutcome::Tree(tree) => shows_text(tree, "Loading"),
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
    let reached = || (seen.lock().unwrap().len(), workspace.newest_action());
    let mut progress = Progress::from(reached());
    loop {
        workspace.settle_reruns();
        let delivered = seen.lock().unwrap().len();
        workspace.confirm_app_view(view, delivered as i64);
        if let Some(tree) = tree_of(seen)
            && condition(&tree)
        {
            let shown = seen.lock().unwrap().len();
            workspace.confirm_app_view(view, shown as i64);
            return tree;
        }
        assert!(
            !progress.stopped(reached),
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

fn send(workspace: &LiquidWorkspace, view: i64, tree: &Value, handler: i64, mut value: Value) {
    value["opened"] = tree["css"]["opened"].clone();
    workspace
        .send_app_event(view, handler, value.to_string())
        .unwrap();
}

fn press(workspace: &LiquidWorkspace, view: i64, tree: &Value) {
    let clicked = handler(tree, "button", "onClick");
    send(workspace, view, tree, clicked, json!({}));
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
    find_node(tree, "input")?["props"]["value"].as_str()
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

    let changed = handler(&tree, "input", "onChange");
    send(&workspace, 1, &tree, changed, json!({"value": "Walk"}));
    let typed = wait_for(&workspace, 1, &seen, |tree| {
        field_value(tree) == Some("Walk")
    });

    press(&workspace, 1, &typed);
    wait_for(&workspace, 1, &seen, |tree| {
        shows_text(tree, "Walk") && field_value(tree) == Some("")
    });
    workspace.close_app_view(1);
}

#[test]
fn a_viewer_whose_role_only_reads_gets_the_refusal_of_its_action() {
    let (_folder, workspace, page, app) = todo_fixture("app-view-reader");
    let reader = reader_of(&workspace, &app);
    let seen = watch(&workspace, 2, &page, &app, Some(reader));
    let tree = wait_for(&workspace, 2, &seen, |tree| !shows_text(tree, "Loading"));
    press(&workspace, 2, &tree);
    wait_for(&workspace, 2, &seen, |tree| {
        shows_text(tree, "the caller's Role does not allow running addTask")
    });
    workspace.close_app_view(2);
}

const EAGER_UI: &str = r#"import { useAction, useQuery } from "liquid:app";

export default function Eager() {
  const rows = useQuery("open", {}) ?? [];
  const addTask = useAction("addTask");
  const add = async () => {
    for (let i = 0; i < 65; i++) await addTask({ title: "More" });
  };
  return <main><button onClick={add}>Add</button><p>{`${rows.length} rows`}</p></main>;
}
"#;

#[test]
fn a_view_that_starts_too_many_actions_at_once_keeps_its_first_64_and_stays_open() {
    let (_folder, workspace, page, app) = app_with_ui("app-view-eager", EAGER_UI);
    let seen = watch(&workspace, 3, &page, &app, None);
    let tree = wait_for(&workspace, 3, &seen, |tree| shows_text(tree, "0 rows"));
    press(&workspace, 3, &tree);
    let limit = "App starts more than 64 actions in one call; \
                 one action can change up to 500 rows";
    wait_for(&workspace, 3, &seen, |tree| {
        let told = tree["css"]["asks"].to_string();
        shows_text(tree, "64 rows") && told.contains(limit)
    });
    workspace.close_app_view(3);
}

#[test]
fn a_view_shows_the_rows_of_all_its_actions_once_they_are_done() {
    let (folder, workspace, page, app) = app_with_ui("app-view-once", EAGER_UI);
    let starts = folder.0.join("starts");
    let program = folder.0.join("worker");
    let worker = test_app_runtime().program;
    let script = format!(
        "#!/bin/sh\nprintf s >> '{}'\nexec '{}' \"$@\"\n",
        starts.display(),
        worker.display()
    );
    std::fs::write(&program, script).unwrap();
    std::fs::set_permissions(&program, PermissionsExt::from_mode(0o700)).unwrap();
    let confinement = Confinement::UnconfinedForTests;
    let runtime = AppRuntime {
        program,
        confinement,
    };
    workspace
        .with_core(|core| core.set_app_runtime(runtime))
        .unwrap();
    let seen = watch(&workspace, 10, &page, &app, None);
    let tree = wait_for(&workspace, 10, &seen, |tree| shows_text(tree, "0 rows"));
    let started = || std::fs::read(&starts).unwrap().len();
    let before = started();
    press(&workspace, 10, &tree);
    wait_for(&workspace, 10, &seen, |tree| shows_text(tree, "64 rows"));
    let started = started() - before;
    assert!(started <= 2, "{started} App workers started for one call");
    let seen = seen.lock().unwrap();
    let between = |tree: &Value| {
        let text = tree.to_string();
        (1..64).any(|rows| text.contains(&format!("\"{rows} rows\"")))
    };
    assert!(
        !seen
            .iter()
            .any(|item| matches!(item, ViewOutcome::Tree(tree) if between(tree))),
        "{seen:?}"
    );
    drop(seen);
    workspace.close_app_view(10);
}

#[test]
fn a_view_ends_with_the_rows_the_workspace_has_however_its_actions_end() {
    let refused = "await addTasks({ titles: \"no list\" });";
    for (name, after, crash) in [
        ("done", "", None),
        ("refused", refused, None),
        (
            "refused-caught",
            "await addTasks({ titles: \"no list\" }).catch(() => {});",
            None,
        ),
        ("failed", "throw new Error(\"stop\");", None),
        (
            "too-many",
            "for (;;) await addTask({ title: \"More\" });",
            None,
        ),
        ("endless", "for (;;) {}", None),
        ("lost", "await addTask({ title: \"More\" });", Some(3)),
    ] {
        let ui = EAGER_UI
            .replace(
                "  const add =",
                "  const addTasks = useAction(\"addTasks\");\n  const add =",
            )
            .replace("i < 65", "i < 3")
            .replace(
                "({ title: \"More\" });\n",
                &format!("({{ title: \"More\" }});\n    {after}\n"),
            );
        let (_folder, workspace, page, app) = app_with_ui(&format!("app-view-ends-{name}"), &ui);
        let views = [11, 12].map(|view| (view, watch(&workspace, view, &page, &app, None)));
        let ended = usize::from(name == "endless");
        let shown = |rows: usize| {
            for (view, seen) in &views[if rows > 0 { ended } else { 0 }..] {
                wait_for(&workspace, *view, seen, |tree| {
                    shows_text(tree, &format!("{rows} rows"))
                });
            }
        };
        shown(0);
        let tree = tree_of(&views[0].1).unwrap();
        if let Some(after) = crash {
            workspace.crash_app_view_worker(11, after);
        }
        press(&workspace, 11, &tree);
        let rows = if name == "too-many" { 64 } else { 3 };
        shown(rows);
        workspace.run_app_action(&page, &app, "addTask", json!({"title": "Later"}));
        shown(rows + 1);
        if name == "endless" {
            let crashed = |item: &ViewOutcome| matches!(item, ViewOutcome::Crashed(told) if told.ends_with("; actions done before: 3"));
            let (view, seen) = &views[0];
            let mut progress = Progress::from(0);
            while !seen.lock().unwrap().last().is_some_and(crashed) {
                let shown = seen.lock().unwrap().len();
                workspace.confirm_app_view(*view, shown as i64);
                assert!(!progress.stopped(|| shown), "{seen:?}");
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        for (view, _) in &views {
            workspace.close_app_view(*view);
        }
    }
}

#[test]
fn a_view_whose_worker_stops_opens_again_and_still_says_why_and_what_was_done() {
    let (_folder, workspace, page, app) = app_with_ui("app-view-stopped", EAGER_UI);
    let seen = watch(&workspace, 5, &page, &app, None);
    let tree = wait_for(&workspace, 5, &seen, |tree| shows_text(tree, "0 rows"));
    workspace.crash_app_view_worker(5, 3);
    press(&workspace, 5, &tree);
    let tree = wait_for(&workspace, 5, &seen, |tree| shows_text(tree, "3 rows"));
    let told = tree["css"]["asks"].to_string();
    assert!(
        told.contains("the App worker stopped; actions done before: 3"),
        "{told}"
    );
    workspace.close_app_view(5);
}

#[test]
fn a_view_that_reaches_its_limit_keeps_saying_what_was_done_when_its_rows_change() {
    let endless = EAGER_UI.replace("i < 65", "i < 3").replace(
        "addTask({ title: \"More\" });\n",
        "addTask({ title: \"More\" });\n    for (;;) {}\n",
    );
    let (_folder, workspace, page, app) = app_with_ui("app-view-limit", &endless);
    let seen = watch(&workspace, 6, &page, &app, None);
    let tree = wait_for(&workspace, 6, &seen, |tree| shows_text(tree, "0 rows"));
    press(&workspace, 6, &tree);
    let crashed = |item: &ViewOutcome| matches!(item, ViewOutcome::Crashed(_));
    let mut progress = Progress::from(0);
    let mut confirmed = || {
        let shown = seen.lock().unwrap().len();
        workspace.confirm_app_view(6, shown as i64);
        assert!(!progress.stopped(|| shown), "{seen:?}");
        std::thread::sleep(Duration::from_millis(5));
    };
    while !seen.lock().unwrap().iter().any(crashed) {
        confirmed();
    }
    workspace.settle_reruns();
    confirmed();
    workspace.close_app_view(6);
    while Arc::strong_count(&seen) > 1 {
        confirmed();
    }
    let seen = seen.lock().unwrap();
    let mut told = seen.iter().filter(|item| crashed(item));
    assert!(
        told.all(|item| matches!(item, ViewOutcome::Crashed(told) if told.ends_with("; actions done before: 3"))),
        "{seen:?}"
    );
}

#[test]
fn a_view_that_loses_its_worker_twice_still_says_why_until_the_person_has_seen_it() {
    let (_folder, workspace, page, app) = app_with_ui("app-view-twice", EAGER_UI);
    let seen = [7, 8].map(|view| watch(&workspace, view, &page, &app, None));
    let shows = |at: usize, after: usize, rows: &str| {
        wait_for(&workspace, 7 + at as i64, &seen[at], |tree| {
            seen[at].lock().unwrap().len() > after && shows_text(tree, rows)
        })
    };
    let tree = shows(0, 0, "0 rows");
    let mut other = shows(1, 0, "0 rows");
    workspace.crash_app_view_worker(7, 3);
    press(&workspace, 7, &tree);
    let told = |tree: &Value| {
        let asks = tree["css"]["asks"].to_string();
        asks.contains("the App worker stopped; actions done before: 3")
    };
    let step = |view: i64, tree: &Value, ran: u64| {
        let step = json!({"op": "read", "ran": ran});
        send(&workspace, view, tree, 0, step);
    };
    let mut lose_it_again = || {
        other = wait_for(&workspace, 8, &seen[1], |tree| {
            shows_text(tree, "3 rows") && tree["css"]["opened"] != other["css"]["opened"]
        });
        let after = seen[0].lock().unwrap().len();
        workspace.crash_app_view_worker(7, 0);
        step(8, &other, 0);
        shows(0, after, "3 rows")
    };
    assert!(told(&shows(0, 0, "3 rows")));
    let tree = lose_it_again();
    assert!(told(&tree));
    step(7, &tree, 1);
    assert!(!told(&lose_it_again()));
    for view in [7, 8] {
        workspace.close_app_view(view);
    }
}

#[test]
fn a_view_that_keeps_ending_its_worker_stops_until_its_app_changes_while_the_others_go_on() {
    let ui = EAGER_UI
        .replace("useQuery }", "useEffect, useQuery }")
        .replace(
            "  return <main>",
            "  useEffect(() => { addTask({ title: \"More\" }).catch(() => {}); }, []);\n  return <main>",
        );
    let (_folder, workspace, page, app) = app_with_ui("app-view-ending", &ui);
    let reader = reader_of(&workspace, &app);
    let sound = watch(&workspace, 13, &page, &app, Some(reader));
    wait_for(&workspace, 13, &sound, |tree| shows_text(tree, "0 rows"));
    workspace.crash_app_view_worker(13, 1);
    let workspace = Arc::new(workspace);
    let ending: Seen = Arc::default();
    let sink = ending.clone();
    let over = |item: &ViewOutcome| matches!(item, ViewOutcome::Crashed(told) if told.contains("This view stopped 3 times in a row"));
    let (held, at) = (Arc::downgrade(&workspace), (page.clone(), app.clone()));
    workspace
        .watch_app_view(14, page.clone(), app.clone(), None, move |item| {
            if over(&item) {
                let workspace = held.upgrade().unwrap();
                apply_ui(&workspace, &at.0, &at.1, EAGER_UI.replace("Add<", "Save<"));
            }
            sink.lock().unwrap().push(item);
            true
        })
        .unwrap();
    workspace.confirm_app_view(14, i64::MAX);
    let style = json!({"op": "style", "turn": 1, "version": 1, "around": {}});
    let mut answered = 0;
    let mut progress = Progress::from(0);
    while !ending.lock().unwrap().iter().any(over) {
        let shown = ending.lock().unwrap().len();
        if shown > answered {
            answered = shown;
            if let Some(tree) = tree_of(&ending) {
                send(&workspace, 14, &tree, 0, style.clone());
            }
        }
        assert!(!progress.stopped(|| 0), "{shown} shown: {ending:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
    for (view, seen) in [(13, &sound), (14, &ending)] {
        wait_for(&workspace, view, seen, |tree| {
            shows_text(tree, "Save") && shows_text(tree, "3 rows")
        });
        workspace.close_app_view(view);
    }
}

#[test]
fn an_app_that_ends_its_worker_before_it_opened_is_not_loaded_without_end() {
    for loaded in ["", r#"{"status":"loaded","declaration":null,"notes":[]}"#] {
        never_opens(loaded);
    }
}

fn never_opens(loaded: &str) {
    let (folder, workspace, page, app) = todo_fixture("app-view-loading");
    let starts = folder.0.join("starts");
    let program = folder.0.join("worker");
    let reply = match loaded.len() {
        0 => String::new(),
        size => format!("printf '\\000\\000\\000\\{size:03o}%s' '{loaded}'\n"),
    };
    let script = format!(
        "#!/bin/sh\nprintf s >> '{}'\nhead -c 1 >/dev/null\n{reply}",
        starts.display()
    );
    std::fs::write(&program, script).unwrap();
    std::fs::set_permissions(&program, PermissionsExt::from_mode(0o700)).unwrap();
    let confinement = Confinement::UnconfinedForTests;
    let runtime = AppRuntime {
        program,
        confinement,
    };
    workspace
        .with_core(|core| core.set_app_runtime(runtime))
        .unwrap();
    let seen = watch(&workspace, 18, &page, &app, None);
    let over = |item: &ViewOutcome| matches!(item, ViewOutcome::Crashed(told) if told.contains("3 times in a row"));
    let begun = || std::fs::read(&starts).map_or(0, |starts| starts.len());
    let mut progress = Progress::from(0);
    while !seen.lock().unwrap().iter().any(over) {
        assert!(!progress.stopped(begun), "{seen:?}");
        let ended = || std::thread::sleep(Duration::from_millis(20));
        workspace.with_core(|_| ended()).unwrap();
        ended();
    }
    let started = begun();
    assert!((3..=6).contains(&started), "{started} for {loaded:?}");
    workspace.close_app_view(18);
}

#[test]
fn what_was_sent_to_a_replaced_view_never_reaches_the_one_that_took_its_place() {
    let ui = EAGER_UI.replace(
        "for (let i = 0; i < 65; i++) await addTask({ title: \"More\" });",
        "await addTask({ title: \"More\" });",
    );
    let (_folder, workspace, page, app) = app_with_ui("app-view-late", &ui);
    let seen = watch(&workspace, 15, &page, &app, None);
    let shows = |rows: &str| wait_for(&workspace, 15, &seen, |tree| shows_text(tree, rows));
    let replaced = shows("0 rows");
    let press = |tree: &Value| press(&workspace, 15, tree);
    let read = |tree: &Value, ran: u64| {
        let read = json!({"op": "read", "ran": ran});
        send(&workspace, 15, tree, 0, read);
    };
    workspace.crash_app_view_worker(15, 1);
    press(&replaced);
    press(&replaced);
    let tree = shows("1 rows");
    press(&replaced);
    let unnumbered = handler(&tree, "button", "onClick");
    workspace
        .send_app_event(15, unnumbered, "{}".into())
        .unwrap();
    read(&replaced, 1);
    assert_ne!(tree["css"]["opened"], replaced["css"]["opened"]);
    workspace.crash_app_view_worker(15, 0);
    read(&tree, 0);
    let tree = wait_for(&workspace, 15, &seen, |next| {
        next["css"]["opened"] != tree["css"]["opened"] && shows_text(next, "1 rows")
    });
    let told = tree["css"]["asks"].to_string();
    assert!(told.contains("actions done before: 1"), "{told}");
    press(&tree);
    shows("2 rows");
    workspace.close_app_view(15);
}

#[test]
fn a_worker_lost_between_requests_counts_against_no_view_and_a_close_comes_before_the_next_try() {
    let (_folder, workspace, page, app) = todo_fixture("app-view-idle");
    let workspace = Arc::new(workspace);
    let (first, second): (Seen, Seen) = Default::default();
    let held = Arc::downgrade(&workspace);
    let closing = Arc::new(Mutex::new(false));
    let (sink, close) = (first.clone(), closing.clone());
    workspace
        .watch_app_view(16, page.clone(), app.clone(), None, move |item| {
            sink.lock().unwrap().push(item);
            if std::mem::take(&mut *close.lock().unwrap()) {
                held.upgrade().unwrap().close_app_view(17);
            }
            true
        })
        .unwrap();
    let sink = second.clone();
    workspace
        .watch_app_view(17, page.clone(), app.clone(), None, move |item| {
            sink.lock().unwrap().push(item);
            true
        })
        .unwrap();
    let ready = |tree: &Value| !shows_text(tree, "Loading");
    let mut shown =
        [(16, &first), (17, &second)].map(|(view, seen)| wait_for(&workspace, view, seen, ready));
    let again = |at: usize, view: i64, seen: &Seen, shown: &mut [Value; 2]| {
        let before = shown[at]["css"]["opened"].clone();
        shown[at] = wait_for(&workspace, view, seen, |tree| {
            tree["css"]["opened"] != before && ready(tree)
        });
    };
    for lost in 0..4 {
        let before = second.lock().unwrap().len();
        *closing.lock().unwrap() = lost == 3;
        let read = |tree: &Value| {
            send(&workspace, 16, tree, 0, json!({"op": "read", "ran": 0}));
        };
        read(&shown[0]);
        workspace.crash_app_view_worker(16, 0);
        read(&shown[0]);
        again(0, 16, &first, &mut shown);
        if lost < 3 {
            again(1, 17, &second, &mut shown);
        } else {
            assert_eq!(second.lock().unwrap().len(), before);
        }
    }
    workspace.crash_app_view_worker(16, 0);
    let third = watch(&workspace, 18, &page, &app, None);
    again(0, 16, &first, &mut shown);
    wait_for(&workspace, 18, &third, ready);
    assert_eq!(first_error(&first), None);
    for view in [16, 18] {
        workspace.close_app_view(view);
    }
}

type Reply = Box<dyn FnMut(&LiquidWorkspace, i64, &Value) + Send>;

fn watch_and(
    workspace: &Arc<LiquidWorkspace>,
    view: i64,
    (page, app): (&str, &str),
    mut reply: Reply,
) -> Seen {
    let seen: Seen = Arc::default();
    let (sink, held) = (seen.clone(), Arc::downgrade(workspace));
    workspace
        .watch_app_view(view, page.into(), app.into(), None, move |item| {
            if let (ViewOutcome::Tree(tree), Some(workspace)) = (&item, held.upgrade()) {
                reply(&workspace, view, tree);
            }
            sink.lock().unwrap().push(item);
            true
        })
        .unwrap();
    workspace.confirm_app_view(view, i64::MAX);
    seen
}

fn styled(workspace: &LiquidWorkspace, view: i64, tree: &Value, turn: usize) {
    let around = json!({"width": 100 + turn});
    let style = json!({"op": "style", "turn": turn, "version": 1, "around": around});
    send(workspace, view, tree, 0, style);
}

#[test]
fn a_view_that_is_always_busy_lets_another_view_of_its_app_open() {
    let (_folder, workspace, page, app) = app_with_ui("app-view-busy", STATIC_UI);
    let workspace = Arc::new(workspace);
    let other: Seen = Arc::default();
    let before = Arc::new(Mutex::new(0));
    let waited = before.clone();
    let (sink, at, mut turn) = (other.clone(), (page.clone(), app.clone()), 0);
    let busy = watch_and(
        &workspace,
        20,
        (&page, &app),
        Box::new(move |workspace, view, tree| {
            if turn == 0 {
                let (sink, page, app) = (sink.clone(), at.0.clone(), at.1.clone());
                let deliver = move |item| {
                    sink.lock().unwrap().push(item);
                    true
                };
                workspace
                    .watch_app_view(21, page, app, None, deliver)
                    .unwrap();
            }
            turn += 1;
            if turn < 24 {
                styled(workspace, view, tree, turn);
            }
            if sink.lock().unwrap().is_empty() {
                *waited.lock().unwrap() += 1;
            }
        }),
    );
    let mut progress = Progress::from(0);
    while busy.lock().unwrap().len() < 24 || other.lock().unwrap().is_empty() {
        assert!(!progress.stopped(|| busy.lock().unwrap().len()), "{busy:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
    let waited = *before.lock().unwrap();
    assert!(waited <= 3, "{waited} replies came first");
    for view in [20, 21] {
        workspace.close_app_view(view);
    }
}

#[test]
fn an_app_whose_worker_is_lost_after_each_opening_stops_until_it_is_opened_or_changed() {
    for (name, views, styles) in [("one", &[22][..], true), ("two", &[22, 23][..], false)] {
        let named = format!("app-view-lost-{name}");
        let (_folder, workspace, page, app) = app_with_ui(&named, STATIC_UI);
        let workspace = Arc::new(workspace);
        let losses = Arc::new(Mutex::new(0));
        let shown = views.iter().map(|view| {
            let losses = losses.clone();
            let reply: Reply = Box::new(move |workspace, view, tree| {
                let mut losses = losses.lock().unwrap();
                if *losses < 12 {
                    *losses += 1;
                    workspace.crash_app_view_worker(view, 0);
                    if styles {
                        styled(workspace, view, tree, 1);
                    }
                }
            });
            (*view, watch_and(&workspace, *view, (&page, &app), reply))
        });
        let shown: Vec<_> = shown.collect();
        for (_, seen) in &shown {
            outcome_where(
                seen,
                |item| matches!(item, ViewOutcome::Crashed(told) if told.contains("3 times in a row")),
            );
        }
        let lost = std::mem::replace(&mut *losses.lock().unwrap(), 12);
        assert!(lost <= 4, "{name}: {lost} losses");
        let again = watch(&workspace, 24, &page, &app, None);
        wait_for(&workspace, 24, &again, |tree| shows_text(tree, "Ready"));
        apply_ui(&workspace, &page, &app, STATIC_UI.replace("Ready", "New"));
        for (view, seen) in shown.iter().chain([&(24, again)]) {
            wait_for(&workspace, *view, seen, |tree| shows_text(tree, "New"));
            workspace.close_app_view(*view);
        }
    }
}

#[test]
fn a_view_that_adds_many_rows_in_one_action_adds_them_all_and_one_undo_takes_them_back() {
    let at_once = EAGER_UI.replace("\"addTask\"", "\"addTasks\"").replace(
        "for (let i = 0; i < 65; i++) await addTask({ title: \"More\" });",
        "await addTask({ titles: JSON.stringify(Array(65).fill(\"More\")) });",
    );
    let (_folder, workspace, page, app) = app_with_ui("app-view-many", &at_once);
    let seen = watch(&workspace, 4, &page, &app, None);
    let tree = wait_for(&workspace, 4, &seen, |tree| shows_text(tree, "0 rows"));
    press(&workspace, 4, &tree);
    let tree = wait_for(&workspace, 4, &seen, |tree| shows_text(tree, "65 rows"));
    assert_eq!(tree["css"]["asks"], json!([]));
    assert!(workspace.undo().unwrap().is_some());
    wait_for(&workspace, 4, &seen, |tree| shows_text(tree, "0 rows"));
    workspace.close_app_view(4);
}

#[test]
fn a_view_and_its_app_calls_recover_with_current_data_after_the_app_worker_stops() {
    let (_folder, workspace, page, app) = todo_fixture("app-view-restart");
    let seen = watch(&workspace, 9, &page, &app, None);
    wait_for(&workspace, 9, &seen, |tree| !shows_text(tree, "Loading"));
    workspace.crash_app_view_worker(9, 0);
    workspace.run_app_action(&page, &app, "addTask", json!({"title": "Walk"}));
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
fn an_open_view_reopens_with_a_fresh_session_when_its_app_files_change() {
    let (_folder, workspace, page, app) = todo_fixture("app-view-reopen");
    let seen = watch(&workspace, 5, &page, &app, None);
    let initial = wait_for(&workspace, 5, &seen, |tree| !shows_text(tree, "Loading"));
    let changed = handler(&initial, "input", "onChange");
    send(&workspace, 5, &initial, changed, json!({"value": "Before"}));
    wait_for(&workspace, 5, &seen, |tree| {
        field_value(tree) == Some("Before")
    });

    let ui = TODO_UI.replace("Add</button>", "Save</button>");
    apply_ui(&workspace, &page, &app, ui);
    let tree = wait_for(&workspace, 5, &seen, |tree| {
        shows_text(tree, "Save") && !shows_text(tree, "Loading")
    });
    assert_eq!(first_error(&seen), None, "the view failed on the change");
    assert_eq!(field_value(&tree), Some(""));

    let changed = handler(&tree, "input", "onChange");
    send(&workspace, 5, &tree, changed, json!({"value": "Walk"}));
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
fn dropping_the_workspace_ends_its_view_before_the_drop_returns() {
    let (_folder, workspace, page, app) = todo_fixture("app-view-drop");
    let seen = watch(&workspace, 10, &page, &app, None);
    wait_for(&workspace, 10, &seen, |tree| !shows_text(tree, "Loading"));
    let replica = Arc::clone(&workspace.inner);
    end_tidying(&replica);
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

const STATIC_UI: &str = r#"export default function Static() {
  return (
    <main>
      <p>Ready</p>
    </main>
  );
}
"#;

#[test]
fn a_view_without_query_watches_fails_when_a_change_removes_its_app() {
    let (_folder, workspace, page, app) = app_with_ui("app-view-removed", STATIC_UI);
    let seen = watch(&workspace, 2, &page, &app, None);
    wait_for(&workspace, 2, &seen, |tree| shows_text(tree, "Ready"));
    workspace
        .done(Mutation::DeletePage {
            page: PageId::parse(&page).unwrap(),
        })
        .unwrap();
    outcome_where(&seen, |item| {
        matches!(item, ViewOutcome::Refused(_) | ViewOutcome::Crashed(_))
    });
    workspace.close_app_view(2);
}

fn held(workspace: &LiquidWorkspace, page: &str, app: &str, assets: &[(&str, Asset, &[u8])]) {
    let (page, block) = (PageId::parse(page).unwrap(), BlockId::parse(app).unwrap());
    for (path, facts, bytes) in assets {
        let asset = workspace.with_core(|core| core.keep_asset(facts.clone(), bytes));
        let asset = Mutation::SetAppDraftAsset {
            page: page.clone(),
            block: block.clone(),
            path: (*path).into(),
            asset: asset.unwrap().unwrap(),
        };
        workspace.done(asset).unwrap();
    }
    let checked = Mutation::SetAppDraftCheck {
        page: page.clone(),
        block: block.clone(),
        summary: "Checked".into(),
    };
    workspace.done(checked).unwrap();
    let applied = Mutation::ApplyAppDraft {
        page,
        block,
        number: 2,
        confirm: false,
    };
    workspace.done(applied).unwrap();
}

#[test]
fn a_picture_is_read_by_its_path_and_described_beside_the_code() {
    let (_folder, workspace, page, app) = todo_fixture("app-view-picture");
    let (picture, font) = (vec![7; 1_500_000], b"a font".to_vec());
    let size = Asset::Picture {
        width: 40,
        height: 30,
    };
    let assets = [
        ("img/hero.png", size, &picture[..]),
        ("own.ttf", font_facts(), &font[..]),
    ];
    held(&workspace, &page, &app, &assets);
    let read = |path: &str| workspace.app_picture(page.clone(), app.clone(), path.into());
    let read_back = BridgeAppPicture {
        bytes: picture,
        width: 40,
        height: 30,
    };
    assert_eq!(read("img/hero.png").unwrap(), Some(read_back));
    for other in ["own.ttf", "ui.tsx", "none.png"] {
        assert_eq!(read(other).unwrap(), None, "{other}");
    }

    let listed: Value =
        serde_json::from_str(&workspace.app_files(page.clone(), app.clone()).unwrap()).unwrap();
    let told = listed["files"]["img/hero.png"].as_str().unwrap();
    assert!(
        told.starts_with("Picture, 40 × 30, 1.5 MB\nSHA-256 "),
        "{told}"
    );
    assert!(
        listed["files"]["own.ttf"]
            .as_str()
            .unwrap()
            .starts_with("Font, 6 bytes")
    );
}

fn font_facts() -> Asset {
    Asset::Font(FontFacts {
        bytes: 1,
        dropped: Vec::new(),
        measures: None,
    })
}

#[test]
fn a_font_leaves_the_workspace_only_rebuilt_and_only_once() {
    let ahem = include_bytes!("../../../app/test/css_conformance/Ahem.ttf");
    let (_folder, workspace, page, app) = todo_fixture("app-view-fonts");
    let assets = [
        ("good.ttf", font_facts(), &ahem[..]),
        ("bad.woff2", font_facts(), b"wOF2 but nothing else"),
    ];
    held(&workspace, &page, &app, &assets);
    let fonts = |files: &[&str], held: &[&String]| {
        let files = files.iter().map(ToString::to_string).collect();
        let held = held.iter().map(ToString::to_string).collect();
        workspace.app_fonts(page.clone(), app.clone(), files, held)
    };
    let family = fonts(&["good.ttf", "bad.woff2", "missing.ttf"], &[]).unwrap();
    let [font] = family.fonts.as_slice() else {
        panic!("one font of three is readable");
    };
    assert!(font.starts_with(&[0, 1, 0, 0]) && font != ahem);
    let number = |at: usize| u32::from_be_bytes(font[at..at + 4].try_into().unwrap()) as usize;
    let tables = usize::from(u16::from_be_bytes([font[4], font[5]]));
    let tables = (0..tables).map(|table| 12 + 16 * table);
    let tables: HashMap<_, _> = tables
        .map(|at| {
            (
                &font[at..at + 4],
                &font[number(at + 8)..][..number(at + 12)],
            )
        })
        .collect();
    for name in [
        &b"cmap"[..],
        b"glyf",
        b"head",
        b"hhea",
        b"hmtx",
        b"loca",
        b"maxp",
    ] {
        assert!(tables[name].len() > 5, "{name:?}");
    }
    let again = fonts(&["good.ttf", "bad.woff2"], &[&family.key]).unwrap();
    assert_eq!((again.key, again.fonts.len()), (family.key, 0));
    assert!(fonts(&["bad.woff2"], &[]).unwrap().fonts.is_empty());
    assert!(fonts(&["good.ttf"; 17], &[]).is_err());

    workspace
        .with_core(|core| {
            let mut runtime = test_app_runtime();
            runtime.program = "/nowhere".into();
            core.set_app_runtime(runtime);
        })
        .unwrap();
    assert!(fonts(&["good.ttf"], &[]).is_err());
}

#[test]
fn a_drawing_and_a_tree_that_wait_survive_the_answers_that_follow_them() {
    let drawn = json!({"type": "frame", "canvas": 2, "draw": [20], "turn": -3, "tree": null, "css": {"heard": 1}});
    let told =
        json!({"type": "frame", "canvas": null, "draw": [], "tree": null, "css": {"heard": 2}});
    let tree = json!({"type": "main", "css": {"heard": 1}});
    let both = merged(told.clone(), merged(drawn.clone(), tree.clone()));
    assert_eq!(both["canvas"], 2);
    assert_eq!(both["draw"], json!([20]));
    assert_eq!(both["tree"], tree);
    assert_eq!(both["css"]["heard"], 2);
    let next =
        json!({"type": "frame", "canvas": 0, "draw": [21], "tree": null, "css": {"heard": 3}});
    assert_eq!(merged(next, told)["draw"], json!([21]));

    let failure = || Some(ViewOutcome::Crashed("the App worker stopped".into()));
    assert_eq!(joined(drawn.clone(), failure()), failure().unwrap());
    let mut whole = drawn;
    whole["tree"] = tree;
    let shown = ViewOutcome::Tree(Arc::new(whole.clone()));
    assert_eq!(joined(whole, failure()), shown);
}
