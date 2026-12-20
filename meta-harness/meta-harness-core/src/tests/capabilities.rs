use std::cell::RefCell;
use std::collections::BTreeSet;

use rusqlite::params;

use super::config::{Fixture, command_server, instruction, propose, url_server};
use crate::config::{Blocks, Change, HostValues, McpServer, ValueKind};
use crate::store::Store;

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
        vec![
            command_server("docs", "docs-mcp", &["DOCS_TOKEN"]),
            url_server("https://wiki", &["Authorization"]),
        ],
    );
    let rendered = RefCell::new(None);
    store
        .set_value("docs", ValueKind::Env, "DOCS_TOKEN", SECRET, |_, values| {
            rendered.replace(
                values
                    .get("docs", ValueKind::Env, "DOCS_TOKEN")
                    .map(str::to_owned),
            );
            Ok(())
        })
        .unwrap();
    assert_eq!(rendered.into_inner().as_deref(), Some(SECRET));

    let current = store.current().unwrap();
    assert_eq!(current.values["docs"].env, keys(&["DOCS_TOKEN"]));
    assert!(current.values.get("m").is_none_or(|m| m.headers.is_empty()));
    let shown = [
        serde_json::to_string(&current).unwrap(),
        format!("{current:?}"),
        format!("{:?}", store.values().unwrap()),
        serde_json::to_string(&store.log().unwrap()).unwrap(),
        serde_json::to_string(&store.pending().unwrap()).unwrap(),
    ];
    for text in shown {
        assert!(!text.contains(SECRET), "{text}");
    }
    let dumped = dump(&fixture.raw());
    assert!(
        dumped.contains("DOCS_TOKEN") && !dumped.contains(SECRET),
        "{dumped}"
    );
}

fn dump(raw: &rusqlite::Connection) -> String {
    [
        "SELECT group_concat(blocks) FROM revision",
        "SELECT group_concat(summary || proposed || client) FROM proposal",
        "SELECT group_concat(client) FROM log",
    ]
    .iter()
    .map(|query| {
        raw.query_row(query, [], |row| row.get::<_, Option<String>>(0))
            .unwrap()
            .unwrap_or_default()
    })
    .collect()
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
    let error = store
        .set_value("docs", ValueKind::Env, "DOCS_TOKEN", "a\0b", ok)
        .unwrap_err();
    assert!(error.contains("NUL"), "{error}");

    store
        .set_value("docs", ValueKind::Env, "DOCS_TOKEN", SECRET, ok)
        .unwrap();
    approve(store, vec![command_server("docs", "docs-mcp", &[])]);
    approve(
        store,
        vec![command_server("docs", "docs-mcp", &["DOCS_TOKEN"])],
    );
    assert!(store.current().unwrap().values.is_empty());
    assert!(
        store
            .values()
            .unwrap()
            .get("docs", ValueKind::Env, "DOCS_TOKEN")
            .is_none()
    );
}

#[test]
fn a_failed_write_of_a_new_value_keeps_the_old_one() {
    let fixture = Fixture::new();
    let store = &fixture.store;
    approve(
        store,
        vec![command_server("docs", "docs-mcp", &["DOCS_TOKEN"])],
    );
    store
        .set_value("docs", ValueKind::Env, "DOCS_TOKEN", "old", ok)
        .unwrap();
    let written = RefCell::new(Vec::new());
    let error = store
        .set_value("docs", ValueKind::Env, "DOCS_TOKEN", "new", |_, values| {
            let value = values
                .get("docs", ValueKind::Env, "DOCS_TOKEN")
                .unwrap()
                .to_owned();
            written.borrow_mut().push(value.clone());
            if value == "new" {
                Err("The disk is full.".to_owned())
            } else {
                Ok(())
            }
        })
        .unwrap_err();
    assert_eq!(error, "The disk is full.");
    assert_eq!(written.into_inner(), ["new", "old"]);
    assert_eq!(
        store
            .values()
            .unwrap()
            .get("docs", ValueKind::Env, "DOCS_TOKEN"),
        Some("old")
    );
}

