use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use super::capabilities::{approve, keys, ok};
use super::config::{Fixture, command_server, skill, url_server};
use super::fake_t3::{Fake, fail, ok as answer};
use super::until;
use crate::config::tools::LIQUID_SKILLS;
use crate::config::{BlockState, Blocks, Change, Follows, Homes, McpServer, Sets, ValueKind};
use crate::service::config::Tools;

const SECRET: &str = "s3cret \"value\"";

struct T3 {
    fake: Fake,
    settings: Arc<Mutex<Value>>,
    refuses: Arc<AtomicBool>,
}

impl T3 {
    async fn start(settings: Value) -> Self {
        let settings = Arc::new(Mutex::new(settings));
        let refuses = Arc::new(AtomicBool::new(false));
        let (held, refusing) = (settings.clone(), refuses.clone());
        let fake = Fake::start(move |tag, payload, id| {
            let mut held = held.lock().unwrap();
            if tag == "server.getSettings" {
                return vec![answer(id, held.clone())];
            }
            if refusing.load(Ordering::SeqCst) {
                let message = format!("Cannot save {payload}");
                return vec![fail(
                    id,
                    json!({"_tag": "Fail", "error": {"message": message}}),
                )];
            }
            let patch = &payload["patch"];
            for (name, server) in patch["mcpServers"].as_object().into_iter().flatten() {
                match server {
                    Value::Null => drop(held["mcpServers"].as_object_mut().unwrap().remove(name)),
                    server => held["mcpServers"][name] = server.clone(),
                }
            }
            for key in ["disabledSkills", "eagerMcpServers"] {
                if patch[key].is_array() {
                    held[key] = patch[key].clone();
                }
            }
            vec![answer(id, json!({}))]
        })
        .await;
        Self {
            fake,
            settings,
            refuses,
        }
    }

    async fn empty() -> Self {
        Self::start(json!({"mcpServers": {}, "disabledSkills": []})).await
    }

    fn refuse(&self, refuses: bool) {
        self.refuses.store(refuses, Ordering::SeqCst);
    }

    fn held(&self) -> Value {
        self.settings.lock().unwrap().clone()
    }
}

fn homes(fixture: &Fixture) -> Homes {
    Homes::under(&fixture.dir().join("meta"))
}

fn blocks(changes: Vec<Change>) -> Blocks {
    let mut blocks = Blocks::default();
    for change in changes {
        crate::config::apply(&mut blocks, change);
    }
    blocks
}

fn take(fixture: &Fixture, blocks: &Blocks, sets: Option<&Sets>) -> crate::config::ApplyReport {
    let north = Follows {
        workspace: "w1".to_owned(),
        name: "North".to_owned(),
    };
    fixture
        .store
        .apply(&north, blocks, sets, [&[], &[]], ok)
        .unwrap()
}

fn state(report: &crate::config::ApplyReport, name: &str) -> BlockState {
    let named = |entry: &&crate::config::BlockReport| entry.block.name == name;
    report.blocks.iter().find(named).unwrap().state.clone()
}

