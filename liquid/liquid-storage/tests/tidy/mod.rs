mod model;

use std::fs;
use std::io::Read as _;

use flate2::read::ZlibDecoder;
use liquid_core::{Action, ActionId, BlockId, Document, Error, PageId, Purge, Store};
use liquid_storage::Sqlite;

use crate::common::{KEY, Replica, apply, create, edit, owner, page, section};
use crate::{keyed, path, reopen, store};

fn typed(keys: usize) -> (PageId, BlockId) {
    let mut db = create(&path());
    let page = page(&mut db);
    let block = section(&mut db, &page);
    for at in 0..keys {
        let done = apply(&mut db, edit(&page, &block, 1 + at, 0, "x")).action;
        if at % 100 == 7 {
            db.revert(&owner(), &[done]).unwrap();
            db.undo(&owner()).unwrap().unwrap();
        }
    }
    (page, block)
}

pub fn step(db: &mut Replica) -> Result<bool, Error> {
    for document in db.loose_documents()? {
        let packed = db.loose_document(&document)?.packed()?;
        if db.replace_packed(packed)? {
            return Ok(true);
        }
    }
    db.tidy_store()
}

#[derive(Debug, PartialEq)]
struct Told {
    history: Vec<Action>,
    of_page: Vec<Action>,
    older: Vec<Action>,
    named: Vec<Action>,
    targeting: Vec<Action>,
    text: String,
}

fn told(mut sql: Sqlite, page: &PageId, block: &BlockId) -> Told {
    let documents = [Document::Page(page.clone())];
    let history = sql.history(None, usize::MAX).unwrap();
    let ids: Vec<ActionId> = history.iter().map(|action| action.id.clone()).collect();
    let middle = &ids[ids.len() / 2 + 3];
    let named: Vec<ActionId> = ids.iter().step_by(7).cloned().collect();
    assert_eq!(
        sql.action(middle).unwrap().as_ref(),
        Some(&history[ids.len() / 2 + 3])
    );
    Told {
        of_page: sql.history_of(&documents, None, usize::MAX).unwrap(),
        older: sql.history_of(&documents, Some(middle), 40).unwrap(),
        named: sql.actions(&named).unwrap(),
        targeting: sql.targeting(&ids).unwrap(),
        history,
        text: Replica::open(sql)
            .unwrap()
            .section(page, block)
            .unwrap()
            .unwrap()[0]
            .text()
            .to_owned(),
    }
}

pub fn count(sql: &str) -> i64 {
    keyed().query_row(sql, [], |row| row.get(0)).unwrap()
}

#[test]
fn a_stop_at_any_step_of_tidying_leaves_the_same_history_and_text() {
    let (page, block) = typed(800);
    let copied = || {
        let copy = path().with_extension("stopped.db");
        for (from, to) in [
            (path(), copy.clone()),
            (
                path().with_extension("db-wal"),
                copy.with_extension("db-wal"),
            ),
        ] {
            fs::copy(from, to).unwrap();
        }
        told(Sqlite::open(&copy, &KEY).unwrap(), &page, &block)
    };
    let mut db = reopen();
    let mut steps = 0;
    loop {
        apply(&mut db, edit(&page, &block, 1, 0, "y"));
        db.undo(&owner()).unwrap().unwrap();
        let before = copied();
        if !step(&mut db).unwrap() {
            break;
        }
        steps += 1;
        assert_eq!(copied(), before, "step {steps}");
        db = Replica::open(db.into_store()).unwrap();
    }
    drop(db);
    assert!(count("SELECT count(*) FROM packs") >= 2);
    assert!(steps >= 3, "{steps}");
}

#[test]
fn a_step_of_tidying_that_fails_changes_nothing_and_goes_on_later() {
    let (page, block) = typed(900);
    let before = told(store(), &page, &block);
    for stop in [
        "DELETE ON chunks",
        "INSERT ON chunks",
        "INSERT ON packs",
        "INSERT ON packed_actions",
        "INSERT ON documents",
        "INSERT ON packed_documents",
        "DELETE ON action_documents",
        "DELETE ON actions",
    ] {
        keyed()
            .execute_batch(&format!(
                "CREATE TRIGGER stop BEFORE {stop} BEGIN SELECT RAISE(ABORT, 'stopped'); END"
            ))
            .unwrap();
        let mut db = reopen();
        while step(&mut db) == Ok(true) {}
        assert!(step(&mut db).is_err(), "{stop}");
        drop(db);
        keyed().execute_batch("DROP TRIGGER stop").unwrap();
        assert_eq!(told(store(), &page, &block), before, "{stop}");
        if stop.ends_with("chunks") {
            continue;
        }
        assert_eq!(count("SELECT count(*) FROM packs"), 0, "{stop}");
    }
    let mut db = reopen();
    while step(&mut db).unwrap() {}
    drop(db);
    assert!(count("SELECT count(*) FROM packs") > 0);
    assert_eq!(told(store(), &page, &block), before);
}

