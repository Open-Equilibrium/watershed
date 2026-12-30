#![cfg(unix)]
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use meta_harness_core::{
    Access, Blocks, CapabilitySet, Choices, ClientKind, Delivery, Follows, McpServer, NewAgent,
    NewTask, Permissions, Schedule, ScheduleKind, Service, ServiceConfig, SetChoice, Sets,
    StartThread, TaskChange, TaskDestination, TaskSetup, TaskWorkspace, ToolChoice, TurnStatus,
    ValueKind, Workspace, remote,
};
use meta_harness_launcher::{Installation, Launcher, Limits};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};

#[path = "../../meta-harness-core/tests/common/mod.rs"]
#[allow(dead_code)]
mod common;
use common::*;

#[path = "t3_contract/update.rs"]
mod update;
#[path = "t3_contract/upgrade.rs"]
mod upgrade;

type Tools = (&'static [&'static str], &'static [&'static str]);

const EVERY: Tools = (
    &["read_thing", "write_thing", "unmarked"],
    &[
        "bad\u{202E}name",
        "read_thing",
        "twin",
        "unmarked",
        "write_thing",
    ],
);
const READING: Tools = (&["read_thing"], &["read_thing", "twin"]);
const WRITING: Tools = (&["write_thing"], &["write_thing"]);
const NOTHING: Tools = (&[], &[]);
const OWED: &str = "may still reach tools it no longer has";

fn script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../meta-harness-core/tests/fixtures/mcp_server.py")
}

fn docs(log: &Path, sign_in: String) -> Blocks {
    let script = script();
    let args = [script.as_path(), Path::new("lines"), log];
    let server = McpServer::Command {
        command: "/usr/bin/python3".to_owned(),
        args: args.map(|part| part.to_string_lossy().into_owned()).into(),
        env: Default::default(),
    };
    let leaky = McpServer::Command {
        command: "/usr/bin/python3".to_owned(),
        args: vec![
            script.to_string_lossy().into_owned(),
            "leaky".to_owned(),
            "/dev/null".to_owned(),
        ],
        env: ["TOKEN".to_owned()].into(),
    };
    let web = McpServer::Url {
        url: sign_in,
        headers: Default::default(),
    };
    Blocks {
        mcp_servers: [
            ("docs".to_owned(), server),
            ("leaky".to_owned(), leaky),
            ("web".to_owned(), web),
        ]
        .into(),
        ..Default::default()
    }
}

struct Contract {
    host: remote::Host,
    blocks: Blocks,
    used: PathBuf,
    read: usize,
}

impl Contract {
    async fn limit(&self, choice: ToolChoice) {
        let set = |id: &str, choice| CapabilitySet {
            id: id.to_owned(),
            name: id.to_owned(),
            skills: Default::default(),
            servers: ["docs", "web"].map(str::to_owned).into(),
            tools: ["docs", "web"]
                .map(|server| (server.to_owned(), ToolChoice::clone(&choice)))
                .into(),
        };
        let sets = Sets {
            sets: vec![set("hiring", choice), set("everyday", ToolChoice::All)],
            ..Sets::default()
        };
        let north = Follows {
            workspace: "w1".to_owned(),
            name: "North".to_owned(),
        };
        let applied = self
            .host
            .apply(north, self.blocks.clone(), Some(&sets), Choices::default());
        applied.await.unwrap();
    }

