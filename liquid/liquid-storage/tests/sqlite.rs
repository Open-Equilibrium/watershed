#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use liquid_core::{
    ActionId, Actor, Created, Document, Error, Found, Mutation, Operation, Origin, PageId,
    PersonId, Purge, Request, SectionEdit, SourceId, Store, Workspace,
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
            id: None,
            name: "Trips".into(),
        },
    ) else {
        panic!("an area")
    };
    let create = Mutation::CreatePage {
        id: None,
        area,
        parent: None,
        title: "Lisbon".into(),
    };
    let Some(Created::Page(page)) = apply(&mut workspace, create) else {
        panic!("a Page")
    };
    let add = Mutation::AddSection {
        id: None,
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
fn the_text_entries_name_each_indexed_block_with_its_page() {
    let scratch = Scratch::new("text-entries");
    let (workspace, page, block) = lisbon(&scratch.db());
    let mut store = workspace.into_store();
    let entries = store.text_entries().unwrap();
    assert!(
        entries.iter().any(|(id, entry_page)| {
            id.split('#').next() == Some(block.as_str()) && entry_page.as_ref() == Some(&page)
        }),
        "{entries:?}"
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
            id: None,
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
            id: None,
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
            id: None,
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

#[test]
fn the_agent_changes_left_to_review_survive_a_reopen_and_an_older_replica() {
    let scratch = Scratch::new("reviews");
    let (mut workspace, page, _) = lisbon(&scratch.db());
    apply(
        &mut workspace,
        Mutation::AllowAgentGrant {
            thread: "thread-scribe".into(),
            profile: liquid_core::AgentProfileId::new("scribe"),
            role: liquid_core::Template::CanManage.id(),
            area: None,
            expires: None,
        },
    );
    let scribe = Actor::Agent {
        profile: liquid_core::AgentProfileId::new("scribe"),
        for_person: PersonId::new("benni"),
        thread: "thread-scribe".into(),
    };
    let mut add = |text: &str| {
        workspace
            .apply(Request {
                actor: scribe.clone(),
                origin: Origin::Cli,
                mutation: Mutation::AddSection {
                    id: None,
                    page: page.clone(),
                    after: None,
                    text: text.into(),
                },
            })
            .unwrap()
            .action
    };
    let kept = add("Tram 28");
    let left = add("Pastéis");
    let reverted = add("Bica");
    let restored = add("Ginjinha");
    let area = workspace.areas().unwrap()[0].id.clone();
    let Some(Created::Page(sintra)) = workspace
        .apply(Request {
            actor: scribe.clone(),
            origin: Origin::Cli,
            mutation: Mutation::CreatePage {
                id: None,
                area,
                parent: None,
                title: "Sintra".into(),
            },
        })
        .unwrap()
        .created
    else {
        panic!("a Page")
    };
    workspace.keep(&owner(), &[kept]).unwrap();
    workspace.revert(&owner(), &[reverted]).unwrap();
    workspace
        .revert(&owner(), std::slice::from_ref(&restored))
        .unwrap();
    workspace.undo(&owner()).unwrap().unwrap();
    drop(workspace);
    let pending = |path: &Path| -> Vec<ActionId> {
        Workspace::open(Sqlite::open(path, &KEY).unwrap())
            .unwrap()
            .to_review()
            .unwrap()
            .into_iter()
            .map(|item| item.action)
            .collect()
    };
    assert_eq!(pending(&scratch.db()).len(), 3);

    let hex = "07".repeat(32);
    rusqlite::Connection::open(scratch.db())
        .unwrap()
        .execute_batch(&format!(
            r#"PRAGMA key = "x'{hex}'"; DROP TABLE reviews; PRAGMA user_version = 4;
               DELETE FROM chunks WHERE document = 'page/{sintra}';"#
        ))
        .unwrap();
    assert_eq!(pending(&scratch.db()), vec![restored, left]);
}

#[test]
fn a_read_through_host_is_kept_on_this_device_across_a_reopen() {
    let scratch = Scratch::new("read-through");
    let source = SourceId::parse(&"c".repeat(32)).unwrap();
    let mut store = Sqlite::open(&scratch.db(), &KEY).unwrap();
    assert_eq!(store.read_through(&source).unwrap(), None);
    store.set_read_through(&source, Some("build-box")).unwrap();
    drop(store);

    let mut store = Sqlite::open(&scratch.db(), &KEY).unwrap();
    assert_eq!(
        store.read_through(&source).unwrap().as_deref(),
        Some("build-box")
    );
    store.set_read_through(&source, None).unwrap();
    assert_eq!(store.read_through(&source).unwrap(), None);
}
