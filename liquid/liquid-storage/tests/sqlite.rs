#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use liquid_core::{
    ActionId, Actor, Binding, Content, Created, Document, Element, Error, Found, Frame, InkColor,
    Mutation, Operation, Origin, PageId, PersonId, Place, Purge, Request, SectionEdit, Shape,
    Store, Workspace,
};
use liquid_storage::Sqlite;

fn text(workspace: &mut Workspace<Sqlite>, page: &PageId, block: &liquid_core::BlockId) -> String {
    let paragraphs = workspace.section(page, block).unwrap().unwrap();
    let lines: Vec<String> = paragraphs
        .iter()
        .map(liquid_core::Paragraph::text)
        .collect();
    lines.join("\n")
}

const KEY: [u8; 32] = [7; 32];

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "liquid-storage-{name}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn db(&self) -> PathBuf {
        self.0.join("replica.db")
    }

    fn on_disk(&self) -> Vec<u8> {
        let mut bytes = std::fs::read(self.db()).unwrap();
        bytes.extend(std::fs::read(self.0.join("replica.db-wal")).unwrap_or_default());
        bytes
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn owner() -> Actor {
    Actor::Person(PersonId::new("benni"))
}

fn apply(workspace: &mut Workspace<Sqlite>, mutation: Mutation) -> Option<Created> {
    workspace
        .apply(Request {
            actor: owner(),
            origin: Origin::Ui,
            mutation,
        })
        .unwrap()
        .created
}

fn lisbon(path: &Path) -> (Workspace<Sqlite>, PageId, liquid_core::BlockId) {
    let store = Sqlite::open(path, &KEY).unwrap();
    let mut workspace = Workspace::create(PersonId::new("benni"), store).unwrap();
    let Some(Created::Area(area)) = apply(
        &mut workspace,
        Mutation::CreateArea {
            name: "Trips".into(),
        },
    ) else {
        panic!("an area")
    };
    let create = Mutation::CreatePage {
        area,
        parent: None,
        title: "Lisbon".into(),
    };
    let Some(Created::Page(page)) = apply(&mut workspace, create) else {
        panic!("a Page")
    };
    let add = Mutation::AddSection {
        page: page.clone(),
        after: None,
        text: "Five days in Lisbon".into(),
    };
    let Some(Created::Block { block, .. }) = apply(&mut workspace, add) else {
        panic!("a Block")
    };
    (workspace, page, block)
}

#[test]
fn an_acknowledged_write_is_there_after_a_reopen() {
    let scratch = Scratch::new("reopen");
    let (_, page, block) = lisbon(&scratch.db());

    let mut workspace = Workspace::open(Sqlite::open(&scratch.db(), &KEY).unwrap()).unwrap();
    let area = workspace.areas().unwrap().remove(0);
    assert_eq!(area.name, "Trips");
    assert_eq!(workspace.pages(&area.id).unwrap()[0].title, "Lisbon");
    let edit = Mutation::EditSection {
        page: page.clone(),
        block: block.clone(),
        edits: vec![SectionEdit::Splice {
            at: 1,
            delete: 0,
            insert: "Our ".into(),
        }],
    };
    apply(&mut workspace, edit);
    drop(workspace);

    let mut workspace = Workspace::open(Sqlite::open(&scratch.db(), &KEY).unwrap()).unwrap();
    assert_eq!(
        text(&mut workspace, &page, &block),
        "Our Five days in Lisbon"
    );
    let history = workspace.history(None, 10).unwrap();
    assert_eq!(history.len(), 5);
    assert!(matches!(
        history[0].operation,
        Operation::Mutation(Mutation::EditSection { .. })
    ));
    assert_eq!(history[4].operation, Operation::CreateWorkspace);
}

#[test]
fn history_reads_in_pages_newest_first() {
    let scratch = Scratch::new("history");
    lisbon(&scratch.db());
    let mut store = Sqlite::open(&scratch.db(), &KEY).unwrap();

    let newest = store.history(None, 2).unwrap();
    let older = store.history(Some(&newest[1].id), 10).unwrap();
    assert_eq!(newest.len(), 2);
    assert_eq!(older.len(), 2);
    assert_eq!(older[1].operation, Operation::CreateWorkspace);
    let mut elsewhere =
        Workspace::create(PersonId::new("benni"), liquid_core::MemoryStore::default()).unwrap();
    let foreign = elsewhere.history(None, 1).unwrap().remove(0).id;
    let unknown = store.history(Some(&foreign), 10);
    assert_eq!(unknown.unwrap_err(), Error::NotFound);
}

#[test]
fn the_file_reveals_nothing_without_its_key() {
    let scratch = Scratch::new("key");
    let (workspace, _, _) = lisbon(&scratch.db());
    let wal = std::fs::read(scratch.0.join("replica.db-wal")).unwrap();
    assert!(!wal.is_empty(), "the writes are in the log");
    let bytes = scratch.on_disk();
    assert!(!bytes.starts_with(b"SQLite format 3"));
    for plain in [&b"Lisbon"[..], b"Trips", b"benni"] {
        assert!(!bytes.windows(plain.len()).any(|window| window == plain));
    }
    drop(workspace);
    let wrong = Sqlite::open(&scratch.db(), &[8; 32]);
    assert!(matches!(wrong, Err(Error::Storage(_))));
}

#[test]
fn a_database_that_holds_a_workspace_takes_no_second_one() {
    let scratch = Scratch::new("second");
    lisbon(&scratch.db());
    let store = Sqlite::open(&scratch.db(), &KEY).unwrap();
    let second = Workspace::create(PersonId::new("mallory"), store);
    assert!(matches!(second, Err(Error::Storage(_))));
}

#[test]
fn a_long_edited_document_loads_from_a_snapshot() {
    let scratch = Scratch::new("compact");
    let (_, page, block) = lisbon(&scratch.db());
    let mut workspace = Workspace::open(Sqlite::open(&scratch.db(), &KEY).unwrap()).unwrap();
    for at in 0..1_200 {
        let edit = Mutation::EditSection {
            page: page.clone(),
            block: block.clone(),
            edits: vec![SectionEdit::Splice {
                at: at + 1,
                delete: 0,
                insert: "x".into(),
            }],
        };
        apply(&mut workspace, edit);
    }
    drop(workspace);

    let mut store = Sqlite::open(&scratch.db(), &KEY).unwrap();
    let chunks = store.chunks(&Document::Page(page.clone())).unwrap();
    assert!(chunks.len() < 1_000, "{} chunks", chunks.len());
    let mut workspace = Workspace::open(store).unwrap();
    let text = text(&mut workspace, &page, &block);
    assert_eq!(text, format!("{}Five days in Lisbon", "x".repeat(1_200)));
}

#[test]
fn one_session_at_a_time_holds_the_replica() {
    let scratch = Scratch::new("exclusive");
    lisbon(&scratch.db());
    let first = Workspace::open(Sqlite::open(&scratch.db(), &KEY).unwrap()).unwrap();

    let Err(Error::Storage(second)) = Sqlite::open(&scratch.db(), &KEY) else {
        panic!("a second session opened the replica")
    };
    assert_eq!(second, "another Liquid session holds this replica");
    drop(first);
    assert!(Sqlite::open(&scratch.db(), &KEY).is_ok());
}

#[test]
fn history_keeps_a_number_cell_exactly() {
    let scratch = Scratch::new("number");
    let (_, page, _) = lisbon(&scratch.db());
    let mut workspace = Workspace::open(Sqlite::open(&scratch.db(), &KEY).unwrap()).unwrap();
    let add = Mutation::AddDatabaseBlock {
        page: page.clone(),
        after: None,
        name: "Expenses".into(),
        layout: liquid_core::Layout::Table,
    };
    let Some(Created::Block { block, .. }) = apply(&mut workspace, add) else {
        panic!("a Database")
    };
    let field = workspace.database(&block).unwrap().unwrap().fields[0]
        .id
        .clone();
    let amount = Mutation::AddField {
        block: block.clone(),
        place: Place::After(field),
        name: "Amount".into(),
        kind: liquid_core::FieldKind::Number,
    };
    let Some(Created::Field(amount)) = apply(&mut workspace, amount) else {
        panic!("a field")
    };
    let row = Mutation::AddRow {
        block: block.clone(),
        place: Place::Last,
        cells: Vec::new(),
    };
    let Some(Created::Row(row)) = apply(&mut workspace, row) else {
        panic!("a row")
    };
    let value = 51.248178375505404;
    let set = Mutation::SetCell {
        block,
        row,
        field: amount,
        value: liquid_core::Cell::Number(value),
    };
    apply(&mut workspace, set.clone());
    drop(workspace);

    let mut store = Sqlite::open(&scratch.db(), &KEY).unwrap();
    let newest = store.history(None, 1).unwrap().remove(0);
    assert_eq!(newest.operation, Operation::Mutation(set));
}

#[test]
fn an_attachment_is_kept_encrypted_and_there_after_a_reopen() {
    let scratch = Scratch::new("attachment");
    let (mut workspace, ..) = lisbon(&scratch.db());
    let file = b"Tram 28 timetable ".repeat(100_000)[..liquid_core::PART + 1000].to_vec();
    let mut upload = workspace.begin_upload(&owner(), file.len() as u64).unwrap();
    workspace.upload(&mut upload, &file).unwrap();
    let attachment = workspace.finish_upload(upload).unwrap();

    let plain = b"Tram 28 timetable";
    let on_disk = scratch.on_disk();
    assert!(!on_disk.windows(plain.len()).any(|window| window == plain));

    drop(workspace);
    let mut store = Sqlite::open(&scratch.db(), &KEY).unwrap();
    assert_eq!(
        store.attachment_size(&attachment.id).unwrap(),
        Some(file.len() as u64)
    );
    let mut read = store.part(&attachment.id, 0).unwrap().unwrap();
    read.extend(store.part(&attachment.id, 1).unwrap().unwrap());
    assert_eq!(read, file);
    assert_eq!(store.part(&attachment.id, 2).unwrap(), None);
}

#[test]
fn a_device_value_is_there_after_a_reopen_and_the_oldest_makes_room() {
    let scratch = Scratch::new("device");
    let mut store = Sqlite::open(&scratch.db(), &KEY).unwrap();
    store.remember("tab/v", Some("t"), 2).unwrap();
    store.remember("gone", Some("x"), 2).unwrap();
    store.remember("gone", None, 2).unwrap();
    drop(store);
    let mut store = Sqlite::open(&scratch.db(), &KEY).unwrap();
    assert_eq!(store.remembered("tab/v").unwrap().as_deref(), Some("t"));
    assert_eq!(store.remembered("gone").unwrap(), None);
    store.remember("later", Some("u"), 2).unwrap();
    store.remember("tab/v", Some("t2"), 2).unwrap();
    store.remember("newest", Some("n"), 2).unwrap();
    assert_eq!(store.remembered("later").unwrap(), None);
    assert_eq!(store.remembered("tab/v").unwrap().as_deref(), Some("t2"));
    assert_eq!(store.remembered("newest").unwrap().as_deref(), Some("n"));
    store.remember("none", Some("x"), 0).unwrap();
    for key in ["none", "tab/v", "newest"] {
        assert_eq!(
            store.remembered(key).unwrap(),
            None,
            "no room keeps nothing"
        );
    }
}

#[test]
fn a_section_whose_words_are_in_different_chunks_is_found_in_the_replica() {
    let scratch = Scratch::new("chunks");
    let (mut workspace, page, _) = lisbon(&scratch.db());
    let filler = "the quiet harbour holds boats and ferries all day long ".repeat(12);
    apply(
        &mut workspace,
        Mutation::AddSection {
            page,
            after: None,
            text: [format!("lisbon {filler}"), format!("{filler}lantern")].join("\n"),
        },
    );
    let found = workspace.search("lisbon lantern", Found::Text, 10).unwrap();
    assert_eq!(found.len(), 1);
    assert!(
        workspace
            .search("lisbon zebra", Found::Text, 10)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn the_search_index_is_kept_in_the_encrypted_replica() {
    let scratch = Scratch::new("search");
    let (mut workspace, page, block) = lisbon(&scratch.db());
    apply(
        &mut workspace,
        Mutation::EditSection {
            page: page.clone(),
            block: block.clone(),
            edits: vec![SectionEdit::Splice {
                at: 20,
                delete: 0,
                insert: ", then Porto \"by train\"".into(),
            }],
        },
    );
    let title = "The long weekend we spent walking up and down the seven hills of Lisbon";
    apply(
        &mut workspace,
        Mutation::RenamePage {
            page,
            title: title.into(),
        },
    );
    let mut store = workspace.into_store();
    store.remember("recent", Some("p"), 1).unwrap();
    store.remember("index-version", None, 1).unwrap();
    assert_eq!(
        store.index_version().unwrap(),
        liquid_core::INDEX_VERSION,
        "device values never evict the index version"
    );
    drop(store);
    let store = Sqlite::open(&scratch.db(), &KEY).unwrap();
    let mut workspace = Workspace::open(store).unwrap();
    let hits = workspace.search("port tra", Found::Text, 10).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].id, block.to_string());
    assert!(hits[0].text.contains("Porto"));
    let pages = workspace.search("lisb", Found::Page, 10).unwrap();
    assert_eq!(pages.len(), 1);
    assert_eq!(pages[0].text, title, "a title is found whole");
    assert!(workspace.search("\"", Found::Text, 10).unwrap().is_empty());
    drop(workspace);
    assert!(
        !scratch.on_disk().windows(5).any(|bytes| bytes == b"Porto"),
        "the index is encrypted with the rest"
    );
}

#[test]
fn a_long_section_is_indexed_in_chunks_named_once_and_removed_whole() {
    let scratch = Scratch::new("chunks");
    let (mut workspace, page, _) = lisbon(&scratch.db());
    let filler = "the quiet harbour holds boats and ferries all day long ".repeat(12);
    let text = [filler.as_str(), &filler, &format!("{filler} lantern")].join("\n");
    let Some(Created::Block { block, view }) = apply(
        &mut workspace,
        Mutation::AddSection {
            page: page.clone(),
            after: None,
            text,
        },
    ) else {
        panic!("a Section")
    };
    let hits = workspace.search("harbour", Found::Text, 10).unwrap();
    assert_eq!(hits.len(), 1, "a Section is named once");
    assert_eq!(hits[0].id, block.to_string());
    let lantern = workspace.search("lantern", Found::Text, 10).unwrap();
    assert_eq!(lantern.len(), 1);
    assert!(lantern[0].text.contains("lantern"));
    apply(&mut workspace, Mutation::RemoveView { page, view });
    assert!(
        workspace
            .search("harbour", Found::Text, 10)
            .unwrap()
            .is_empty()
    );
    assert!(
        workspace
            .search("lantern", Found::Text, 10)
            .unwrap()
            .is_empty()
    );
}

fn keyed(path: &Path) -> rusqlite::Connection {
    let connection = rusqlite::Connection::open(path).unwrap();
    let hex: String = KEY.iter().map(|byte| format!("{byte:02x}")).collect();
    connection
        .execute_batch(&format!("PRAGMA key = \"x'{hex}'\";"))
        .unwrap();
    connection
}

#[cfg(target_vendor = "apple")]
#[test]
fn on_apple_the_replica_is_encrypted_by_the_systems_crypto() {
    let scratch = Scratch::new("provider");
    drop(lisbon(&scratch.db()));
    let provider: String = keyed(&scratch.db())
        .query_row("PRAGMA cipher_provider", [], |row| row.get(0))
        .unwrap();
    assert_eq!(provider, "commoncrypto");
}

#[test]
fn a_replica_written_by_the_openssl_build_still_opens() {
    let scratch = Scratch::new("openssl");
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/openssl-written.db"),
        scratch.db(),
    )
    .unwrap();
    let connection = keyed(&scratch.db());
    let text: String = connection
        .query_row("SELECT v FROM t", [], |row| row.get(0))
        .unwrap();
    assert_eq!(text, "written by the OpenSSL build");
    let mut check = connection.prepare("PRAGMA cipher_integrity_check").unwrap();
    let problems: Vec<String> = check
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert!(problems.is_empty(), "{problems:?}");
}

