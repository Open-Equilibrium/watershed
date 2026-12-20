use rusqlite::Connection;

use super::Dir;
use crate::hosts::{self, Access, ClientKind};
use crate::store::Store;

const MINUTE: u64 = 60_000;

fn store() -> Connection {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(hosts::SCHEMA).unwrap();
    db
}

fn kind_of(db: &Connection, token: &str) -> Option<ClientKind> {
    hosts::client(db, token).unwrap().map(|(kind, _, _)| kind)
}

#[test]
fn a_pairing_code_pairs_once_within_five_minutes_however_it_is_typed() {
    let db = store();
    let code = hosts::invite(&db, ClientKind::Device, Access::Auto, 0).unwrap();
    let typed = code.replace('-', "").to_lowercase();
    assert!(hosts::pair(&db, &typed, "phone", MINUTE).is_ok());
    assert!(hosts::pair(&db, &code, "phone", MINUTE).is_err(), "used");

    let expired = hosts::invite(&db, ClientKind::Device, Access::Auto, 10 * MINUTE).unwrap();
    assert!(
        hosts::pair(&db, &expired, "tablet", 15 * MINUTE).is_err(),
        "expired"
    );
}

#[test]
fn at_most_five_pairing_codes_are_live_at_once() {
    let db = store();
    for _ in 0..5 {
        hosts::invite(&db, ClientKind::Host, Access::Auto, 0).unwrap();
    }
    assert!(hosts::invite(&db, ClientKind::Host, Access::Auto, 0).is_err());
    assert!(
        hosts::invite(&db, ClientKind::Host, Access::Auto, 5 * MINUTE).is_ok(),
        "expired codes do not count"
    );
}

#[test]
fn a_token_admits_the_kind_of_client_that_paired_with_it_until_revoked() {
    let db = store();
    let device = hosts::invite(&db, ClientKind::Device, Access::Auto, 0).unwrap();
    let host = hosts::invite(&db, ClientKind::Host, Access::Auto, 0).unwrap();
    let device_token = hosts::pair(&db, &device, "phone", 0).unwrap().0;
    let host_token = hosts::pair(&db, &host, "other", 0).unwrap().0;
    assert_eq!(device_token.len(), 64, "256 bits in hex");
    assert_eq!(kind_of(&db, &device_token), Some(ClientKind::Device));
    assert_eq!(kind_of(&db, &host_token), Some(ClientKind::Host));
    assert_eq!(kind_of(&db, &device_token[..63]), None);

    assert!(hosts::revoke(&db, "phone").unwrap(), "a client was revoked");
    assert_eq!(kind_of(&db, &device_token), None);
    assert!(
        !hosts::revoke(&db, "phone").unwrap(),
        "nothing left to revoke"
    );
}

#[test]
fn a_label_another_paired_host_holds_gets_the_next_suffix() {
    let db = store();
    assert_eq!(
        hosts::pin_t3_label(&db, "alpha", "Laptop").unwrap(),
        "Laptop"
    );
    assert_eq!(
        hosts::pin_t3_label(&db, "beta", "Laptop").unwrap(),
        "Laptop 2"
    );
    assert_eq!(
        hosts::pin_t3_label(&db, "beta", "Laptop ").unwrap(),
        "Laptop 2",
        "the same host keeps its label under the same name"
    );
    assert!(hosts::pin_t3_label(&db, "beta", "Desk").is_err());
}

#[test]
fn a_suffixed_label_stays_distinct_at_the_t3_name_limit() {
    let db = store();
    let long = "L".repeat(120);
    let first = hosts::pin_t3_label(&db, "alpha", &long).unwrap();
    let second = hosts::pin_t3_label(&db, "beta", &long).unwrap();
    assert_ne!(
        hosts::link_session_label(&first),
        hosts::link_session_label(&second)
    );
}

