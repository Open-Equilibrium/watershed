use meta_harness_core::FileChange;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

use liquid_app_runtime::Confinement;
use liquid_core::{AppAction, AppConnection, AppRuntime, BlockId, Mutation};
use serde_json::{Value, json};

use super::access::{EDIT, every_kind, setup};
use super::app_view::TODO_UI;
use super::space::{Space, all_of, every_entry, mutation, query};
use super::t3::until;
use crate::api::diff_lines::BridgeFileLines;
use crate::api::replica::LiquidWorkspace;
use crate::api::role::{BridgeGrant, BridgeTargetKind};
use crate::api::workspace::{
    BridgeApp, BridgeDraftConnection, BridgeMutation, BridgeMutationKind, BridgeResource,
    BridgeResourceKind,
};
use crate::app_query;
use crate::given::given;
use crate::state::locked;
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
    AppRuntime {
        program,
        confinement: Confinement::SYSTEM,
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

    pub(super) fn ended(&self) {
        let worker = std::fs::read_to_string(self.0.join("started")).unwrap();
        let alive = || Command::new("kill").args(["-0", worker.trim()]).output();
        until(|| !alive().unwrap().status.success());
    }

    pub(super) fn holds(&self) {
        for told in ["started", "go"] {
            let _ = std::fs::remove_file(self.0.join(told));
        }
    }
}

impl Held {
    fn goes_on(&self) {
        let _ = std::fs::write(self.0.join("go"), "");
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        self.goes_on();
    }
}

pub(super) fn held_app(core: &LiquidWorkspace, area: &str, folder: &Path) -> (String, Held) {
    let app = "import {app} from 'liquid:app'; export default app({queries: {}, actions: {}});";
    core.with_core(|core| core.set_app_runtime(test_app_runtime()))
        .unwrap();
    let page = core.make(mutation!(CreatePage, area = area, text = "Todos"));
    let app = core.new_app(&page.page.unwrap(), "", &[("app.ts", app)]);
    (app, hold_apps(core, folder))
}

