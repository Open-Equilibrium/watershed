use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use liquid_channel::{
    Failure, HITS_PER_ROUND, MAX_CLIENTS, MAX_REQUEST_BYTES, MAX_RESPONSE_BYTES, Response,
};
use liquid_core::{
    AreaId, BlockId, ChartKind, LIQUID_AI, MarkdownFile, Mutation, OTHER_AGENTS, PageId, Template,
};
use serde_json::{Value, json};

use super::app::{app_on_new_page, held_app, test_app_runtime};
use super::app_view::COUNTS;
use super::opening::Memory;
use super::space::{all_of, mutation, query};
use super::t3::until;
use super::workspace::Folder;
use crate::api::chart::{BridgeChartSetup, BridgeChartValue};
use crate::api::replica::LiquidWorkspace;
use crate::api::workspace::{BridgeAgentGrant, BridgeGrantState, BridgeResourceKind};
use crate::channel::{answer, link_liq, runs_on, stop_signal};
use crate::subscriptions::AppQuery;
use crate::threads;

const DESK: &str = "desk";

struct Served {
    workspace: LiquidWorkspace,
    path: PathBuf,
    folder: Folder,
}

fn unserved(folder: &Folder, name: &str) -> LiquidWorkspace {
    let no_runtime = || {
        let reason = "no App runtime in this test".into();
        Err(liquid_core::Error::App(reason))
    };
    LiquidWorkspace::open_at(&folder.0.join(name), &Memory::default(), true, no_runtime).unwrap()
}

fn channel_path(name: &str) -> (Folder, PathBuf) {
    let id = std::process::id();
    let folder = Folder(PathBuf::from(format!("/tmp/lqb-{name}-{id}")));
    let _ = std::fs::remove_dir_all(&folder.0);
    std::fs::create_dir_all(&folder.0).unwrap();
    let path = liquid_channel::socket_path_in(&folder.0);
    (folder, path)
}

impl Served {
    fn new(name: &str) -> Self {
        let (folder, path) = channel_path(name);
        let mut workspace = unserved(&folder, "replica");
        workspace.serve(&path).unwrap();
        threads::set_host(DESK.into());
        Self {
            workspace,
            path,
            folder,
        }
    }

    fn send(&self, line: &[u8]) -> Response {
        say(UnixStream::connect(&self.path).unwrap(), line)
    }

    fn status(&self, thread: &str) -> Result<Value, Failure> {
        self.ask(thread, "status", Value::Null)
    }

    fn ask(&self, thread: &str, command: &str, args: Value) -> Result<Value, Failure> {
        let line = json!({"thread": thread, "command": command, "args": args});
        let answer = self.send(line.to_string().as_bytes());
        match answer.error {
            Some(error) => Err(error),
            None => Ok(answer.result.unwrap()),
        }
    }

    fn allow(&self, thread: &str, profile: &str, expires: Option<i64>) {
        self.allow_on(DESK, thread, profile, expires);
    }

    fn allow_on(&self, host: &str, thread: &str, profile: &str, expires: Option<i64>) {
        let role = Template::CanView.id().to_string();
        self.workspace
            .allow_agent_grant(
                host.into(),
                thread.into(),
                profile.into(),
                role,
                None,
                expires,
            )
            .unwrap();
    }

    fn remember(&self, thread: &str, profile: &str) {
        threads::remember(&threads::folder_of(&self.path), thread, profile).unwrap();
    }

    fn heard(&self) -> impl Fn() -> usize {
        let workspace = all_of(BridgeResourceKind::Workspace);
        let heard = self.workspace.hear(1, workspace);
        move || heard.lock().unwrap().len()
    }
}

fn say(mut stream: UnixStream, line: &[u8]) -> Response {
    let _ = stream.write_all(line);
    let _ = stream.write_all(b"\n");
    read(stream)
}

fn read(stream: UnixStream) -> Response {
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).unwrap();
    serde_json::from_str(&line).unwrap()
}

fn listing() -> MutexGuard<'static, ()> {
    let listing: &'static Mutex<()> = &super::LISTING;
    listing.lock().unwrap_or_else(PoisonError::into_inner)
}

