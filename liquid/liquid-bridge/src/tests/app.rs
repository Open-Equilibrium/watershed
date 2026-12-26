use std::os::unix::fs::PermissionsExt;
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use liquid_app_runtime::Confinement;
use liquid_core::{AppRuntime, BlockId, Mutation};
use serde_json::{Value, json};

use super::access::{EDIT, every_kind, setup};
use super::app_view::{TODO_UI, todo_fixture};
use super::space::{Space, all_of, every_entry, mutation, query};
use super::t3::until;
use crate::api::diff_lines::BridgeFileLines;
use crate::api::events::BridgeChangeStatus;
use crate::api::replica::LiquidWorkspace;
use crate::api::role::{BridgeGrant, BridgeTargetKind};
use crate::api::workspace::{
    BridgeApp, BridgeAppAction, BridgeAppConnection, BridgeDraftConnection, BridgeMutation,
    BridgeResource, BridgeResourceKind,
};
use crate::app_query;
use crate::given::given;
use crate::subscriptions::AppQuery;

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
  },
  actions: {
    addHabit: action({ description: "Adds a habit", args: { name: text() } }, (db, args) => { db.table(habits).insert({ name: args.name }); return "added"; }),
  },
});
"#;

pub(super) fn test_app_runtime() -> AppRuntime {
    let test = std::env::current_exe().unwrap();
    let target = test.parent().and_then(Path::parent).unwrap();
    let program = target.join("liquid-app-worker");
    assert!(
        program.is_file(),
        "the App worker is missing: build it with `cargo build -p liquid-app-runtime --bin liquid-app-worker`"
    );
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

pub(super) fn app_on_new_page(
    workspace: &LiquidWorkspace,
    title: &str,
    files: &[(&str, &str)],
) -> (String, String, String) {
    let area = workspace.make(mutation!(CreateArea, text = "Private"));
    let area = area.area.unwrap();
    let page = workspace.make(mutation!(CreatePage, area = &area, text = title));
    let page = page.page.unwrap();
    let app = workspace.new_app(&page, "", files);
    (area, page, app)
}

pub(super) struct Held(PathBuf);

impl Held {
    pub(super) fn started(&self) {
        until(|| self.0.join("started").exists());
    }

    pub(super) fn goes_on(&self) {
        let _ = std::fs::write(self.0.join("go"), "");
    }

    pub(super) fn holds(&self) {
        for told in ["started", "go"] {
            let _ = std::fs::remove_file(self.0.join(told));
        }
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        self.goes_on();
    }
}

pub(super) fn held_app(core: &LiquidWorkspace, area: &str, folder: &Path) -> (String, Held) {
    let program = folder.join("worker");
    let script = "#!/bin/sh\ncd \"$(dirname \"$0\")\"\ntouch started\nfor turn in $(seq 400); do [ -f go ] && exit; sleep 0.05; done\n";
    std::fs::write(&program, script).unwrap();
    std::fs::set_permissions(&program, PermissionsExt::from_mode(0o700)).unwrap();
    let app = "import {app} from 'liquid:app'; export default app({queries: {}, actions: {}});";
    core.with_core(|core| core.set_app_runtime(test_app_runtime()))
        .unwrap();
    let page = core.make(mutation!(CreatePage, area = area, text = "Todos"));
    let app = core.new_app(&page.page.unwrap(), "", &[("app.ts", app)]);
    let confinement = Confinement::UnconfinedForTests;
    let runtime = AppRuntime {
        program,
        confinement,
    };
    core.with_core(|core| core.set_app_runtime(runtime))
        .unwrap();
    (app, Held(folder.to_path_buf()))
}

struct Live {
    space: Space,
    app: String,
    tasks: String,
}

type Seen = Arc<Mutex<Vec<Result<String, String>>>>;

impl Live {
    fn new(name: &str) -> Self {
        let space = Space::new(name);
        space
            .with_core(|core| core.set_app_runtime(test_app_runtime()))
            .unwrap();
        let live = Self {
            app: space.new_app(&space.page, "Habits", &[("app.ts", LIVE)]),
            tasks: space.table("Tasks"),
            space,
        };
        live.bind(&live.tasks);
        live
    }

    fn on(&self, write: BridgeMutation) -> BridgeMutation {
        BridgeMutation {
            page: Some(self.space.page.clone()),
            block: Some(self.app.clone()),
            ..write
        }
    }

    fn make(&self, write: BridgeMutation) {
        self.space.make(self.on(write));
    }

    fn bind(&self, table: &str) {
        self.make(mutation!(BindAppConnection, text = "tasks", table = table));
    }

    fn summary(&self) -> BridgeApp {
        let asked = query!(App, page = &self.space.page, block = &self.app);
        self.space.find(asked).app.unwrap()
    }

    fn watch(&self, id: i64, query: &str) -> Seen {
        let seen = Seen::default();
        let sink = seen.clone();
        let deliver = move |item| {
            sink.lock().unwrap().push(item);
            true
        };
        let page = given(&self.space.page, "page").unwrap();
        let app = given(&self.app, "block").unwrap();
        let mut inner = self.space.state().unwrap();
        let call = inner.owner_call();
        let query = AppQuery::new(
            page,
            app,
            query.into(),
            Value::Null,
            call,
            Box::new(deliver),
        );
        inner.follow_query(id, query).unwrap();
        inner.release_unfollowed();
        drop(inner);
        seen
    }

    fn confirm(&self, id: i64, applied: i64) {
        self.space.state().unwrap().confirm_query(id, applied);
    }

    fn sync(&self, seen: &[&Seen]) {
        let delivered =
            || -> Vec<_> { seen.iter().map(|seen| seen.lock().unwrap().len()).collect() };
        loop {
            self.space.settle_reruns();
            let before = delivered();
            for (at, count) in before.iter().enumerate() {
                self.confirm(at as i64 + 1, *count as i64);
            }
            self.space.settle_reruns();
            if delivered() == before {
                return;
            }
        }
    }

    fn add_habit(&self, name: &str) {
        let args = json!({"name": name});
        self.space
            .run_app_action(&self.space.page, &self.app, "addHabit", args);
    }
}

#[cfg(target_os = "macos")]
#[test]
fn the_bridge_opens_a_workspace_whose_app_worker_is_seatbelt_confined() {
    let (_folder, workspace) = super::workspace::open("app-runtime");
    let runtime = workspace.with_core(|core| core.app_runtime()).unwrap();
    let runtime = runtime.unwrap();
    assert_eq!(runtime.confinement, Confinement::Seatbelt);
    assert!(runtime.program.ends_with("liquid-app-worker"));
}

#[test]
fn an_app_lists_its_actions_and_connections_and_a_role_grants_one_action() {
    let live = Live::new("app-summary");
    let (space, app) = (&live.space, &live.app);
    let connection = |table: Option<&String>| BridgeAppConnection {
        alias: "tasks".into(),
        table: table.cloned(),
    };
    let shown = live.summary();
    let action = BridgeAppAction {
        name: "addHabit".into(),
        description: "Adds a habit".into(),
    };
    assert_eq!(shown.actions, [action]);
    assert_eq!(shown.connections, [connection(Some(&live.tasks))]);
    let version = &shown.versions[0];
    let version = (version.number, version.summary.as_str(), version.in_use);
    assert_eq!(version, (1, "First version", true));
    live.make(mutation!(UnbindAppConnection, text = "tasks"));
    assert_eq!(live.summary().connections, [connection(None)]);
    let unknown = mutation!(BindAppConnection, text = "other", table = &live.tasks);
    assert!(space.apply(live.on(unknown)).is_err());

    let grant = |actions: Option<Vec<String>>| BridgeGrant {
        kind: BridgeTargetKind::App,
        id: Some(app.clone()),
        allows: EDIT,
        actions,
    };
    let coach = setup(every_kind(), vec![grant(Some(vec!["addHabit".into()]))]);
    let role = space.make(mutation!(CreateRole, role_setup = coach.clone()));
    let role = role.role.unwrap();
    let read = || space.find(query!(Roles)).roles.pop().unwrap().setup;
    assert_eq!(read(), coach);
    let coach = setup(every_kind(), vec![grant(None)]);
    space.make(mutation!(SetRole, role = &role, role_setup = coach.clone()));
    assert_eq!(read(), coach);

    let view = mutation!(AddAppView, page = &space.page, block = app, text = "Twice");
    let view = space.make(view).view.unwrap();
    let apps = space.find(query!(Apps)).apps;
    assert_eq!(apps[0].id, *app);
    let views = space.views().into_iter().filter(|view| view.block == *app);
    let views: Vec<_> = views.map(|view| view.id).collect();
    assert!(views.contains(&view));
    for view in views {
        space.make(mutation!(RemoveView, page = &space.page, view = &view));
    }
    space.purge(None, None, None, Some(app.clone())).unwrap();
    let newest = space.entries(every_entry()).remove(0);
    assert_eq!(newest.title, "Deleted an App for good");
}

#[test]
fn a_draft_shows_its_changes_and_becomes_a_version_that_can_be_restored() {
    let live = Live::new("app-draft");
    let draft = || live.summary().draft;
    let changed = LIVE.replace("Adds a habit", "Adds one habit");
    live.make(mutation!(SetAppDraftFile, path = "app.ts", text = &changed));
    live.make(mutation!(SetAppDraftFile, path = "ui.tsx", text = TODO_UI));
    live.make(mutation!(RemoveAppDraftFile, path = "ui.tsx"));
    let shown = draft().unwrap();
    assert_eq!(
        (shown.check, shown.thread, shown.changes.len()),
        (None, None, 1)
    );
    let BridgeFileLines { file, lines } = &shown.changes[0];
    assert_eq!(file.path, "app.ts");
    assert_eq!(file.status, BridgeChangeStatus::Modified);
    assert_eq!((file.added, file.removed), (1, 1));
    assert!(lines.text.contains("Adds one habit"));

    let connection = |table: Option<&str>| BridgeDraftConnection {
        alias: "tasks".into(),
        table: table.map(Into::into),
    };
    live.make(mutation!(RemoveAppDraftConnection, text = "tasks"));
    assert_eq!(draft().unwrap().connections, [connection(None)]);
    let other = live.space.table("Other");
    let bind = mutation!(SetAppDraftConnection, text = "tasks", table = &other);
    live.make(bind);
    assert_eq!(draft().unwrap().connections, [connection(Some("Other"))]);
    live.space.make(mutation!(DeleteTable, block = &other));
    assert_eq!(
        draft().unwrap().connections,
        [connection(Some(&other))],
        "a deleted Table is labelled by its id"
    );
    let bind = mutation!(SetAppDraftConnection, text = "tasks", table = &live.tasks);
    live.make(bind);
    assert_eq!(draft().unwrap().connections, []);

    let apply = |number: i64| mutation!(ApplyAppDraft, version = number);
    let unchecked = live.space.apply(live.on(apply(2)));
    assert_eq!(unchecked.unwrap_err(), "Check this draft first.");
    live.make(mutation!(SetAppDraftCheck, text = "Checked by the test"));
    assert_eq!(
        draft().unwrap().check.as_deref(),
        Some("Checked by the test")
    );
    live.make(mutation!(SetAppDraftSummary, text = "Says one"));
    live.make(apply(2));
    let versions = || -> Vec<_> {
        let versions = live.summary().versions.into_iter();
        versions
            .map(|version| (version.number, version.in_use, version.summary))
            .collect()
    };
    let expected = |used: i64| {
        let version = |number, summary: &str| (number, number == used, summary.to_owned());
        [version(1, "First version"), version(2, "Says one")]
    };
    assert_eq!(versions(), expected(2));
    assert!(draft().is_none());
    let applied = live.summary().versions.remove(1);
    assert!(applied.author.is_some());
    let newest = live.space.entries(every_entry()).remove(0);
    assert_eq!(newest.actions, [applied.action]);
    live.make(mutation!(RestoreAppVersion, version = 1));
    assert_eq!(versions(), expected(1));
    live.make(mutation!(
        SetAppDraftFile,
        path = "a.ts",
        text = "export {};"
    ));
    live.make(mutation!(DiscardAppDraft));
    assert!(draft().is_none());
}

#[test]
fn a_change_that_drops_rows_is_applied_and_restored_only_once_confirmed() {
    let live = Live::new("app-drops");
    live.add_habit("Run");
    let renamed = LIVE.replace("\"Habits\"", "\"Rituals\"");
    live.make(mutation!(SetAppDraftFile, path = "app.ts", text = &renamed));
    live.make(mutation!(SetAppDraftCheck, text = "Checked"));
    let kept = || {
        let tables = live.space.find(query!(Tables)).tables;
        let table = tables.iter().find(|table| table.name != "Tasks").unwrap();
        let rows = live.space.find(query!(Rows, block = &table.id)).count;
        let versions = live.summary().versions.into_iter();
        let used = versions.filter(|version| version.in_use);
        let used: Vec<_> = used.map(|version| version.number).collect();
        (table.name.clone(), rows, used)
    };
    let holds = |table: &str, rows, version| (table.to_owned(), rows, vec![version]);
    for (write, dropped, made) in [
        (
            mutation!(ApplyAppDraft, version = 2),
            holds("Habits", 1, 1),
            holds("Rituals", 0, 2),
        ),
        (
            mutation!(RestoreAppVersion, version = 1),
            holds("Rituals", 1, 2),
            holds("Habits", 0, 1),
        ),
    ] {
        assert_eq!(kept(), dropped);
        let refusal = format!(
            "this change would drop the Table {} with its rows; confirm it to apply",
            dropped.0
        );
        let refused = live.space.apply(live.on(write.clone()));
        assert_eq!(refused.unwrap_err(), refusal);
        assert_eq!(kept(), dropped);
        live.make(BridgeMutation {
            confirm: true,
            ..write
        });
        assert_eq!(kept(), made);
        live.add_habit("Read");
    }
}

#[test]
fn a_live_app_query_reruns_for_its_read_set_and_releases_everything_when_closed() {
    let live = Live::new("app-live-query");
    let space = &live.space;
    space.rest_nothing();
    let other = space.table("Other");
    let (names, rows) = (live.watch(1, "names"), live.watch(2, "rows"));
    let latest = || {
        live.sync(&[&names, &rows]);
        let last = |seen: &Seen| {
            let seen = seen.lock().unwrap();
            (seen.len(), seen.last().cloned().unwrap().unwrap())
        };
        [last(&names), last(&rows)]
    };
    let seen = |names: (usize, &str), rows: (usize, &str)| {
        [names, rows].map(|(count, text)| (count, text.to_owned()))
    };
    assert_eq!(latest(), seen((1, "[]"), (1, "0")));
    live.add_habit("Run");
    assert_eq!(latest(), seen((2, r#"["Run"]"#), (1, "0")));
    space.row(&live.tasks);
    assert_eq!(latest(), seen((2, r#"["Run"]"#), (2, "1")));
    space.row(&other);
    space.row(&other);
    let unrelated = latest();
    assert_eq!(unrelated[1].0, 2, "an unrelated Table reruns nothing");
    live.bind(&other);
    assert_eq!(latest()[1], (3, "2".to_owned()), "a new binding does");

    let (page, table) = (space.page_id(), BlockId::parse(&other).unwrap());
    let block = BlockId::parse(&live.app).unwrap();
    assert!(space.app_hosted(&block));
    let follow = BridgeResource {
        block: Some(live.app.clone()),
        ..all_of(BridgeResourceKind::App)
    };
    space.watch(3, follow, |_| true).unwrap();
    space.close(1);
    space.close(2);
    assert!(!space.app_hosted(&block), "a change feed keeps no worker");
    space.close(3);
    let closed = latest();
    live.add_habit("Walk");
    space.row(&other);
    assert_eq!(latest(), closed, "a closed subscription hears nothing");
    assert!(!space.is_loaded(&page) && !space.is_table_loaded(&table));
    assert!(!space.app_hosted(&block));
}

#[test]
fn an_app_nothing_follows_leaves_no_process_and_its_draft_is_read_without_one() {
    let live = Live::new("app-draft");
    let (space, block) = (&live.space, BlockId::parse(&live.app).unwrap());
    live.summary();
    assert!(!space.app_hosted(&block), "after a read nothing follows");
    let drafted = || {
        let asked = query!(AppDraft, page = &space.page, block = &live.app);
        space.find(asked).app
    };
    assert_eq!(drafted(), None);
    live.make(mutation!(SetAppDraftFile, path = "app.ts", text = "1"));
    assert_eq!(drafted(), None, "a draft no agent wrote");
    let none = || Err(liquid_core::Error::App("no process".into()));
    space
        .with_core(|core| core.set_app_runtime_source(none))
        .unwrap();
    let by_agent = Mutation::SetAppDraftFile {
        page: space.page_id(),
        block,
        path: "app.ts".into(),
        text: LIVE.into(),
    };
    space.as_scribe(by_agent);
    let shown = drafted().unwrap();
    assert_eq!(
        shown.draft.unwrap().thread.as_deref(),
        Some("thread-scribe")
    );
    assert_eq!(shown.versions.len(), 1);
}

#[test]
fn a_live_result_waits_for_its_confirmation_and_an_error_ends_no_stream() {
    let live = Live::new("app-live-window");
    let ok = |text: &str| Ok(text.to_owned());
    let rows = live.watch(1, "rows");
    live.space.settle_reruns();
    for _ in 0..3 {
        live.space.row(&live.tasks);
    }
    live.space.settle_reruns();
    let seen = || rows.lock().unwrap().clone();
    assert_eq!(seen(), [ok("0")], "a result waits for the one before");
    live.confirm(1, 1);
    live.space.settle_reruns();
    assert_eq!(seen(), [ok("0"), ok("3")], "only the latest is sent");
    live.space.close(1);

    let live = Live::new("app-live-error");
    let strict = live.watch(1, "strict");
    live.sync(&[&strict]);
    for _ in 0..2 {
        live.space.row(&live.tasks);
        live.sync(&[&strict]);
    }
    let seen = strict.lock().unwrap().clone();
    let failed = seen[1].as_ref().unwrap_err();
    assert!(failed.contains("one task"), "{failed}");
    assert_eq!([&seen[0], &seen[2]], [&ok("0"), &ok("2")]);
}

#[test]
fn a_panicking_query_frees_the_runner_and_fails_its_rerun() {
    let (_folder, workspace, page, app) = todo_fixture("app-query-panic");
    let shared = workspace.inner.clone();
    let delivered = Seen::default();
    let sink = delivered.clone();
    {
        let mut inner = shared.lock().unwrap();
        let call = inner.owner_call();
        let query = AppQuery::new(
            liquid_core::PageId::parse(&page).unwrap(),
            BlockId::parse(&app).unwrap(),
            "open".into(),
            serde_json::json!({}),
            call,
            Box::new(move |outcome| {
                sink.lock().unwrap().push(outcome);
                true
            }),
        );
        inner.follow_query(7, query).unwrap();
        assert!(inner.claim_runner());
    }
    let panicked = std::panic::catch_unwind(AssertUnwindSafe(|| {
        app_query::drain_with(shared.clone(), |_, _| panic!("a query that panics"));
    }));
    assert!(panicked.is_err());
    let mut inner = shared.lock().unwrap();
    assert!(!inner.runner);
    let stopped = Err("the App query stopped".to_owned());
    assert_eq!(delivered.lock().unwrap().as_slice(), [stopped]);
    inner.subscriptions.schedule(&[7]);
    assert!(inner.subscriptions.has_ready());
}