#[test]
fn a_page_s_earlier_versions_deleted_for_good_stay_gone_after_a_reopen() {
    let scratch = Scratch::new("purge");
    let (mut workspace, page, block) = lisbon(&scratch.db());
    let secret = apply(
        &mut workspace,
        Mutation::EditSection {
            page: page.clone(),
            block: block.clone(),
            edits: vec![SectionEdit::Splice {
                at: 1,
                delete: 0,
                insert: "hunter2 ".into(),
            }],
        },
    );
    assert!(secret.is_none());
    let typed = workspace.history(None, 1).unwrap().remove(0).id;
    apply(
        &mut workspace,
        Mutation::EditSection {
            page: page.clone(),
            block: block.clone(),
            edits: vec![SectionEdit::Splice {
                at: 1,
                delete: 8,
                insert: String::new(),
            }],
        },
    );
    let Some(Created::Block {
        view: typed_view, ..
    }) = apply(
        &mut workspace,
        Mutation::AddSection {
            page: page.clone(),
            after: None,
            text: "hunter3".into(),
        },
    )
    else {
        panic!("a Section")
    };
    let receipt = b"the receipt";
    let mut upload = workspace
        .begin_upload(&owner(), receipt.len() as u64)
        .unwrap();
    workspace.upload(&mut upload, receipt).unwrap();
    let attachment = workspace.finish_upload(upload).unwrap().id;
    let Some(Created::Block {
        view: media_view, ..
    }) = apply(
        &mut workspace,
        Mutation::AddMediaBlock {
            page: page.clone(),
            after: None,
            name: "Receipt.pdf".into(),
            media_type: "application/pdf".into(),
            attachment,
        },
    )
    else {
        panic!("a Media Block")
    };
    for view in [typed_view, media_view] {
        apply(
            &mut workspace,
            Mutation::RemoveView {
                page: page.clone(),
                view,
            },
        );
    }
    workspace
        .purge(&owner(), &liquid_core::Purge::Page(page.clone()))
        .unwrap();
    let wal = std::fs::metadata(scratch.0.join("replica.db-wal")).map_or(0, |file| file.len());
    assert_eq!(wal, 0);
    drop(workspace);

    let mut store = Sqlite::open(&scratch.db(), &KEY).unwrap();
    let touching = store
        .history_of(&[Document::Page(page.clone())], None, 100)
        .unwrap();
    assert!(matches!(touching[0].operation, Operation::Purge { .. }));
    let mut workspace = Workspace::open(store).unwrap();
    assert_eq!(text(&mut workspace, &page, &block), "Five days in Lisbon");
    let records = serde_json::to_string(&workspace.history(None, 100).unwrap()).unwrap();
    assert!(!records.contains("hunter2"));
    assert_eq!(
        workspace.revert(&owner(), &[typed]).unwrap_err(),
        Error::Purged
    );
    drop(workspace);
    let connection = keyed(&scratch.db());
    let count = |sql: &str| -> i64 { connection.query_row(sql, [], |row| row.get(0)).unwrap() };
    assert_eq!(
        count("SELECT count(*) FROM search_data WHERE instr(block, CAST('hunter2' AS BLOB)) > 0"),
        0
    );
    assert_eq!(
        count("SELECT count(*) FROM chunks WHERE instr(bytes, CAST('hunter3' AS BLOB)) > 0"),
        0
    );
    assert_eq!(count("SELECT count(*) FROM attachments"), 0);
    assert_eq!(count("SELECT count(*) FROM parts"), 0);
}