fn hold_apps(core: &LiquidWorkspace, folder: &Path) -> Held {
    let program = folder.join("worker");
    let script = "#!/bin/sh\ncd \"$(dirname \"$0\")\"\necho $$ > started\nfor turn in $(seq 400); do [ -f go ] && exit; sleep 0.05; done\n";
    std::fs::write(&program, script).unwrap();
    std::fs::set_permissions(&program, PermissionsExt::from_mode(0o700)).unwrap();
    let confinement = Confinement::UnconfinedForTests;
    let runtime = AppRuntime {
        program,
        confinement,
    };
    core.with_core(|core| core.set_app_runtime(runtime))
        .unwrap();
    Held(folder.to_path_buf())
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

#[cfg(any(target_os = "macos", all(target_os = "linux", target_arch = "x86_64")))]
#[test]
fn the_bridge_opens_a_workspace_with_the_system_confined_worker() {
    let (_folder, workspace) = super::workspace::open("app-runtime");
    let runtime = workspace.with_core(|core| core.app_runtime()).unwrap();
    let runtime = runtime.unwrap();
    assert_eq!(runtime.confinement, Confinement::SYSTEM);
    assert_eq!(runtime.program, test_app_runtime().program);
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn a_bundle_named_deps_never_uses_a_worker_outside_the_bundle() {
    let folder = super::workspace::Folder::new("bundle");
    let bundle = folder.0.join("deps");
    std::fs::create_dir_all(&bundle).unwrap();
    let outside = folder.0.join("liquid-app-worker");
    std::fs::write(&outside, b"").unwrap();
    let missing = || {
        let result = crate::opening::app_runtime_beside(&bundle.join("liquid"));
        assert!(
            matches!(result, Err(liquid_core::Error::App(reason)) if reason.contains("missing"))
        );
    };
    missing();
    std::os::unix::fs::symlink(outside, bundle.join("liquid-app-worker")).unwrap();
    missing();
}

#[test]
fn an_app_lists_its_actions_and_connections_and_a_role_grants_one_action() {
    let live = Live::new("app-summary");
    let (space, app) = (&live.space, &live.app);
    let connection = |table: Option<&String>| AppConnection {
        alias: "tasks".into(),
        table: table.map(|table| BlockId::parse(table).unwrap()),
    };
    let shown = live.summary();
    let action = AppAction {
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
    assert_eq!(apps[0].id.as_str(), app);
    let views = space.views().into_iter().filter(|view| view.block == *app);
    let views: Vec<_> = views.map(|view| view.id).collect();
    assert!(views.contains(&view));
    for view in views {
        space.make(mutation!(RemoveView, page = &space.page, view = &view));
    }
    space.purge(None, None, None, Some(app.clone())).unwrap();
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
    assert_eq!(file.status, FileChange::Modified);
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

    let apply = |number: i64| {
        let shown = draft().unwrap().content;
        mutation!(ApplyAppDraft, id = &shown, version = number)
    };
    let unchecked = live.space.apply(live.on(apply(2)));
    assert_eq!(
        unchecked.unwrap_err(),
        crate::message::message(liquid_core::Error::NoCheck)
    );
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
    let first = live.summary().versions.remove(0).action;
    live.make(mutation!(RestoreAppVersion, id = first, version = 1));
    assert_eq!(versions(), expected(1));
    live.make(mutation!(
        SetAppDraftFile,
        path = "a.ts",
        text = "export {};"
    ));
    let unnamed = live.space.apply(live.on(mutation!(DiscardAppDraft)));
    assert!(unnamed.is_err() && draft().is_some());
    let shown = draft().unwrap().content;
    live.make(mutation!(DiscardAppDraft, id = &shown));
    assert!(draft().is_none());

    let none = || Err(liquid_core::Error::App("no process".into()));
    live.space
        .with_core(|core| core.set_app_runtime_source(none))
        .unwrap();
    live.space.as_scribe(Mutation::SetAppDraftFile {
        page: live.space.page_id(),
        block: BlockId::parse(&live.app).unwrap(),
        path: "app.ts".into(),
        text: changed,
    });
    let asked = query!(AppDraft, page = &live.space.page, block = &live.app);
    assert!(live.space.find(asked).app.is_some());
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
    let shown = live.summary().draft.unwrap().content;
    let first = live.summary().versions.remove(0).action;
    let holds = |table: &str, rows, version| (table.to_owned(), rows, vec![version]);
    for (write, dropped, made) in [
        (
            mutation!(ApplyAppDraft, id = &shown, version = 2),
            holds("Habits", 1, 1),
            holds("Rituals", 0, 2),
        ),
        (
            mutation!(RestoreAppVersion, id = &first, version = 1),
            holds("Rituals", 1, 2),
            holds("Habits", 0, 1),
        ),
    ] {
        assert_eq!(kept(), dropped);
        let write = BridgeMutation {
            confirm: true,
            ..write
        };
        assert!(live.space.make(live.on(write.clone())).action.is_empty());
        assert_eq!(kept(), dropped);
        let version = (write.kind == BridgeMutationKind::RestoreAppVersion).then(|| first.clone());
        let (page, app) = (live.space.page.clone(), live.app.clone());
        let drops = live.space.app_drops(page, app, version).unwrap();
        assert!(drops.lost[0].contains(&dropped.0) && drops.lost[0].contains("rows"));
        live.make(BridgeMutation {
            named: Some(vec![drops.mark]),
            ..write
        });
        assert_eq!(kept(), made);
        live.add_habit("Read");
    }
}

#[test]
fn a_person_goes_on_writing_while_an_app_is_loaded() {
    let live = Live::new("app-loads");
    live.make(mutation!(SetAppDraftFile, path = "ui.tsx", text = TODO_UI));
    live.make(mutation!(SetAppDraftCheck, text = "Checked"));
    let (page, app) = (live.space.page.clone(), live.app.clone());
    let shown = live.summary().draft.unwrap().content;
    let held = hold_apps(&live.space, &live.space.folder.0);
    let app_id: BlockId = given(&app, "block").unwrap();
    let asks: [&(dyn Fn() + Sync); 3] = [
        &|| drop(live.space.query(query!(App, page = &page, block = &app))),
        &|| drop(live.space.app_drops(page.clone(), app.clone(), None)),
        &|| {
            let apply = live.on(mutation!(ApplyAppDraft, id = &shown, version = 2));
            drop(live.space.apply(apply));
        },
    ];
    for ask in asks {
        live.space
            .with_core(|core| core.release_app(&app_id))
            .unwrap();
        held.holds();
        std::thread::scope(|scope| {
            let asking = scope.spawn(ask);
            held.started();
            live.space.row(&live.tasks);
            assert!(!asking.is_finished());
            held.goes_on();
        });
    }
}

#[test]
fn live_totals_follow_the_table_the_formula_reads() {
    use super::space::{links_to, number};
    use liquid_core::FieldKind;

    let space = Space::new("live-totals");
    space
        .with_core(|w| w.set_app_runtime(test_app_runtime()))
        .unwrap();
    let tasks = space.table("Summary");
    let rates = space.table("Rates");
    let rate = space.field(&rates, "Rate", FieldKind::Number);
    let row = space.row(&rates);
    space.fill(&rates, &row, &rate, number(10.));
    let total = space.field(&tasks, "Total", FieldKind::Formula);
    let link = space.linked_field(&tasks, "Price", &rates);
    let id = space.row(&tasks);
    space.fill(&tasks, &id, &link, links_to(&row));
    let source = r#"import {app,connection,query} from "liquid:app";
export default app({connections:{tasks:connection()},queries:{
  rows:query(db=>db.table("tasks").list()[0].fields.Total),
  one:query(db=>db.table("tasks").get("ROW").fields.Total)
}});"#
        .replace("ROW", &id);
    let app = space.new_app(&space.page, "Totals", &[("app.ts", &source)]);
    let live = Live { space, app, tasks };
    live.bind(&live.tasks);
    let latest = |seen: &Seen| seen.lock().unwrap().last().unwrap().clone().unwrap();
    let open = live.watch(1, "rows");
    let one = live.watch(2, "one");
    for formula in [
        format!("SUM({{{rates}.{rate}}})"),
        format!("SUM({{{link}}}.{{{rate}}})"),
        format!("INDEX({{{link}}}.{{{rate}}},1)"),
    ] {
        live.space.make(mutation!(
            SetFieldFormula,
            block = &live.tasks,
            field = &total,
            text = &formula
        ));
        live.sync(&[&open, &one]);
        assert_eq!(latest(&open), "10");
        assert_eq!(latest(&one), "10");
        for value in [25., 10.] {
            live.space.fill(&rates, &row, &rate, number(value));
            live.sync(&[&open, &one]);
            assert_eq!(latest(&open), value.to_string(), "{formula}");
            assert_eq!(latest(&one), value.to_string(), "{formula}");
        }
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
        [&names, &rows].map(|seen| seen.lock().unwrap().last().cloned().unwrap().unwrap())
    };
    assert_eq!(latest(), ["[]", "0"]);
    live.add_habit("Run");
    assert_eq!(latest(), [r#"["Run"]"#, "0"]);
    space.row(&live.tasks);
    assert_eq!(latest(), [r#"["Run"]"#, "1"]);
    space.row(&other);
    space.row(&other);
    assert_eq!(latest()[1], "1");
    live.bind(&other);
    assert_eq!(latest()[1], "2");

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

    let unconfirmed = live.watch(4, "rows");
    space.settle_reruns();
    space.row(&other);
    space.settle_reruns();
    assert_eq!(
        unconfirmed.lock().unwrap().last().unwrap().as_deref(),
        Ok("3")
    );
}

#[test]
fn live_queries_take_turns_across_apps_without_overlapping_on_one_app() {
    let live = Live::new("app-query-turns");
    let other = live
        .space
        .new_app(&live.space.page, "Other", &[("app.ts", LIVE)]);
    let mut inner = locked(&live.space.inner);
    for (id, app) in [(1, &live.app), (2, &live.app), (3, &other)] {
        let query = AppQuery::new(
            live.space.page_id(),
            given(app, "block").unwrap(),
            "rows".into(),
            Value::Null,
            inner.owner_call(),
            Box::new(|_| true),
        );
        inner.follow_query(id, query).unwrap();
    }
    assert!(inner.claim_runner());
    let first = inner.next_rerun().unwrap();
    assert_eq!(first.subscription, 1);
    assert!(inner.claim_runner());
    let second = inner.next_rerun().unwrap();
    assert_eq!(second.subscription, 3);
    assert!(!inner.claim_runner());
    inner.complete_rerun(1, &first.block, (None, Ok("1".into())));
    assert_eq!(inner.next_rerun().unwrap().subscription, 2);
    inner.complete_rerun(2, &first.block, (None, Ok("2".into())));
    inner.complete_rerun(3, &second.block, (None, Ok("3".into())));
    assert!(inner.next_rerun().is_none());
    assert!(inner.next_rerun().is_none());
}

#[test]
fn a_panicking_query_frees_the_runner() {
    let live = Live::new("app-query-panic");
    let shared = live.space.inner.clone();
    {
        let mut inner = live.space.state().unwrap();
        let call = inner.owner_call();
        let query = AppQuery::new(
            given(&live.space.page, "page").unwrap(),
            given(&live.app, "block").unwrap(),
            "rows".into(),
            Value::Null,
            call,
            Box::new(|_| true),
        );
        inner.follow_query(7, query).unwrap();
        assert!(inner.claim_runner());
    }
    let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        app_query::drain_with(shared.clone(), |_, _| panic!("a query that panics"));
    }));
    assert!(panicked.is_err());
    assert_eq!(locked(&shared).runners, 0);
}

#[test]
fn app_block_reads_its_draft_and_versions_without_a_worker() {
    let live = Live::new("app-block-edits");
    let space = &live.space;
    live.make(mutation!(SetAppDraftFile, path = "ui.tsx", text = TODO_UI));
    let read = |view: &String| query!(App, page = &space.page, block = &live.app, view = view);
    assert!(space.query(read(&space.view)).is_err());
    let full = live.summary();
    space
        .with_core(|core| {
            core.set_app_runtime_source(|| Err(liquid_core::Error::App("offline".into())));
        })
        .unwrap();
    let views = space.views();
    let view = views.iter().find(|view| view.block == live.app).unwrap();
    let edits = space.find(read(&view.id)).app.unwrap();
    assert_eq!((edits.draft, edits.versions), (full.draft, full.versions));
}