fn refusal(report: &crate::config::ApplyReport, name: &str) -> String {
    match state(report, name) {
        BlockState::Failed(reason) => reason,
        _ => panic!("{name} is not refused: {report:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn entries_are_on_for_every_thread_until_sets_arrive_and_off_from_then_on() {
    let fixture = Fixture::new();
    let store = &fixture.store;
    approve(
        store,
        vec![
            command_server("docs", "docs-mcp", &["TOKEN", "UNSET"]),
            url_server("https://mcp.example.com/", &["Authorization"]),
            skill("review"),
            skill("liquid-apps"),
        ],
    );
    store
        .set_value("docs", ValueKind::Env, "TOKEN", SECRET)
        .unwrap();
    store
        .set_value("m", ValueKind::Header, "Authorization", "Bearer abc")
        .unwrap();
    let own = json!({"enabled": true, "transport": {"type": "http", "url": "https://own"}});
    let t3 = T3::start(json!({"mcpServers": {"own": own}, "disabledSkills": ["mine"]})).await;
    let (client, homes, tools) = (t3.fake.client().await, homes(&fixture), Tools::default());

    let pushed = tools.push(store, &homes, &client).await;
    assert_eq!((pushed.failure, pushed.refused.len()), (None, 0));
    let servers = |on: bool| {
        json!({
            "own": own,
            "docs": {"enabled": on, "transport": {
                "type": "stdio", "command": "docs-mcp", "args": ["--stdio"],
                "env": [{"name": "TOKEN", "value": SECRET, "sensitive": true}]}},
            "m": {"enabled": on, "transport": {
                "type": "http", "url": "https://mcp.example.com/",
                "headers": [{"name": "Authorization", "value": "Bearer abc", "sensitive": true}]}},
        })
    };
    let held = t3.held();
    assert_eq!(held["mcpServers"], servers(true));
    assert_eq!(held["disabledSkills"], json!(["mine"]));

    let blocks = store.current().unwrap().blocks;
    take(&fixture, &blocks, Some(&Sets::default()));
    tools.push(store, &homes, &client).await;
    let held = t3.held();
    assert_eq!(held["mcpServers"], servers(false));
    assert_eq!(
        held["disabledSkills"],
        json!(["mine", "liquid-apps-x", "review", "review-x"])
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn t3_keeps_a_stored_value_for_a_new_version_of_the_same_package_only() {
    let fixture = Fixture::new();
    let store = &fixture.store;
    let pinned = |package: &str| Change::McpServer {
        name: "docs".to_owned(),
        server: Some(McpServer::Command {
            command: "npx".to_owned(),
            args: vec!["-y".to_owned(), package.to_owned()],
            env: keys(&["TOKEN"]),
        }),
    };
    let t3 = T3::empty().await;
    let (client, homes, tools) = (t3.fake.client().await, homes(&fixture), Tools::default());
    approve(store, vec![pinned("docs-mcp@1.2.3")]);
    store
        .set_value("docs", ValueKind::Env, "TOKEN", SECRET)
        .unwrap();
    let secret = json!([{"name": "TOKEN", "value": SECRET, "sensitive": true}]);
    for (package, env) in [("docs-mcp@1.3.0", secret), ("other-mcp@1.3.0", json!([]))] {
        approve(store, vec![pinned(package)]);
        assert_eq!(tools.push(store, &homes, &client).await.failure, None);
        let held = &t3.held()["mcpServers"]["docs"]["transport"];
        assert_eq!(held["args"], json!(["-y", package]));
        assert_eq!(held["env"], env, "{package}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_persons_own_server_and_disabled_skill_survive_every_apply_and_removal() {
    let fixture = Fixture::new();
    let own = json!({"enabled": true, "transport": {"type": "stdio", "command": "mine"}});
    let settings = json!({"mcpServers": {"docs": own}, "eagerMcpServers": ["docs"],
        "disabledSkills": ["Review", "mine"]});
    let t3 = T3::start(settings.clone()).await;
    let (client, homes, tools) = (t3.fake.client().await, homes(&fixture), Tools::default());
    let wanted = blocks(vec![
        command_server("docs", "docs-mcp", &[]),
        command_server("wiki", "wiki-mcp", &[]),
        skill("review"),
        skill("screen"),
    ]);
    let report = take(&fixture, &wanted, Some(&Sets::default()));
    let outcome = tools.push(&fixture.store, &homes, &client).await;
    let report = outcome.mark(report, true);
    let reason = refusal(&report, "docs");
    assert!(
        reason.contains("docs") && reason.contains("already"),
        "{reason}"
    );
    assert_eq!(state(&report, "wiki"), BlockState::Applied);
    let held = t3.held();
    assert_eq!(held["mcpServers"]["docs"], own);
    assert_eq!(held["mcpServers"]["wiki"]["enabled"], false);
    assert_eq!(held["eagerMcpServers"], json!(["docs", "wiki"]));
    assert_eq!(
        held["disabledSkills"],
        json!(["Review", "mine", "review-x", "screen", "screen-x"])
    );

    take(&fixture, &Blocks::default(), Some(&Sets::default()));
    tools.push(&fixture.store, &homes, &client).await;
    assert_eq!(t3.held(), settings);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_name_t3_refuses_fails_alone_with_its_reason() {
    let fixture = Fixture::new();
    let long = "a".repeat(49);
    let bad = ["Docs", "3d", "t3-code", "t3-code-direct", &long, "blank"];
    let named = bad.iter().chain(&["docs"]).map(|name| {
        let command = if *name == "blank" { " " } else { "docs-mcp" };
        command_server(name, command, &[])
    });
    let blocks = blocks(named.collect());
    let t3 = T3::empty().await;
    let (client, tools) = (t3.fake.client().await, Tools::default());
    let report = take(&fixture, &blocks, None);
    let outcome = tools.push(&fixture.store, &homes(&fixture), &client).await;
    assert_eq!(outcome.failure, None);
    let report = outcome.mark(report, false);
    assert_eq!(state(&report, "docs"), BlockState::Applied);
    for name in bad {
        let reason = refusal(&report, name);
        assert!(reason.contains(name), "{reason}");
    }
    let held: BTreeMap<String, Value> =
        serde_json::from_value(t3.held()["mcpServers"].clone()).unwrap();
    assert_eq!(held.keys().collect::<Vec<_>>(), ["docs"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_push_t3_refuses_reports_failed_without_a_value_and_is_tried_again() {
    let fixture = Fixture::new();
    let store = &fixture.store;
    let homes = homes(&fixture);
    let docs = command_server("docs", "docs-mcp", &["TOKEN"]);
    let blocks = blocks(vec![docs, skill("review")]);
    let report = take(&fixture, &blocks, Some(&Sets::default()));
    store
        .set_value("docs", ValueKind::Env, "TOKEN", SECRET)
        .unwrap();
    let t3 = T3::empty().await;
    t3.refuse(true);
    let (client, tools) = (t3.fake.client().await, Tools::default());

    let marked = tools
        .push(store, &homes, &client)
        .await
        .mark(report.clone(), true);
    for name in ["docs", "review"] {
        let reason = refusal(&marked, name);
        assert!(!reason.contains("s3cret"), "{reason}");
    }
    assert!(tools.outcome().failure.is_some());

    t3.refuse(false);
    tokio::select! {
        () = tools.keep(Duration::from_millis(10), || tools.look(store, &homes, &client)) => {}
        () = until("a retried push".to_owned(), || tools.outcome().failure.is_none()) => {}
    }
    assert_eq!(tools.outcome().mark(report.clone(), true), report);
    assert_eq!(t3.held()["mcpServers"]["docs"]["enabled"], false);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_push_cut_off_while_it_waits_still_counts_as_not_taken() {
    let fixture = Fixture::new();
    let t3 = Fake::start(|_, _, _| Vec::new()).await;
    let (client, homes, tools) = (t3.client().await, homes(&fixture), Tools::default());
    tokio::select! {
        _ = tools.push(&fixture.store, &homes, &client) => panic!("T3 never answers"),
        () = t3.received("server.getSettings", 1) => {}
    }
    assert!(tools.outcome().failure.is_some());
}

#[test]
fn the_skills_liquid_installs_are_the_ones_no_set_turns_off() {
    let skills =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../liquid/liquid-cli/skills");
    let shipped = std::fs::read_dir(skills)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(keys(&LIQUID_SKILLS), shipped);
}