fn page_actions(workspace: &mut Workspace<Sqlite>, page: &PageId) -> Vec<ActionId> {
    workspace
        .history(None, 100)
        .unwrap()
        .into_iter()
        .filter(|action| {
            action
                .changes
                .iter()
                .any(|(document, _)| *document == Document::Page(page.clone()))
        })
        .map(|action| action.id)
        .collect()
}

#[test]
fn an_upgrade_that_fails_is_retried_on_the_next_open() {
    let scratch = Scratch::new("upgrade");
    let (mut workspace, page, _) = lisbon(&scratch.db());
    let expected = page_actions(&mut workspace, &page);
    drop(workspace);
    keyed(&scratch.db())
        .execute_batch("PRAGMA user_version = 2;")
        .unwrap();
    assert!(matches!(
        Sqlite::open(&scratch.db(), &KEY),
        Err(Error::Storage(message)) if message.contains("action_documents")
    ));

    keyed(&scratch.db())
        .execute_batch("DROP TABLE action_documents;")
        .unwrap();
    let mut store = Sqlite::open(&scratch.db(), &KEY).unwrap();
    assert_eq!(
        ids(store
            .history_of(&[Document::Page(page)], None, 100)
            .unwrap()),
        expected
    );
}

#[test]
fn an_upgrade_skips_an_action_it_cannot_decode_and_indexes_the_rest() {
    let scratch = Scratch::new("upgrade-skip");
    let (mut workspace, page, _) = lisbon(&scratch.db());
    let on_page = page_actions(&mut workspace, &page);
    drop(workspace);
    let skipped = on_page[0].clone();
    let connection = keyed(&scratch.db());
    a_newer_action(&connection, &skipped);
    connection
        .execute_batch("DROP TABLE action_documents; PRAGMA user_version = 2;")
        .unwrap();
    drop(connection);

    let mut store = Sqlite::open(&scratch.db(), &KEY).unwrap();
    assert_eq!(
        ids(store
            .history_of(&[Document::Page(page)], None, 100)
            .unwrap()),
        on_page
            .into_iter()
            .filter(|id| *id != skipped)
            .collect::<Vec<_>>()
    );
}