#[test]
fn requests_clients_and_answers_over_their_cap_are_refused_naming_it() {
    let served = Served::new("caps");
    let refused = |answer: Response, code: &str, limit: usize| {
        let error = answer.error.unwrap();
        assert_eq!((&*error.code, error.limit), (code, Some(limit as u64)));
    };
    let connect = |_| UnixStream::connect(&served.path).unwrap();
    let mut idle: Vec<_> = (0..MAX_CLIENTS).map(connect).collect();
    refused(served.send(b"{}"), "busy", MAX_CLIENTS);
    let oversize = say(idle.pop().unwrap(), &vec![b'x'; MAX_REQUEST_BYTES + 1]);
    refused(oversize, "too_large", MAX_REQUEST_BYTES);
    let (near, far) = UnixStream::pair().unwrap();
    answer(&mut &near, &Ok(json!("x".repeat(MAX_RESPONSE_BYTES)))).unwrap();
    refused(read(far), "too_large", MAX_RESPONSE_BYTES);
}

#[test]
fn a_workspace_stays_open_with_the_channel_off_and_keeps_the_reason() {
    let (folder, path) = channel_path("off");
    let keys = Memory::default();
    let open = || LiquidWorkspace::open_with(&folder.0.join("replica"), &keys).unwrap();
    let mut first = open();
    assert!(crate::state::locked(&first.inner).tidy.is_some());
    let before = Arc::weak_count(&first.inner);
    first.serve(&path).unwrap();
    let mut off = unserved(&folder, "second");
    off.serve_or_note(Ok((path.clone(), threads::folder_of(&path))));
    off.query(query!(Areas)).unwrap();
    let reason = off.channel_notice().unwrap();
    assert!(reason.contains("another Liquid session serves the channel"));
    let kept = std::fs::read_to_string(liquid_channel::off_path(&path));
    assert_eq!(kept.unwrap(), reason);

    let folder = &folder.0;
    let blocked = folder.join("blocked");
    std::fs::write(&blocked, b"a file").unwrap();
    let link = |at: PathBuf| link_liq(&at.join("bin/liq"), &folder.join("liq"));
    let notice = link(blocked).unwrap();
    assert!(notice.contains("liq"), "{notice}");
    assert!(link(folder.clone()).is_none());

    std::fs::remove_file(&path).unwrap();
    first.channel = None;
    assert_eq!(Arc::weak_count(&first.inner), before);
    drop(first);
    open().serve(&path).unwrap();
}

#[test]
fn a_thread_asks_once_and_acts_under_its_registered_profile_once_allowed() {
    let served = Served::new("asks");
    let heard = served.heard();
    let refused = || assert_eq!(served.status("early").unwrap_err().code, "no_grant");
    let before = heard();
    refused();
    assert!(heard() > before);
    refused();
    served.remember("early", LIQUID_AI);
    let requested = served.workspace.find(query!(AgentGrants)).agent_grants;
    assert_eq!(requested.len(), 1);
    assert_eq!(requested[0].profile, LIQUID_AI);
    assert_eq!(
        requested[0].host, DESK,
        "it names the host of this computer"
    );
    let expires = Some(threads::now_ms() + 3_600_000);
    served.allow("early", OTHER_AGENTS, expires);
    assert_eq!(served.status("early").unwrap()["agent"], LIQUID_AI);
}

