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
use crate::service::config::{Tools, set_value};

const SECRET: &str = "s3cret \"value\"";

pub(super) struct T3 {
    fake: Fake,
    settings: Arc<Mutex<Value>>,
    refuses: Arc<AtomicBool>,
    lost: Arc<AtomicBool>,
}

impl T3 {
    async fn start(settings: Value) -> Self {
        let settings = Arc::new(Mutex::new(settings));
        let refuses = Arc::new(AtomicBool::new(false));
        let lost = Arc::new(AtomicBool::new(false));
        let losing = lost.clone();
        let (held, refusing) = (settings.clone(), refuses.clone());
        let fake = Fake::start(move |tag, payload, id| {
            let mut held = held.lock().unwrap();
            if tag == "server.getSettings" {
                return vec![answer(id, held.clone())];
            }
            if refusing.load(Ordering::SeqCst) {
                let message = format!("Cannot save {payload} with {SECRET}");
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
            for server in held["mcpServers"].as_object_mut().unwrap().values_mut() {
                for field in ["env", "headers"] {
                    if let Some(vars) = server["transport"]
                        .get_mut(field)
                        .and_then(Value::as_array_mut)
                    {
                        for var in vars {
                            if var["sensitive"] == true && var["value"] != "" {
                                var["value"] = json!("");
                                var["valueRedacted"] = json!(true);
                            }
                        }
                    }
                }
            }
            if losing.load(Ordering::SeqCst) {
                return vec![fail(
                    id,
                    json!({"_tag":"Fail","error":{"message":"offline"}}),
                )];
            }
            vec![answer(id, held.clone())]
        })
        .await;
        Self {
            fake,
            settings,
            refuses,
            lost,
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

pub(super) async fn set_token(fixture: &Fixture, value: &str) -> (T3, crate::t3::Client) {
    let t3 = T3::empty().await;
    let client = t3.fake.client().await;
    let store = &fixture.store;
    push(fixture, &client).await;
    set_value(store, &client, "docs", ValueKind::Env, "DOCS_TOKEN", value)
        .await
        .unwrap();
    (t3, client)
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
    let own = json!({"enabled": true, "transport": {"type": "http", "url": "https://own"}});
    let t3 = T3::start(json!({"mcpServers": {"own": own}, "disabledSkills": ["mine"]})).await;
    let (client, homes, tools) = (t3.fake.client().await, homes(&fixture), Tools::default());

    let pushed = tools.push(store, &homes, &client).await;
    assert_eq!((pushed.failure, pushed.refused.len()), (None, 0));
    set_value(store, &client, "docs", ValueKind::Env, "TOKEN", SECRET)
        .await
        .unwrap();
    set_value(
        store,
        &client,
        "m",
        ValueKind::Header,
        "Authorization",
        "Bearer abc",
    )
    .await
    .unwrap();
    let servers = |on: bool| {
        json!({
            "own": own,
            "docs": {"enabled": on, "transport": {
                "type": "stdio", "command": "docs-mcp", "args": ["--stdio"],
                "env": [{"name": "TOKEN", "value": "", "sensitive": true, "valueRedacted":true}]}},
            "m": {"enabled": on, "transport": {
                "type": "http", "url": "https://mcp.example.com/",
                "headers": [{"name": "Authorization", "value": "", "sensitive": true, "valueRedacted":true}]}},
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
    t3.settings.lock().unwrap()["mcpServers"]["docs"]["transport"]["env"] = json!([]);
    assert_eq!(tools.push(store, &homes, &client).await.failure, None);
    assert!(!store.current().unwrap().values.contains_key("docs"));
    assert_eq!(
        t3.held()["mcpServers"]["docs"]["transport"]["env"],
        json!([])
    );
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
    assert_eq!(tools.push(store, &homes, &client).await.failure, None);
    set_value(store, &client, "docs", ValueKind::Env, "TOKEN", SECRET)
        .await
        .unwrap();
    let secret = json!([{"name": "TOKEN", "value": "", "sensitive": true, "valueRedacted":true}]);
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
    let t3 = T3::empty().await;
    let (client, tools) = (t3.fake.client().await, Tools::default());

    assert_eq!(tools.push(store, &homes, &client).await.failure, None);
    t3.refuse(true);
    let error = set_value(store, &client, "docs", ValueKind::Env, "TOKEN", SECRET)
        .await
        .unwrap_err();
    assert!(!error.contains("s3cret"));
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

async fn bound_docs() -> (Fixture, T3, crate::t3::Client) {
    let fixture = Fixture::new();
    take(&fixture, &docs("docs"), Some(&identified("docs")));
    let (t3, client) = set_token(&fixture, SECRET).await;
    (fixture, t3, client)
}

fn docs(name: &str) -> Blocks {
    blocks(vec![command_server(name, "docs-mcp", &["DOCS_TOKEN"])])
}

fn identified(name: &str) -> Sets {
    Sets {
        server_ids: [(name.to_owned(), "stable".to_owned())].into(),
        ..Sets::default()
    }
}

async fn push(fixture: &Fixture, client: &crate::t3::Client) {
    let outcome = Tools::default()
        .push(&fixture.store, &homes(fixture), client)
        .await;
    assert_eq!(outcome.failure, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_set_never_rebinds_the_previous_targets_value() {
    let (fixture, t3, client) = bound_docs().await;
    let store = &fixture.store;
    t3.refuse(true);
    approve(
        store,
        vec![command_server("docs", "other", &["DOCS_TOKEN"])],
    );
    let refused = Tools::default()
        .push(store, &homes(&fixture), &client)
        .await;
    assert!(refused.failure.is_some());
    set_value(store, &client, "docs", ValueKind::Env, "DOCS_TOKEN", "new")
        .await
        .unwrap_err();
    assert!(store.current_in(&t3.held()).unwrap().values.is_empty());
    t3.refuse(false);
    push(&fixture, &client).await;
    assert_eq!(
        t3.held()["mcpServers"]["docs"]["transport"]["env"],
        json!([])
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pending_rename_cannot_replace_a_new_value_on_retry() {
    let (fixture, t3, client) = bound_docs().await;
    let store = &fixture.store;
    let tools = Tools::default();
    let wiki = docs("wiki");
    let sets = identified("wiki");
    let choices = crate::config::Choices::default();
    let north = super::thread_sets::north();
    t3.refuse(true);
    let (_, outcome) = tools
        .apply(store, &homes(&fixture), &client, |settings| {
            store.apply_placed(&north, &wiki, Some(&sets), &choices, ok, settings)
        })
        .await
        .unwrap();
    assert!(outcome.failure.is_some());
    t3.refuse(false);
    set_value(store, &client, "wiki", ValueKind::Env, "DOCS_TOKEN", "new")
        .await
        .unwrap();
    push(&fixture, &client).await;
    let held = t3.held();
    let var = &held["mcpServers"]["wiki"]["transport"]["env"][0];
    assert!(var["storedAs"].is_null());
    assert_eq!(var["valueRedacted"], true);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_empty_settings_read_cannot_erase_a_binding() {
    let (fixture, t3, client) = bound_docs().await;
    let empty = fixture.store.current_in(&json!({"mcpServers":{}})).unwrap();
    assert!(empty.values.is_empty());
    let restored = fixture.store.current_in(&t3.held()).unwrap();
    assert!(restored.values.contains_key("docs"));
    push(&fixture, &client).await;
    assert_eq!(
        t3.held()["mcpServers"]["docs"]["transport"]["env"][0]["valueRedacted"],
        true
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn first_push_after_upgrade_rejects_a_marker_for_another_target() {
    let (fixture, t3, client) = bound_docs().await;
    super::capabilities::legacy_values(&fixture);
    t3.settings.lock().unwrap()["mcpServers"]["docs"]["transport"]["args"] = json!(["--other"]);
    let before = t3.held();
    let store = fixture.reopen();
    let outcome = Tools::default()
        .push(&store, &homes(&fixture), &client)
        .await;
    assert_eq!(outcome.failure, None);
    assert!(store.current_in(&t3.held()).unwrap().values.is_empty());
    assert_eq!(t3.held(), before);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rename_to_a_name_t3_refuses_keeps_the_value() {
    let (fixture, t3, client) = bound_docs().await;
    let store = &fixture.store;
    t3.settings.lock().unwrap()["mcpServers"]["wiki"] =
        json!({"enabled": true, "transport": {"type": "stdio", "command": "mine", "env": []}});
    let before = t3.held();
    let north = Follows {
        workspace: "w1".to_owned(),
        name: "North".to_owned(),
    };
    for name in ["wiki", "Wiki", "notes"] {
        let (wanted, sets) = (docs(name), identified(name));
        let applied = Tools::default()
            .apply(store, &homes(&fixture), &client, |settings| {
                let choices = crate::config::Choices::default();
                store.apply_placed(&north, &wanted, Some(&sets), &choices, ok, settings)
            })
            .await;
        if name == "notes" {
            assert!(
                store
                    .current_in(&t3.held())
                    .unwrap()
                    .values
                    .contains_key("notes")
            );
        } else {
            assert!(applied.is_err(), "{name}");
            assert_eq!(t3.held(), before, "{name}");
        }
    }
}

async fn apply_server(
    f: &Fixture,
    store: &crate::store::Store,
    client: &crate::t3::Client,
    name: &str,
) -> BlockState {
    let (wanted, sets) = if name.is_empty() {
        (Blocks::default(), Sets::default())
    } else {
        (docs(name), identified(name))
    };
    let north = super::thread_sets::north();
    let choices = Default::default();
    let (report, outcome) = Tools::default()
        .apply(store, &homes(f), client, |settings| {
            store.apply_placed(&north, &wanted, Some(&sets), &choices, ok, settings)
        })
        .await
        .unwrap();
    let name = if name.is_empty() { "docs" } else { name };
    state(&outcome.mark(report, true), name)
}

fn failed(result: BlockState) -> String {
    let BlockState::Failed(reason) = result else {
        panic!("expected failed placement")
    };
    reason
}

fn personal(t: &T3, name: &str) -> Value {
    let own =
        json!({"enabled":true,"transport":{"type":"stdio","command":"mine","args":[],"env":[]}});
    t.settings.lock().unwrap()["mcpServers"][name] = own.clone();
    own
}

#[tokio::test]
async fn an_interrupted_rename_never_claims_a_personal_destination() {
    for gone in [false, true] {
        let (f, t, c) = bound_docs().await;
        t.refuse(true);
        failed(apply_server(&f, &f.store, &c, "wiki").await);
        t.refuse(false);
        let own = personal(&t, "wiki");
        if gone {
            t.settings.lock().unwrap()["mcpServers"]
                .as_object_mut()
                .unwrap()
                .remove("docs");
        }
        let store = f.reopen();
        Tools::default().push(&store, &homes(&f), &c).await;
        assert_eq!(t.held()["mcpServers"]["wiki"], own);
        let bound = crate::thread_sets::Binding {
            changes: super::thread_sets::changes(&[], &[("wiki", true)]),
            ..Default::default()
        };
        let offered = store.offered().unwrap().tools(&bound);
        assert!(!offered.servers.contains_key("wiki"));
        assert_eq!(
            apply_server(&f, &store, &c, "docs").await,
            BlockState::Applied
        );
        assert_eq!(t.held()["mcpServers"]["wiki"], own);
        let current = store.current_in(&t.held()).unwrap();
        assert_eq!(current.values.contains_key("docs"), !gone);
    }
}

#[tokio::test]
async fn interrupted_removal_or_rename_never_claims_a_reused_source() {
    for (name, lost) in [("", true), ("wiki", true), ("wiki", false)] {
        let (f, t, c) = bound_docs().await;
        if !lost {
            f.raw().execute_batch("CREATE TRIGGER stop_confirmation BEFORE UPDATE OF source ON mcp_value BEGIN SELECT RAISE(ABORT,'interrupted'); END;").unwrap();
        }
        t.lost.store(lost, Ordering::SeqCst);
        failed(apply_server(&f, &f.store, &c, name).await);
        f.raw()
            .execute_batch("DROP TRIGGER IF EXISTS stop_confirmation")
            .unwrap();
        assert!(t.held()["mcpServers"]["docs"].is_null());
        t.lost.store(false, Ordering::SeqCst);
        let own = personal(&t, "docs");
        let store = f.reopen();
        Tools::default().push(&store, &homes(&f), &c).await;
        assert_eq!(t.held()["mcpServers"]["docs"], own);
        if !name.is_empty() {
            let current = store.current_in(&t.held()).unwrap();
            assert!(current.values.contains_key("wiki"));
            let sets = identified("docs");
            let north = super::thread_sets::north();
            store
                .apply(&north, &docs("docs"), Some(&sets), [&[], &[]], ok)
                .unwrap();
            Tools::default().push(&store, &homes(&f), &c).await;
            assert_eq!(t.held()["mcpServers"]["docs"], own);
        }
    }
}

#[tokio::test]
async fn a_lost_creation_reply_still_allows_removal_after_restart() {
    let f = Fixture::new();
    let t = T3::empty().await;
    let c = t.fake.client().await;
    t.lost.store(true, Ordering::SeqCst);
    failed(apply_server(&f, &f.store, &c, "docs").await);
    assert!(t.held()["mcpServers"]["docs"].is_object());
    t.lost.store(false, Ordering::SeqCst);
    assert_eq!(
        apply_server(&f, &f.reopen(), &c, "").await,
        BlockState::Applied
    );
    assert!(t.held()["mcpServers"]["docs"].is_null());
}

#[tokio::test]
async fn an_ignored_removal_or_creation_is_reported() {
    let (f, t, _) = bound_docs().await;
    let fake = Fake::start(move |_, _, id| vec![answer(id, t.held())]).await;
    let c = fake.client().await;
    failed(apply_server(&f, &f.store, &c, "").await);
    let empty = Fixture::new();
    failed(apply_server(&empty, &empty.store, &c, "wiki").await);
}

#[tokio::test]
async fn a_project_collision_warns_about_reentering_values() {
    let (f, t, c) = bound_docs().await;
    t.settings.lock().unwrap()["projectSettingsOverrides"] =
        json!({"p":{"mcpServers":{"docs":{"transport":{"type":"stdio","command":"mine"}}}}});
    let result = apply_server(&f, &f.store, &c, "docs").await;
    assert!(failed(result).contains("again"));
    assert!(t.held()["mcpServers"]["docs"].is_null());
    assert!(f.store.current().unwrap().values.is_empty());
}

#[tokio::test]
async fn one_apply_cannot_swap_chain_replace_or_reuse_names() {
    for (before, after) in [
        (["docs", "wiki"], ["wiki", "docs"]),
        (["docs", "wiki"], ["wiki", "notes"]),
        (["docs", "wiki"], ["wiki", ""]),
        (["docs", ""], ["wiki", "docs"]),
    ] {
        let pair = |[first, second]: [&str; 2]| {
            let mut both = docs(first);
            let mut ids = identified(first);
            if !second.is_empty() {
                both.mcp_servers.extend(docs(second).mcp_servers);
                ids.server_ids.insert(second.into(), "second".into());
            }
            (both, ids)
        };
        let f = Fixture::new();
        let (both, ids) = pair(before);
        take(&f, &both, Some(&ids));
        let (t, _) = set_token(&f, SECRET).await;
        let (want, ids) = pair(after);
        let previous = f.store.current().unwrap();
        let result = f.store.apply(
            &super::thread_sets::north(),
            &want,
            Some(&ids),
            [&[], &[]],
            |_| panic!("wrote homes"),
        );
        assert!(result.unwrap_err().contains("two steps"));
        assert_eq!(f.store.current().unwrap(), previous);
        let current = f.store.current_in(&t.held()).unwrap();
        assert!(current.values.contains_key("docs"));
    }
}

#[tokio::test]
async fn an_older_store_checks_its_last_target_before_removing_a_server() {
    for changed in [false, true] {
        let (f, t, c) = bound_docs().await;
        f.raw()
            .execute_batch("ALTER TABLE managed_tool DROP COLUMN target")
            .unwrap();
        if changed {
            personal(&t, "docs");
        }
        let store = f.reopen();
        assert_eq!(apply_server(&f, &store, &c, "").await, BlockState::Applied);
        assert_eq!(t.held()["mcpServers"]["docs"].is_object(), changed);
    }
}

#[tokio::test]
async fn upgrading_mid_rename_finishes_the_move_with_its_binding() {
    let (f, t, c) = bound_docs().await;
    take(&f, &docs("wiki"), Some(&identified("wiki")));
    f.raw()
        .execute_batch("ALTER TABLE managed_tool DROP COLUMN target")
        .unwrap();
    let store = f.reopen();
    let outcome = Tools::default().push(&store, &homes(&f), &c).await;
    assert!(outcome.failure.is_none() && outcome.refused.is_empty());
    assert!(t.held()["mcpServers"]["docs"].is_null());
    let current = store.current_in(&t.held()).unwrap();
    assert!(current.values.contains_key("wiki"));
}

#[tokio::test]
async fn a_confined_thread_gets_a_pending_global_server_switched_off() {
    let f = Fixture::new();
    take(&f, &docs("docs"), None);
    let t = T3::empty().await;
    t.lost.store(true, Ordering::SeqCst);
    let outcome = Tools::default()
        .push(&f.store, &homes(&f), &t.fake.client().await)
        .await;
    assert!(outcome.failure.is_some());
    assert_eq!(t.held()["mcpServers"]["docs"]["enabled"], true);
    let bound = crate::thread_sets::Binding {
        confined: true,
        ..Default::default()
    };
    let offered = f.store.offered().unwrap();
    assert!(!offered.holds_limits());
    assert_eq!(offered.tools(&bound).servers.get("docs"), Some(&false));
}

#[tokio::test]
async fn a_disconnect_after_seeing_a_personal_server_cannot_grant_it() {
    let (f, t, _) = bound_docs().await;
    personal(&t, "docs");
    t.settings.lock().unwrap()["mcpServers"]["docs"]["enabled"] = json!(false);
    let first = AtomicBool::new(true);
    let fake = Fake::start(move |_, _, id| {
        if first.swap(false, Ordering::SeqCst) {
            vec![answer(id, t.held())]
        } else {
            vec![fail(
                id,
                json!({"_tag":"Fail","error":{"message":"offline"}}),
            )]
        }
    })
    .await;
    failed(apply_server(&f, &f.store, &fake.client().await, "docs").await);
    let bound = crate::thread_sets::Binding {
        changes: super::thread_sets::changes(&[], &[("docs", true)]),
        ..Default::default()
    };
    let offered = f.reopen().offered().unwrap();
    assert!(!offered.tools(&bound).servers.contains_key("docs"));
}

#[tokio::test]
async fn a_kept_name_and_a_local_destination_are_still_occupied() {
    for name in ["docs", "wiki"] {
        let (f, t, c) = bound_docs().await;
        let mut ids = identified(name);
        let mut wanted = docs(name);
        if name == "docs" {
            approve(
                &f.store,
                vec![command_server(name, "docs-mcp", &["DOCS_TOKEN", "LOCAL"])],
            );
            push(&f, &c).await;
            wanted = f.store.current().unwrap().blocks;
            let kept = apply_server(&f, &f.store, &c, "").await;
            assert!(matches!(kept, BlockState::Differs(_)));
            ids.server_ids.insert(name.into(), "new".into());
        } else {
            approve(&f.store, vec![command_server(name, "local", &[])]);
            push(&f, &c).await;
        }
        let north = super::thread_sets::north();
        let before = f.store.current_in(&t.held()).unwrap();
        let result = f.store.apply(&north, &wanted, Some(&ids), [&[], &[]], ok);
        assert!(result.unwrap_err().contains("two steps"));
        assert!(before.values.contains_key("docs"));
        assert_eq!(f.store.current_in(&t.held()).unwrap(), before);
    }
}

#[test]
fn leaving_a_server_on_the_host_preserves_its_identity() {
    let north = super::thread_sets::north();
    let other = command_server("docs", "other", &[]);
    let leave = [other.block()];
    let wanted = blocks(vec![other]);
    for previous in [Sets::default(), identified("docs")] {
        let f = Fixture::new();
        take(&f, &docs("docs"), Some(&previous));
        let mut next = identified("docs");
        next.server_ids.insert("docs".into(), "new".into());
        let result = f
            .store
            .apply(&north, &wanted, Some(&next), [&[], &leave], ok);
        assert!(matches!(
            state(&result.unwrap(), "docs"),
            BlockState::Differs(_)
        ));
        let current = f.store.current().unwrap();
        assert_eq!(current.blocks, docs("docs"));
        assert_eq!(current.sets.unwrap().server_ids, previous.server_ids);
    }
}

#[test]
fn changing_workspaces_keeps_a_value_only_for_the_same_target() {
    let north = super::thread_sets::north();
    let south = Follows {
        workspace: "w2".into(),
        name: "South".into(),
    };
    let sets = |workspace: &Follows, id: &str| Sets {
        server_ids: [("docs".into(), id.into())].into(),
        sent: Some(crate::Sent {
            workspace: workspace.workspace.clone(),
            blocks: Vec::new(),
            own: Vec::new(),
        }),
        ..Default::default()
    };
    for command in ["docs-mcp", "other"] {
        let f = Fixture::new();
        take(&f, &docs("docs"), Some(&sets(&north, "stable")));
        let store = &f.store;
        store
            .remember_key("docs", ValueKind::Env, "DOCS_TOKEN")
            .unwrap();
        store.follow(&south).unwrap();
        let wanted = blocks(vec![command_server("docs", command, &["DOCS_TOKEN"])]);
        let next = sets(&south, "another");
        let shown = store
            .apply(&south, &wanted, Some(&next), [&[], &[]], ok)
            .unwrap();
        let same = command == "docs-mcp";
        assert_eq!(shown.deletes.contains_key("docs"), !same);
        assert!(shown.values.contains_key("docs"));
        if let BlockState::Differs(host) = state(&shown, "docs") {
            let choices = crate::config::Choices {
                seen: vec![host],
                deletes: shown.deletes,
                ..Default::default()
            };
            store
                .apply_placed(&south, &wanted, Some(&next), &choices, ok, None)
                .unwrap();
        }
        let current = store.current().unwrap();
        assert_eq!(current.blocks, wanted);
        assert_eq!(current.sets.unwrap().server_ids, next.server_ids);
        assert_eq!(current.values.contains_key("docs"), same);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn looking_replaces_missing_servers_and_reports_manual_replacements() {
    let fixture = Fixture::new();
    let store = &fixture.store;
    let wanted = blocks(vec![
        command_server("docs", "docs-mcp", &[]),
        command_server("wiki", "wiki-mcp", &[]),
    ]);
    let report = take(&fixture, &wanted, None);
    let t3 = T3::empty().await;
    let (client, homes, tools) = (t3.fake.client().await, homes(&fixture), Tools::default());
    tools.push(store, &homes, &client).await;
    {
        let mut settings = t3.settings.lock().unwrap();
        let servers = settings["mcpServers"].as_object_mut().unwrap();
        servers.remove("docs");
        servers.get_mut("wiki").unwrap()["enabled"] = json!(false);
    }
    let checked = tools
        .look(store, &homes, &client)
        .await
        .mark(report.clone(), false);
    assert_eq!(state(&checked, "docs"), BlockState::Applied);
    refusal(&checked, "wiki");
    assert_eq!(t3.held()["mcpServers"]["wiki"]["enabled"], false);
    assert_eq!(
        t3.held()["mcpServers"]["docs"]["transport"]["command"],
        "docs-mcp"
    );
    t3.settings.lock().unwrap()["mcpServers"]["docs"]["transport"]["command"] = json!("local");
    let outcome = tools.look(store, &homes, &client).await;
    refusal(&outcome.mark(report, false), "docs");
    tools.push(store, &homes, &client).await;
    assert_eq!(t3.held()["mcpServers"]["wiki"]["enabled"], false);
    assert_eq!(
        t3.held()["mcpServers"]["docs"]["transport"]["command"],
        "local"
    );
}

#[tokio::test]
async fn project_conflicts_preserve_cleanup_only_for_unchanged_servers() {
    let f = Fixture::new();
    let t = T3::empty().await;
    let (client, homes, tools) = (t.fake.client().await, homes(&f), Tools::default());
    let mut projects = json!({});
    let mut servers = Vec::new();
    for name in ["docs", "wiki", "notes"] {
        servers.push(command_server(name, "global", &[]));
        projects["p"]["mcpServers"][name] = json!({"transport":{"type":"stdio","command":"mine"}});
    }
    take(&f, &blocks(servers), None);
    tools.push(&f.store, &homes, &client).await;
    {
        let mut settings = t.settings.lock().unwrap();
        settings["projectSettingsOverrides"] = projects.clone();
        settings["mcpServers"]["wiki"]["enabled"] = json!(false);
        settings["mcpServers"]["notes"]["transport"]["command"] = json!("local");
    }
    let outcome = tools.look(&f.store, &homes, &client).await;
    assert_eq!(outcome.refused.len(), 3);
    let bound = crate::thread_sets::Binding {
        changes: super::thread_sets::changes(&[], &[("docs", true)]),
        ..Default::default()
    };
    assert!(
        !f.reopen()
            .offered()
            .unwrap()
            .tools(&bound)
            .servers
            .contains_key("docs")
    );
    take(&f, &Blocks::default(), None);
    let outcome = tools.push(&f.reopen(), &homes, &client).await;
    assert!(outcome.failure.is_none() && outcome.refused.is_empty());
    assert_eq!(t.held()["projectSettingsOverrides"], projects);
    assert_eq!(t.held()["mcpServers"]["wiki"]["enabled"], false);
    assert_eq!(
        t.held()["mcpServers"]["notes"]["transport"]["command"],
        "local"
    );
    assert!(t.held()["mcpServers"]["docs"].is_null());
}