#[test]
fn a_source_s_path_stays_on_this_device_after_a_reopen() {
    let scratch = Scratch::new("source");
    let file = scratch.0.join("bank-export.csv");
    std::fs::write(&file, "Date,Amount\n2026-11-01,-84.20\n").unwrap();
    let (mut workspace, _, _) = lisbon(&scratch.db());
    let area = workspace.areas().unwrap()[0].id.clone();
    let applied = workspace
        .add_source(&owner(), &area, None, file.to_str().unwrap())
        .unwrap();
    let Some(Created::Source(source)) = applied.created else {
        panic!("a Source")
    };
    drop(workspace);

    let store = Sqlite::open(&scratch.db(), &KEY).unwrap();
    let mut workspace = Workspace::open(store).unwrap();
    assert_eq!(
        workspace.source_path(&source).unwrap().as_deref(),
        file.to_str()
    );
    drop(workspace);
    let connection = keyed(&scratch.db());
    let path = file.to_str().unwrap();
    for table in ["actions", "chunks"] {
        let holding: i64 = connection
            .query_row(
                &format!(
                    "SELECT count(*) FROM {table} WHERE instr(CAST({} AS BLOB), CAST(?1 AS BLOB)) > 0",
                    if table == "actions" { "record" } else { "bytes" }
                ),
                [path],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(holding, 0, "{table}");
    }
}

fn without_key(value: &mut serde_json::Value, key: &str) {
    match value {
        serde_json::Value::Object(map) => {
            map.remove(key);
            map.values_mut().for_each(|value| without_key(value, key));
        }
        serde_json::Value::Array(items) => items.iter_mut().for_each(|item| without_key(item, key)),
        _ => {}
    }
}

#[test]
fn an_upgrade_indexes_a_whiteboard_action_recorded_before_bindings() {
    let scratch = Scratch::new("whiteboard-upgrade");
    let (mut workspace, page, _) = lisbon(&scratch.db());
    let Some(Created::Block { block, .. }) = apply(
        &mut workspace,
        Mutation::AddWhiteboardBlock {
            page: page.clone(),
            after: None,
        },
    ) else {
        panic!("a Whiteboard Block")
    };
    let rectangle = Element {
        frame: Frame {
            x: 1.0,
            y: 2.0,
            width: 3.0,
            height: 4.0,
            rotation: 0.0,
        },
        color: InkColor::Data1,
        width: 1,
        doc_page: 0,
        content: Content::Shape {
            shape: Shape::Rectangle,
            seed: 1,
        },
        binding: Binding::default(),
        replaces: None,
    };
    let drawing = workspace
        .apply(Request {
            actor: owner(),
            origin: Origin::Ui,
            mutation: Mutation::EditDrawing {
                page: page.clone(),
                block,
                add: vec![rectangle],
                change: vec![],
                remove: vec![],
            },
        })
        .unwrap()
        .action;
    drop(workspace);

    let connection = keyed(&scratch.db());
    let records: Vec<(i64, String)> = connection
        .prepare("SELECT seq, record FROM actions")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    for (seq, record) in records {
        let mut value: serde_json::Value = serde_json::from_str(&record).unwrap();
        without_key(&mut value, "binding");
        connection
            .execute(
                "UPDATE actions SET record = ?1 WHERE seq = ?2",
                rusqlite::params![value.to_string(), seq],
            )
            .unwrap();
    }
    connection
        .execute_batch("DROP TABLE action_documents; PRAGMA user_version = 2;")
        .unwrap();
    drop(connection);

    let mut store = Sqlite::open(&scratch.db(), &KEY).unwrap();
    let history = store
        .history_of(&[Document::Page(page)], None, 100)
        .unwrap();
    assert!(history.iter().any(|action| action.id == drawing));
}

#[test]
fn a_long_row_is_found_by_a_snippet_of_its_cells_as_text_is() {
    let scratch = Scratch::new("rows");
    let (mut workspace, page, _) = lisbon(&scratch.db());
    let Some(Created::Block { block: table, .. }) = apply(
        &mut workspace,
        Mutation::AddDatabaseBlock {
            page,
            after: None,
            name: "Notes".into(),
            layout: liquid_core::Layout::Table,
        },
    ) else {
        panic!("a Table")
    };
    let Some(Created::Row(row)) = apply(
        &mut workspace,
        Mutation::AddRow {
            block: table.clone(),
            place: Place::Last,
            cells: Vec::new(),
        },
    ) else {
        panic!("a row")
    };
    let name = workspace.database(&table).unwrap().unwrap().fields[0]
        .id
        .clone();
    apply(
        &mut workspace,
        Mutation::SetCell {
            block: table.clone(),
            row: row.clone(),
            field: name,
            value: liquid_core::Cell::Text(
                "one two three four five six seven eight nine ten eleven twelve thirteen Porto"
                    .into(),
            ),
        },
    );
    let hits = workspace.search("porto", Found::Row, 10).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].id, format!("{table}/{row}"));
    assert!(
        hits[0].text.starts_with('…') && hits[0].text.ends_with("Porto"),
        "a long row shows the snippet around its match: {}",
        hits[0].text
    );
}

