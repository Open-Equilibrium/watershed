use crate::state::locked;
use std::os::unix::fs::PermissionsExt;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use liquid_app_runtime::{Asset, Confinement, FontFacts};
use liquid_core::{
    AppRuntime, AutomationSetup, BlockId, Mutation, Operation, PageId, RevertKind, Step, Trigger,
};
use serde_json::{Value, json};

use super::access::every_kind;
use super::app::{app_on_new_page, test_app_runtime};
use super::opening::Memory;
use super::reach::Progress;
use super::space::{Space, mutation, query};
use super::t3::until;
use super::workspace::{Folder, mutation, open, open_keyed, typed};
use crate::api::database::BridgeRow;
use crate::api::replica::LiquidWorkspace;
use crate::api::role::{BridgeAllows, BridgeGrant, BridgeRoleSetup, BridgeTargetKind};
use crate::api::workspace::{BridgeMutation, BridgeMutationKind};
use crate::app_action::act;
use crate::given::given;
use crate::state::Inner;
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

fn runs_worker(workspace: &LiquidWorkspace, folder: &Folder, script: &str) {
    let program = folder.0.join("worker");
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
}

fn reader_of(workspace: &LiquidWorkspace, app: &str) -> String {
    let grant = BridgeGrant {
        kind: BridgeTargetKind::App,
        id: Some(app.into()),
        allows: READ_ONLY,
        actions: None,
    };
    role_with(workspace, "Reader", vec![grant])
}

