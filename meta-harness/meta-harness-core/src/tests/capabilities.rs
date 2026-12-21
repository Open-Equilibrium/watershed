use std::cell::RefCell;
use std::collections::BTreeSet;

use super::agents::new_agent;
use super::config::{Fixture, command_server, propose, url_server};
use crate::config::{Blocks, Change, HostValues, ValueKind};
use crate::store::Store;
use crate::{Permissions, agents};

const SECRET: &str = "s3cret-value";

pub(super) fn ok(_: &Blocks, _: &HostValues) -> Result<(), String> {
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
    let rendered = RefCell::new(None);
    store
        .set_value("docs", ValueKind::Env, "DOCS_TOKEN", SECRET, |_, values| {
            let value = values.get("docs", ValueKind::Env, "DOCS_TOKEN");
            rendered.replace(value.map(str::to_owned));
            Ok(())
        })
        .unwrap();
    assert_eq!(rendered.into_inner().as_deref(), Some(SECRET));
    let current = store.current().unwrap();
    assert_eq!(current.values["docs"].env, keys(&["DOCS_TOKEN"]));
    let raw = fixture.raw();
    let stored: String = [
        "SELECT group_concat(blocks) FROM revision",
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
        format!("{:?}", store.values().unwrap()),
        serde_json::to_string(&store.log().unwrap()).unwrap(),
        stored,
    ];
    for text in shown {
        assert!(!text.contains(SECRET), "{text}");
    }

    let failed =
        store.set_value(
            "docs",
            ValueKind::Env,
            "DOCS_TOKEN",
            "new",
            |_, values| match values.get("docs", ValueKind::Env, "DOCS_TOKEN") {
                Some("new") => Err("The disk is full.".to_owned()),
                _ => Ok(()),
            },
        );
    assert_eq!(failed.unwrap_err(), "The disk is full.");
    let kept = store.values().unwrap();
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
        let error = store.set_value(server, kind, key, SECRET, ok).unwrap_err();
        assert!(!error.contains(SECRET), "{error}");
        assert!(error.contains(key) && error.contains(server), "{error}");
    }
    store
        .set_value("docs", ValueKind::Env, "DOCS_TOKEN", SECRET, ok)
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
fn an_older_store_loses_its_inline_and_unbound_values_once_and_keeps_its_agents() {
    let fixture = Fixture::new();
    let agent = new_agent(Permissions::Auto);
    let legacy = agents::create(&fixture.store.db(), fixture.dir(), &agent, "thread-1").unwrap();
    let docs = |token: &str| {
        format!(
            r#"{{"mcp_servers":{{"docs":{{"command":{{"command":"d","args":[],"env":{{"TOKEN":"{token}"}}}}}}}}}}"#
        )
    };
    let raw = fixture.raw();
    raw.execute_batch(&format!(
        r#"ALTER TABLE agent_profile DROP COLUMN title;
           ALTER TABLE agent_profile DROP COLUMN icon;
           INSERT INTO revision (number, blocks) VALUES (1, '{}'), (2, '{}');
           INSERT INTO proposal (summary, proposed, client, at_ms) VALUES ('add', '{}', 'cli', 0);
           PRAGMA user_version = 0;"#,
        docs("older-value"),
        docs("newest-value"),
        r#"{"changes":[{"mcp_server":{"name":"extra","server":{"command":{"command":"e","args":[],"env":{"KEY":"pending-value"}}}}}]}"#,
    ))
    .unwrap();

    let store = fixture.reopen();
    let read = agents::of_thread(&store.db(), fixture.dir(), "thread-1")
        .unwrap()
        .unwrap();
    assert_eq!(
        (read.id, read.title.as_str(), read.icon.as_str()),
        (legacy.id, "news-bot", "")
    );
    let bound = |store: &Store, server: &str, key: &str| {
        let values = store.values().unwrap();
        values.get(server, ValueKind::Env, key).map(str::to_owned)
    };
    assert_eq!(
        bound(&store, "docs", "TOKEN").as_deref(),
        Some("newest-value")
    );
    let history = "SELECT (SELECT group_concat(blocks) FROM revision)
        || (SELECT group_concat(proposed) FROM proposal)";
    let history: String = raw.query_row(history, [], |row| row.get(0)).unwrap();
    assert!(
        history.contains("KEY") && !history.contains("-value"),
        "{history}"
    );
    let number = store.pending().unwrap()[0].number;
    store.approve("cli", number, ok).unwrap();
    assert_eq!(
        bound(&store, "extra", "KEY").as_deref(),
        Some("pending-value")
    );

    raw.execute_batch(
        "CREATE TABLE unbound AS SELECT server, kind, key, value FROM mcp_value;
         DROP TABLE mcp_value;
         ALTER TABLE unbound RENAME TO mcp_value;
         PRAGMA user_version = 1;",
    )
    .unwrap();
    let store = fixture.reopen();
    assert_eq!(bound(&store, "docs", "TOKEN"), None);
    store
        .set_value("docs", ValueKind::Env, "TOKEN", SECRET, ok)
        .unwrap();
    let store = fixture.reopen();
    assert_eq!(bound(&store, "docs", "TOKEN").as_deref(), Some(SECRET));
    for change in ["UPDATE revision SET blocks = '{}'", "DELETE FROM proposal"] {
        assert!(raw.execute(change, []).is_err(), "{change}");
    }
}