#[test]
fn a_chart_is_read_over_the_channel_with_the_rights_of_the_thread() {
    let _listing = listing();
    let served = Served::new("chart");
    let workspace = &served.workspace;
    let area = workspace.make(mutation!(CreateArea, text = "Sprints"));
    let area = area.area.unwrap();
    let page = workspace.make(mutation!(CreatePage, area = &area, text = "Sprint 12"));
    let page = page.page.unwrap();
    let other = workspace
        .make(mutation!(CreateArea, text = "Backlog"))
        .area
        .unwrap();
    let table = workspace.make(mutation!(CreateTable, area = &other, text = "Tickets"));
    let table = table.block.unwrap();
    workspace.row(&table);
    let chart = workspace.make(mutation!(AddChartBlock, page = &page));
    let chart = chart.block.unwrap();
    let setup = BridgeChartSetup {
        kind: ChartKind::Line,
        table: Some(table.clone()),
        page: None,
        block: None,
        source: None,
        group: None,
        value: BridgeChartValue::Count,
        field: None,
        filters: Vec::new(),
        unit: None,
        from: None,
        to: None,
        over_time: true,
        even: false,
    };
    let set = mutation!(SetChart, page = &page, block = &chart, chart = setup);
    workspace.make(set);
    let read = |thread: &str| {
        let args = json!({"page": "Sprint 12", "chart": chart});
        served.ask(thread, "chart read", args)
    };
    assert_eq!(read("thread-1").unwrap_err().code, "no_grant");
    served.remember("thread-1", "scribe");
    served.allow("thread-1", "scribe", None);
    let answer = read("thread-1").unwrap();
    assert_eq!(
        (
            &answer["source"],
            &answer["over_time"],
            &answer["points"][0]["value"]
        ),
        (&json!("Tickets"), &json!(true), &json!(1.0))
    );
    assert_eq!(answer.get("problem"), None);
    let drawing = std::cell::Cell::new(false);
    let args = json!({"page": page, "chart": chart});
    let result = workspace.door().chart_for(
        &|inner| {
            let profile = liquid_core::AgentProfileId::new("scribe");
            if drawing.replace(true) {
                let mutation = Mutation::AllowAgentGrant {
                    host: DESK.into(),
                    thread: "thread-1".into(),
                    profile: profile.clone(),
                    role: Template::CanView.id(),
                    area: AreaId::parse(&area),
                    expires: None,
                };
                let actor = inner.owner();
                inner.workspace.apply(liquid_core::Request {
                    actor,
                    origin: liquid_core::Origin::Ui,
                    mutation,
                })?;
            }
            inner
                .workspace
                .known_agent(DESK, "thread-1", Some(&profile))
        },
        &args,
    );
    assert_eq!(result.unwrap_err().code, "denied");
    served.allow("thread-1", "scribe", None);
    workspace.make(mutation!(DeleteTable, block = &table));
    let problem = read("thread-1").unwrap()["problem"].clone();
    let problem = problem.as_str().unwrap();
    assert!(problem.contains("Table") && problem.contains("deleted"));
    let unknown = json!({"page": "Sprint 12", "chart": "Burndown"});
    let unknown = served.ask("thread-1", "chart read", unknown);
    assert_eq!(unknown.unwrap_err().code, "not_found");
}

#[test]
fn a_search_of_more_hits_than_one_round_answers_with_the_page_asked_for() {
    let served = Served::new("search");
    let files = (0..HITS_PER_ROUND + 20).map(|at| MarkdownFile {
        path: format!("Notes/{at}.md"),
        text: "The budget.".into(),
    });
    let area = served.workspace.make(mutation!(CreateArea, text = "Notes"));
    let import = Mutation::ImportMarkdown {
        roots: Vec::new(),
        area: AreaId::parse(&area.area.unwrap()).unwrap(),
        parent: None,
        files: files.collect(),
        images: Vec::new(),
    };
    served.workspace.done(import).unwrap();
    let expires = Some(threads::now_ms() + 3_600_000);
    served.allow("finds", OTHER_AGENTS, expires);
    let ask = |start: usize| {
        let args = json!({"search": "budget", "limit": 15, "cursor": start.to_string()});
        served.ask("finds", "pages", args).unwrap()
    };
    let last = ask(HITS_PER_ROUND + 10);
    assert_eq!(last["pages"].as_array().unwrap().len(), 10, "{last}");
    assert_eq!(last.get("cursor"), None);
    let first = ask(0);
    assert_eq!(first["pages"].as_array().unwrap().len(), 15);
    assert_eq!(first["cursor"], "15");
}

