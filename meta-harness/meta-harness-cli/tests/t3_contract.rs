#![cfg(unix)]
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use meta_harness_core::{
    Blocks, CapabilitySet, Follows, McpServer, Permissions, Service, ServiceConfig, SetChoice,
    Sets, StartThread, ToolChoice, TurnStatus, ValueKind, Workspace, remote,
};
use serde_json::Value;

#[path = "../../meta-harness-core/tests/common/mod.rs"]
#[allow(dead_code)]
mod common;
use common::*;

const EVERY: [&str; 3] = ["read_thing", "write_thing", "unmarked"];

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
            .apply(north, self.blocks.clone(), Some(sets), Vec::new());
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

    async fn uses(&mut self, relayed: bool, tools: &[&str], what: &str) -> String {
        let used = self.used().await;
        assert_eq!(used["ran"], serde_json::json!(tools), "{what}: {used}");
        assert_eq!(used["relayed"], relayed, "{what}: {used}");
        let listed = |tool: &&&str| {
            used["listed"]
                .to_string()
                .contains(&format!("{:?}", **tool))
        };
        assert_eq!(
            EVERY.iter().filter(listed).count(),
            tools.len(),
            "{what}: {used}"
        );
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
    let _web = tokio::process::Command::new("/usr/bin/python3")
        .args([script().as_path(), Path::new("url"), &web])
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let port = loop {
        let started = std::fs::read_to_string(&web).unwrap_or_default();
        if let Some(port) = started.trim_end().strip_prefix("port ") {
            break port.to_owned();
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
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
    let direct = contract.uses(false, &EVERY, "no limit").await;
    assert_eq!(direct, hiring.id());

    tell(&hiring, "spawn").await;
    let early = contract.uses(false, &EVERY, "a copy without a limit").await;

    contract.limit(ToolChoice::ReadOnly).await;
    let early = project.open(&early).await.unwrap();
    tell(&early, "tools").await;
    contract
        .uses(true, &["read_thing"], "a copy made before the limit")
        .await;
    tell(&hiring, "tools").await;
    contract
        .uses(true, &["read_thing"], "a session open before the limit")
        .await;
    let everyday = begin("everyday", "tools").await;
    contract
        .uses(true, &EVERY, "another set with all tools")
        .await;
    tell(&everyday, "tools-unnamed").await;
    contract
        .uses(true, &[], "an agent that names no thread")
        .await;

    tell(&hiring, "delegate").await;
    let child = contract.uses(true, &["read_thing"], "a subagent").await;
    tell(&hiring, "spawn").await;
    let copy = contract
        .uses(true, &["read_thing"], "a thread its agent created")
        .await;
    assert!(child != hiring.id() && copy != hiring.id() && child != copy);
    let fork = hiring.fork(1, None).await.unwrap();
    let fork = project.open(&fork).await.unwrap();
    tell(&fork, "tools").await;
    contract.uses(true, &["read_thing"], "a fork").await;

    let known: Vec<String> = listed(&contract.host).await;
    tell(&hiring, "spawn-silent").await;
    let now = listed(&contract.host).await;
    let silent = now.iter().find(|id| !known.contains(id)).unwrap();
    let silent = project.open(silent).await.unwrap();
    tell(&silent, "tools").await;
    contract
        .uses(true, &[], "a created thread without a known parent")
        .await;

    let one = [
        ("write_thing".to_owned(), true),
        ("read_thing".to_owned(), false),
    ];
    contract.limit(ToolChoice::Selected(one.into())).await;
    tell(&hiring, "tools").await;
    contract.uses(true, &["write_thing"], "a fixed list").await;
    let copy = project.open(&copy).await.unwrap();
    tell(&copy, "tools").await;
    contract
        .uses(true, &["write_thing"], "a copy after its set changed")
        .await;
    let web = contract.host.look_up_tools("web").await.unwrap();
    assert!(web.signs_in);
    for (thread, offered) in [(&everyday, "offered: docs web"), (&hiring, "offered: docs")] {
        tell(thread, "offered").await;
        let said = thread.snapshot().await.unwrap().transcript;
        assert_eq!(said.last().unwrap().text, offered);
    }

    contract.limit(ToolChoice::All).await;
    tell(&hiring, "tools").await;
    contract.uses(false, &EVERY, "the limit ended").await;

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

async fn listed(host: &remote::Host) -> Vec<String> {
    let threads = host.threads().await.unwrap();
    threads.into_iter().map(|listed| listed.thread.id).collect()
}