fn role_with(workspace: &LiquidWorkspace, name: &str, grants: Vec<BridgeGrant>) -> String {
    workspace
        .apply(BridgeMutation {
            role_setup: Some(BridgeRoleSetup {
                name: name.into(),
                sensitive: every_kind(),
                grants,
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
    let shown = workspace.with_core(|core| core.app_summary(&page_id, &app_id));
    workspace
        .done(Mutation::ApplyAppDraft {
            page: page_id,
            block: app_id,
            draft: shown.unwrap().unwrap().draft.unwrap().content,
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
fn a_busy_app_hears_one_tick_of_an_interval_at_a_time_and_none_after_it_closed() {
    let ui = r#"import { useAction, useInterval, useState } from "liquid:app";
let ticks = 0;
export default function Clock() {
  const [shown, show] = useState(0);
  const addTask = useAction("addTask");
  useInterval(() => { ticks++; if (shown === 2) addTask({ title: "late" }); }, 50);
  return <button onClick={() => show(ticks)}>{"Ticks " + shown}</button>;
}"#;
    let (_folder, workspace, page, app) = app_with_ui("interval-ticks", ui);
    let workspace = Arc::new(workspace);
    let early = |tree: &Value| shows_text(tree, "Ticks 0") || shows_text(tree, "Ticks 1");
    let seen = watch_and(
        &workspace,
        1,
        (&page, &app),
        Box::new(move |workspace, view, tree| {
            let timer = tree["css"]["timers"][0][0].as_i64().unwrap();
            for _ in 0..3 {
                send(workspace, view, tree, timer, json!({"interval": true}));
            }
            if early(tree) {
                press(workspace, view, tree);
            } else {
                workspace.close_app_view(view);
            }
        }),
    );
    let before = workspace.newest_action();
    let last = wait_for(&workspace, 1, &seen, |tree| !early(tree));
    assert!(shows_text(&last, "Ticks 2"), "{last}");
    let driver = locked(&workspace.inner).threads.pop().unwrap();
    driver.join().unwrap();
    assert_eq!(workspace.newest_action(), before);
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

    let listed = workspace.app_files(page.clone(), app.clone()).unwrap();
    let listed: Value = serde_json::from_str(&listed).unwrap();
    assert_eq!(listed["files"]["ui.tsx"], TODO_UI);
    workspace.close_app_view(1);
}

#[test]
fn only_what_a_person_presses_in_an_app_starts_an_automation() {
    let ui = r#"import { useAction, useEffect, useQuery } from "liquid:app";
export default function Todos() {
  const rows = useQuery("open", {}) ?? [];
  const addTask = useAction("addTask");
  const add = (title) => addTask({ title });
  useEffect(() => void add("mounted"), []);
  useEffect(() => void (rows.includes("awaited") && add("arrived")), [rows.includes("awaited")]);
  return <form onSubmit={(event) => { event.preventDefault(); add("sent"); }}>
    <p>{rows.join()}</p>
    <input aria-label="Title" onBlur={() => add("left")} />
    <button onClick={async () => {
      await Promise.resolve();
      await add("pressed");
      await add("awaited");
      setTimeout(() => add("later"), 50);
    }}>Go</button></form>;
}"#;
    let (_folder, workspace, page, app) = app_with_ui("app-starts", ui);
    let table = workspace.with_core(|core| core.tables()).unwrap();
    let table = table.unwrap().remove(0).id;
    let setup = Box::new(AutomationSetup {
        name: "Tell".into(),
        trigger: Some(Trigger::RowAdded(table)),
        conditions: Vec::new(),
        steps: vec![
            Step::Notify {
                message: "Hi".into(),
            }
            .into(),
        ],
        outside: false,
    });
    workspace
        .done(Mutation::CreateAutomation { setup })
        .unwrap();
    let seen = watch(&workspace, 1, &page, &app, None);
    let shows = |title: &str| {
        let holds = |tree: &Value| tree.to_string().contains(title);
        wait_for(&workspace, 1, &seen, holds)
    };
    let sent = |on: &str| json!({"sent": {"on": on, "seq": 1}});
    let tree = shows("Go");
    let placed = json!({"op": "style", "version": 1, "around": {}});
    send(&workspace, 1, &tree, 0, placed);
    let tree = shows("mounted");
    let left = handler(&tree, "input", "onBlur");
    send(&workspace, 1, &tree, left, sent("onBlur"));
    let tree = shows("left");
    let go = handler(&tree, "button", "onClick");
    send(&workspace, 1, &tree, go, sent("onClick"));
    shows("sent");
    let tree = shows("arrived");
    let timer = tree["css"]["timers"][0][0].as_i64().unwrap();
    send(&workspace, 1, &tree, timer, json!({}));
    shows("later");
    let history = workspace.with_core(|core| core.history(None, 50));
    let history = history.unwrap().unwrap();
    let runs = history
        .iter()
        .filter(|action| matches!(action.operation, Operation::Run { .. }));
    assert_eq!(runs.count(), 3, "pressed, awaited and sent");
    let quiet = history.iter().filter(|action| action.quiet);
    assert_eq!(quiet.count(), 4, "mounted, left, arrived and later");
}

#[test]
fn what_a_person_presses_is_saved_when_the_workspace_closes_at_once() {
    let keys = Memory::default();
    let (folder, workspace) = open_keyed("app-closing", &keys);
    workspace
        .with_core(|core| core.set_app_runtime(test_app_runtime()))
        .unwrap();
    let ui = r#"import { useAction } from "liquid:app";
export default function Todos() {
  const addTask = useAction("addTask");
  const add = async () => { for (const title of ["one", "two"]) await addTask({ title }); };
  return <button onClick={add}>Go</button>;
}"#;
    let files = [("app.ts", TODO_APP), ("ui.tsx", ui)];
    let (_, page, app) = app_on_new_page(&workspace, "Todos", &files);
    let seen = watch(&workspace, 1, &page, &app, None);
    let tree = wait_for(&workspace, 1, &seen, |tree| shows_text(tree, "Go"));
    let go = handler(&tree, "button", "onClick");
    for seq in 1..3 {
        let sent = json!({"sent": {"on": "onClick", "seq": seq}});
        send(&workspace, 1, &tree, go, sent);
    }
    drop(workspace);
    let workspace = LiquidWorkspace::open_with(&folder.0, &keys).unwrap();
    let history = workspace.with_core(|core| core.history(None, 50));
    let history = history.unwrap().unwrap();
    let saved = history
        .iter()
        .filter(|action| matches!(action.operation, Operation::App { .. }));
    assert_eq!(saved.count(), 4);
}

pub(super) const COUNTS: &str = r#"import { app, query, action, table, text } from "liquid:app";
const items = table("Items", { title: text() });
const busy = (ms) => { const end = Date.now() + ms; while (Date.now() < end); };
export default app({
  tables: { items },
  queries: { open: query(() => []) },
  actions: {
    addTask: action({ description: "Counts", args: { title: text() } }, (db, args) => {
      const count = () => db.table(items).list({ limit: 1000 }).length;
      const first = count();
      const id = db.table(items).insert({ title: args.title });
      busy(Number(args.title));
      if (count() !== first + 1) throw new Error("two states");
      db.table(items).update(id, { title: "saw " + first });
    }),
  },
});
"#;

fn counting(name: &str) -> (Folder, LiquidWorkspace, String, String, BlockId) {
    let (folder, workspace) = open(name);
    workspace
        .with_core(|core| core.set_app_runtime(test_app_runtime()))
        .unwrap();
    let ui = r#"import { useAction } from "liquid:app";
export default function Counts() {
  const add = useAction("addTask");
  const press = async () => { await add({ title: "700" }); await add({ title: "0" }); };
  return <button onClick={press}>Go</button>;
}"#;
    let files = [("app.ts", COUNTS), ("ui.tsx", ui)];
    let (_, page, app) = app_on_new_page(&workspace, "Counts", &files);
    let table = workspace.with_core(|core| core.tables()).unwrap();
    let table = table.unwrap().remove(0).id;
    (folder, workspace, page, app, table)
}

fn titles(workspace: &LiquidWorkspace, table: &BlockId) -> Vec<String> {
    let rows = workspace.find(query!(Rows, block = table.as_str())).rows;
    let title = |row: BridgeRow| {
        let cell = row.cells.into_iter().next();
        cell.and_then(|cell| cell.value.text).unwrap_or_default()
    };
    rows.into_iter().map(title).collect()
}

#[test]
fn a_person_goes_on_while_an_app_computes_and_its_actions_stay_whole_and_in_order() {
    let (_folder, workspace, page, app, table) = counting("app-computes");
    let notes = workspace.make(mutation!(AddSection, page = &page, text = "Notes"));
    let seen = watch(&workspace, 1, &page, &app, None);
    let tree = wait_for(&workspace, 1, &seen, |tree| shows_text(tree, "Go"));
    let acted = || {
        let history = workspace.with_core(|core| core.history(None, 1000));
        let history = history.unwrap().unwrap().into_iter();
        let app = |action: &liquid_core::Action| matches!(action.operation, Operation::App { .. });
        history.filter(app).count()
    };
    press(&workspace, 1, &tree);
    let mut written = 0;
    while acted() == 0 {
        let more = typed(&page, notes.block.as_ref().unwrap(), 1, "x");
        workspace.apply(more).unwrap();
        written += 1;
    }
    assert!(
        written > 10,
        "only {written} changes while the App computed"
    );
    until(|| acted() == 2);
    assert_eq!(titles(&workspace, &table), ["saw 0", "saw 1"]);
}

#[test]
fn app_actions_among_other_changes_agree_with_one_order_of_them_all() {
    let (_folder, workspace, page, app, table) = counting("app-order");
    let (page, app): (PageId, BlockId) =
        (PageId::parse(&page).unwrap(), BlockId::parse(&app).unwrap());
    let call = workspace.state().unwrap().owner_call();
    let run = |busy: u64| {
        let args = json!({"title": busy.to_string()});
        let lease = |inner: &mut Inner| {
            let workspace = &mut inner.workspace;
            workspace.lease_action(&page, &app, &call, "addTask", args.clone(), None)
        };
        act::<_, liquid_core::Error>(&workspace.inner, true, lease, |_, _| Ok(())).unwrap();
    };
    std::thread::scope(|scope| {
        for turn in 0..2 {
            let run = &run;
            scope.spawn(move || (0..8).for_each(|at| run((at * 37 + turn * 53) % 90)));
        }
        let mut rows = Vec::new();
        for at in 0..40 {
            match at % 3 {
                2 => {
                    let row = rows.pop().unwrap();
                    workspace.make(mutation!(RemoveRow, block = table.as_str(), row = row));
                }
                _ => rows.push(workspace.row(table.as_str())),
            }
            std::thread::sleep(Duration::from_millis(at * 17 % 40));
        }
    });
    let history = workspace.with_core(|core| core.history(None, 1000));
    let (mut count, mut saw) = (0, Vec::new());
    for action in history.unwrap().unwrap().iter().rev() {
        match &action.operation {
            Operation::App { .. } => {
                saw.push(format!("saw {count}"));
                count += 1;
            }
            Operation::Mutation(Mutation::AddRow { .. }) => count += 1,
            Operation::Mutation(Mutation::RemoveRow { .. }) => count -= 1,
            _ => {}
        }
    }
    let mut told = titles(&workspace, &table);
    told.retain(|title| !title.is_empty());
    told.sort();
    saw.sort();
    assert_eq!((saw.len(), &told), (16, &saw));
}

#[test]
fn a_long_list_of_live_rows_can_show_the_next_ones() {
    let app = r#"import { app, query } from "liquid:app";
export default app({ queries: { one: query((_, { at }) => "row " + at) }, actions: {} });
"#;
    let ui = r#"import { useQuery, useState } from "liquid:app";
const Row = ({ at }) => <p>{useQuery("one", { at }) ?? "Loading"}</p>;
export default function List() {
  const [from, show] = useState(0);
  const rows = from === 512 ? 257 : 256;
  return <main><button onClick={() => show(from + 256)}>Next</button>
    {Array.from({ length: rows }, (_, at) => <Row key={from + at} at={from + at} />)}</main>;
}"#;
    let (_folder, workspace) = open("app-rows");
    workspace
        .with_core(|core| core.set_app_runtime(test_app_runtime()))
        .unwrap();
    let files = [("app.ts", app), ("ui.tsx", ui)];
    let (_, page, app) = app_on_new_page(&workspace, "List", &files);
    let seen = watch(&workspace, 1, &page, &app, None);
    for last in ["row 255", "row 511"] {
        let tree = wait_for(&workspace, 1, &seen, |tree| shows_text(tree, last));
        press(&workspace, 1, &tree);
    }
    let told = || match seen.lock().unwrap().last() {
        Some(ViewOutcome::Crashed(told)) => told.contains("more than 256 queries"),
        _ => false,
    };
    until(told);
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
    let reply = match loaded.len() {
        0 => String::new(),
        size => format!("printf '\\000\\000\\000\\{size:03o}%s' '{loaded}'\n"),
    };
    let script = format!(
        "#!/bin/sh\nprintf s >> '{}'\nhead -c 1 >/dev/null\n{reply}",
        starts.display()
    );
    runs_worker(&workspace, &folder, &script);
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
fn an_idle_view_reports_its_worker_exit_and_takes_the_next_press() {
    let (_folder, workspace, page, app) =
        app_with_ui("app-view-idle-exit", &EAGER_UI.replace("i < 65", "i < 3"));
    let seen = watch(&workspace, 9, &page, &app, None);
    let first = wait_for(&workspace, 9, &seen, |tree| shows_text(tree, "0 rows"));
    workspace.crash_app_view_worker(9, 0);
    let fresh = wait_for(&workspace, 9, &seen, |tree| {
        tree["css"]["opened"] != first["css"]["opened"]
            && tree["css"]["asks"]
                .to_string()
                .contains("lost what was not saved: the App worker stopped")
            && shows_text(tree, "0 rows")
    });
    press(&workspace, 9, &fresh);
    let mut shown = wait_for(&workspace, 9, &seen, |tree| shows_text(tree, "3 rows"));
    let mut restarts = 1;
    loop {
        styled(&workspace, 9, &shown, 1);
        shown = wait_for(&workspace, 9, &seen, |tree| tree["css"]["turn"] == 1);
        workspace.crash_app_view_worker(9, 0);
        let opened = shown["css"]["opened"].clone();
        let again = || tree_of(&seen).filter(|tree| tree["css"]["opened"] != opened);
        let until = Instant::now() + Duration::from_secs(2);
        while again().is_none() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
        let Some(tree) = again() else { break };
        (shown, restarts) = (tree, restarts + 1);
        assert!(restarts < 9, "a worker nobody uses is started without end");
    }
    press(&workspace, 9, &shown);
    let before = shown["css"]["opened"].clone();
    let fresh = wait_for(&workspace, 9, &seen, |tree| tree["css"]["opened"] != before);
    press(&workspace, 9, &fresh);
    wait_for(&workspace, 9, &seen, |tree| shows_text(tree, "6 rows"));
    workspace.close_app_view(9);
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

fn first_error(seen: &Seen) -> Option<String> {
    seen.lock().unwrap().iter().find_map(|item| match item {
        ViewOutcome::Refused(message) | ViewOutcome::Crashed(message) => Some(message.clone()),
        ViewOutcome::Tree(_) => None,
    })
}

#[test]
fn a_picture_keeps_its_size_and_a_font_already_held_is_not_sent_again() {
    let ahem = include_bytes!("../../../app/test/css_conformance/Ahem.ttf");
    let (_folder, workspace, page, app) = todo_fixture("app-view-assets");
    let (page_id, block) = (PageId::parse(&page).unwrap(), BlockId::parse(&app).unwrap());
    let font = Asset::Font(FontFacts {
        bytes: 1,
        dropped: Vec::new(),
        measures: None,
    });
    let size = Asset::Picture {
        width: 40,
        height: 30,
    };
    for (path, facts, bytes) in [
        ("hero.png", size, &b"a picture"[..]),
        ("good.ttf", font, &ahem[..]),
    ] {
        let asset = workspace.with_core(|core| core.keep_asset(facts, bytes));
        let asset = Mutation::SetAppDraftAsset {
            page: page_id.clone(),
            block: block.clone(),
            path: path.into(),
            asset: asset.unwrap().unwrap(),
        };
        workspace.done(asset).unwrap();
    }
    let checked = Mutation::SetAppDraftCheck {
        page: page_id.clone(),
        block: block.clone(),
        summary: "Checked".into(),
    };
    workspace.done(checked).unwrap();
    let shown = workspace.with_core(|core| core.app_summary(&page_id, &block));
    let applied = Mutation::ApplyAppDraft {
        page: page_id,
        block,
        draft: shown.unwrap().unwrap().draft.unwrap().content,
        number: 2,
        confirm: false,
    };
    workspace.done(applied).unwrap();

    let picture = workspace.app_picture(page.clone(), app.clone(), "hero.png".into());
    let picture = picture.unwrap().unwrap();
    assert_eq!((picture.width, picture.height), (40, 30));
    let fonts = |held: Vec<String>| {
        let files = vec!["good.ttf".into()];
        let fonts = workspace.app_fonts(page.clone(), app.clone(), files, held);
        fonts.unwrap()
    };
    let first = fonts(Vec::new());
    assert!(fonts(vec![first.key]).fonts.is_empty());
}

#[test]
fn a_view_is_refused_for_a_role_that_cannot_read_the_app() {
    let (_folder, workspace, page, app) = todo_fixture("app-view-no-read");
    let outsider = role_with(&workspace, "Outsider", Vec::new());
    let seen = watch(&workspace, 4, &page, &app, Some(outsider));
    outcome_where(&seen, |item| !matches!(item, ViewOutcome::Tree(_)));
    let refusal = first_error(&seen).unwrap();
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
    assert!(locked(&workspace.inner).views.is_empty());

    watch(&workspace, 7, &copy, &app, None);
    let replica = Arc::clone(&workspace.inner);
    drop(workspace);
    let mut inner = locked(&replica);
    assert!(inner.views.is_empty());
    assert!(inner.workspace.remembered("probe").is_err());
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

#[test]
fn connecting_a_table_keeps_the_open_input() {
    use super::space::{Space, mutation};
    let space = Space::new("app-view-connect");
    space
        .with_core(|w| w.set_app_runtime(test_app_runtime()))
        .unwrap();
    let code = TODO_APP
        .replace("action, table", "connection, action, table")
        .replace(
            "tables: { items },",
            "tables: { items }, connections: { extra: connection() },",
        );
    let app = space.new_app(
        &space.page,
        "Todos",
        &[("app.ts", &code), ("ui.tsx", TODO_UI)],
    );
    let table = space.table("Extra");
    let seen = watch(&space, 1, &space.page, &app, None);
    let tree = wait_for(&space, 1, &seen, |tree| !shows_text(tree, "Loading"));
    send(
        &space,
        1,
        &tree,
        handler(&tree, "input", "onChange"),
        json!({"value": "Walk"}),
    );
    let typed = wait_for(&space, 1, &seen, |tree| field_value(tree) == Some("Walk"));
    space.make(mutation!(
        BindAppConnection,
        page = &space.page,
        block = &app,
        text = "extra",
        table = &table
    ));
    press(&space, 1, &typed);
    let saved = wait_for(&space, 1, &seen, |tree| {
        shows_text(tree, "Walk") || tree["css"]["opened"] != typed["css"]["opened"]
    });
    assert!(shows_text(&saved, "Walk"));
    space.close_app_view(1);
}

#[test]
fn an_app_a_version_sent_to_trash_returns_alone_through_a_large_change() {
    let space = Space::new("app-large");
    space
        .with_core(|core| core.set_app_runtime(test_app_runtime()))
        .unwrap();
    let then = space.make(typed(&space.page, &space.block, 10, "!")).action;
    let app = space.new_app(&space.page, "Todos", &[("app.ts", TODO_APP)]);
    let titles = json!(vec!["Water"; 80]).to_string();
    space.run_app_action(&space.page, &app, "addTasks", json!({ "titles": titles }));
    space.make(typed(&space.page, &space.block, 11, " Boat"));
    let restore = |told| {
        let restored = space.restore(space.page.clone(), then.clone(), false, told);
        restored.unwrap().asks
    };
    if let Some(asks) = restore(None) {
        assert_eq!(restore(Some(asks.mark)), None);
    }
    space.make(typed(&space.page, &space.block, 11, " Later"));
    let shown = || {
        let tables = space.with_core(|core| core.tables().unwrap()).unwrap();
        let tables = tables.into_iter().map(|table| table.id.to_string());
        let rows = tables.map(|table| space.find(query!(Rows, block = &table)).count);
        let rows: i64 = rows.sum();
        let trash = space.trash().unwrap().len();
        (space.text(&space.block).concat(), rows, trash)
    };
    let state = |rows, trash| ("Five days! Later".to_owned(), rows, trash);
    assert_eq!(shown(), state(0, 1));
    let entry = space.trash().unwrap().remove(0);
    let [deleted, restored] =
        [entry.action, entry.original].map(|id| given(&id, "action").unwrap());
    let back = space.large_with(Some(Default::default()), |w, owner| {
        Ok((Some(w.restore_trash(owner, &deleted)?), ()))
    });
    back.unwrap();
    assert_eq!(shown(), state(80, 0));
    for (kind, rows, trash) in [(RevertKind::Undo, 0, 1), (RevertKind::Redo, 80, 0)] {
        space.history_step(kind, &[], |_, _| {}).unwrap();
        assert_eq!(shown(), state(rows, trash));
    }
    let revert = space.history_step(RevertKind::Revert, &[restored], |_, _| {});
    revert.unwrap();
    let (text, rows, trash) = shown();
    assert!(text.contains(" Boat") && text.contains(" Later"));
    assert_eq!((rows, trash), (80, 0));
    let apps = space.with_core(|core| core.apps().unwrap().len());
    assert_eq!(apps, Ok(1));
}