#[test]
fn a_thread_with_the_same_id_on_another_host_has_its_own_profile_and_grant() {
    let served = Served::new("two-hosts");
    let expires = Some(threads::now_ms() + 3_600_000);
    served.remember("shared", LIQUID_AI);
    served.allow_on("laptop", "shared", OTHER_AGENTS, expires);
    assert_eq!(served.status("shared").unwrap_err().code, "no_grant");
    served.allow("shared", OTHER_AGENTS, expires);
    let grants = || {
        let grants = served.workspace.find(query!(AgentGrants)).agent_grants;
        let read = |grant: BridgeAgentGrant| (grant.host, grant.profile, grant.state);
        grants.into_iter().map(read).collect::<Vec<_>>()
    };
    let granted = |host: &str, profile: &str, state| (host.into(), profile.into(), state);
    assert_eq!(
        grants(),
        [
            granted(DESK, LIQUID_AI, BridgeGrantState::Allowed),
            granted("laptop", OTHER_AGENTS, BridgeGrantState::Allowed),
        ]
    );
    let revoke = |host: &str| {
        let revoked = served
            .workspace
            .revoke_agent_grant(host.into(), "shared".into());
        revoked.unwrap();
    };
    revoke("laptop");
    assert!(served.status("shared").is_ok());
    served.allow_on("laptop", "shared", OTHER_AGENTS, expires);
    revoke(DESK);
    assert_eq!(grants()[1].2, BridgeGrantState::Allowed);
    assert_eq!(served.status("shared").unwrap_err().code, "no_grant");
}

#[test]
fn a_registry_that_cannot_be_read_is_left_as_it_is_and_the_change_fails() {
    let folder = Folder::new("registry-unread");
    std::fs::create_dir_all(&folder.0).unwrap();
    threads::remember(&folder.0, "kept", "agent-1").unwrap();
    let file = folder.0.join("threads.json");
    let whole = std::fs::read(&file).unwrap();
    let cut = &whole[..whole.len() - 2];
    std::fs::write(&file, cut).unwrap();
    let refused = threads::remember(&folder.0, "new", "agent-2").unwrap_err();
    assert!(refused.contains("threads.json"), "{refused}");
    assert!(threads::forget_thread(&folder.0, "other").is_err());
    assert_eq!(std::fs::read(&file).unwrap(), cut);
    std::fs::write(&file, &whole).unwrap();
    threads::remember(&folder.0, "new", "agent-2").unwrap();
    let kept = threads::profile_of(&folder.0, "kept");
    assert_eq!(kept, Some(liquid_core::AgentProfileId::new("agent-1")));
}

#[test]
fn a_grant_ends_and_is_announced_when_a_later_host_listing_lacks_its_thread() {
    let _listing = listing();
    let served = Served::new("ended");
    for thread in ["gone", "kept"] {
        served.remember(thread, "scribe");
        served.allow(thread, "scribe", None);
    }
    let heard = served.heard();
    let before = heard();
    threads::observe(threads::Listing {
        at: threads::now_ms() + 1_000,
        host: DESK.into(),
        live: vec!["kept".into()],
    });
    assert!(served.status("kept").is_ok());
    assert!(heard() > before);
    assert_eq!(served.status("gone").unwrap_err().code, "no_grant");
    threads::forget();
}

#[test]
fn a_routine_is_asked_for_only_by_a_thread_its_host_lists_and_then_waits() {
    let _listing = listing();
    threads::forget();
    let served = Served::new("routine");
    served.remember("own", "scribe");
    served.allow("own", "scribe", None);
    let ask = || {
        let news = json!({"title": "News", "text": "Read.", "every": "60"});
        served.ask("own", "routine add", news)
    };
    let observe = |host: &str, live: &str| {
        threads::observe(threads::Listing {
            at: 0,
            host: host.into(),
            live: vec![live.into()],
        });
    };
    assert_eq!(ask().unwrap_err().code, "busy");
    observe("elsewhere", "own");
    assert_eq!(ask().unwrap_err().code, "busy");
    observe(DESK, "other");
    assert_eq!(ask().unwrap_err().code, "refused");
    assert_eq!(served.workspace.routine_requests(), Ok(vec![]));
    observe(DESK, "own");
    let heard = served.heard();
    let before = heard();
    assert_eq!(ask().unwrap()["state"], "waiting");
    assert!(heard() > before);
    let waiting = served.workspace.routine_requests().unwrap();
    assert_eq!((&*waiting[0].host, &*waiting[0].thread), (DESK, "own"));
    threads::forget();
}

