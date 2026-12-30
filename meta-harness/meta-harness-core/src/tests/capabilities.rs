use std::collections::BTreeSet;

use super::agents::new_agent;
use super::config::{Fixture, command_server, propose, url_server};
use crate::config::{Blocks, Change, ValueKind};
use crate::store::Store;
use crate::{Permissions, agents};

const SECRET: &str = "s3cret-value";

pub(super) fn ok(_: &Blocks) -> Result<(), String> {
    Ok(())
}

pub(super) fn keys(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

pub(super) fn approve(store: &Store, changes: Vec<Change>) {
    let number = propose(store, changes);
    store.approve("cli", number, ok).unwrap();
}

#[test]
fn an_mcp_value_stays_on_the_host_and_shows_only_as_a_key_that_has_one() {
    let fixture = Fixture::new();
    let store = &fixture.store;
    approve(
        store,
        vec![command_server("docs", "docs-mcp", &["DOCS_TOKEN"])],
    );
    store
        .set_value("docs", ValueKind::Env, "DOCS_TOKEN", SECRET)
        .unwrap();
    let current = store.current().unwrap();
    assert_eq!(current.values["docs"].env, keys(&["DOCS_TOKEN"]));
    let raw = fixture.raw();
    let stored: String = [
        "SELECT group_concat(blocks) FROM revision",
        "SELECT group_concat(block) FROM stored_block",
        "SELECT group_concat(summary || proposed || client) FROM proposal",
    ]
    .iter()
    .map(|query| {
        raw.query_row(query, [], |row| row.get::<_, Option<String>>(0))
            .unwrap()
            .unwrap_or_default()
    })
    .collect();
    let shown = [
        serde_json::to_string(&current).unwrap(),
        format!("{current:?}"),
        format!("{:?}", store.catalog().unwrap().values),
        serde_json::to_string(&store.log().unwrap()).unwrap(),
        stored,
    ];
    for text in shown {
        assert!(!text.contains(SECRET), "{text}");
    }

    let kept = store.catalog().unwrap().values;
    assert_eq!(kept.get("docs", ValueKind::Env, "DOCS_TOKEN"), Some(SECRET));
}

#[test]
fn a_value_is_set_only_for_a_key_the_configuration_names_and_leaves_with_its_key() {
    let fixture = Fixture::new();
    let store = &fixture.store;
    approve(
        store,
        vec![command_server("docs", "docs-mcp", &["DOCS_TOKEN"])],
    );
    for (server, kind, key) in [
        ("docs", ValueKind::Env, "OTHER"),
        ("docs", ValueKind::Header, "DOCS_TOKEN"),
        ("wiki", ValueKind::Env, "DOCS_TOKEN"),
    ] {
        let error = store.set_value(server, kind, key, SECRET).unwrap_err();
        assert!(!error.contains(SECRET), "{error}");
        assert!(error.contains(key) && error.contains(server), "{error}");
    }
    store
        .set_value("docs", ValueKind::Env, "DOCS_TOKEN", SECRET)
        .unwrap();
    approve(store, vec![command_server("docs", "docs-mcp", &[])]);
    approve(
        store,
        vec![command_server("docs", "docs-mcp", &["DOCS_TOKEN"])],
    );
    assert!(store.current().unwrap().values.is_empty());
}

#[test]
fn a_value_inside_a_change_is_refused_without_repeating_it() {
    for (server, kind) in [
        (format!(r#""command":"x","env":{{"K":"{SECRET}"}}"#), "env"),
        (format!(r#""command":"x","env":"{SECRET}""#), "env"),
        (
            format!(r#""url":"https://x","headers":{{"A":"{SECRET}"}}"#),
            "headers",
        ),
    ] {
        let text = format!(r#"{{"mcp_server":{{"name":"docs","server":{{{server}}}}}}}"#);
        let error = serde_json::from_str::<Change>(&text)
            .unwrap_err()
            .to_string();
        assert!(!error.contains(SECRET), "{error}");
        assert!(error.contains(kind) && error.contains("null"), "{error}");
    }
    let keys_only: Change = serde_json::from_str(
        r#"{"mcp_server":{"name":"m","server":{"url":"https://x","headers":{"Authorization":null}}}}"#,
    )
    .unwrap();
    assert_eq!(keys_only, url_server("https://x", &["Authorization"]));
}

#[test]
fn reopening_keeps_agents_and_only_values_bound_to_current_servers() {
    let fixture = Fixture::new();
    let agent = new_agent(Permissions::Auto);
    let original = agents::create(&fixture.store.db(), fixture.dir(), &agent, "thread-1").unwrap();
    let raw = fixture.raw();
    let docs = command_server("docs", "d", &["TOKEN"]);
    approve(
        &fixture.store,
        vec![docs, command_server("gone", "g", &["KEY"])],
    );
    for (name, key, value) in [
        ("docs", "TOKEN", "older-value"),
        ("gone", "KEY", "gone-value"),
        ("docs", "TOKEN", "newest-value"),
    ] {
        fixture
            .store
            .set_value(name, ValueKind::Env, key, value)
            .unwrap();
    }
    approve(
        &fixture.store,
        vec![Change::McpServer {
            name: "gone".into(),
            server: None,
        }],
    );
    let number = propose(&fixture.store, vec![command_server("extra", "e", &["KEY"])]);
    let store = fixture.reopen();
    let read = agents::of_thread(&store.db(), fixture.dir(), "thread-1")
        .unwrap()
        .unwrap();
    assert_eq!(
        (read.id, read.title.as_str(), read.icon.as_str()),
        (original.id, "news-bot", "")
    );
    let bound = |store: &Store, server: &str, key: &str| {
        let values = store.catalog().unwrap().values;
        values.get(server, ValueKind::Env, key).map(str::to_owned)
    };
    assert_eq!(
        bound(&store, "docs", "TOKEN").as_deref(),
        Some("newest-value")
    );
    assert_eq!(bound(&store, "gone", "KEY"), None);
    let history = "SELECT (SELECT group_concat(blocks) FROM revision)
        || (SELECT group_concat(proposed) FROM proposal)";
    let history: String = raw.query_row(history, [], |row| row.get(0)).unwrap();
    assert!(
        history.contains("KEY") && !history.contains("-value"),
        "{history}"
    );
    assert_eq!(store.pending().unwrap()[0].number, number);
    assert_eq!(bound(&store, "extra", "KEY"), None);
    store.approve("cli", number, ok).unwrap();
    assert_eq!(bound(&store, "extra", "KEY"), None);
    store
        .set_value("extra", ValueKind::Env, "KEY", "pending-value")
        .unwrap();
    let store = fixture.reopen();
    assert_eq!(
        bound(&store, "extra", "KEY").as_deref(),
        Some("pending-value")
    );

    approve(&store, vec![command_server("docs", "changed", &["TOKEN"])]);
    let store = fixture.reopen();
    assert_eq!(bound(&store, "docs", "TOKEN"), None);
    store
        .set_value("docs", ValueKind::Env, "TOKEN", SECRET)
        .unwrap();
    let store = fixture.reopen();
    assert_eq!(bound(&store, "docs", "TOKEN").as_deref(), Some(SECRET));
    for change in ["UPDATE revision SET blocks = '{}'", "DELETE FROM proposal"] {
        assert!(raw.execute(change, []).is_err(), "{change}");
    }
}
