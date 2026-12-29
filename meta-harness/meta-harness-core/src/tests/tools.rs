use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use super::capabilities::{approve, keys, ok};
use super::config::{Fixture, command_server, skill, url_server};
use super::fake_t3::{Fake, fail, ok as answer};
use super::{put, until};
use crate::config::server_tools::given;
use crate::config::tools::LIQUID_SKILLS;
use crate::config::{BlockState, Blocks, Change, Follows, Homes, McpServer, Sets, ValueKind};
use crate::relay::Relay;
use crate::service::config::Tools;
use crate::store::Store;
use crate::{CapabilitySet, ServerTool, ServerTools, ToolChoice};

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

fn asked(store: &Store, server: &str) -> String {
    let catalog = store.catalog().unwrap();
    given(server, &catalog.blocks.mcp_servers[server], &catalog.values)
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
async fn only_a_server_some_set_limits_starts_through_the_relay() {
    let fixture = Fixture::new();
    let store = &fixture.store;
    let changes = vec![
        command_server("docs", "docs-mcp", &["TOKEN"]),
        command_server("wiki", "wiki-mcp", &[]),
        url_server("https://mcp.example.com/", &["Authorization", "X-Unset"]),
    ];
    approve(store, changes.clone());
    let kinds = [
        ("docs", ValueKind::Env, "TOKEN"),
        ("m", ValueKind::Header, "Authorization"),
    ];
    for (server, kind, key) in kinds {
        store.set_value(server, kind, key, SECRET).unwrap();
    }
    let relay = Relay {
        program: "/opt/meta".into(),
        home: "/data".into(),
    };
    let t3 = T3::start(json!({"mcpServers": {}, "eagerMcpServers": ["own"]})).await;
    let (client, homes, tools) = (
        t3.fake.client().await,
        homes(&fixture),
        Tools::new(relay, Default::default()),
    );
    let set = |limited: &[&str]| {
        let limit = |name: &&str| ((*name).to_owned(), ToolChoice::ReadOnly);
        let hiring = CapabilitySet {
            id: "s1".to_owned(),
            name: "Hiring".to_owned(),
            servers: keys(&["docs", "m", "wiki"]),
            tools: limited.iter().map(limit).collect(),
            ..Default::default()
        };
        Sets {
            sets: vec![hiring],
            ..Sets::default()
        }
    };
    let direct = |held: &Value, name: &str| held[name]["transport"].clone();
    take(&fixture, &blocks(changes.clone()), Some(&set(&[])));
    tools.push(store, &homes, &client).await;
    let plain = t3.held()["mcpServers"].clone();
    assert_eq!(direct(&plain, "docs")["command"], "docs-mcp");
    assert_eq!(t3.held()["eagerMcpServers"], json!(["own", "docs", "wiki"]));

    take(
        &fixture,
        &blocks(changes.clone()),
        Some(&set(&["docs", "m"])),
    );
    t3.refuse(true);
    tools.push(store, &homes, &client).await;
    assert_eq!(store.catalog().unwrap().managed.relayed, keys(&[]));
    t3.refuse(false);
    tools.push(store, &homes, &client).await;
    assert_eq!(
        store.catalog().unwrap().managed.relayed,
        keys(&["docs", "m"])
    );
    let held = t3.held()["mcpServers"].clone();
    assert_eq!(
        t3.held()["eagerMcpServers"],
        json!(["own", "docs", "m", "wiki"])
    );
    assert_eq!(direct(&held, "wiki"), direct(&plain, "wiki"));
    let value = |name: &str, server: &str| {
        let given = asked(store, server);
        json!([{"name": name, "value": SECRET, "sensitive": true},
               {"name": "META_HARNESS_SERVER", "value": given, "sensitive": true}])
    };
    assert_eq!(
        direct(&held, "docs"),
        json!({"type": "stdio", "command": "/opt/meta", "env": value("TOKEN", "docs"),
               "args": ["mcp-relay", "/data", "docs", "--", "docs-mcp", "--stdio"]})
    );
    assert_eq!(
        direct(&held, "m"),
        json!({"type": "stdio", "command": "/opt/meta", "env": value("META_HARNESS_HEADER_0", "m"),
               "args": ["mcp-relay", "/data", "m", "--url", "https://mcp.example.com/",
                        "Authorization"]})
    );

    take(&fixture, &blocks(changes), Some(&set(&[])));
    tools.push(store, &homes, &client).await;
    assert_eq!(t3.held()["mcpServers"], plain);
    assert_eq!(t3.held()["eagerMcpServers"], json!(["own", "docs", "wiki"]));
    assert_eq!(store.catalog().unwrap().managed.relayed, keys(&[]));
    take(&fixture, &Blocks::default(), None);
    tools.push(store, &homes, &client).await;
    assert_eq!(t3.held()["eagerMcpServers"], json!(["own"]));
}

#[test]
fn a_host_keeps_the_tools_it_saw_as_plain_text_while_it_has_the_server() {
    let fixture = Fixture::new();
    let store = &fixture.store;
    approve(store, vec![command_server("docs", "docs-mcp", &[])]);
    let tool = |name: &str, description: String| ServerTool {
        name: name.to_owned(),
        description,
        reads: true,
    };
    let long = "word ".repeat(1000);
    let mut listed = vec![
        tool("read", "Reads\n\u{202E}one\u{0007} thing".to_owned()),
        tool("bad\u{200B}", String::new()),
        tool(&"n".repeat(129), String::new()),
        tool("long", long),
    ];
    listed.extend((0..600).map(|n| tool(&format!("t{n}"), String::new())));
    let seen = ServerTools {
        tools: listed,
        ..Default::default()
    };
    let docs = asked(store, "docs");
    store.saw_tools("docs", &docs, seen.clone()).unwrap();
    assert!(store.saw_tools("gone", &docs, seen).is_err());
    let kept = fixture.reopen().server_tools().unwrap();
    assert_eq!(kept.keys().collect::<Vec<_>>(), ["docs"]);
    let docs = &kept["docs"];
    assert!(docs.seen_ms > 0 && docs.tools.len() <= 512);
    assert_eq!(docs.tools[0], tool("read", "Reads one thing".to_owned()));
    assert_eq!(docs.tools[1].name, "long");
    assert_eq!(docs.tools[1].description.chars().count(), 200);
    let removed = Change::McpServer {
        name: "docs".to_owned(),
        server: None,
    };
    approve(store, vec![removed]);
    assert_eq!(store.server_tools().unwrap(), BTreeMap::new());
}

#[test]
fn saved_tools_belong_to_one_definition_and_repeat_no_stored_value() {
    let fixture = Fixture::new();
    let store = &fixture.store;
    let docs = |command: &str| command_server("docs", command, &["TOKEN", "LEVEL"]);
    approve(store, vec![docs("docs-mcp")]);
    let set = |key: &str, value: &str| store.set_value("docs", ValueKind::Env, key, value).unwrap();
    set("TOKEN", "Bearer tok-1234567890");
    set("LEVEL", "info");
    let long = format!("{} tok-1234567890", "w".repeat(190));
    let said = [
        "Uses tok-1234567890 to read",
        "Uses Bearer tok-1234567890",
        &long,
        "Level: info",
        "Returns information…",
    ];
    let tool = |description: &&str| ServerTool {
        name: format!("t{}", description.len()),
        description: (*description).to_owned(),
        reads: true,
    };
    let seen = ServerTools {
        tools: said.iter().map(tool).collect(),
        ..Default::default()
    };
    let see = || {
        let docs = asked(store, "docs");
        store.saw_tools("docs", &docs, seen.clone()).unwrap()
    };
    let kept = see();
    let hidden = kept.tools.iter().map(|tool| {
        let text = &tool.description;
        assert!(!text.contains("tok-") && !text.contains(": info"), "{text}");
        text.starts_with("Not shown")
    });
    assert_eq!(hidden.collect::<Vec<_>>(), [true, true, true, true, false]);
    assert_eq!(store.server_tools().unwrap()["docs"], kept);

    let shown = |error: &str| store.catalog().unwrap().values.hide_in(error.to_owned());
    assert_eq!(
        shown("Unknown bearer or Bear\n"),
        "Unknown bearer or Bear\n"
    );
    assert!(shown("Unknown bearer or Bear…\n").contains("repeats a stored value"));

    set("LEVEL", "info");
    assert_eq!(store.server_tools().unwrap().len(), 1);
    set("LEVEL", "debug");
    assert_eq!(store.server_tools().unwrap(), BTreeMap::new());
    see();
    approve(store, vec![docs("other-mcp")]);
    assert_eq!(store.server_tools().unwrap(), BTreeMap::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_asks_to_sign_in_gets_a_direct_entry_beside_its_relay_until_it_lists() {
    let fixture = Fixture::new();
    let store = &fixture.store;
    let long = "m".repeat(48);
    let changes = vec![
        url_server("https://mcp.example.com/", &["X-Key"]),
        command_server(&long, "docs-mcp", &[]),
    ];
    approve(store, changes.clone());
    let t3 = T3::empty().await;
    let (client, homes, tools) = (t3.fake.client().await, homes(&fixture), Tools::default());
    let set = |id: &str, choice: ToolChoice| CapabilitySet {
        id: id.to_owned(),
        name: id.to_owned(),
        servers: keys(&["m", &long]),
        tools: [("m".to_owned(), choice.clone()), (long.clone(), choice)].into(),
        ..Default::default()
    };
    let sets = Sets {
        sets: vec![
            set("hiring", ToolChoice::ReadOnly),
            set("everyday", ToolChoice::All),
        ],
        ..Sets::default()
    };
    let kinds = || -> BTreeMap<String, String> {
        let held = t3.held()["mcpServers"].as_object().unwrap().clone();
        let held = held.into_iter().map(|(name, entry)| {
            assert_eq!(entry["enabled"], false);
            let kind = entry["transport"]["type"].as_str().unwrap();
            (name, kind.to_owned())
        });
        held.collect()
    };
    let relays = [("m", "stdio"), (&long, "stdio")];
    let relays = BTreeMap::from(relays.map(|(name, kind)| (name.to_owned(), kind.to_owned())));
    assert!(store.catalog().unwrap().is_placed("m"));
    take(&fixture, &blocks(changes), Some(&sets));
    assert!(!store.catalog().unwrap().is_placed("m"));
    tools.push(store, &homes, &client).await;
    assert!(store.catalog().unwrap().is_placed("m"));
    assert_eq!(kinds(), relays);

    let signs_in = ServerTools {
        signs_in: true,
        ..Default::default()
    };
    for server in ["m", &long] {
        let asked = asked(store, server);
        store.saw_tools(server, &asked, signs_in.clone()).unwrap();
        assert!(!store.catalog().unwrap().is_placed(server));
    }
    tools.push(store, &homes, &client).await;
    let direct = store.catalog().unwrap().direct;
    let mut both = relays.clone();
    both.insert(direct["m"].clone(), "http".to_owned());
    both.insert(direct[&long].clone(), "stdio".to_owned());
    assert_eq!(kinds(), both);
    assert!(direct.values().all(|name| name.len() <= 48));
    let entry = &t3.held()["mcpServers"][&direct[&long]]["transport"];
    assert_eq!(entry["command"], "docs-mcp");

    let before = asked(store, "m");
    store
        .saw_tools("m", &before, ServerTools::default())
        .unwrap();
    assert!(!store.catalog().unwrap().is_placed("m"));
    tools.push(store, &homes, &client).await;
    both.remove(&direct["m"]);
    assert_eq!(kinds(), both);

    store
        .set_value("m", ValueKind::Header, "X-Key", SECRET)
        .unwrap();
    let late = store.saw_tools("m", &before, signs_in).unwrap_err();
    assert!(late.contains("m changed after"), "{late}");
    assert_eq!(store.server_tools().unwrap().get("m"), None);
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
    let old = homes.claude.join("mcp.json");
    put(&old, "{}");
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
    assert!(tools.outcome().failure.is_some() && old.exists());

    t3.refuse(false);
    tokio::select! {
        () = tools.keep(Duration::from_millis(10), || tools.look(store, &homes, &client)) => {}
        () = until("a retried push".to_owned(), || tools.outcome().failure.is_none()) => {}
    }
    assert_eq!(tools.outcome().mark(report.clone(), true), report);
    assert_eq!(t3.held()["mcpServers"]["docs"]["enabled"], false);
    assert!(!old.exists());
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