fn host_labels(store: &Store) -> Vec<(String, String, Option<String>)> {
    let db = store.db();
    let mut query = db
        .prepare("SELECT client, label, migrated_from FROM host_label ORDER BY rowid")
        .unwrap();
    query
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn expected_labels(rows: &[(&str, &str, Option<&str>)]) -> Vec<(String, String, Option<String>)> {
    rows.iter()
        .map(|(client, label, from)| {
            (
                client.to_string(),
                label.to_string(),
                from.map(str::to_owned),
            )
        })
        .collect()
}

#[test]
fn a_store_with_duplicate_labels_is_made_unique_once_on_open() {
    let home = Dir::new();
    let path = home.join("meta-harness.sqlite");
    let store = Store::open(&path).unwrap();
    store
        .db()
        .execute_batch(
            "ALTER TABLE host_label DROP COLUMN requested;
             INSERT INTO host_label (client, label)
                 VALUES ('alpha', 'Laptop'), ('beta', 'Laptop'), ('gamma', 'Desk');",
        )
        .unwrap();
    drop(store);

    let store = Store::open(&path).unwrap();
    let expected = expected_labels(&[
        ("alpha", "Laptop", None),
        ("beta", "Laptop 2", Some("Laptop")),
        ("gamma", "Desk", None),
    ]);
    assert_eq!(host_labels(&store), expected);
    drop(store);

    let store = Store::open(&path).unwrap();
    assert_eq!(host_labels(&store), expected);
}

fn migrated(home: &Dir, rows: &str) -> Store {
    let path = home.join("meta-harness.sqlite");
    let store = Store::open(&path).unwrap();
    store
        .db()
        .execute_batch(&format!(
            "ALTER TABLE host_label DROP COLUMN requested;
             INSERT INTO host_label (client, label) VALUES {rows};"
        ))
        .unwrap();
    drop(store);
    Store::open(&path).unwrap()
}

#[test]
fn a_renamed_host_keeps_none_of_its_old_label_when_another_host_holds_it() {
    let home = Dir::new();
    let store = migrated(&home, "('alpha', 'Laptop'), ('beta', 'Laptop')");
    assert!(
        !hosts::held_t3_labels(&store.db(), "beta")
            .unwrap()
            .contains(&hosts::link_session_label("Laptop")),
        "beta's sessions under its old label end when beta is revoked"
    );
}

#[test]
fn a_new_host_never_takes_a_label_a_renamed_host_still_carries() {
    let home = Dir::new();
    let store = migrated(&home, "('alpha', 'Laptop'), ('beta', 'Laptop')");
    hosts::revoke(&store.db(), "alpha").unwrap();
    assert_eq!(
        hosts::requested_t3_label(&store.db(), "alpha").unwrap(),
        None,
        "alpha's label row is gone"
    );
    assert_eq!(
        hosts::pin_t3_label(&store.db(), "gamma", "Laptop").unwrap(),
        "Laptop 3"
    );
}

#[test]
fn a_renamed_duplicate_avoids_every_label_the_store_already_holds() {
    let home = Dir::new();
    let store = migrated(
        &home,
        "('alpha', 'Work'), ('beta', 'Work'), ('gamma', 'Work 2')",
    );
    assert_eq!(
        host_labels(&store),
        expected_labels(&[
            ("alpha", "Work", None),
            ("beta", "Work 3", Some("Work")),
            ("gamma", "Work 2", None),
        ])
    );
}

#[test]
fn a_host_paired_under_a_taken_name_keeps_only_the_other_hosts_labels() {
    let db = store();
    hosts::pin_t3_label(&db, "alpha", "Laptop").unwrap();
    hosts::pin_t3_label(&db, "beta", "Laptop").unwrap();
    assert_eq!(
        hosts::held_t3_labels(&db, "beta").unwrap(),
        [hosts::link_session_label("Laptop")]
    );
    assert_eq!(
        hosts::held_t3_labels(&db, "alpha").unwrap(),
        [hosts::link_session_label("Laptop 2")]
    );
}