#[test]
fn a_value_inside_a_change_is_refused_without_repeating_it() {
    for (server, kind) in [
        (format!(r#""command":"x","env":{{"K":"{SECRET}"}}"#), "env"),
        (
            format!(r#""command":"x","env":{{"K":{{"v":"{SECRET}"}}}}"#),
            "env",
        ),
        (format!(r#""command":"x","env":"{SECRET}""#), "env"),
        (
            format!(r#""url":"https://x","headers":{{"A":"{SECRET}"}}"#),
            "headers",
        ),
        (
            format!(r#""url":"https://x","headers":"{SECRET}""#),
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
fn opening_a_store_moves_stored_values_to_the_host_and_strips_them_from_its_history() {
    let fixture = Fixture::new();
    let raw = fixture.raw();
    raw.pragma_update(None, "user_version", 0).unwrap();
    let old = |token: &str| {
        format!(
            r#"{{"mcp_servers":{{"docs":{{"command":{{"command":"d","args":["-v"],"env":{{"TOKEN":"{token}"}}}}}},"wiki":{{"url":{{"url":"https://wiki"}}}}}}}}"#
        )
    };
    for (number, token) in [(1, "older-value"), (2, "newest-value")] {
        raw.execute(
            "INSERT INTO revision (number, blocks) VALUES (?1, ?2)",
            params![number, old(token)],
        )
        .unwrap();
    }
    raw.execute(
        "INSERT INTO proposal (summary, proposed, client, at_ms) VALUES ('add', ?1, 'cli', 0)",
        [r#"{"changes":[{"mcp_server":{"name":"extra","server":{"command":{"command":"e","args":[],"env":{"KEY":"pending-value"}}}}}]}"#],
    )
    .unwrap();
    drop(raw);

    let store = fixture.reopen();
    let current = store.current().unwrap();
    assert_eq!(
        current.blocks.mcp_servers["docs"],
        McpServer::Command {
            command: "d".to_owned(),
            args: vec!["-v".to_owned()],
            env: keys(&["TOKEN"]),
        }
    );
    assert_eq!(
        current.blocks.mcp_servers["wiki"],
        McpServer::Url {
            url: "https://wiki".to_owned(),
            headers: BTreeSet::new(),
        }
    );
    let values = store.values().unwrap();
    assert_eq!(
        values.get("docs", ValueKind::Env, "TOKEN"),
        Some("newest-value")
    );
    let raw = fixture.raw();
    let dumped = dump(&raw);
    assert!(
        dumped.contains("KEY")
            && !["older-value", "newest-value", "pending-value"]
                .iter()
                .any(|value| dumped.contains(value)),
        "{dumped}"
    );
    assert!(
        raw.execute("UPDATE revision SET blocks = '{}'", [])
            .is_err()
    );
    assert!(
        raw.execute("UPDATE proposal SET summary = 'x'", [])
            .is_err()
    );

    let pending = store.pending().unwrap();
    let rendered = RefCell::new(None);
    store
        .approve("cli", pending[0].number, |_, values| {
            rendered.replace(
                values
                    .get("extra", ValueKind::Env, "KEY")
                    .map(str::to_owned),
            );
            Ok(())
        })
        .unwrap();
    assert_eq!(rendered.into_inner().as_deref(), Some("pending-value"));
    drop(fixture.reopen());
}

#[test]
fn a_store_moves_stored_values_only_when_it_is_first_opened() {
    let fixture = Fixture::new();
    fixture
        .raw()
        .execute(
            "INSERT INTO revision (number, blocks) VALUES (1, ?1)",
            [r#"{"mcp_servers":{"docs":{"command":{"command":"d","env":{"TOKEN":"late-value"}}}}}"#],
        )
        .unwrap();

    drop(fixture.reopen());
    assert!(dump(&fixture.raw()).contains("late-value"));
}

#[test]
fn a_value_stored_before_targets_were_kept_is_bound_to_its_servers_current_target() {
    let fixture = Fixture::new();
    approve(
        &fixture.store,
        vec![url_server("https://wiki", &["Authorization"])],
    );
    fixture
        .raw()
        .execute_batch(
            "DROP TABLE mcp_value;
             CREATE TABLE mcp_value (
                 server TEXT NOT NULL, kind TEXT NOT NULL, key TEXT NOT NULL, value TEXT NOT NULL,
                 PRIMARY KEY (server, kind, key));
             INSERT INTO mcp_value VALUES ('m', 'header', 'Authorization', 'kept-value');
             PRAGMA user_version = 1;",
        )
        .unwrap();

    let store = fixture.reopen();
    approve(&store, vec![instruction("rules", "x")]);
    let value = |store: &Store| {
        store
            .values()
            .unwrap()
            .get("m", ValueKind::Header, "Authorization")
            .map(str::to_owned)
    };
    assert_eq!(value(&store).as_deref(), Some("kept-value"));
    approve(
        &store,
        vec![url_server("https://elsewhere", &["Authorization"])],
    );
    assert_eq!(value(&store), None);
}