#[test]
fn liquid_answers_while_an_app_runs_for_an_agent_and_a_grant_decision_ends_it() {
    let served = Served::new("checking");
    let area = served
        .workspace
        .make(mutation!(CreateArea, text = "Private"));
    let (app, held) = held_app(&served.workspace, &area.area.unwrap(), &served.folder.0);
    let expires = Some(threads::now_ms() + 3_600_000);
    served.remember("maker", "scribe");
    served.allow("maker", "scribe", expires);
    let check = json!({"thread": "maker", "command": "app check", "args": {"app": app}});
    let render = json!({"thread": "maker", "command": "app render", "args": {"app": app}});
    std::thread::scope(|scope| {
        let check = &check;
        let served = &served;
        let checking = scope.spawn(move || served.send(check.to_string().as_bytes()));
        held.started();
        assert_eq!(served.status("maker").unwrap()["agent"], "scribe");
        let second =
            json!({"thread": "maker", "command": "app check", "args": {"app": app, "done": true}});
        let second = served.send(second.to_string().as_bytes());
        assert_eq!(second.error.unwrap().code, "busy");
        let began = Instant::now();
        served.allow("maker", "scribe", expires);
        let ended = checking.join().unwrap().error.unwrap();
        assert_eq!(ended.code, "no_check");
        held.holds();
        let drawing = scope.spawn(move || served.send(render.to_string().as_bytes()));
        held.started();
        served.allow("maker", "scribe", expires);
        let ended = drawing.join().unwrap().error.unwrap();
        assert_eq!(ended.code, "stopped");
        assert!(began.elapsed() < Duration::from_secs(8));
    });
}

#[test]
fn what_an_app_computed_for_an_agent_is_held_to_the_protection_at_its_end() {
    let served = Served::new("protection");
    let workspace = &served.workspace;
    workspace
        .with_core(|core| core.set_app_runtime(test_app_runtime()))
        .unwrap();
    let (_, _, app) = app_on_new_page(workspace, "Counts", &[("app.ts", COUNTS)]);
    let table = workspace.find(query!(Tables)).tables.remove(0).id;
    served.remember("maker", "scribe");
    let role = Template::CanEdit.id().to_string();
    let (host, thread, profile) = (DESK.into(), "maker".into(), "scribe".into());
    let allowed = workspace.allow_agent_grant(host, thread, profile, role, None, None);
    allowed.unwrap();
    let args = json!({"app": app, "action": "addTask", "args": {"title": "600"}});
    let answer = std::thread::scope(|scope| {
        let running = scope.spawn(|| served.ask("maker", "app run", args));
        std::thread::sleep(Duration::from_millis(250));
        workspace.make(mutation!(ProtectTable, block = &table));
        running.join().unwrap()
    });
    assert!(answer.is_err());
    assert_eq!(workspace.find(query!(Rows, block = &table)).count, 0);
}

#[test]
fn a_workspace_closes_without_waiting_for_the_apps_it_runs() {
    let served = Served::new("closing");
    let area = served
        .workspace
        .make(mutation!(CreateArea, text = "Private"));
    let area = area.area.unwrap();
    let (app, held) = held_app(&served.workspace, &area, &served.folder.0);
    let page = served.workspace.find(query!(Pages, area = &area)).pages;
    let page = page[0].id.clone();
    served.remember("maker", "scribe");
    served.allow("maker", "scribe", Some(threads::now_ms() + 3_600_000));
    let check = json!({"thread": "maker", "command": "app check", "args": {"app": app}});
    let mut checking = UnixStream::connect(&served.path).unwrap();
    writeln!(checking, "{check}").unwrap();
    held.started();
    held.holds();
    let viewed = served
        .workspace
        .watch_app_view(1, page.clone(), app.clone(), None, |_| true);
    viewed.unwrap();
    held.started();
    held.holds();
    let (page, app) = (PageId::parse(&page).unwrap(), BlockId::parse(&app).unwrap());
    let mut inner = served.workspace.state().unwrap();
    let call = inner.owner_call();
    let query = AppQuery::new(
        page,
        app,
        "none".into(),
        Value::Null,
        call,
        Box::new(|_| true),
    );
    inner.follow_query(2, query).unwrap();
    inner.release_unfollowed();
    drop(inner);
    held.started();
    let began = Instant::now();
    drop(served.workspace);
    assert!(began.elapsed() < Duration::from_secs(5));
}