    async fn used(&mut self) -> Value {
        for _ in 0..600 {
            let text = std::fs::read_to_string(&self.used).unwrap_or_default();
            if let Some(line) = text.lines().nth(self.read)
                && text.ends_with('\n')
            {
                self.read += 1;
                return serde_json::from_str(line).unwrap();
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("no thread used the server");
    }

    async fn uses(&mut self, relayed: bool, (ran, listed): Tools, what: &str) -> String {
        let used = self.used().await;
        assert_eq!(used["ran"], serde_json::json!(ran), "{what}: {used}");
        assert_eq!(used["listed"], serde_json::json!(listed), "{what}: {used}");
        assert_eq!(used["relayed"], relayed, "{what}: {used}");
        used["thread"].as_str().unwrap().to_owned()
    }
}

async fn tell(thread: &remote::Thread, text: &str) {
    let turns = thread.snapshot().await.unwrap().turns.len();
    let sent = thread.send_with(text, false, Default::default());
    sent.await.unwrap();
    ended(thread, turns + 1).await;
}

async fn ended(thread: &remote::Thread, turns: usize) {
    let ended = |turn: &meta_harness_core::Turn| turn.status == TurnStatus::Completed;
    wait(thread, |s| {
        s.turns.iter().filter(|turn| ended(turn)).count() >= turns
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_and_its_copies_use_only_the_tools_their_set_gives() {
    let dir = tempdir::Dir::new();
    let (home, log) = (dir.path().join("home"), dir.path().join("log"));
    let config = ServiceConfig {
        relay: env!("CARGO_BIN_EXE_meta").into(),
        ..service_config(&home)
    };
    let service = Service::start(config).await.unwrap();
    let host = remote::Host::connect(&home, "contract").await.unwrap();
    let web = dir.path().join("web");
    let mut server = tokio::process::Command::new("/usr/bin/python3")
        .args([script().as_path(), Path::new("url"), &web])
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let started = async {
        loop {
            let said = std::fs::read_to_string(&web).unwrap_or_default();
            if let Some((said, _)) = said.split_once('\n') {
                return said.strip_prefix("port ").unwrap().to_owned();
            }
            let left = server.try_wait().unwrap();
            assert!(left.is_none(), "the web server ended: {left:?}");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    let port = tokio::time::timeout(Duration::from_secs(20), started).await;
    let port = port.expect("the web server names its port");
    let repo = dir.path().join("repo");
    seed_repo(&repo);
    let project = host.project(&repo).await.unwrap();
    let mut contract = Contract {
        host,
        blocks: docs(&log, format!("http://127.0.0.1:{port}/sign-in")),
        used: repo.join("used.jsonl"),
        read: 0,
    };
    let begin = async |set: &str, text: &str| {
        let begun = StartThread {
            set: SetChoice::Id(set.to_owned()),
            ..start(text, Workspace::Checkout, Permissions::FullAccess)
        };
        let thread = project.start(begun).await.unwrap();
        ended(&thread, 1).await;
        thread
    };
    contract.limit(ToolChoice::All).await;
    let hiring = begin("hiring", "tools").await;
    let direct = contract.uses(false, EVERY, "no limit").await;
    assert_eq!(direct, hiring.id());

    tell(&hiring, "spawn").await;
    let early = contract.uses(false, EVERY, "a copy without a limit").await;
    assert_ne!(early, hiring.id());

    let early = project.open(&early).await.unwrap();
    ended(&early, 1).await;
    contract.limit(ToolChoice::ReadOnly).await;
    tell(&early, "tools").await;
    let used = contract
        .uses(true, READING, "a copy made before the limit")
        .await;
    assert_eq!(used, early.id());
    tell(&hiring, "tools").await;
    contract
        .uses(true, READING, "a session open before the limit")
        .await;
    let everyday = begin("everyday", "tools").await;
    contract
        .uses(true, EVERY, "another set with all tools")
        .await;
    tell(&everyday, "tools-unnamed").await;
    contract
        .uses(true, NOTHING, "an agent that names no thread")
        .await;

    tell(&hiring, "delegate").await;
    let child = contract.uses(true, READING, "a subagent").await;
    tell(&hiring, "spawn").await;
    let copy = contract
        .uses(true, READING, "a thread its agent created")
        .await;
    assert!(child != hiring.id() && copy != hiring.id() && child != copy);
    let fork = hiring.fork(1, None).await.unwrap();
    let fork = project.open(&fork).await.unwrap();
    tell(&fork, "tools").await;
    contract.uses(true, READING, "a fork").await;

    let known: Vec<String> = listed(&contract.host).await;
    tell(&hiring, "spawn-silent").await;
    let created = async {
        loop {
            let now = listed(&contract.host).await;
            if let Some(new) = now.into_iter().find(|id| !known.contains(id)) {
                return new;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    let silent = soon("the created thread in the list", created).await;
    let silent = project.open(&silent).await.unwrap();
    tell(&silent, "tools").await;
    contract
        .uses(true, NOTHING, "a created thread without a known parent")
        .await;

    let one = [
        ("write_thing".to_owned(), true),
        ("read_thing".to_owned(), false),
    ];
    contract.limit(ToolChoice::Selected(one.into())).await;
    tell(&hiring, "tools").await;
    contract.uses(true, WRITING, "a fixed list").await;
    let copy = project.open(&copy).await.unwrap();
    tell(&copy, "tools").await;
    contract
        .uses(true, WRITING, "a copy after its set changed")
        .await;
    let offered = async |thread: &remote::Thread| {
        tell(thread, "offered").await;
        let said = thread.snapshot().await.unwrap().transcript;
        said.last().unwrap().text.clone()
    };
    let seen = contract.host.look_up_tools("web").await.unwrap();
    assert!(seen.signs_in);
    let direct = offered(&everyday).await;
    let name = direct.strip_prefix("offered: docs by relay, web-direct-");
    assert_eq!(name.map(str::len), Some(6), "{direct}");
    assert_eq!(offered(&hiring).await, "offered: docs by relay");
    std::fs::write(dir.path().join("web.signed-in"), "").unwrap();
    let seen = contract.host.look_up_tools("web").await.unwrap();
    assert!(!seen.signs_in && !seen.tools.is_empty());
    for thread in [&everyday, &hiring] {
        assert_eq!(
            offered(thread).await,
            "offered: docs by relay, web by relay"
        );
    }

    contract.limit(ToolChoice::All).await;
    tell(&hiring, "tools").await;
    contract.uses(false, EVERY, "the limit ended").await;

    let host = &contract.host;
    let stored = host.set_value(
        "leaky",
        ValueKind::Env,
        "TOKEN",
        "tok-1234567890".to_owned().into(),
    );
    stored.await.unwrap();
    let error = host.look_up_tools("leaky").await.unwrap_err();
    assert!(error.contains("repeats a stored value"), "{error}");
    assert!(!error.contains("tok-"), "{error}");
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn interrupted_threads_keep_their_own_tools_before_configuration_lands() {
    resume_tools(false).await;
    resume_tools(true).await;
}

async fn resume_tools(refuse: bool) {
    use meta_harness_core::{BlockState, Trial};

    let (dir, repo, home) = fixture();
    let config = ServiceConfig {
        relay: env!("CARGO_BIN_EXE_meta").into(),
        ..service_config(&home)
    };
    std::fs::write(home.join("resumes-sessions"), "").unwrap();
    let service = Service::start(config.clone()).await.unwrap();
    let mut contract = Contract {
        host: remote::Host::connect(&home, "contract").await.unwrap(),
        blocks: docs(&dir.path().join("log"), "http://127.0.0.1:9/".to_owned()),
        used: repo.join("used.jsonl"),
        read: 0,
    };
    contract.limit(ToolChoice::ReadOnly).await;
    let project = contract.host.project(&repo).await.unwrap();
    let mut threads = Vec::new();
    for (set, tools) in [("everyday", EVERY), ("hiring", READING)] {
        let begun = StartThread {
            set: SetChoice::Id(set.to_owned()),
            ..start("say-wait", Workspace::Checkout, Permissions::FullAccess)
        };
        let thread = project.start(begun).await.unwrap();
        wait(&thread, |s| {
            s.transcript.iter().any(|item| item.text == "Waiting.")
        })
        .await;
        threads.push((thread.id().to_owned(), tools));
    }
    service.stop().await;

    let file = home.join("t3/userdata/settings.json");
    let mut settings: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    settings.as_object_mut().unwrap().remove("eagerMcpServers");
    std::fs::write(&file, settings.to_string()).unwrap();
    if refuse {
        rusqlite::Connection::open(home.join("meta-harness.sqlite"))
            .unwrap()
            .execute_batch(
                "CREATE TRIGGER refuse BEFORE DELETE ON managed_tool
                            BEGIN SELECT RAISE(ABORT, 'placement refused'); END;",
            )
            .unwrap();
    }
    let probe = repo.join("tools-on-load");
    std::fs::write(&probe, "").unwrap();
    let used = contract.used.clone();
    let trial = Trial {
        verify_backup: |home| {
            trial_copies(home);
            Ok(())
        },
        prepared: Box::pin(async { Ok(()) }),
        started: Box::new(move || {
            for _ in 0..600 {
                let text = std::fs::read_to_string(&used).unwrap_or_default();
                if text.lines().count() >= 2 && text.ends_with('\n') {
                    std::fs::remove_file(probe).unwrap();
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            panic!("the two interrupted sessions did not resume");
        }),
    };
    let service = Service::start_on_trial(config, trial).await.unwrap();
    contract.host = remote::Host::connect(&home, "contract").await.unwrap();
    let state = async |contract: &Contract| {
        let report = contract
            .host
            .compare("w1", contract.blocks.clone())
            .await
            .unwrap();
        report
            .blocks
            .into_iter()
            .find(|entry| entry.block.name == "docs")
            .unwrap()
            .state
    };
    if refuse {
        use std::os::unix::fs::PermissionsExt;
        assert!(
            matches!(state(&contract).await, BlockState::Failed(reason) if reason.contains("placement refused"))
        );
        rusqlite::Connection::open(home.join("meta-harness.sqlite"))
            .unwrap()
            .execute_batch("DROP TRIGGER refuse")
            .unwrap();

        contract.blocks.mcp_servers.remove("leaky");
        let folder = file.parent().unwrap();
        let prior = std::fs::metadata(folder).unwrap().permissions();
        let old_file = std::fs::metadata(&file).unwrap().permissions();
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o500)).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o400)).unwrap();
        contract.limit(ToolChoice::ReadOnly).await;
        std::fs::set_permissions(&file, old_file).unwrap();
        std::fs::set_permissions(folder, prior).unwrap();
        assert!(matches!(state(&contract).await, BlockState::Failed(reason)
            if reason.contains("EACCES") && reason.contains("settings")));
    } else {
        assert_eq!(state(&contract).await, BlockState::Applied);
    }
    let mut resumed = std::collections::HashMap::new();
    for _ in &threads {
        let used = contract.used().await;
        assert_eq!(used["relayed"], true);
        assert_eq!(used["ran"], json!([]));
        assert_eq!(used["listed"], json!([]));
        let pid = used["pid"].as_u64().unwrap();
        assert!(!resumed.values().any(|other| *other == pid));
        resumed.insert(used["thread"].as_str().unwrap().to_owned(), pid);
    }
    assert!(!dir.path().join("log").exists());
    let project = contract.host.project(&repo).await.unwrap();
    for (id, tools) in threads {
        let pid = resumed[&id];
        let thread = project.open(&id).await.unwrap();
        thread
            .send_with("tools", false, Default::default())
            .await
            .unwrap();
        let used = contract.used().await;
        assert_eq!(used["thread"], id);
        assert_eq!(used["relayed"], true);
        assert_eq!(
            used["pid"], pid,
            "T3 reopened the session (refuse={refuse})"
        );
        assert_eq!(used["ran"], json!(tools.0));
        assert_eq!(used["listed"], json!(tools.1));
    }
    let log = std::fs::read_to_string(dir.path().join("log")).unwrap();
    let calls = log
        .lines()
        .filter_map(|line| line.strip_prefix("tools/call "));
    assert_eq!(
        calls.collect::<Vec<_>>(),
        ["read_thing", "write_thing", "unmarked", "read_thing"]
    );
    if refuse {
        contract.limit(ToolChoice::ReadOnly).await;
        assert_eq!(state(&contract).await, BlockState::Applied);
    }
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_starts_no_turn_with_tools_it_lost_while_it_worked() {
    let dir = tempdir::Dir::new();
    let (home, log) = (dir.path().join("home"), dir.path().join("log"));
    let config = ServiceConfig {
        relay: env!("CARGO_BIN_EXE_meta").into(),
        ..service_config(&home)
    };
    let service = Service::start(config).await.unwrap();
    let repo = dir.path().join("repo");
    seed_repo(&repo);
    let mut contract = Contract {
        host: remote::Host::connect(&home, "contract").await.unwrap(),
        blocks: docs(&log, "http://127.0.0.1:9/".to_owned()),
        used: repo.join("used.jsonl"),
        read: 0,
    };
    contract.limit(ToolChoice::All).await;
    let project = contract.host.project(&repo).await.unwrap();
    let begun = StartThread {
        set: SetChoice::Id("hiring".to_owned()),
        ..start("secret", Workspace::Checkout, Permissions::FullAccess)
    };
    let thread = project.start(begun).await.unwrap();
    let asked = async |thread: &remote::Thread, turns: usize| {
        let asks =
            |s: &meta_harness_core::Snapshot| s.turns.len() == turns && s.requests.len() == 1;
        wait(thread, asks).await.requests[0].id.clone()
    };
    let request = asked(&thread, 1).await;
    let say = |text: &'static str| thread.send_with(text, false, Default::default());
    contract.limit(ToolChoice::ReadOnly).await;
    let early = say("tools").await;
    let canceled = thread.recover_from_limit(Some(false), None).await;
    assert!(!canceled.is_err_and(|error| error.contains(OWED)));
    thread.decline_secret(&request).await.unwrap();
    if early.is_err() {
        ended(&thread, 1).await;
        say("tools").await.unwrap();
    }
    contract.uses(true, READING, "the turn after a limit").await;
    assert!(early.unwrap_err().contains(OWED));
    ended(&thread, 2).await;

    say("secret").await.unwrap();
    let request = asked(&thread, 3).await;
    contract
        .limit(ToolChoice::Selected(Default::default()))
        .await;
    say("tools").await.unwrap();
    thread.decline_secret(&request).await.unwrap();
    let narrowed = "a message queued after the relay had less to give";
    contract.uses(true, NOTHING, narrowed).await;
    ended(&thread, 4).await;

    contract.limit(ToolChoice::All).await;
    say("secret").await.unwrap();
    let request = asked(&thread, 5).await;
    say("tools").await.unwrap();
    wait(&thread, |s| s.turns.len() == 6).await;
    contract.limit(ToolChoice::ReadOnly).await;
    let queued = thread.send_queued_now(6).await.unwrap_err();
    assert!(queued.contains(OWED), "{queued}");
    thread.cancel_queued(6).await.unwrap();
    thread.decline_secret(&request).await.unwrap();
    ended(&thread, 5).await;
    say("tools").await.unwrap();
    contract.uses(true, READING, "the message sent again").await;

    contract.limit(ToolChoice::All).await;

    let agent = contract.host.agent_create(NewAgent {
        name: Some("scout".to_owned()),
        root: repo.to_string_lossy().into_owned(),
        model: model(),
        permissions: Permissions::FullAccess,
        instructions: String::new(),
        request: Some("secret".to_owned()),
        thread: None,
        set: SetChoice::Id("hiring".to_owned()),
    });
    let agent = agent.await.unwrap();
    let scout = project.open(&agent.thread).await.unwrap();
    let request = asked(&scout, 1).await;
    contract.limit(ToolChoice::ReadOnly).await;
    let root = repo.to_string_lossy();
    let mention = || {
        contract
            .host
            .agent_mention(&agent.id, &root, thread.id(), "Go")
    };
    let early = mention().await.unwrap_err();
    assert!(early.contains(OWED), "{early}");
    scout.decline_secret(&request).await.unwrap();
    ended(&scout, 1).await;
    mention().await.unwrap();

    contract.limit(ToolChoice::All).await;
    let projects = contract.host.task_projects().await.unwrap();
    let id = projects.into_iter().next().unwrap().id;
    let routine = contract.host.add_task(secrets(id)).await.unwrap().id;
    let listed = contract
        .host
        .watch_scheduled_tasks()
        .await
        .unwrap()
        .current()
        .tasks;
    let live = listed.iter().find(|task| task.automation.id == routine);
    let created = live.unwrap().automation.created_at.clone();
    let run = || {
        contract
            .host
            .change_task(&routine, &created, TaskChange::RunNow)
    };
    let mut tasks = contract.host.watch_scheduled_tasks().await.unwrap();
    run().await.unwrap();
    let bound = async {
        let mut listed = tasks.current().tasks;
        loop {
            let task = listed
                .into_iter()
                .find(|task| task.automation.id == routine);
            if let Some(thread) = task.and_then(|task| task.thread) {
                return thread;
            }
            listed = tasks.changed().await.unwrap().tasks;
        }
    };
    let bound = soon("the thread of the routine", bound).await;
    let bound = project.open(&bound).await.unwrap();
    let request = asked(&bound, 1).await;
    bound.decline_secret(&request).await.unwrap();
    ended(&bound, 1).await;
    let hiring = SetChoice::Id("hiring".to_owned());
    let set = bound.set_tools(hiring, Default::default(), Default::default());
    set.await.unwrap();
    bound.run_automation_now(&routine, &created).await.unwrap();
    let request = asked(&bound, 2).await;
    contract.limit(ToolChoice::ReadOnly).await;
    let refusals = [
        run().await.map(drop).unwrap_err(),
        bound
            .run_automation_now(&routine, &created)
            .await
            .unwrap_err(),
    ];
    for refused in refusals {
        assert!(refused.contains(OWED), "{refused}");
    }
    bound.decline_secret(&request).await.unwrap();
    ended(&bound, 2).await;
    run().await.unwrap();
    asked(&bound, 3).await;
    service.stop().await;
}

fn secrets(project: String) -> NewTask {
    NewTask {
        id: None,
        title: "Secrets".to_owned(),
        prompt: "secret".to_owned(),
        schedule: Schedule {
            kind: ScheduleKind::Interval,
            every_ms: Some(3_600_000),
            time_of_day: None,
            weekdays: Vec::new(),
            run_at: None,
        },
        delivery: Delivery::Queue,
        filters: Vec::new(),
        signature: None,
        setup: TaskSetup {
            project,
            destination: TaskDestination::Continue,
            workspace: TaskWorkspace::Checkout,
            model: model(),
            permissions: Permissions::FullAccess,
        },
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_from_before_the_sets_keeps_no_server_its_first_set_leaves_out() {
    let dir = tempdir::Dir::new();
    let (home, log) = (dir.path().join("home"), dir.path().join("log"));
    let config = ServiceConfig {
        relay: env!("CARGO_BIN_EXE_meta").into(),
        ..service_config(&home)
    };
    let service = Service::start(config).await.unwrap();
    let repo = dir.path().join("repo");
    seed_repo(&repo);
    let host = remote::Host::connect(&home, "contract").await.unwrap();
    let mut blocks = docs(&log, "http://127.0.0.1:9/".to_owned());
    blocks.mcp_servers.retain(|name, _| name == "docs");
    let follow = async |sets: Option<Sets>| {
        let north = Follows {
            workspace: "w1".to_owned(),
            name: "North".to_owned(),
        };
        let applied = host.apply(north, blocks.clone(), sets.as_ref(), Choices::default());
        applied.await.unwrap();
    };
    follow(None).await;
    let project = host.project(&repo).await.unwrap();
    let begin = async |text: &str| {
        let begun = start(text, Workspace::Checkout, Permissions::FullAccess);
        project.start(begun).await.unwrap()
    };
    let said = async |thread: &remote::Thread, turns: usize| {
        ended(thread, turns).await;
        let said = thread.snapshot().await.unwrap().transcript;
        said.last().unwrap().text.clone()
    };
    let idle = begin("offered").await;
    assert_eq!(said(&idle, 1).await, "offered: docs");
    let working = begin("secret").await;
    let request = wait(&working, |s| s.requests.len() == 1).await;
    let request = request.requests[0].id.clone();

    follow(Some(Sets::default())).await;
    let early = working
        .send_with("offered", false, Default::default())
        .await;
    let early = early.unwrap_err();
    assert!(
        early.starts_with("This thread may still reach tools"),
        "{early}"
    );
    working.decline_secret(&request).await.unwrap();
    ended(&working, 1).await;
    tell(&working, "offered").await;
    let after = said(&working, 2).await;
    tell(&idle, "offered").await;
    let rested = said(&idle, 2).await;
    assert_eq!([after, rested], ["offered: ", "offered: "]);
    service.stop().await;
}

async fn listed(host: &remote::Host) -> Vec<String> {
    let threads = host.threads().await.unwrap();
    threads.into_iter().map(|listed| listed.thread.id).collect()
}

fn device_call(home: &Path, thread: &str) -> tokio::process::Child {
    tokio::process::Command::new(env!("CARGO_BIN_EXE_meta"))
        .args(["device-call", thread])
        .env("META_HARNESS_HOME", home)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap()
}

async fn refused(home: &Path, thread: &str) -> Value {
    let asked = device_call(home, thread).wait_with_output();
    let asked = soon("the refusal", asked).await.unwrap();
    serde_json::from_slice(&asked.stdout).unwrap()
}

async fn soon<T>(what: &str, step: impl Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(30), step)
        .await
        .unwrap_or_else(|_| panic!("timed out waiting for {what}"))
}

async fn paired(local: &remote::Host, url: &str, name: &str) -> remote::Host {
    let code = local.invite(ClientKind::Device, Access::Auto).await;
    let paired = remote::pair(url, &code.unwrap(), name).await.unwrap();
    let device = remote::Host::connect_to(url, &paired.token, name).await;
    device.unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_program_beside_a_thread_reaches_the_device_that_started_it() {
    let (dir, repo, home) = fixture();
    let unserved = dir.path().join("unserved");
    std::fs::create_dir(&unserved).unwrap();
    let nowhere = refused(&unserved, "thread").await;
    assert_eq!(nowhere, json!({"state": "unreachable"}));
    std::fs::create_dir(unserved.join("connection.json")).unwrap();
    let unreadable = refused(&unserved, "thread").await;
    assert_eq!(unreadable["state"], "failed", "{unreadable}");
    let here = Some(vec![std::net::Ipv4Addr::LOCALHOST.into()]);
    let service = Service::start_with_remote(service_config(&home), here);
    let service = service.await.unwrap();
    let local = remote::Host::connect(&home, "contract").await.unwrap();
    let url = loop {
        let free = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = free.local_addr().unwrap().port();
        drop(free);
        match local.remote_on(port).await {
            Ok(_) => break format!("ws://127.0.0.1:{port}"),
            Err(error) => assert!(error.contains("already in use"), "{error}"),
        }
    };
    let device = paired(&local, &url, "phone").await;
    let laptop = paired(&local, &url, "laptop").await;
    let begun = StartThread {
        device_calls: true,
        ..start("Go", Workspace::Checkout, Permissions::FullAccess)
    };
    let project = device.project(&repo).await.unwrap();
    let thread = project.start(begun).await.unwrap().id().to_owned();
    assert_eq!(refused(&home, &thread).await, json!({"state": "away"}));
    let plain = start("Go", Workspace::Checkout, Permissions::FullAccess);
    let plain = project.start(plain).await.unwrap().id().to_owned();
    assert_eq!(refused(&home, &plain).await, json!({"state": "not_passed"}));
    assert_eq!(refused(&home, "t").await, json!({"state": "refused"}));

    let mut others = laptop.device_calls().await.unwrap();
    assert_eq!(refused(&home, &thread).await, json!({"state": "away"}));
    let mut calls = device.device_calls().await.unwrap();
    let mut program = device_call(&home, &thread);
    let mut asks = program.stdin.take().unwrap();
    let mut heard = BufReader::new(program.stdout.take().unwrap()).lines();
    let call = soon("the call", calls.recv()).await.unwrap().unwrap();
    assert_eq!(call.thread, thread);
    assert!(laptop.take_device_call(&call.connection).await.is_err());
    let taken = device.take_device_call(&call.connection);
    let mut line = soon("the taken call", taken).await.unwrap();
    let state = soon("the state", heard.next_line()).await.unwrap();
    assert_eq!(state.as_deref(), Some(r#"{"state":"open"}"#));
    asks.write_all(b"asked\n").await.unwrap();
    let asked = soon("the request", line.read()).await.unwrap();
    assert_eq!(asked.as_deref(), Some(&b"asked\n"[..]));
    line.write(b"answered\n").await.unwrap();
    drop(line);
    let answer = soon("the answer", heard.next_line()).await.unwrap();
    assert_eq!(answer.as_deref(), Some("answered"));
    let more = soon("the end of the answer", heard.next_line()).await;
    assert_eq!(more.unwrap(), None);
    let ended = soon("the end", program.wait()).await.unwrap();
    assert!(ended.success());
    let quiet = Duration::from_millis(300);
    let heard = tokio::time::timeout(quiet, others.recv()).await;
    assert!(heard.is_err(), "another device hears nothing");
    service.stop().await;
    assert_eq!(
        refused(&home, &thread).await,
        json!({"state": "unreachable"})
    );
}

struct Serving(std::process::Child);

impl Drop for Serving {
    fn drop(&mut self) {
        let service = rustix::process::Pid::from_child(&self.0);
        rustix::process::kill_process(service, rustix::process::Signal::TERM).unwrap();
        self.0.wait().unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_cannot_use_the_commands_that_act_for_a_person() {
    let (dir, _repo, home) = fixture();
    let service = Service::start(service_config(&home)).await.unwrap();
    let unserved = dir.path().join("unserved");
    let typed = dir.path().join("typed");
    std::fs::write(&typed, "typed by a person\n").unwrap();
    let value = || std::fs::File::open(&typed).unwrap();
    let meta = |args: &[&str], thread: Option<&str>| {
        let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_meta"));
        command.args(args).stdin(value());
        match thread {
            Some(thread) => command
                .env("T3CODE_THREAD_ID", thread)
                .env("META_HARNESS_HOME", &unserved),
            None => command
                .env_remove("T3CODE_THREAD_ID")
                .env("META_HARNESS_HOME", &home),
        };
        let done = command.output().unwrap();
        let mut told = done.stdout;
        told.extend(done.stderr);
        (
            done.status.code(),
            String::from_utf8_lossy(&told).into_owned(),
        )
    };
    assert_eq!(meta(&["status"], None).0, Some(0));
    let change = dir.path().join("change.json");
    let server = r#"{"command": "gh-mcp", "env": {"GITHUB_TOKEN": null}}"#;
    let text = format!(r#"[{{"mcp_server": {{"name": "github", "server": {server}}}}}]"#);
    std::fs::write(&change, text).unwrap();
    let (code, proposal) = meta(&["config", "propose", change.to_str().unwrap()], None);
    assert_eq!(code, Some(0), "{proposal}");
    let approve = ["config", "approve", proposal.trim()];
    let set_env = ["config", "mcp", "set-env", "github", "GITHUB_TOKEN"];
    for args in [["config", "show"], ["config", "pending"], ["config", "log"]] {
        assert_eq!(meta(&args, None).0, Some(0), "{args:?}");
    }
    let (_, error) = meta(&["config", "revert", "99"], None);
    assert!(error.contains("no revision 99"), "{error}");
    for args in [
        &["run", "Hi", "--model", "scripted/scripted"][..],
        &["attach", "t"],
        &["sessions", "answer", "t", "r", "accept"],
        &["schedule", "list"],
        &["metrics"],
        &approve,
        &["config", "reject", proposal.trim()],
        &set_env,
        &["config", "mcp", "set-header", "github", "Authorization"],
    ] {
        for thread in [None, Some("thread-1")] {
            let (code, error) = meta(args, thread);
            assert_eq!(code, Some(1), "{args:?}");
            assert!(error.contains("inside an agent's session"), "{error}");
        }
    }
    service.stop().await;

    let prefix = dir.path().canonicalize().unwrap().join("prefix");
    let version = prefix.join("versions/1.0.0_1/bin");
    for folder in [&version, &prefix.join("bin")] {
        std::fs::create_dir_all(folder).unwrap();
        std::fs::write(folder.join("liq"), "").unwrap();
    }
    let state = r#"{"current":"1.0.0_1"}"#;
    std::fs::write(prefix.join("versions/state.json"), state).unwrap();
    std::fs::copy(env!("CARGO_BIN_EXE_meta"), version.join("meta")).unwrap();
    let serving = std::process::Command::new(version.join("meta"))
        .arg("serve")
        .env("META_HARNESS_HOME", &home)
        .spawn();
    let _serving = Serving(serving.unwrap());
    let ready = async {
        loop {
            match remote::Host::connect(&home, "contract").await {
                Ok(host) => return host,
                Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
            }
        }
    };
    let host = tokio::time::timeout(Duration::from_secs(60), ready).await;
    let told = host.unwrap().status().await.unwrap().liq;
    assert_eq!(told.map(PathBuf::from), Some(prefix.join("bin/liq")));
    for args in [&["schedule", "list"][..], &approve, &set_env] {
        let (code, told) = meta(args, None);
        assert_eq!(code, Some(0), "{args:?}: {told}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_launcher_tries_a_version_keeps_it_and_goes_back_from_one_cut_off() {
    let (dir, _repo, home) = fixture();
    let config = service_config(&home);
    let installation = Installation::at(dir.path().join("prefix"));
    for folder in ["1.0.0_1", "1.1.0_1"] {
        let folder = installation.versions().join(folder);
        std::fs::create_dir_all(folder.join("bin")).unwrap();
        std::fs::write(folder.join("bundle-info"), "").unwrap();
        for name in ["meta", "liq", "meta-launcher"] {
            let source = if name == "meta" {
                env!("CARGO_BIN_EXE_meta")
            } else {
                "/bin/sh"
            };
            std::fs::copy(source, folder.join("bin").join(name)).unwrap();
        }
    }
    let state = installation.versions().join("state.json");
    std::fs::write(&state, r#"{"current":"1.0.0_1"}"#).unwrap();
    let folders = [home.clone(), home.join("t3/userdata")];
    let databases = [
        folders[0].join("meta-harness.sqlite"),
        folders[1].join("statev2.sqlite"),
    ];
    let asks = json!({"type": "update", "to": "1.1.0_1", "home": home, "databases": folders});
    let launcher = Launcher {
        installation: installation.clone(),
        command: |folder: &str, verb: &str| {
            let mut command;
            if (folder, verb) == ("1.0.0_1", "serve") {
                command = tokio::process::Command::new("/bin/sh");
                command.args(["-c", "echo \"$0\"; cat", &asks.to_string()]);
            } else {
                command = tokio::process::Command::new(installation.program(folder, "meta")?);
                command.args(["launch", verb]);
            }
            command
                .env_remove("T3CODE_THREAD_ID")
                .env("META_HARNESS_T3", &config.t3)
                .env("META_HARNESS_HOME", &home);
            Ok(command)
        },
        limits: Limits::default(),
    };
    let ended = async || {
        let mut ended = installation.state().unwrap().unwrap();
        while ended.last.is_none() || remote::Host::connect(&home, "contract").await.is_err() {
            tokio::time::sleep(Duration::from_millis(100)).await;
            ended = installation.state().unwrap().unwrap();
        }
        if ended.last.unwrap().kept {
            let t3 = t3_started(&home, "serve").expect("T3 runs");
            rustix::process::kill_process(t3, rustix::process::Signal::STOP).unwrap();
        }
    };
    let launched = async |what: &str| {
        let launched = tokio::time::timeout(Duration::from_secs(120), launcher.run(ended()));
        let launched = launched.await;
        let launched = launched.unwrap_or_else(|_| panic!("timed out waiting for {what}"));
        assert_eq!(launched, Ok(0), "{what}");
        installation.state().unwrap().unwrap()
    };
    Service::start(config.clone()).await.unwrap().stop().await;
    for database in &databases {
        let sql = "CREATE TABLE marked (text TEXT); INSERT INTO marked VALUES ('before')";
        sqlite(database).execute_batch(sql).unwrap();
    }

    let kept = launched("the trial").await;
    assert_eq!(kept.current, "1.1.0_1");
    let last = kept.last.unwrap();
    assert!(last.kept && last.failed.is_none(), "{last:?}");
    for database in &databases {
        let sql = "UPDATE marked SET text = 'after' WHERE text = 'before'";
        assert_eq!(sqlite(database).execute(sql, []), Ok(1));
    }

    let cut_off = json!({"current": "1.1.0_1", "update": {
        "to": "1.0.0_1", "home": home, "databases": folders, "copied": databases, "phase": "begun"}});
    std::fs::write(&state, cut_off.to_string()).unwrap();
    let trial = json!({"installation": installation.prefix(),
        "makes": ["meta-harness.sqlite", "t3/userdata/statev2.sqlite"]});
    std::fs::write(home.join("trial.json"), trial.to_string()).unwrap();
    std::fs::remove_file(folders[1].join("server-runtime.json")).expect("a killed T3 leaves it");
    let back = launched("the way back").await;
    assert_eq!(back.current, "1.1.0_1");
    let last = back.last.unwrap();
    assert!(!last.kept && last.failed.is_some(), "{last:?}");
    for (database, folder) in databases.iter().zip(&folders) {
        let marked = sqlite(database).query_row("SELECT text FROM marked", [], |row| row.get(0));
        assert_eq!(marked, Ok("before".to_owned()), "{}", database.display());
        assert!(!folder.join("before-update").exists());
    }
}

fn sqlite(database: &Path) -> rusqlite::Connection {
    let found = rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE;
    rusqlite::Connection::open_with_flags(database, found).unwrap()
}

fn t3_started(home: &Path, wanted: &str) -> Option<rustix::process::Pid> {
    let record = std::fs::read(home.join("t3/t3-process.json")).ok()?;
    let record: Value = serde_json::from_slice(&record).unwrap();
    let pid = record["pid"].as_i64().unwrap();
    let command = std::process::Command::new("ps")
        .args(["-o", "command=", "-p", &pid.to_string()])
        .output()
        .unwrap();
    let command = String::from_utf8(command.stdout).unwrap();
    let expected = format!("{} {wanted}", t3().canonicalize().unwrap().display());
    let rest = command.trim().strip_prefix(&expected)?;
    let ours = rest.is_empty() || rest.starts_with(' ');
    ours.then(|| rustix::process::Pid::from_raw(pid.try_into().unwrap()))?
}

fn is_alive(process: rustix::process::Pid) -> bool {
    let id = process.as_raw_nonzero().to_string();
    let state = std::process::Command::new("ps")
        .args(["-o", "stat=", "-p", &id])
        .output()
        .unwrap();
    let said = String::from_utf8(state.stderr).unwrap();
    let state = String::from_utf8(state.stdout).unwrap();
    assert!(said.is_empty(), "ps failed: {said}");
    !state.trim().is_empty() && !state.trim().starts_with('Z')
}

const RUNNER_HOME: &str = "WATERSHED_TEST_USER_HOME";

fn isolated_command(binary: &Path, home: &Path) -> std::process::Command {
    let mut command = std::process::Command::new(binary);
    command
        .env_clear()
        .env(RUNNER_HOME, std::env::var_os(RUNNER_HOME).unwrap())
        .env("HOME", home)
        .env("TMPDIR", home);
    if let Some(profile) = std::env::var_os("LLVM_PROFILE_FILE") {
        command.env("LLVM_PROFILE_FILE", profile);
    }
    command
}

#[tokio::test(flavor = "multi_thread")]
async fn a_t3_is_stopped_after_its_meta_was_killed_whatever_it_published() {
    let (dir, _repo, _) = fixture();
    let home = dir.path().join("jürgen");
    let t3 = service_config(&home).t3;
    let installation = Installation::at(dir.path().join("prefix"));
    let target = installation.versions().join("1.1.0_1/bin/meta");
    std::fs::create_dir_all(target.parent().unwrap()).unwrap();
    std::fs::copy(env!("CARGO_BIN_EXE_meta"), &target).unwrap();
    let meta = |verb: &str| {
        let binary = if verb == "try" {
            &target
        } else {
            Path::new(env!("CARGO_BIN_EXE_meta"))
        };
        let mut command = isolated_command(binary, dir.path());
        command
            .args(["launch", verb])
            .env("META_HARNESS_T3", &t3)
            .env("META_HARNESS_HOME", &home)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null());
        command
    };
    let settles = || meta("settle").status().unwrap().success();
    let published = home.join("t3/userdata/server-runtime.json");
    let record = home.join("t3/t3-process.json");
    for (verb, wanted, publishes) in [
        ("serve", "serve", false),
        ("try", "auth session list --json", false),
        ("serve", "serve", true),
    ] {
        let in_the_way = published.join("in the way");
        if publishes {
            std::fs::remove_dir_all(&published).unwrap();
            let state = installation.versions().join("state.json");
            std::fs::write(state, r#"{"current": "1.0.0_1"}"#).unwrap();
        } else {
            std::fs::create_dir_all(in_the_way).unwrap();
        }
        let _held = (verb == "try").then(|| {
            let held = installation.hold().unwrap();
            let update = json!({"current": "1.0.0_1", "update": {
                "to": "1.1.0_1", "home": home, "databases": [home, home.join("t3/userdata")],
                "copied": trial_copies(&home), "phase": "trying"}});
            std::fs::write(
                installation.versions().join("state.json"),
                update.to_string(),
            )
            .unwrap();
            held
        });
        let mut version = meta(verb).spawn().unwrap();
        let started = async {
            loop {
                if let Some(pid) = t3_started(&home, wanted)
                    && (!publishes || published.is_file())
                {
                    return pid;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        let t3 = tokio::time::timeout(Duration::from_secs(60), started).await;
        let t3 = t3.expect("T3 starts");
        version.kill().unwrap();
        version.wait().unwrap();
        assert!(is_alive(t3), "T3 lives on");
        if publishes {
            std::fs::remove_file(&record).unwrap();
            let hidden = dir.path().join("hidden");
            std::fs::rename(&published, &hidden).unwrap();
            assert!(!settles(), "T3 still holds its data");
            std::fs::rename(&hidden, &published).unwrap();
        }
        assert!(settles());
        assert!(!is_alive(t3), "{verb} left T3 behind");
    }
}