fn a_newer_action(connection: &rusqlite::Connection, id: &ActionId) {
    let (seq, record): (i64, String) = connection
        .query_row(
            "SELECT seq, record FROM actions WHERE id = ?1",
            [id.as_str()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    let mut value: serde_json::Value = serde_json::from_str(&record).unwrap();
    value["operation"] = serde_json::json!({ "FromANewerLiquid": {} });
    connection
        .execute(
            "UPDATE actions SET record = ?1 WHERE seq = ?2",
            rusqlite::params![value.to_string(), seq],
        )
        .unwrap();
}

fn ids(actions: Vec<liquid_core::Action>) -> Vec<ActionId> {
    actions.into_iter().map(|action| action.id).collect()
}

#[test]
fn history_skips_an_action_this_liquid_cannot_decode_and_keeps_pages_full() {
    let scratch = Scratch::new("undecodable-history");
    let (mut workspace, page, _) = lisbon(&scratch.db());
    let all = ids(workspace.history(None, 100).unwrap());
    let on_page: Vec<ActionId> = workspace
        .history(None, 100)
        .unwrap()
        .into_iter()
        .filter(|action| {
            action
                .changes
                .iter()
                .any(|(document, _)| *document == Document::Page(page.clone()))
        })
        .map(|action| action.id)
        .collect();
    drop(workspace);
    let skipped = all[1].clone();
    a_newer_action(&keyed(&scratch.db()), &skipped);
    let expected: Vec<ActionId> = all.iter().filter(|id| **id != skipped).cloned().collect();

    let mut store = Sqlite::open(&scratch.db(), &KEY).unwrap();
    assert_eq!(ids(store.history(None, 100).unwrap()), expected);
    assert_eq!(ids(store.history(None, 2).unwrap()), expected[..2].to_vec());
    assert_eq!(
        ids(store.history(Some(&expected[1]), 100).unwrap()),
        expected[2..].to_vec()
    );
    let expected_on_page: Vec<ActionId> = on_page.into_iter().filter(|id| *id != skipped).collect();
    assert_eq!(
        ids(store
            .history_of(&[Document::Page(page)], None, 100)
            .unwrap()),
        expected_on_page
    );
}

#[test]
fn a_purge_refuses_while_an_action_this_liquid_cannot_decode_is_kept() {
    let scratch = Scratch::new("undecodable-purge");
    let (mut workspace, page, block) = lisbon(&scratch.db());
    apply(
        &mut workspace,
        Mutation::EditSection {
            page: page.clone(),
            block,
            edits: vec![SectionEdit::Splice {
                at: 1,
                delete: 0,
                insert: "hunter2 ".into(),
            }],
        },
    );
    let kept = ids(workspace.history(None, 100).unwrap())[1].clone();
    drop(workspace);
    a_newer_action(&keyed(&scratch.db()), &kept);

    let mut workspace = Workspace::open(Sqlite::open(&scratch.db(), &KEY).unwrap()).unwrap();
    assert!(matches!(
        workspace.purge(&owner(), &Purge::Page(page)),
        Err(Error::Storage(_))
    ));
}

#[test]
fn undo_revert_and_restore_refuse_while_a_change_from_a_newer_liquid_lies_after_their_point() {
    let scratch = Scratch::new("undecodable-undo");
    let (mut workspace, page, block) = lisbon(&scratch.db());
    let before = ids(workspace.history(None, 1).unwrap())[0].clone();
    apply(
        &mut workspace,
        Mutation::EditSection {
            page: page.clone(),
            block,
            edits: vec![SectionEdit::Splice {
                at: 1,
                delete: 0,
                insert: "hunter2 ".into(),
            }],
        },
    );
    let edit = ids(workspace.history(None, 1).unwrap())[0].clone();
    apply(
        &mut workspace,
        Mutation::CreateArea {
            name: "Porto".into(),
        },
    );
    let newer = ids(workspace.history(None, 1).unwrap())[0].clone();
    drop(workspace);
    a_newer_action(&keyed(&scratch.db()), &newer);

    let mut workspace = Workspace::open(Sqlite::open(&scratch.db(), &KEY).unwrap()).unwrap();
    assert!(matches!(workspace.undo(&owner()), Err(Error::Storage(_))));
    assert!(matches!(
        workspace.revert(&owner(), std::slice::from_ref(&edit)),
        Err(Error::Storage(_))
    ));
    assert!(matches!(
        workspace.restore(&owner(), &page, &before),
        Err(Error::Storage(_))
    ));
}