#[test]
fn a_client_that_never_reads_its_answer_gives_its_place_back() {
    let served = Served::new("unread");
    let workspace = &served.workspace;
    workspace
        .with_core(|core| core.set_app_runtime(test_app_runtime()))
        .unwrap();
    let app = "import {app} from 'liquid:app'; export default app({queries: {}, actions: {}});";
    let long = format!("//{}", "x".repeat(250_000));
    let files = [("app.ts", app), ("notes.ts", &long)];
    let (_, _, app) = app_on_new_page(workspace, "Notes", &files);
    served.remember("maker", "scribe");
    served.allow("maker", "scribe", Some(threads::now_ms() + 3_600_000));
    let args = json!({"app": app, "path": "notes.ts"});
    let read = json!({"thread": "maker", "command": "app read", "args": args});
    let unread = (0..MAX_CLIENTS).map(|_| {
        let mut client = UnixStream::connect(&served.path).unwrap();
        writeln!(client, "{read}").unwrap();
        client
    });
    let _unread: Vec<_> = unread.collect();
    let full = || served.send(b"{}").error.unwrap().code == "busy";
    assert!(full());
    until(|| !full());
}

#[test]
fn a_channel_whose_wait_keeps_failing_still_ends_once_it_is_closed() {
    let (stop, stopped) = stop_signal().unwrap();
    let failing = || Err(rustix::io::Errno::NOMEM);
    assert!(runs_on(&stopped, failing));
    drop(stop);
    assert!(!runs_on(&stopped, failing));
}

#[test]
fn an_app_action_keeps_the_turn_of_its_agent_while_another_agent_runs_one() {
    let _listing = listing();
    threads::forget();
    let served = Served::new("turn-run");
    let workspace = &served.workspace;
    workspace
        .with_core(|core| core.set_app_runtime(test_app_runtime()))
        .unwrap();
    threads::read_turns(|thread| Some(format!("turn-of-{thread}")));
    let apps = ["maker", "other"].map(|thread| {
        served.remember(thread, "scribe");
        let (host, role) = (DESK.into(), Template::CanEdit.id().to_string());
        workspace
            .allow_agent_grant(host, thread.into(), "scribe".into(), role, None, None)
            .unwrap();
        app_on_new_page(workspace, thread, &[("app.ts", COUNTS)]).2
    });
    let run = |thread: &str, app: &str, busy: &str| {
        let args = json!({"app": app, "action": "addTask", "args": {"title": busy}});
        served.ask(thread, "app run", args).unwrap();
    };
    std::thread::scope(|scope| {
        scope.spawn(|| run("maker", &apps[0], "500"));
        std::thread::sleep(Duration::from_millis(200));
        scope.spawn(|| run("other", &apps[1], "900"));
    });
    let history = workspace.with_core(|core| core.history(None, 1000));
    let mut turns: Vec<_> = history.unwrap().unwrap().into_iter().collect();
    turns.retain(|action| matches!(action.operation, liquid_core::Operation::App { .. }));
    let turns = turns.iter().map(|action| match &action.actor {
        liquid_core::Actor::App { caller, .. } => match &**caller {
            liquid_core::Actor::Agent { thread, .. } => {
                (&**thread, action.turn.as_ref().map(|turn| &*turn.run))
            }
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    });
    assert_eq!(
        turns.collect::<BTreeMap<_, _>>(),
        BTreeMap::from([
            ("maker", Some("turn-of-maker")),
            ("other", Some("turn-of-other"))
        ])
    );
}