#[test]
fn a_tidied_workspace_takes_less_space() {
    typed(1_500);
    store().clear_log().unwrap();
    let before = fs::metadata(path()).unwrap().len();
    let mut db = reopen();
    let mut steps = 0;
    while step(&mut db).unwrap() {
        steps += 1;
    }
    db.into_store().clear_log().unwrap();
    let after = fs::metadata(path()).unwrap().len();
    let packed = count("SELECT count(*) FROM packed_actions");
    let bytes = count("SELECT sum(length(records)) FROM packs");
    assert!(packed >= 1_024, "{packed}");
    assert!(bytes < 200 * packed, "{bytes} bytes for {packed} Actions");
    let given_back = (before - after) / 4_096;
    let expected = 2 * (1 + 1_500 / 128 + given_back / 128 + 2);
    assert!(
        steps <= expected,
        "{steps} steps to give back {given_back} pages"
    );
    assert!(after * 5 < before * 3, "{before} bytes became {after}");
}

#[test]
fn a_workspace_of_an_older_liquid_opens_and_is_given_back_its_space() {
    let (page, block) = typed(1_100);
    let before = told(store(), &page, &block);
    keyed()
        .execute_batch(
            "DROP TABLE packs; DROP TABLE packed_actions; DROP TABLE documents;
             DROP TABLE packed_documents; PRAGMA user_version = 6;
             PRAGMA auto_vacuum = NONE; VACUUM;",
        )
        .unwrap();
    assert_eq!(count("PRAGMA auto_vacuum"), 0);
    let large = fs::metadata(path()).unwrap().len();
    let mut db = reopen();
    while step(&mut db).unwrap() {}
    drop(db);
    drop(reopen());
    assert_eq!(count("PRAGMA auto_vacuum"), 2);
    assert!(fs::metadata(path()).unwrap().len() * 3 < large * 2);
    assert_eq!(told(store(), &page, &block), before);
}

#[test]
fn purge_leaves_no_text_in_packed_history() {
    let mut db = create(&path());
    let page = page(&mut db);
    let block = section(&mut db, &page);
    for _ in 0..450 {
        apply(&mut db, edit(&page, &block, 1, 0, "redacted"));
        apply(&mut db, edit(&page, &block, 1, 8, ""));
    }
    while step(&mut db).unwrap() {}
    let packed = |sql: &str| -> Vec<Vec<u8>> {
        let db = keyed();
        let mut rows = db.prepare(sql).unwrap();
        let rows = rows.query_map([], |row| row.get(0)).unwrap();
        rows.map(Result::unwrap).collect()
    };
    let texts = || -> String {
        let packs = packed("SELECT records FROM packs");
        let read = |bytes: Vec<u8>| {
            let mut text = String::new();
            ZlibDecoder::new(&bytes[..])
                .read_to_string(&mut text)
                .unwrap();
            text
        };
        packs.into_iter().map(read).collect()
    };
    drop(db);
    assert!(texts().contains(page.as_str()));
    let told = store().history(None, usize::MAX).unwrap().len();
    let mut db = reopen();
    db.purge(&owner(), &Purge::Page(page.clone())).unwrap();
    drop(db);
    assert!(!texts().is_empty());
    assert!(!texts().contains("redacted"));
    assert_eq!(store().history(None, usize::MAX).unwrap().len(), told + 1);
}

#[test]
fn an_action_of_a_newer_liquid_is_never_packed_and_still_refuses_a_purge() {
    let (page, _) = typed(900);
    keyed()
        .execute_batch(
            r#"UPDATE actions SET record = json_set(record, '$.operation', json('{"Newer":{}}'))
               WHERE seq = 50;"#,
        )
        .unwrap();
    let mut db = reopen();
    while step(&mut db).unwrap() {}
    drop(db);
    assert_eq!(count("SELECT min(seq) FROM actions"), 50);
    let refused = reopen().purge(&owner(), &Purge::Page(page));
    assert!(matches!(refused, Err(Error::Storage(_))));
}
