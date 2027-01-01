#![cfg(unix)]
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use meta_harness_core::{
    Access, Blocks, CapabilitySet, Choices, ClientKind, Delivery, Follows, McpServer, NewAgent,
    NewTask, Permissions, Schedule, ScheduleKind, Service, ServiceConfig, SetChoice, Sets,
    StartThread, TaskChange, TaskDestination, TaskSetup, TaskWorkspace, TurnStatus, Workspace,
    remote,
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

const OWED: &str = "may still reach tools it no longer has";

fn docs() -> Blocks {
    let server = McpServer::Command {
        command: "docs-mcp".to_owned(),
        args: Vec::new(),
        env: Default::default(),
    };
    Blocks {
        mcp_servers: [("docs".to_owned(), server)].into(),
        ..Blocks::default()
    }
}

fn for_device_calls(home: &Path) -> ServiceConfig {
    ServiceConfig {
        meta: env!("CARGO_BIN_EXE_meta").into(),
        ..service_config(home)
    }
}

fn north() -> Follows {
    Follows {
        workspace: "w1".to_owned(),
        name: "North".to_owned(),
    }
}

fn hiring() -> SetChoice {
    SetChoice::Id("hiring".to_owned())
}

fn with_set(set: &str, text: &str) -> StartThread {
    StartThread {
        set: SetChoice::Id(set.to_owned()),
        ..start(text, Workspace::Checkout, Permissions::FullAccess)
    }
}

struct Contract {
    host: remote::Host,
    blocks: Blocks,
    used: PathBuf,
    read: usize,
}

impl Contract {
    async fn new(home: &Path, repo: &Path) -> Self {
        Self {
            host: remote::Host::connect(home, "contract").await.unwrap(),
            blocks: docs(),
            used: repo.join("used.jsonl"),
            read: 0,
        }
    }

    async fn switch(&self, on: bool) {
        let set = |id: &str, enabled| CapabilitySet {
            id: id.to_owned(),
            name: id.to_owned(),
            servers: if enabled {
                ["docs".to_owned()].into()
            } else {
                Default::default()
            },
            ..CapabilitySet::default()
        };
        let sets = Sets {
            sets: vec![set("hiring", on), set("everyday", true)],
            ..Sets::default()
        };
        let applied = self.host.apply(
            north(),
            self.blocks.clone(),
            Some(&sets),
            Choices::default(),
        );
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
        panic!("no thread reported its servers");
    }

    async fn uses(&mut self, on: bool) -> String {
        let used = self.used().await;
        assert_eq!(used["docs"], on);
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
    let (_dir, repo, home) = fixture();
    let service = Service::start(for_device_calls(&home)).await.unwrap();
    let mut contract = Contract::new(&home, &repo).await;
    let project = contract.host.project(&repo).await.unwrap();
    let begin = async |set: &str, text: &str| {
        let thread = project.start(with_set(set, text)).await.unwrap();
        ended(&thread, 1).await;
        thread
    };
    contract.switch(true).await;
    let hiring = begin("hiring", "tools").await;
    let settled = async || {
        soon("the parent to receive its new switches", async {
            loop {
                let tools = hiring.snapshot().await.unwrap().tools.unwrap();
                if !tools.pending && !tools.reaches_lost {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await;
    };
    assert_eq!(contract.uses(true).await, hiring.id());
    for prompt in ["spawn", "delegate"] {
        tell(&hiring, prompt).await;
        assert_ne!(contract.uses(true).await, hiring.id());
    }
    contract.switch(false).await;
    settled().await;
    tell(&hiring, "tools").await;
    assert_eq!(contract.uses(false).await, hiring.id());
    let everyday = begin("everyday", "tools").await;
    assert_eq!(contract.uses(true).await, everyday.id());
    for prompt in ["spawn", "delegate"] {
        tell(&hiring, prompt).await;
        assert_ne!(contract.uses(false).await, hiring.id());
    }
    let fork = hiring.fork(1, None).await.unwrap();
    let fork = project.open(&fork).await.unwrap();
    tell(&fork, "tools").await;
    assert_eq!(contract.uses(false).await, fork.id());
    contract.switch(true).await;
    settled().await;
    tell(&hiring, "tools").await;
    assert_eq!(contract.uses(true).await, hiring.id());
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn interrupted_threads_keep_their_own_tools_before_configuration_lands() {
    resume_tools(false).await;
    resume_tools(true).await;
}

async fn resume_tools(refuse: bool) {
    use meta_harness_core::{BlockState, Trial};

    let (_dir, repo, home) = fixture();
    let config = for_device_calls(&home);
    std::fs::write(home.join("resumes-sessions"), "").unwrap();
    let service = Service::start(config.clone()).await.unwrap();
    let mut contract = Contract::new(&home, &repo).await;
    contract.switch(false).await;
    let project = contract.host.project(&repo).await.unwrap();
    let mut threads = Vec::new();
    for (set, tools) in [("everyday", true), ("hiring", false)] {
        let thread = project.start(with_set(set, "say-wait")).await.unwrap();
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

        contract.blocks.mcp_servers.insert(
            "other".to_owned(),
            contract.blocks.mcp_servers["docs"].clone(),
        );
        let folder = file.parent().unwrap();
        let prior = std::fs::metadata(folder).unwrap().permissions();
        let old_file = std::fs::metadata(&file).unwrap().permissions();
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o500)).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o400)).unwrap();
        contract.switch(false).await;
        std::fs::set_permissions(&file, old_file).unwrap();
        std::fs::set_permissions(folder, prior).unwrap();
        assert!(matches!(state(&contract).await, BlockState::Failed(reason)
            if reason.contains("EACCES") && reason.contains("settings")));
    } else {
        assert_eq!(state(&contract).await, BlockState::Applied);
    }
    let mut resumed = std::collections::BTreeMap::new();
    for _ in &threads {
        let used = contract.used().await;
        let id = used["thread"].as_str().unwrap().to_owned();
        assert!(
            resumed
                .insert(id, used["docs"].as_bool().unwrap())
                .is_none()
        );
    }
    let project = contract.host.project(&repo).await.unwrap();
    for (id, on) in threads {
        assert_eq!(resumed[&id], on);
        let thread = project.open(&id).await.unwrap();
        thread
            .send_with("tools", false, Default::default())
            .await
            .unwrap();
        assert_eq!(contract.uses(on).await, id);
    }
    if refuse {
        contract.switch(false).await;
        assert_eq!(state(&contract).await, BlockState::Applied);
    }
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_starts_no_turn_with_tools_it_lost_while_it_worked() {
    let (_dir, repo, home) = fixture();
    let service = Service::start(for_device_calls(&home)).await.unwrap();
    let mut contract = Contract::new(&home, &repo).await;
    contract.switch(true).await;
    let project = contract.host.project(&repo).await.unwrap();
    let thread = project.start(with_set("hiring", "secret")).await.unwrap();
    let asked = async |thread: &remote::Thread, turns: usize| {
        let asks =
            |s: &meta_harness_core::Snapshot| s.turns.len() == turns && s.requests.len() == 1;
        wait(thread, asks).await.requests[0].id.clone()
    };
    let request = asked(&thread, 1).await;
    let say = |text: &'static str| thread.send_with(text, false, Default::default());
    contract.switch(false).await;
    let early = say("tools").await;
    let canceled = thread.recover_from_limit(Some(false), None).await;
    assert!(!canceled.is_err_and(|error| error.contains(OWED)));
    thread.decline_secret(&request).await.unwrap();
    if early.is_err() {
        ended(&thread, 1).await;
        say("tools").await.unwrap();
    }
    assert_eq!(contract.uses(false).await, thread.id());
    assert!(early.unwrap_err().contains(OWED));
    ended(&thread, 2).await;

    say("secret").await.unwrap();
    let request = asked(&thread, 3).await;
    say("tools").await.unwrap();
    thread.decline_secret(&request).await.unwrap();
    assert_eq!(contract.uses(false).await, thread.id());
    ended(&thread, 4).await;

    contract.switch(true).await;
    say("secret").await.unwrap();
    let request = asked(&thread, 5).await;
    say("tools").await.unwrap();
    wait(&thread, |s| s.turns.len() == 6).await;
    contract.switch(false).await;
    let queued = thread.send_queued_now(6).await.unwrap_err();
    assert!(queued.contains(OWED), "{queued}");
    thread.cancel_queued(6).await.unwrap();
    thread.decline_secret(&request).await.unwrap();
    ended(&thread, 5).await;
    say("tools").await.unwrap();
    assert_eq!(contract.uses(false).await, thread.id());

    contract.switch(true).await;

    let agent = contract.host.agent_create(NewAgent {
        name: Some("scout".to_owned()),
        root: repo.to_string_lossy().into_owned(),
        model: model(),
        permissions: Permissions::FullAccess,
        instructions: String::new(),
        request: Some("secret".to_owned()),
        thread: None,
        set: hiring(),
    });
    let agent = agent.await.unwrap();
    let scout = project.open(&agent.thread).await.unwrap();
    let request = asked(&scout, 1).await;
    contract.switch(false).await;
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

    contract.switch(true).await;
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
    let set = bound.set_tools(hiring(), Default::default(), Default::default());
    set.await.unwrap();
    bound.run_automation_now(&routine, &created).await.unwrap();
    let request = asked(&bound, 2).await;
    contract.switch(false).await;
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
    let (_dir, repo, home) = fixture();
    let service = Service::start(for_device_calls(&home)).await.unwrap();
    let host = remote::Host::connect(&home, "contract").await.unwrap();
    let blocks = docs();
    let follow = async |sets: Option<Sets>| {
        let applied = host.apply(north(), blocks.clone(), sets.as_ref(), Choices::default());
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
    let (dir, repo, home) = fixture();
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
    for args in [
        ["config", "show"],
        ["config", "pending"],
        ["config", "log"],
        ["remote", "status"],
        ["host", "list"],
        ["agent", "list"],
        ["price", "list"],
    ] {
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
        &[
            "agent",
            "create",
            "helper",
            "--project",
            repo.to_str().unwrap(),
            "--model",
            "scripted/scripted",
            "--permissions",
            "full-access",
        ],
        &["agent", "remove", "helper"],
        &["remote", "on"],
        &["remote", "off"],
        &["invite", "--device"],
        &["invite", "--host"],
        &["host", "add", "ws://127.0.0.1:1"],
        &["host", "remove", "studio"],
        &["host", "revoke", "studio"],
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
    let host = host.unwrap();
    let told = host.status().await.unwrap().liq;
    assert_eq!(told.map(PathBuf::from), Some(prefix.join("bin/liq")));
    for args in [
        &["schedule", "list"][..],
        &approve,
        &set_env,
        &["remote", "off"],
    ] {
        let (code, told) = meta(args, None);
        assert_eq!(code, Some(0), "{args:?}: {told}");
    }
    std::fs::write(&typed, "").unwrap();
    assert_eq!(meta(&set_env, None).0, Some(1));
    let set = async || {
        host.config()
            .await
            .unwrap()
            .values
            .get("github")
            .is_some_and(|keys| keys.env.contains("GITHUB_TOKEN"))
    };
    assert!(set().await);
    let mut clear = set_env.to_vec();
    clear.push("--clear");
    assert_eq!(meta(&clear, None).0, Some(0));
    assert!(!set().await);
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

#[tokio::test(flavor = "multi_thread")]
async fn serve_disconnects_clients_and_recovers_after_t3_ends() {
    let (dir, _, home) = fixture();
    let mut command = isolated_command(Path::new(env!("CARGO_BIN_EXE_meta")), dir.path());
    command
        .arg("serve")
        .env("META_HARNESS_HOME", &home)
        .env("META_HARNESS_T3", service_config(&home).t3);
    let _serving = Serving(command.spawn().unwrap());
    let ready = async || loop {
        if let Ok(host) = remote::Host::connect(&home, "contract").await {
            return host;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    let host = soon("startup", ready()).await;
    let pid = t3_started(&home, "serve").unwrap();
    rustix::process::kill_process(pid, rustix::process::Signal::KILL).unwrap();
    soon("the dead host to disconnect", async {
        while host.status().await.is_ok() {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await;
    let recovered = soon("recovery", ready()).await;
    recovered.status().await.unwrap();
    assert_ne!(t3_started(&home, "serve").unwrap(), pid);
}
