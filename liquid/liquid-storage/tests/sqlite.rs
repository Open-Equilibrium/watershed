#![allow(clippy::unwrap_used)]
mod common;
mod search;
mod tidy;

use common::{KEY, Replica, apply, create, edit, owner, page, section};
use liquid_core::{
    Action, ActionId, Actor, AgentProfileId, AttachmentId, BlockId, Created, Document, EntryQuery,
    Error, Found, KeptKind, MAX_KEPT_ROWS, MarkdownFile, MemoryStore, Mutation, Operation, Origin,
    PageId, Purge, Request, ReviewState, SourceId, Store, Template, Unopened, Write,
};
use liquid_storage::Sqlite;
use rusqlite::Connection;
use std::{
    fs,
    path::{Path, PathBuf},
};

fn path() -> PathBuf {
    let home = PathBuf::from(std::env::var_os("WATERSHED_TEST_USER_HOME").unwrap());
    home.join(std::thread::current().name().unwrap())
        .with_extension("db")
}

fn store() -> Sqlite {
    Sqlite::open(&path(), &KEY).unwrap()
}

fn reopen() -> Replica {
    Replica::open(store()).unwrap()
}

fn keyed() -> Connection {
    let db = Connection::open(path()).unwrap();
    let hex = "07".repeat(32);
    db.execute_batch(&format!(r#"PRAGMA key = "x'{hex}'";"#))
        .unwrap();
    db
}

#[test]
fn openssl_file_is_readable_and_intact() {
    fs::copy("tests/fixtures/openssl-written.db", path()).unwrap();
    let db = keyed();
    let text: String = db.query_row("SELECT v FROM t", [], |r| r.get(0)).unwrap();
    assert_eq!(text, "written by the OpenSSL build");
    assert!(
        !db.prepare("PRAGMA cipher_integrity_check")
            .unwrap()
            .exists([])
            .unwrap()
    );
}

#[test]
fn only_one_session_can_hold_the_replica() {
    let first = store();
    let held = Sqlite::open(&path(), &KEY).err();
    assert_eq!(held, Some(Error::Unopened(Unopened::Held)));
    drop(first);
    drop(store());
}

#[test]
fn encrypted_replica_is_searchable_after_compaction() {
    let mut db = create(&path());
    let p = page(&mut db);
    let b = section(&mut db, &p);
    for i in 1..=1000 {
        apply(&mut db, edit(&p, &b, i, 0, "x"));
    }
    apply(&mut db, edit(&p, &b, 1001, 0, " Porto by train"));
    let mut sql = db.into_store();
    sql.remember("recent", Some("p"), 1).unwrap();
    assert_eq!(
        sql.remembered_under("rec").unwrap(),
        [("recent".into(), "p".into())]
    );
    assert!(sql.remembered_under("p").unwrap().is_empty());
    sql.remember("cut\0short", Some("q"), 9).unwrap();
    for prefix in ["cut", "cut\0", "cut\0short"] {
        assert_eq!(sql.remembered_under(prefix).unwrap().len(), 1, "{prefix:?}");
    }
    let several = ["one", "two"].map(|key| liquid_core::Write::Remember {
        key: key.into(),
        value: Some(key.into()),
    });
    sql.migrate(&several).unwrap();
    assert_eq!(sql.remembered("two").unwrap().as_deref(), Some("two"));
    assert_eq!(sql.index_version().unwrap(), liquid_core::INDEX_VERSION);
    assert_eq!(sql.indexed_of(Found::Text).unwrap()[0].1.as_ref(), Some(&p));
    let row = |id: &str| liquid_core::IndexWrite {
        found: Found::Row,
        id: id.into(),
        entry: Some(liquid_core::IndexEntry {
            page: None,
            table: None,
            text: id.into(),
        }),
    };
    sql.index(&["a/0", "a/f", "ab/0", "b/0"].map(row), None)
        .unwrap();
    for (id, held) in [
        ("a/", vec!["a/0", "a/f"]),
        ("a/0", vec!["a/0"]),
        ("a", vec![]),
    ] {
        let found = sql.indexed(Found::Row, id).unwrap().into_iter();
        assert_eq!(found.map(|(id, _)| id).collect::<Vec<_>>(), held, "{id}");
    }
    let wal = fs::read(path().with_extension("db-wal")).unwrap();
    assert!(!wal.is_empty());
    drop(sql);
    let file = fs::read(path()).unwrap();
    assert!(!file.starts_with(b"SQLite format 3"));
    for bytes in [file, wal] {
        for plain in [&b"Lisbon"[..], b"Porto", b"observer"] {
            assert!(!bytes.windows(plain.len()).any(|w| w == plain));
        }
    }
    let refused = Sqlite::open(&path(), &[8; 32]).err();
    assert_eq!(refused, Some(Error::Unopened(Unopened::WrongKey)));
    let copy = path().with_extension("copy");
    Sqlite::snapshot(&path(), &KEY, &copy).unwrap();
    assert!(Sqlite::open(&copy, &[8; 32]).is_err());
    let mut snapshot = Replica::open(Sqlite::open(&copy, &KEY).unwrap()).unwrap();
    let area = snapshot.areas().unwrap().remove(0).id;
    assert_eq!(snapshot.pages(&area).unwrap()[0].id, p);
    assert!(store().chunks(&Document::Page(p.clone())).unwrap().len() < 1000);
    let mut db = reopen();
    let text = db.section(&p, &b).unwrap().unwrap()[0].text();
    assert_eq!(text, format!("{} Porto by train", "x".repeat(1000)));
    assert_eq!(
        db.search("port tra", Found::Text, 10).unwrap()[0].id,
        b.as_str()
    );
    assert_eq!(
        db.search("lisb", Found::Page, 10).unwrap()[0].text,
        "Lisbon"
    );
}

#[test]
fn a_file_that_is_refused_keeps_its_bytes_and_its_log() {
    let mut db = create(&path());
    page(&mut db);
    drop(db);
    let current: u32 = keyed()
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    for (version, why) in [
        (99, Unopened::Newer { version: 99 }),
        (1, Unopened::Older),
        (current - 1, Unopened::Older),
    ] {
        let session = keyed();
        session.execute_batch("PRAGMA journal_mode = WAL").unwrap();
        session
            .execute_batch(&format!(
                "PRAGMA user_version = {version}; PRAGMA wal_checkpoint(TRUNCATE);
                 CREATE TABLE IF NOT EXISTS logged (at); INSERT INTO logged VALUES (1);"
            ))
            .unwrap();
        for log in ["full", "empty", "none"] {
            let copy = path().with_extension(format!("{version}-{log}"));
            let named = |end| PathBuf::from(format!("{}{end}", copy.display()));
            fs::copy(path(), &copy).unwrap();
            let written = fs::read(path().with_extension("db-wal")).unwrap();
            assert!(!written.is_empty());
            match log {
                "full" => fs::write(named("-wal"), &written).unwrap(),
                "empty" => fs::write(named("-wal"), b"").unwrap(),
                _ => {}
            }
            let bytes = || ["", "-wal", "-shm"].map(|end| fs::read(named(end)).ok());
            let before = bytes();
            for (key, why) in [(KEY, why), ([8; 32], Unopened::WrongKey)] {
                let refused = Sqlite::open(&copy, &key).err();
                assert_eq!(refused, Some(Error::Unopened(why)), "{version}, {log} log");
                assert!(
                    bytes() == before,
                    "{version}, {log} log: {why:?} changed it"
                );
            }
        }
    }
}

fn copy_of_the_files(name: &str) -> Sqlite {
    let copy = path().with_extension(name);
    for end in ["", "-wal"] {
        let named = |path: &Path| PathBuf::from(format!("{}{end}", path.display()));
        fs::copy(named(&path()), named(&copy)).unwrap();
    }
    Sqlite::open(&copy, &KEY).unwrap()
}

#[test]
fn a_file_that_lost_its_workspace_is_refused_and_stays_as_it_was() {
    let mut db = create(&path());
    page(&mut db);
    let mut sql = db.into_store();
    let document = Document::Workspace;
    sql.migrate(&[Write::Remove { document }]).unwrap();
    let named = |file: &Path, end| PathBuf::from(format!("{}{end}", file.display()));
    let logged = path().with_extension("logged");
    for end in ["", "-wal"] {
        fs::copy(named(&path(), end), named(&logged, end)).unwrap();
    }
    drop(sql);
    let one_value = path().with_extension("one-value");
    let mut sql = Sqlite::open(&one_value, &KEY).unwrap();
    sql.remember("recent", Some("p"), 1).unwrap();
    drop(sql);
    let cut = path().with_extension("cut");
    fs::write(&cut, &fs::read(&one_value).unwrap()[..1]).unwrap();
    for file in [path(), logged, one_value, cut] {
        let bytes = || ["", "-wal"].map(|end| fs::read(named(&file, end)).unwrap_or_default());
        let before = bytes();
        let refused = Sqlite::open(&file, &KEY).err();
        assert_eq!(refused, Some(Error::Unopened(Unopened::WrongKey)));
        assert!(bytes() == before, "{} changed", file.display());
    }
}

#[test]
fn a_file_made_without_its_workspace_yet_still_takes_one() {
    keyed().execute_batch("PRAGMA journal_mode = WAL").unwrap();
    drop(store());
    drop(create(&path()));
    assert!(reopen().areas().unwrap().is_empty());
}

#[test]
fn a_very_large_change_is_saved_whole_and_loses_no_edit() {
    let mut db = create(&path());
    let p = page(&mut db);
    let b = section(&mut db, &p);
    let document = Document::Page(p.clone());
    let small = "s".repeat(5_000);
    let large = "L".repeat(10_000);
    let shown = |db: &mut Replica| db.section(&p, &b).unwrap().unwrap()[0].text();
    let saved = |sql: &mut Sqlite| sql.chunks(&document).unwrap().len();
    apply(&mut db, edit(&p, &b, 1, 0, &small));
    let mut sql = db.into_store();
    let before = saved(&mut sql);
    assert!(before > 1);

    let mut other = Replica::open(copy_of_the_files("other")).unwrap();
    apply(&mut other, edit(&p, &b, 1, 0, "elsewhere "));
    let chunk = other.into_store().chunks(&document).unwrap().pop().unwrap();

    drop(sql);
    keyed()
        .execute_batch(
            "CREATE TRIGGER stop AFTER INSERT ON actions
             BEGIN SELECT RAISE(ROLLBACK, 'stopped'); END",
        )
        .unwrap();
    let mut db = reopen();
    let paste = || Request {
        actor: owner(),
        origin: Origin::Ui,
        mutation: edit(&p, &b, 5_001, 0, &large),
    };
    let refused = db.apply(paste());
    assert!(matches!(refused, Err(Error::Storage(e)) if e.contains("stopped")));
    assert_eq!(shown(&mut db), small);
    let mut sql = db.into_store();
    assert_eq!(saved(&mut sql), before);
    drop(sql);
    keyed().execute_batch("DROP TRIGGER stop").unwrap();
    let mut db = reopen();
    assert_eq!(shown(&mut db), small);

    db.apply(paste()).unwrap();
    let mut stopped = copy_of_the_files("stopped");
    assert_eq!(saved(&mut stopped), 1);
    let mut stopped = Replica::open(stopped).unwrap();
    assert_eq!(shown(&mut stopped), format!("{small}{large}"));

    apply(&mut db, edit(&p, &b, 15_001, 0, " end"));
    let mut sql = db.into_store();
    assert_eq!(saved(&mut sql), 2);
    sql.migrate(&[Write::Append {
        document: document.clone(),
        chunk,
    }])
    .unwrap();
    drop(sql);
    let mut db = reopen();
    assert_eq!(shown(&mut db), format!("elsewhere {small}{large} end"));
    db.undo(&owner()).unwrap().unwrap();
    let undone = shown(&mut db);
    let whole_edits = [String::new(), small.clone(), format!("{small}{large}")];
    let left = undone.strip_prefix("elsewhere ").unwrap();
    assert!(whole_edits.iter().any(|kept| kept == left));
    db.redo(&owner()).unwrap().unwrap();
    let again = shown(&mut db);
    assert!(again.contains("elsewhere "));
    assert!(again.replace("elsewhere ", "") == format!("{small}{large} end"));
}

fn keep(kind: KeptKind, id: impl ToString, value: Option<&str>) -> Write {
    Write::Keep {
        kind,
        id: id.to_string(),
        value: value.map(str::to_owned),
    }
}

fn what_is_kept_is_refused_at_the_limit_and_never_dropped(store: &mut impl Store) {
    let (start, assigned) = (KeptKind::Start, KeptKind::Assigned);
    let first = ["b", "a"].map(|id| keep(start, id, Some("asked")));
    store.migrate(&first).unwrap();
    store.migrate(&[keep(start, "b", Some("sent"))]).unwrap();
    let pair = |id: &str, value: &str| (id.to_owned(), value.to_owned());
    let waiting = [pair("b", "sent"), pair("a", "asked")];
    assert_eq!(store.kept_under(start, "").unwrap(), waiting);
    assert_eq!(store.kept(start, "b").unwrap().as_deref(), Some("sent"));
    assert_eq!(store.kept(assigned, "b").unwrap(), None);
    assert_eq!(store.kept_under(start, "a").unwrap(), waiting[1..]);
    let under = [(start, "a"), (start, ""), (start, "c"), (assigned, "")];
    let under = under.map(|(kind, prefix)| store.keeps_under(kind, prefix).unwrap());
    assert_eq!(under, [true, true, false, false]);

    let fill: Vec<Write> = (2..MAX_KEPT_ROWS)
        .map(|n| keep(assigned, n, Some("done")))
        .collect();
    store.migrate(&fill).unwrap();
    let document = Document::Table(BlockId::new().unwrap());
    let chunk = b"changed".to_vec();
    let with_a_document = [
        Write::Append {
            document: document.clone(),
            chunk,
        },
        keep(start, "c", Some("asked")),
        keep(KeptKind::Armed, "c", Some("print")),
    ];
    let refused = store.migrate(&with_a_document);
    assert!(matches!(refused, Err(Error::Refused(_))), "{refused:?}");
    assert!(store.chunks(&document).unwrap().is_empty());
    assert_eq!(store.kept_under(start, "").unwrap(), waiting);

    assert_eq!(store.kept(KeptKind::Armed, "c").unwrap(), None);
    let apart = keep(KeptKind::Armed, "a", Some("print"));
    store.migrate(&[apart]).unwrap();

    let settled = [keep(assigned, "b", Some("done")), keep(start, "b", None)];
    store.migrate(&settled).unwrap();
    assert_eq!(store.kept_under(start, "").unwrap(), waiting[1..]);
    assert_eq!(
        store.kept_under(assigned, "").unwrap().len(),
        MAX_KEPT_ROWS - 1
    );
    store.migrate(&[keep(start, "a", None)]).unwrap();
    store.migrate(&with_a_document).unwrap();
    assert_eq!(store.chunks(&document).unwrap().len(), 1);
    store.remember("draft", Some("held"), 1).unwrap();
    store.remember("tab", Some("held"), 1).unwrap();
    assert_eq!(store.remembered_under("").unwrap().len(), 1);
    assert_eq!(store.kept_under(start, "").unwrap(), [pair("c", "asked")]);
}

#[test]
fn both_stores_refuse_to_keep_more_than_the_limit_and_drop_nothing() {
    drop(create(&path()));
    what_is_kept_is_refused_at_the_limit_and_never_dropped(&mut MemoryStore::default());
    what_is_kept_is_refused_at_the_limit_and_never_dropped(&mut store());
    assert_eq!(store().kept_under(KeptKind::Start, "").unwrap().len(), 1);
}

#[test]
fn text_typed_before_a_crash_is_one_action_after_it() {
    let mut db = create(&path());
    let p = page(&mut db);
    let b = section(&mut db, &p);
    let before = db.history(None, 100).unwrap();
    let mut typed = Vec::new();
    for (n, key) in ["a", "b", "🙂", "c"].into_iter().enumerate() {
        let at = [1, 2, 3, 5][n];
        let request = Request {
            actor: owner(),
            origin: Origin::Ui,
            mutation: edit(&p, &b, at, 0, key),
        };
        typed.push(db.type_into(request).unwrap().action);
    }
    let copy = copy_of_the_files("crash");
    drop(db);
    let mut db = Replica::open(copy).unwrap();
    assert_eq!(db.section(&p, &b).unwrap().unwrap()[0].text(), "ab🙂c");
    let crashed = db.history(None, 100).unwrap();
    let mut db = reopen();
    assert_eq!(db.section(&p, &b).unwrap().unwrap()[0].text(), "ab🙂c");
    let now = db.history(None, 100).unwrap();
    assert_eq!(now[0].id, typed[3]);
    assert_eq!(now[1..], before, "all keys are one Action");
    let told = |all: &[Action]| -> Vec<_> {
        let one = |one: &Action| (one.id.clone(), one.at, one.operation.clone());
        all.iter().map(one).collect()
    };
    assert_eq!(told(&crashed), told(&now), "as a copy of the open files");
    drop(db);
    assert_eq!(store().kept(KeptKind::Typing, "section").unwrap(), None);
    assert_eq!(reopen().history(None, 100).unwrap(), now);
}

#[test]
fn an_opened_replica_deduplicates_parts_and_reclaims_unfinished_uploads() {
    drop(create(&path()));
    let mut db = store();
    let id = AttachmentId::parse(&"a".repeat(64)).unwrap();
    for upload in ["first", "copy"] {
        db.put_part(upload, 0, b"tram").unwrap();
        db.finish_upload(upload, &id, 4, 1).unwrap();
    }
    db.finish_upload("first", &id, 4, 1).unwrap();
    db.discard_upload("first").unwrap();
    db.put_part("gap", 1, b"x").unwrap();
    assert!(db.finish_upload("gap", &id, 1, 1).is_err());
    assert!(db.put_part("wrap", u64::MAX, b"x").is_err());
    drop(db);
    let mut db = store();
    while db.tidy().unwrap() {}
    assert_eq!(db.part(&id, 0).unwrap().unwrap(), b"tram");
    assert_eq!(db.attachment_size(&id).unwrap(), Some(4));
    drop(db);
    let count: i64 = keyed()
        .query_row("SELECT count(*) FROM parts", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 1);
}

#[test]
fn purge_removes_text_history_index_and_attachment_bytes() {
    let mut db = create(&path());
    let p = page(&mut db);
    let b = section(&mut db, &p);
    let typed = apply(&mut db, edit(&p, &b, 1, 0, "redacted")).action;
    apply(&mut db, edit(&p, &b, 1, 8, "visible"));
    let mut upload = db.begin_upload(&owner(), 4).unwrap();
    db.upload(&mut upload, b"file").unwrap();
    let attachment = db.finish_upload(upload).unwrap().id;
    let page = p.clone();
    let media = Mutation::AddMediaBlock {
        id: None,
        page,
        after: None,
        name: "r.pdf".into(),
        media_type: "application/pdf".into(),
        attachment: attachment.clone(),
    };
    let Some(Created::Block { view, .. }) = apply(&mut db, media).created else {
        panic!()
    };
    apply(
        &mut db,
        Mutation::RemoveView {
            page: p.clone(),
            view,
        },
    );
    db.purge(&owner(), &Purge::Page(p.clone())).unwrap();
    assert_eq!(
        fs::metadata(path().with_extension("db-wal")).map_or(0, |m| m.len()),
        0
    );
    assert_eq!(db.attachment_part(&attachment, 0).unwrap(), None);
    while db.tidy_store().unwrap() {}
    drop(db);
    let latest = store()
        .history_of(&[Document::Page(p.clone())], None, 1)
        .unwrap();
    assert!(matches!(latest[0].operation, Operation::Purge { .. }));
    let mut db = reopen();
    assert_eq!(db.section(&p, &b).unwrap().unwrap()[0].text(), "visible");
    assert_eq!(db.revert(&owner(), &[typed]).unwrap_err(), Error::Purged);
    drop(db);
    for query in [
        "SELECT 1 FROM chunks WHERE instr(bytes, CAST('redacted' AS BLOB)) > 0",
        "SELECT 1 FROM search_data WHERE instr(block, CAST('redacted' AS BLOB)) > 0",
        "SELECT 1 FROM actions WHERE instr(record,'redacted') > 0",
        "SELECT 1 FROM attachments",
        "SELECT 1 FROM parts",
    ] {
        assert!(
            !keyed().prepare(query).unwrap().exists([]).unwrap(),
            "{query}"
        );
    }
}

#[test]
fn history_skips_unknown_actions_but_destructive_operations_refuse() {
    let mut db = create(&path());
    let p = page(&mut db);
    let b = section(&mut db, &p);
    let before = db.history(None, 1).unwrap().remove(0).id;
    let typed = apply(&mut db, edit(&p, &b, 1, 0, "text")).action;
    apply(&mut db, edit(&p, &b, 1, 0, "unknown"));
    drop(db);
    keyed()
        .execute_batch(
            r#"UPDATE actions SET record=json_set(record,'$.operation',json('{"Newer":{}}'))
        WHERE seq=(SELECT max(seq) FROM actions);"#,
        )
        .unwrap();
    assert!(matches!(
        reopen().purge(&owner(), &Purge::Page(p.clone())),
        Err(Error::Storage(_))
    ));
    let actions = store()
        .history_of(&[Document::Page(p.clone())], None, 100)
        .unwrap();
    assert_eq!(actions[0].id, typed);
    let mut db = reopen();
    assert!(matches!(db.undo(&owner()), Err(Error::Storage(_))));
    assert!(matches!(
        db.revert(&owner(), &[typed]),
        Err(Error::Storage(_))
    ));
    assert!(matches!(
        db.restore(&owner(), &p, &before),
        Err(Error::Storage(_))
    ));
    assert!(matches!(
        db.purge(&owner(), &Purge::Page(p.clone())),
        Err(Error::Storage(_))
    ));
    drop(db);
    assert_eq!(
        reopen().section(&p, &b).unwrap().unwrap()[0].text(),
        "unknowntext"
    );
}

#[test]
fn what_was_settled_before_its_content_was_named_stays_in_history() {
    let mut db = create(&path());
    let p = page(&mut db);
    let b = section(&mut db, &p);
    let settled = apply(&mut db, edit(&p, &b, 1, 0, "text")).action;
    drop(db);
    for operation in [
        r#"{"Mutation":{"DiscardAppDraft":{"page":"p","block":"b"}}}"#,
        r#"{"Mutation":{"ApplyAppDraft":{"page":"p","block":"b","number":2,"confirm":false}}}"#,
        r#"{"Mutation":{"RestoreAppVersion":{"page":"p","block":"b","number":1,"confirm":false}}}"#,
    ] {
        let write = "UPDATE actions SET record = json_set(record, '$.operation', json(?1))
                     WHERE seq = (SELECT max(seq) FROM actions)";
        keyed().execute(write, [operation]).unwrap();
        assert_eq!(store().history(None, 1).unwrap()[0].id, settled);
    }
    reopen().purge(&owner(), &Purge::Page(p)).unwrap();
}

fn scribe(db: &mut Replica) -> Actor {
    let thread = "thread-scribe";
    let profile = AgentProfileId::new("scribe");
    let grant = Mutation::AllowAgentGrant {
        host: "desk".into(),
        thread: thread.into(),
        profile: profile.clone(),
        role: Template::CanManage.id(),
        area: None,
        expires: None,
    };
    apply(db, grant);
    db.agent_actor("desk", thread, Some(&profile), &mut Vec::new())
        .unwrap()
}

#[test]
fn pending_reviews_survive_a_reopen() {
    let mut db = create(&path());
    let p = page(&mut db);
    let actor = scribe(&mut db);
    let mut last = None;
    let [kept, left, reverted, restored, twice] = ["A", "B", "C", "D", "E"].map(|text| {
        let block = section(&mut db, &p);
        last = Some(block.clone());
        db.apply(Request {
            actor: actor.clone(),
            origin: Origin::Cli,
            mutation: edit(&p, &block, 1, 0, text),
        })
        .unwrap()
        .action
    });
    db.keep(&owner(), &[kept]).unwrap();
    db.revert(&owner(), &[reverted]).unwrap();
    db.revert(&owner(), std::slice::from_ref(&restored))
        .unwrap();
    db.undo(&owner()).unwrap().unwrap();
    let revert = |db: &mut Replica, id: &ActionId| {
        db.revert(&owner(), std::slice::from_ref(id))
            .unwrap()
            .action
    };
    let gone = revert(&mut db, &twice);
    revert(&mut db, &gone);
    let undone = db.undo(&owner()).unwrap().unwrap().action;
    assert_eq!(db.to_review().unwrap().len(), 2);
    db.undo(&owner()).unwrap().unwrap();
    apply(&mut db, edit(&p, &last.unwrap(), 1, 1, ""));
    revert(&mut db, &undone);
    db.undo(&owner()).unwrap().unwrap();
    drop(db);
    let pending = reopen().to_review().unwrap();
    let pending: Vec<ActionId> = pending.into_iter().map(|kept| kept.action).collect();
    assert_eq!(pending, [&twice, &restored, &left].map(Clone::clone));
}

#[test]
fn the_history_tells_what_was_undone_and_kept_after_a_reopen() {
    let mut db = create(&path());
    let p = page(&mut db);
    let b = section(&mut db, &p);
    let [first, second] = ["A", "B"].map(|text| apply(&mut db, edit(&p, &b, 1, 0, text)).action);
    db.revert(&owner(), std::slice::from_ref(&second)).unwrap();
    db.revert(&owner(), std::slice::from_ref(&first)).unwrap();
    db.undo(&owner()).unwrap().unwrap();
    let scribe = scribe(&mut db);
    let edited = Request {
        actor: scribe,
        origin: Origin::Cli,
        mutation: edit(&p, &b, 1, 0, "C"),
    };
    let edited = db.apply(edited).unwrap().action;
    db.keep(&owner(), std::slice::from_ref(&edited)).unwrap();
    let query = EntryQuery {
        page: Some(p),
        actor: None,
        origin: None,
        before: None,
        block: None,
        agents: false,
        to_review: false,
        limit: 100,
    };
    let told = db.entries(&query).unwrap();
    let entry = |id: &ActionId| {
        let entry = told.entries.iter().find(|entry| entry.actions.contains(id));
        entry.unwrap()
    };
    assert_eq!([&first, &second].map(|id| entry(id).undone), [false, true]);
    assert_eq!(entry(&edited).review, Some(ReviewState::Kept(owner())));
    drop(db);
    assert_eq!(reopen().entries(&query).unwrap(), told);
}

#[test]
fn a_read_through_host_survives_a_reopen_until_it_is_cleared_or_its_source_is_removed() {
    drop(create(&path()));
    let source = SourceId::parse(&"c".repeat(32)).unwrap();
    assert_eq!(store().read_through(&source).unwrap(), None);
    store()
        .set_read_through(&source, Some("build-box"))
        .unwrap();
    let kept = store().read_through(&source).unwrap();
    assert_eq!(kept.as_deref(), Some("build-box"));
    store().set_read_through(&source, None).unwrap();
    assert_eq!(store().read_through(&source).unwrap(), None);
    store().set_read_through(&source, Some("other")).unwrap();
    store().locate(&source, "/home/benni/repo").unwrap();
    let kept = store().read_through(&source).unwrap();
    assert_eq!(kept.as_deref(), Some("other"));
    let path = store().source_path(&source).unwrap();
    assert_eq!(path.as_deref(), Some("/home/benni/repo"));
    let document = Document::Source(source.clone());
    store().migrate(&[Write::Remove { document }]).unwrap();
    assert_eq!(store().read_through(&source).unwrap(), None);
    assert_eq!(store().source_path(&source).unwrap(), None);
}

#[test]
fn text_an_undo_or_a_restore_brought_back_is_still_known_after_a_reopen() {
    let mut db = create(&path());
    let p = page(&mut db);
    let block = section(&mut db, &p);
    let shown = |db: &mut Replica| -> String {
        let paragraphs = db.section(&p, &block).unwrap().unwrap();
        paragraphs
            .iter()
            .map(|paragraph| paragraph.text())
            .collect()
    };
    let beside = |db: &mut Replica, at: usize, text: &str| {
        db.apply(Request {
            actor: owner(),
            origin: Origin::Cli,
            mutation: edit(&p, &block, at, 0, text),
        })
        .unwrap();
    };
    beside(&mut db, 1, "!");
    let one = apply(&mut db, edit(&p, &block, 1, 0, "one ")).action;
    beside(&mut db, 1, "?");
    let two = apply(&mut db, edit(&p, &block, 6, 0, "two ")).action;
    beside(&mut db, 11, ".");
    apply(&mut db, edit(&p, &block, 1, 5, ""));
    let whole = db.undo(&owner()).unwrap().unwrap().action;
    assert_eq!(shown(&mut db), "?one two !.");
    apply(&mut db, edit(&p, &block, 1, 11, ""));
    db.restore(&owner(), &p, &whole).unwrap();
    assert_eq!(shown(&mut db), "?one two !.");
    drop(db);
    let mut db = reopen();
    beside(&mut db, 12, "…");
    db.revert(&owner(), &[two]).unwrap();
    assert_eq!(shown(&mut db), "?one !.…");
    db.revert(&owner(), &[one]).unwrap();
    assert_eq!(shown(&mut db), "?!.…");
}

#[test]
fn the_history_of_more_documents_than_a_statement_takes_is_read() {
    let mut db = create(&path());
    let p = page(&mut db);
    section(&mut db, &p);
    let mut sql = db.into_store();
    let gone = (0..40_000).map(|at| PageId::parse(&format!("{at:032x}")).unwrap());
    let documents: Vec<Document> = gone.chain([p]).map(Document::Page).collect();
    assert_eq!(sql.history_of(&documents, None, 10).unwrap().len(), 2);
}

#[test]
fn the_newest_change_of_a_document_is_the_newest_that_can_be_read() {
    let mut db = create(&path());
    let p = page(&mut db);
    let b = section(&mut db, &p);
    let [typed, unknown, last] =
        ["text", "unknown", "last"].map(|text| apply(&mut db, edit(&p, &b, 1, 0, text)).action);
    drop(db);
    let newer = r#"UPDATE actions SET record=json_set(record,'$.operation',json('{"Newer":{}}'))
        WHERE id = ?1"#;
    keyed().execute(newer, [unknown.as_str()]).unwrap();
    let shown = Document::Page(p);
    let newest = store()
        .newest_of(std::slice::from_ref(&shown), &last)
        .unwrap();
    assert_eq!(newest.len(), 1);
    assert_eq!((&newest[0].0, &newest[0].1.id), (&shown, &typed));
}

fn found_beside(hidden: &str) -> String {
    let file = |path: &str, text: String| MarkdownFile {
        path: path.into(),
        text,
    };
    let long = format!("{}\n\n{}", "gold ".repeat(180), "silver ".repeat(130));
    let shown = vec![
        file("Mostly gold.md", "gold gold gold gold silver".into()),
        file(
            "Mostly silver.md",
            "silver silver silver gold and more".into(),
        ),
        file("Short.md", "gold and silver".into()),
        file("Long.md", long),
    ];
    let others = (0..60).map(|at| file(&format!("{at}.md"), hidden.repeat(1 + at)));
    let mut db = create(&path().with_extension(hidden.trim()));
    let areas = [("Shown", shown), ("Hidden", others.collect())].map(|(name, files)| {
        let area = Mutation::CreateArea {
            id: None,
            name: name.into(),
        };
        let Some(Created::Area(area)) = apply(&mut db, area).created else {
            panic!("an Area")
        };
        let import = Mutation::ImportMarkdown {
            roots: Vec::new(),
            area: area.clone(),
            parent: None,
            files,
            images: Vec::new(),
        };
        apply(&mut db, import);
        area
    });
    let profile = AgentProfileId::new("scribe");
    apply(
        &mut db,
        Mutation::SetAgentRole {
            agent: profile.clone(),
            role: Template::CanView.id(),
        },
    );
    apply(
        &mut db,
        Mutation::AllowAgentGrant {
            host: "desk".into(),
            thread: "t".into(),
            profile: profile.clone(),
            role: Template::CanView.id(),
            area: Some(areas[0].clone()),
            expires: None,
        },
    );
    let actor = db
        .agent_actor("desk", "t", Some(&profile), &mut Vec::new())
        .unwrap();
    let args = serde_json::json!({"search": "gold silver"});
    let (found, _) = db.cli(actor, "pages", args).unwrap();
    let pages = found["pages"].as_array().unwrap();
    assert_eq!(pages.len(), 4, "{found}");
    let shown = pages.iter().map(|page| (&page["title"], &page["text"]));
    format!("{:?}", shown.collect::<Vec<_>>())
}

#[test]
fn what_an_agent_may_not_read_changes_neither_the_order_nor_the_text_of_its_hits() {
    let beside_gold = found_beside("gold ");
    assert_eq!(beside_gold, found_beside("silver "));
    assert_eq!(beside_gold, found_beside("lead "));
}

#[test]
fn what_a_trial_wrote_is_kept_or_taken_back_as_a_whole() {
    drop(create(&path()));
    let mut store = store();
    let steps = |store: &mut Sqlite, value: &str| {
        store.remember("draft", Some(value), 10).unwrap();
        let kept = Write::Keep {
            kind: KeptKind::Start,
            id: "row".into(),
            value: Some(value.into()),
        };
        store.migrate(&[kept]).unwrap();
    };
    let held = |store: &mut Sqlite| {
        let draft = store.remembered("draft").unwrap();
        (draft, store.kept(KeptKind::Start, "row").unwrap())
    };
    let both = |value: &str| (Some(value.to_owned()), Some(value.to_owned()));
    store.begin_trial().unwrap();
    steps(&mut store, "first");
    assert_eq!(held(&mut store), both("first"));
    store.end_trial(false).unwrap();
    assert_eq!(held(&mut store), (None, None));
    store.begin_trial().unwrap();
    steps(&mut store, "second");
    store.end_trial(true).unwrap();
    drop(store);
    assert_eq!(held(&mut self::store()), both("second"));
}

#[test]
fn a_decomposed_word_at_a_chunk_border_is_found() {
    let mut db = create(&path());
    let p = page(&mut db);
    let mut missed = Vec::new();
    let words = [
        "Mu\u{308}ller",
        "pru\u{308}fungsordnung",
        "re\u{301}sume\u{301}",
        "don't_stop",
        "a.bakery@example.com",
    ];
    let asks = [
        "Mu\u{308}ller",
        "prüfungsordnung",
        "résumé",
        "don't_stop",
        "a.bakery@example.com",
    ];
    for (word, ask) in words.iter().zip(asks) {
        for shift in 0..6 {
            let mut text = "ab ".repeat(329);
            text.push_str(&"x".repeat(5 + shift));
            text.push(' ');
            text.push_str(word);
            text.push_str(" tail tail");
            let fresh = section(&mut db, &p);
            apply(&mut db, common::edit(&p, &fresh, 1, 0, &text));
            let hits = db.search(ask, Found::Text, 100).unwrap();
            if !hits.iter().any(|hit| hit.id == fresh.as_str()) {
                missed.push((ask, shift));
            }
        }
    }
    assert!(missed.is_empty(), "missed {missed:?}");
}

#[test]
fn observed_documents_follow_commits_undo_and_unrecorded_writes_only() {
    let mut db = create(&path());
    let p = page(&mut db);
    let b = section(&mut db, &p);
    let doc = Document::Page(p.clone());
    let read = std::collections::HashSet::from([doc.clone()]);
    let snapshot = db.storage().chunks(&doc).unwrap().concat();
    for step in 0..3 {
        let before = db.storage().chunks(&doc).unwrap();
        let [watch, later] = [(); 2].map(|()| db.storage().watch());
        match step {
            0 => {
                apply(&mut db, edit(&p, &b, 1, 0, "X"));
            }
            1 => {
                db.undo(&owner()).unwrap().unwrap();
            }
            _ => {
                let store = db.storage();
                let writes = [Write::Replace {
                    document: doc.clone(),
                    snapshot: snapshot.clone(),
                }];
                for keep in [false, true] {
                    store.begin_trial().unwrap();
                    store.migrate(&writes).unwrap();
                    assert!(!watch.overlaps(&read, false));
                    store.end_trial(keep).unwrap();
                    assert_eq!(watch.overlaps(&read, false), keep);
                }
            }
        }
        assert_ne!(before, db.storage().chunks(&doc).unwrap());
        assert!(watch.overlaps(&read, false) && later.overlaps(&read, false));
        assert!(!watch.overlaps(&Default::default(), false));
    }
}
