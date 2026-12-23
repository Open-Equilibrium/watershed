#![allow(clippy::unwrap_used)]
mod common;

use common::{KEY, Replica, apply, create, edit, owner, page, section};
use liquid_core::{
    AgentProfileId, AttachmentId, BlockId, Created, Document, Error, Found, IndexMatch, KeptKind,
    MAX_KEPT_ROWS, MarkdownFile, MemoryStore, Mutation, Operation, Origin, PageId, Place, Purge,
    Request, SourceId, Store, Template, Write,
};
use liquid_storage::Sqlite;
use rusqlite::Connection;
use std::{fs, path::PathBuf};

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
    assert!(
        matches!(Sqlite::open(&path(), &KEY), Err(Error::Storage(e)) if e.contains("holds this replica"))
    );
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
    assert_eq!(sql.text_entries().unwrap()[0].1.as_ref(), Some(&p));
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
    assert!(matches!(
        Sqlite::open(&path(), &[8; 32]),
        Err(Error::Storage(_))
    ));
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
    what_is_kept_is_refused_at_the_limit_and_never_dropped(&mut MemoryStore::default());
    what_is_kept_is_refused_at_the_limit_and_never_dropped(&mut store());
    assert_eq!(store().kept_under(KeptKind::Start, "").unwrap().len(), 1);
}

#[test]
fn upgrades_deduplicate_parts_and_reclaim_unfinished_uploads() {
    drop(store());
    keyed().execute_batch("DROP TABLE parts; DROP TABLE attachments; DROP TABLE action_documents; DROP TABLE reviews; PRAGMA user_version=1").unwrap();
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
    assert_eq!(store().part(&id, 0).unwrap().unwrap(), b"tram");
    assert_eq!(store().attachment_size(&id).unwrap(), Some(4));
    let count: i64 = keyed()
        .query_row("SELECT count(*) FROM parts", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 1);
}

#[test]
fn an_index_without_the_tables_of_row_pages_is_built_again() {
    let mut db = create(&path());
    page(&mut db);
    let area = db.areas().unwrap().remove(0).id;
    let add = Mutation::CreateTable {
        area,
        name: "Costs".into(),
        id: None,
    };
    let Some(Created::Table(table)) = apply(&mut db, add).created else {
        panic!("a Table")
    };
    let add = Mutation::AddRow {
        block: table.clone(),
        place: Place::Last,
        cells: Vec::new(),
    };
    let Some(Created::Row(row)) = apply(&mut db, add).created else {
        panic!("a Row")
    };
    let note = db.row_page(&table, &row).unwrap();
    let text = section(&mut db, &note);
    apply(&mut db, edit(&note, &text, 1, 0, "budget"));
    drop(db);
    keyed()
        .execute_batch(
            "DROP TABLE search; DELETE FROM search_rows; UPDATE search_version SET version = 6;
             CREATE VIRTUAL TABLE search USING fts5(found UNINDEXED, id UNINDEXED, page UNINDEXED,
                 text, tokenize = 'unicode61 remove_diacritics 2');
             INSERT INTO search (found, id, page, text) VALUES ('text', 'old#0', '', 'budget');
             INSERT INTO search_rows (found, id, row) VALUES ('text', 'old#0', last_insert_rowid());",
        )
        .unwrap();
    let mut store = reopen().into_store();
    let hits = store.matched(&["budg".into()], Found::Text, 9).unwrap();
    let expected = IndexMatch {
        id: text.to_string(),
        page: Some(note),
        table: Some(table),
    };
    assert_eq!(hits, [expected]);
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
        attachment,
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
fn upgrade_skips_unknown_actions_but_destructive_operations_refuse() {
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
    keyed()
        .execute_batch("DROP TABLE action_documents; PRAGMA user_version=2")
        .unwrap();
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
fn pending_reviews_survive_reopen_and_migration() {
    let mut db = create(&path());
    let p = page(&mut db);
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
    apply(&mut db, grant);
    let actor = db
        .agent_actor("desk", thread, Some(&profile), &mut Vec::new())
        .unwrap();
    let [kept, left, reverted, restored] = ["A", "B", "C", "D"].map(|text| {
        let block = section(&mut db, &p);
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
    drop(db);
    for upgrade in [false, true] {
        if upgrade {
            keyed()
                .execute_batch("DROP TABLE reviews; PRAGMA user_version=4")
                .unwrap();
        }
        let pending = reopen().to_review().unwrap();
        assert_eq!(pending.len(), 2);
        assert_eq!(pending[0].action, restored);
        assert_eq!(pending[1].action, left);
    }
}

#[test]
fn a_read_through_host_survives_a_reopen_until_it_is_cleared_or_its_source_is_removed() {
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
fn the_history_of_more_documents_than_a_statement_takes_is_read() {
    let mut db = create(&path());
    let p = page(&mut db);
    section(&mut db, &p);
    let mut sql = db.into_store();
    let gone = (0..40_000).map(|at| PageId::parse(&format!("{at:032x}")).unwrap());
    let documents: Vec<Document> = gone.chain([p]).map(Document::Page).collect();
    assert_eq!(sql.history_of(&documents, None, 10).unwrap().len(), 2);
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
