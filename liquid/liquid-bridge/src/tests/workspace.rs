use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use crate::api::database::BridgeLayout;
use crate::api::replica::LiquidWorkspace;
use crate::api::section::{
    BridgeMark, BridgeMarkKind, BridgeParagraph, BridgeSectionEdit, BridgeSectionEditKind,
};
use crate::api::workspace::{
    BridgeBlockKind, BridgeChange, BridgeMutation, BridgeMutationKind, BridgeQuery,
    BridgeQueryKind, BridgeResource, BridgeResourceKind, BridgeTextStyle, BridgeTile, BridgeView,
    MAX_WINDOW,
};
use crate::keys::{KEY_NAME_FILE, Keys, path_name};

#[derive(Default)]
pub(super) struct Memory(Mutex<HashMap<String, [u8; 32]>>);

impl Memory {
    pub(super) fn only(&self) -> Option<[u8; 32]> {
        let keys = self.0.lock().unwrap();
        (keys.len() == 1).then(|| *keys.values().next().unwrap())
    }
}

#[derive(Default)]
struct Scripted<'a> {
    inner: Option<&'a Memory>,
    key: Option<[u8; 32]>,
    refuse_write: bool,
    refuse_delete: bool,
    unreadable: Option<String>,
}

impl Keys for Scripted<'_> {
    fn read(&self, name: &str) -> Result<Option<[u8; 32]>, String> {
        if self.unreadable.as_deref() == Some(name) {
            return Err("the keychain is locked".into());
        }
        match (self.key, self.inner) {
            (Some(key), _) => Ok(Some(key)),
            (None, Some(inner)) => inner.read(name),
            (None, None) => Ok(None),
        }
    }

    fn write(&self, name: &str, key: &[u8; 32]) -> Result<(), String> {
        if self.refuse_write {
            return Err("the keychain refused the write".into());
        }
        self.inner.map_or(Ok(()), |inner| inner.write(name, key))
    }

    fn delete(&self, name: &str) -> Result<(), String> {
        if self.refuse_delete {
            return Err("the keychain refused the delete".into());
        }
        self.inner.map_or(Ok(()), |inner| inner.delete(name))
    }
}

impl Keys for Memory {
    fn read(&self, name: &str) -> Result<Option<[u8; 32]>, String> {
        Ok(self.0.lock().unwrap().get(name).copied())
    }

    fn write(&self, name: &str, key: &[u8; 32]) -> Result<(), String> {
        self.0.lock().unwrap().insert(name.into(), *key);
        Ok(())
    }

    fn delete(&self, name: &str) -> Result<(), String> {
        self.0.lock().unwrap().remove(name);
        Ok(())
    }
}

pub(super) struct Folder(pub(super) PathBuf);

impl Folder {
    pub(super) fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "liquid-bridge-{name}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(super) fn open(name: &str) -> (Folder, LiquidWorkspace) {
    let folder = Folder::new(name);
    let workspace = LiquidWorkspace::open_with(&folder.0, &Memory::default()).unwrap();
    (folder, workspace)
}

pub(super) fn mutation(kind: BridgeMutationKind) -> BridgeMutation {
    BridgeMutation {
        id: None,
        kind,
        agent: None,
        area: None,
        page: None,
        parent: None,
        block: None,
        view: None,
        after: None,
        last: false,
        text: None,
        at: 0,
        delete: 0,
        edits: Vec::new(),
        field: None,
        row: None,
        field_kind: None,
        link: None,
        color: 0,
        option: None,
        format: None,
        group_unit: None,
        card_fields: None,
        cell: None,
        sorts: Vec::new(),
        filters: Vec::new(),
        tab: None,
        tile: None,
        last_view: None,
        layout: BridgeLayout::Table,
        tabs: Vec::new(),
        media_type: None,
        attachment: None,
        drawing_style: None,
        drawing: None,
        line: None,
        line_setup: None,
        total: None,
        chart: None,
        automation: None,
        automation_setup: None,
        on: false,
        path: None,
        version: 0,
        confirm: false,
        role: None,
        role_setup: None,
        roles: Vec::new(),
        template: None,
        source: None,
        table: None,
    }
}

pub(super) fn query(kind: BridgeQueryKind) -> BridgeQuery {
    BridgeQuery {
        kind,
        area: None,
        page: None,
        block: None,
        start: 0,
        limit: MAX_WINDOW,
        field: None,
        sorts: Vec::new(),
        filters: Vec::new(),
        within: None,
        group_unit: None,
        search: None,
        totals: Vec::new(),
    }
}

pub(super) fn typed(page: &str, block: &str, at: i64, text: &str) -> BridgeMutation {
    BridgeMutation {
        page: Some(page.into()),
        block: Some(block.into()),
        edits: vec![BridgeSectionEdit {
            kind: BridgeSectionEditKind::Splice,
            at,
            end: at,
            text: text.into(),
            style: BridgeTextStyle::Paragraph,
            marks: Vec::new(),
            level: 0,
        }],
        ..mutation(BridgeMutationKind::EditSection)
    }
}

pub(super) fn on_block(page: &str, block: &str, kind: BridgeMutationKind) -> BridgeMutation {
    BridgeMutation {
        page: Some(page.into()),
        block: Some(block.into()),
        ..mutation(kind)
    }
}

pub(super) fn query_on(page: &str, block: &str, kind: BridgeQueryKind) -> BridgeQuery {
    BridgeQuery {
        page: Some(page.into()),
        block: Some(block.into()),
        ..query(kind)
    }
}

pub(super) fn resource(kind: BridgeResourceKind) -> BridgeResource {
    BridgeResource {
        kind,
        area: None,
        page: None,
        block: None,
    }
}

pub(super) fn lisbon(workspace: &LiquidWorkspace) -> (String, String, String, String) {
    let area = workspace
        .apply(BridgeMutation {
            text: Some("Trips".into()),
            ..mutation(BridgeMutationKind::CreateArea)
        })
        .unwrap()
        .area
        .unwrap();
    let page = workspace
        .apply(BridgeMutation {
            area: Some(area.clone()),
            text: Some("Lisbon".into()),
            ..mutation(BridgeMutationKind::CreatePage)
        })
        .unwrap()
        .page
        .unwrap();
    let added = workspace
        .apply(BridgeMutation {
            page: Some(page.clone()),
            text: Some("Five days".into()),
            ..mutation(BridgeMutationKind::AddSection)
        })
        .unwrap();
    (area, page, added.block.unwrap(), added.view.unwrap())
}

pub(super) fn section(
    workspace: &LiquidWorkspace,
    page: &str,
    block: &str,
) -> Vec<BridgeParagraph> {
    workspace
        .query(BridgeQuery {
            page: Some(page.into()),
            block: Some(block.into()),
            ..query(BridgeQueryKind::Section)
        })
        .unwrap()
        .section
}

pub(super) fn text(workspace: &LiquidWorkspace, page: &str, block: &str) -> Option<String> {
    let paragraphs = section(workspace, page, block);
    let lines: Vec<String> = paragraphs
        .iter()
        .map(|paragraph| paragraph.runs.iter().map(|run| run.text.as_str()).collect())
        .collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

pub(super) fn views(workspace: &LiquidWorkspace, page: &str) -> Vec<BridgeView> {
    workspace
        .query(BridgeQuery {
            page: Some(page.into()),
            ..query(BridgeQueryKind::Views)
        })
        .unwrap()
        .views
}

fn areas(workspace: &LiquidWorkspace) -> i64 {
    workspace
        .query(query(BridgeQueryKind::Areas))
        .unwrap()
        .count
}

#[test]
fn a_replica_without_its_key_is_refused() {
    let folder = Folder::new("key");
    lisbon(&LiquidWorkspace::open_with(&folder.0, &Memory::default()).unwrap());

    let missing = LiquidWorkspace::open_with(&folder.0, &Memory::default());
    assert_eq!(
        missing.err().unwrap(),
        "the replica's key is missing from the keychain"
    );
    let other = Scripted {
        key: Some([9; 32]),
        ..Scripted::default()
    };
    assert!(LiquidWorkspace::open_with(&folder.0, &other).is_err());
}

#[test]
fn an_empty_replica_file_counts_as_missing() {
    let (folder, keys) = seeded("empty-file");
    std::fs::write(folder.0.join("replica.db"), b"").unwrap();

    assert!(LiquidWorkspace::open_with(&folder.0, &keys).is_err());
    assert!(
        LiquidWorkspace::missing_with(&folder.0, &keys)
            .unwrap()
            .is_some()
    );
}

#[test]
fn a_folder_without_a_key_is_not_missing() {
    let folder = Folder::new("fresh-missing");
    assert_eq!(
        LiquidWorkspace::missing_with(&folder.0, &Memory::default()).unwrap(),
        None
    );
}

#[test]
fn a_chosen_file_of_another_replica_is_refused_and_the_folder_stays_missing() {
    let (folder, keys) = seeded("adopt-refused");
    let (other, _) = seeded("adopt-other");
    std::fs::remove_file(folder.0.join("replica.db")).unwrap();

    let error = LiquidWorkspace::adopt_with(&folder.0, &other.0.join("replica.db"), &keys)
        .err()
        .unwrap();
    assert!(!error.is_empty());
    assert!(!folder.0.join("replica.db").exists());
    assert!(
        LiquidWorkspace::missing_with(&folder.0, &keys)
            .unwrap()
            .is_some()
    );
}

#[test]
fn a_chosen_file_another_session_holds_is_refused_until_it_closes() {
    let (folder, keys) = seeded("adopt-live");
    let live = Folder::new("adopt-live-source");
    std::fs::create_dir_all(&live.0).unwrap();
    for name in ["replica.db", KEY_NAME_FILE] {
        std::fs::copy(folder.0.join(name), live.0.join(name)).unwrap();
    }
    std::fs::remove_file(folder.0.join("replica.db")).unwrap();
    let session = LiquidWorkspace::open_with(&live.0, &keys).unwrap();

    let chosen = live.0.join("replica.db");
    assert!(LiquidWorkspace::adopt_with(&folder.0, &chosen, &keys).is_err());
    assert!(!folder.0.join("replica.db").exists());

    drop(session);
    LiquidWorkspace::adopt_with(&folder.0, &chosen, &keys).unwrap();
    assert_eq!(
        areas(&LiquidWorkspace::open_with(&folder.0, &keys).unwrap()),
        1
    );
}

#[test]
fn adopting_a_file_at_the_old_staging_path_keeps_it_and_its_log() {
    let folder = Folder::new("adopt-staged");
    let keys = Memory::default();
    let session = LiquidWorkspace::open_with(&folder.0, &keys).unwrap();
    lisbon(&session);
    let chosen = folder.0.join("replica.db.chosen");
    let log = folder.0.join("replica.db.chosen-wal");
    std::fs::copy(folder.0.join("replica.db"), &chosen).unwrap();
    std::fs::copy(folder.0.join("replica.db-wal"), &log).unwrap();
    drop(session);
    for name in ["replica.db", "replica.db-wal", "replica.db-shm"] {
        let _ = std::fs::remove_file(folder.0.join(name));
    }
    let before = (
        std::fs::read(&chosen).unwrap(),
        std::fs::read(&log).unwrap(),
    );
    assert!(!before.1.is_empty());

    LiquidWorkspace::adopt_with(&folder.0, &chosen, &keys).unwrap();

    assert_eq!(
        (
            std::fs::read(&chosen).unwrap(),
            std::fs::read(&log).unwrap()
        ),
        before
    );
    assert_eq!(
        areas(&LiquidWorkspace::open_with(&folder.0, &keys).unwrap()),
        1
    );
}

#[test]
fn a_staging_folder_a_crashed_adoption_left_is_removed_once_no_session_holds_the_replica() {
    let (folder, keys) = seeded("adopt-crashed");
    let session = LiquidWorkspace::open_with(&folder.0, &keys).unwrap();
    let stale = folder
        .0
        .join(format!("replica.db.chosen-{}", "0f".repeat(16)));
    let unlike = folder
        .0
        .join(format!("replica.db.chosen-{}", "0f".repeat(15)));
    let left = |dir: &std::path::Path| {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::copy(folder.0.join("replica.db"), dir.join("replica.db")).unwrap();
    };
    left(&stale);
    left(&unlike);

    assert!(LiquidWorkspace::open_with(&folder.0, &keys).is_err());
    assert!(
        stale.exists(),
        "a session holding the replica may be adopting"
    );
    drop(session);
    drop(LiquidWorkspace::open_with(&folder.0, &keys).unwrap());
    assert!(!stale.exists());
    assert!(unlike.join("replica.db").exists());

    left(&stale);
    let picked = folder.0.join("picked.db");
    std::fs::rename(folder.0.join("replica.db"), &picked).unwrap();
    LiquidWorkspace::adopt_with(&folder.0, &picked, &keys).unwrap();
    assert!(!stale.exists());
    assert!(unlike.join("replica.db").exists());
}

#[test]
fn a_file_chosen_from_a_leftover_staging_folder_is_adopted() {
    let (folder, keys) = seeded("adopt-from-staging");
    let staging = folder
        .0
        .join(format!("replica.db.chosen-{}", "0f".repeat(16)));
    std::fs::create_dir_all(&staging).unwrap();
    let picked = staging.join("replica.db");
    std::fs::rename(folder.0.join("replica.db"), &picked).unwrap();

    LiquidWorkspace::adopt_with(&folder.0, &picked, &keys).unwrap();

    assert_eq!(
        areas(&LiquidWorkspace::open_with(&folder.0, &keys).unwrap()),
        1
    );
}

fn seeded(name: &str) -> (Folder, Memory) {
    let folder = Folder::new(name);
    let keys = Memory::default();
    lisbon(&LiquidWorkspace::open_with(&folder.0, &keys).unwrap());
    (folder, keys)
}

fn filed_under_path(folder: &Folder) -> Memory {
    let keys = Memory::default();
    lisbon(&LiquidWorkspace::open_with(&folder.0, &keys).unwrap());
    let key = keys.only().unwrap();
    let _ = std::fs::remove_file(folder.0.join(KEY_NAME_FILE));
    let filed = Memory::default();
    filed.write(&path_name(&folder.0).unwrap(), &key).unwrap();
    filed
}

#[test]
fn a_key_filed_under_the_folder_path_moves_to_a_key_name_once() {
    let folder = Folder::new("migrate");
    let keys = filed_under_path(&folder);
    let path = path_name(&folder.0).unwrap();

    let refusing = Scripted {
        inner: Some(&keys),
        refuse_write: true,
        ..Scripted::default()
    };
    assert!(LiquidWorkspace::open_with(&folder.0, &refusing).is_err());
    assert!(
        keys.read(&path).unwrap().is_some(),
        "a failed move keeps the old key"
    );

    let workspace = LiquidWorkspace::open_with(&folder.0, &keys).unwrap();
    assert_eq!(areas(&workspace), 1);
    drop(workspace);
    assert_eq!(keys.read(&path).unwrap(), None);
    assert!(folder.0.join(KEY_NAME_FILE).is_file());
    assert!(LiquidWorkspace::open_with(&folder.0, &keys).is_ok());
}

#[test]
fn a_legacy_key_the_keychain_cannot_delete_still_opens_the_workspace() {
    let folder = Folder::new("migrate-delete");
    let keys = filed_under_path(&folder);

    let refusing = Scripted {
        inner: Some(&keys),
        refuse_delete: true,
        ..Scripted::default()
    };
    let workspace = LiquidWorkspace::open_with(&folder.0, &refusing).unwrap();
    assert_eq!(areas(&workspace), 1);
}

#[test]
fn a_failed_path_entry_lookup_does_not_block_the_key_named_by_the_folder() {
    let (folder, keys) = seeded("path-unreadable");
    let path = path_name(&folder.0).unwrap();

    let keychain = Scripted {
        inner: Some(&keys),
        unreadable: Some(path),
        ..Scripted::default()
    };
    LiquidWorkspace::open_with(&folder.0, &keychain)
        .expect("the key the folder names opens the replica");
}

#[test]
fn a_malformed_key_name_file_is_refused() {
    let (folder, keys) = seeded("malformed");
    std::fs::write(folder.0.join(KEY_NAME_FILE), "not a key name").unwrap();

    let error = LiquidWorkspace::open_with(&folder.0, &keys).err().unwrap();
    assert!(error.contains("malformed"), "{error}");
}

#[cfg(unix)]
#[test]
fn a_key_name_that_is_no_regular_file_is_refused() {
    let (folder, _) = seeded("key-name-pipe");
    let name = folder.0.join(KEY_NAME_FILE);
    let pipe = folder.0.join("pipe");
    let made = std::process::Command::new("mkfifo")
        .arg(&pipe)
        .status()
        .unwrap();
    assert!(made.success());
    let refusal = |dir: PathBuf| {
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(LiquidWorkspace::open_with(&dir, &Memory::default()).err());
        });
        receiver
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("the open returns without waiting for a writer")
    };
    std::fs::remove_file(&name).unwrap();
    std::os::unix::fs::symlink(&pipe, &name).unwrap();
    let error = refusal(folder.0.clone()).expect("a link to a pipe is refused");
    assert!(error.contains("no plain file"), "{error}");
    std::fs::remove_file(&name).unwrap();
    std::fs::rename(&pipe, &name).unwrap();
    let error = refusal(folder.0.clone()).expect("a pipe is refused");
    assert!(error.contains("no plain file"), "{error}");
}

#[test]
fn a_title_rename_names_its_page_to_the_followers_of_its_area() {
    let (_folder, workspace) = open("rename");
    let (area, page, _, _) = lisbon(&workspace);
    let seen: Arc<Mutex<Vec<BridgeChange>>> = Arc::default();
    let record = seen.clone();
    workspace
        .watch(
            1,
            BridgeResource {
                area: Some(area.clone()),
                ..resource(BridgeResourceKind::Pages)
            },
            move |change| {
                record.lock().unwrap().push(change);
                true
            },
        )
        .unwrap();
    workspace
        .apply(BridgeMutation {
            page: Some(page.clone()),
            text: Some("Porto".into()),
            ..mutation(BridgeMutationKind::RenamePage)
        })
        .unwrap();
    workspace
        .apply(BridgeMutation {
            area: Some(area.clone()),
            text: Some("Braga".into()),
            ..mutation(BridgeMutationKind::CreatePage)
        })
        .unwrap();
    let seen: Vec<(Option<String>, i64)> = seen
        .lock()
        .unwrap()
        .iter()
        .map(|change| (change.resource.page.clone(), change.seq))
        .collect();
    assert_eq!(
        seen,
        [(None, 1), (Some(page.clone()), 2), (None, 3)],
        "a rename names its Page, and the area's sequence counts it"
    );
    let one = workspace
        .query(BridgeQuery {
            area: Some(area),
            page: Some(page),
            ..query(BridgeQueryKind::Pages)
        })
        .unwrap();
    assert_eq!(one.count, 1);
    assert_eq!(one.pages[0].title, "Porto", "the Page is read by its id");
}

#[test]
fn every_way_a_subscription_ends_leaves_nothing_behind() {
    let (_folder, workspace) = open("ends");
    let areas = || resource(BridgeResourceKind::Areas);
    workspace.watch(1, areas(), |_| false).unwrap();
    workspace.close(1);
    let mut first = true;
    workspace
        .watch(2, areas(), move |_| std::mem::take(&mut first))
        .unwrap();
    lisbon(&workspace);
    workspace.close(2);

    workspace.close(3);
    let heard = Arc::new(Mutex::new(0));
    let counted = heard.clone();
    workspace
        .watch(3, areas(), move |_| {
            *counted.lock().unwrap() += 1;
            true
        })
        .unwrap();
    workspace.watch(4, areas(), |_| true).unwrap();
    assert!(
        workspace.watch(4, areas(), |_| true).is_err(),
        "an open subscription keeps its id"
    );
    workspace.close(4);
    workspace
        .apply(BridgeMutation {
            text: Some("Home".into()),
            ..mutation(BridgeMutationKind::CreateArea)
        })
        .unwrap();
    assert_eq!(
        *heard.lock().unwrap(),
        0,
        "a close that overtook its subscription ends it quietly"
    );

    let nameless = || resource(BridgeResourceKind::Views);
    assert!(workspace.watch(5, nameless(), |_| true).is_err());
    workspace.close(5);
    workspace.close(6);
    assert!(workspace.watch(6, nameless(), |_| true).is_err());

    assert_eq!(workspace.lifecycle_markers(), 0);
}

#[test]
fn a_page_nothing_follows_leaves_memory_after_each_call() {
    let (_folder, workspace) = open("release");
    let (_, page, block, _) = lisbon(&workspace);
    let id = liquid_core::PageId::parse(&page).unwrap();
    assert!(!workspace.is_loaded(&id), "after the write that made it");

    let views = BridgeResource {
        page: Some(page.clone()),
        ..resource(BridgeResourceKind::Views)
    };
    workspace.watch(1, views, |_| true).unwrap();
    assert_eq!(text(&workspace, &page, &block).unwrap(), "Five days");
    assert!(workspace.is_loaded(&id), "while followed");
    workspace.close(1);
    assert!(!workspace.is_loaded(&id));
    assert_eq!(text(&workspace, &page, &block).unwrap(), "Five days");
    assert!(!workspace.is_loaded(&id), "after a read nothing follows");
    let refused = workspace.apply(typed(&page, &block, 99, "x"));
    assert_eq!(refused.unwrap_err(), "text position out of range");
    assert!(!workspace.is_loaded(&id), "after a refused write");
}

#[test]
fn reads_and_writes_refuse_malformed_requests() {
    let (_folder, workspace) = open("refuse");
    let (area, page, block, _) = lisbon(&workspace);

    let unknown = workspace.apply(BridgeMutation {
        page: Some("trips".into()),
        text: Some("x".into()),
        ..mutation(BridgeMutationKind::AddSection)
    });
    assert_eq!(unknown.unwrap_err(), "page is missing or no identity");
    let untitled = workspace.apply(BridgeMutation {
        page: Some(page.clone()),
        ..mutation(BridgeMutationKind::RenamePage)
    });
    assert_eq!(untitled.unwrap_err(), "text is missing");
    let backwards = workspace.apply(BridgeMutation {
        page: Some(page.clone()),
        block: Some(block),
        text: Some("x".into()),
        at: -1,
        ..mutation(BridgeMutationKind::EditText)
    });
    assert_eq!(backwards.unwrap_err(), "at is negative");
    let negative = workspace.query(BridgeQuery {
        start: -1,
        ..query(BridgeQueryKind::Areas)
    });
    assert_eq!(negative.unwrap_err(), "start is negative");
    let malformed_id = workspace.apply(BridgeMutation {
        area: Some(area),
        text: Some("Porto".into()),
        id: Some("not-an-id".into()),
        ..mutation(BridgeMutationKind::CreatePage)
    });
    assert_eq!(malformed_id.unwrap_err(), "id is missing or no identity");
}

#[test]
#[ignore = "needs the operating system's keychain"]
fn the_keychain_keeps_a_replica_key() {
    let keychain = crate::keys::Keychain;
    let name = "liquid-bridge-test";
    keychain.delete(name).unwrap();
    assert_eq!(keychain.read(name).unwrap(), None);
    keychain.write(name, &[5; 32]).unwrap();
    assert_eq!(keychain.read(name).unwrap(), Some([5; 32]));
    keychain.delete(name).unwrap();
    assert_eq!(keychain.read(name).unwrap(), None);

    let folder = Folder::new("keychain");
    lisbon(&LiquidWorkspace::open(folder.0.display().to_string()).unwrap());
    let reopened = LiquidWorkspace::open(folder.0.display().to_string()).unwrap();
    assert_eq!(areas(&reopened), 1);
    let key_name = std::fs::read_to_string(folder.0.join(KEY_NAME_FILE)).unwrap();
    keychain.delete(&key_name).unwrap();
}

#[test]
fn one_session_at_a_time_opens_a_replica_folder() {
    let folder = Folder::new("exclusive");
    let keys = Memory::default();
    let first = LiquidWorkspace::open_with(&folder.0, &keys).unwrap();
    let key = keys.only();

    let second = LiquidWorkspace::open_with(&folder.0, &Memory::default());
    assert_eq!(
        second.err().unwrap(),
        "another Liquid session holds this replica"
    );
    assert_eq!(keys.only(), key);
    drop(first);
    assert!(LiquidWorkspace::open_with(&folder.0, &keys).is_ok());
}

#[test]
fn sections_edit_break_and_join_through_the_bridge() {
    let (_folder, workspace) = open("text");
    let (_, page, block, view) = lisbon(&workspace);
    let edit = |kind, at, end, style, marks: Vec<BridgeMark>| BridgeSectionEdit {
        kind,
        at,
        end,
        text: String::new(),
        style,
        marks,
        level: 0,
    };
    let bold = BridgeMark {
        kind: BridgeMarkKind::Bold,
        url: None,
        formula: None,
        shown: None,
    };
    workspace
        .apply(BridgeMutation {
            page: Some(page.clone()),
            block: Some(block.clone()),
            edits: vec![
                edit(
                    BridgeSectionEditKind::Split,
                    5,
                    0,
                    BridgeTextStyle::Todo,
                    Vec::new(),
                ),
                edit(
                    BridgeSectionEditKind::Mark,
                    1,
                    5,
                    BridgeTextStyle::Paragraph,
                    vec![bold.clone()],
                ),
            ],
            ..mutation(BridgeMutationKind::EditSection)
        })
        .unwrap();
    let paragraphs = section(&workspace, &page, &block);
    assert_eq!(paragraphs.len(), 2);
    assert_eq!(paragraphs[0].runs[0].text, "Five");
    assert_eq!(paragraphs[0].runs[0].marks, std::slice::from_ref(&bold));
    assert_eq!(paragraphs[1].style, BridgeTextStyle::Todo);
    assert_eq!(paragraphs[1].runs[0].text, " days");

    let broken = workspace
        .apply(BridgeMutation {
            page: Some(page.clone()),
            view: Some(view.clone()),
            at: 5,
            ..mutation(BridgeMutationKind::BreakSection)
        })
        .unwrap();
    let (rest, rest_view) = (broken.block.unwrap(), broken.view.unwrap());
    assert_eq!(text(&workspace, &page, &block).as_deref(), Some("Five"));
    assert_eq!(text(&workspace, &page, &rest).as_deref(), Some(""));
    let join = |view: &str| BridgeMutation {
        page: Some(page.clone()),
        view: Some(view.into()),
        ..mutation(BridgeMutationKind::JoinSection)
    };
    assert_eq!(
        workspace.apply(join(&view)).unwrap_err(),
        "a Section starts here"
    );
    workspace.apply(join(&rest_view)).unwrap();
    assert_eq!(text(&workspace, &page, &block).as_deref(), Some("Five\n"));
    assert_eq!(text(&workspace, &page, &rest), None);
}

#[test]
fn a_tile_and_a_move_cross_the_bridge() {
    let (_folder, workspace) = open("arrange");
    let (_, page, _, first) = lisbon(&workspace);
    let second = workspace
        .apply(BridgeMutation {
            page: Some(page.clone()),
            after: Some(first.clone()),
            ..mutation(BridgeMutationKind::AddWhiteboardBlock)
        })
        .unwrap()
        .view
        .unwrap();
    let tile = BridgeTile {
        column: 4,
        span: 8,
        rows: None,
    };
    for write in [
        BridgeMutation {
            view: Some(second.clone()),
            tile: Some(tile),
            ..mutation(BridgeMutationKind::SetTile)
        },
        BridgeMutation {
            view: Some(second.clone()),
            last_view: Some(second.clone()),
            ..mutation(BridgeMutationKind::MoveViews)
        },
    ] {
        workspace
            .apply(BridgeMutation {
                page: Some(page.clone()),
                ..write
            })
            .unwrap();
    }
    let answer = workspace
        .query(BridgeQuery {
            page: Some(page),
            ..query(BridgeQueryKind::Views)
        })
        .unwrap();
    assert!(answer.arranged);
    let shown: Vec<_> = answer
        .views
        .iter()
        .map(|view| (view.id.clone(), view.tile))
        .collect();
    assert_eq!(shown, [(second.clone(), Some(tile)), (first.clone(), None)]);
}

#[test]
fn a_page_s_icon_crosses_the_bridge() {
    let (_folder, workspace) = open("icon");
    let (area, page, _, _) = lisbon(&workspace);
    workspace
        .apply(BridgeMutation {
            page: Some(page),
            text: Some("🧳".into()),
            ..mutation(BridgeMutationKind::SetPageIcon)
        })
        .unwrap();
    let pages = workspace
        .query(BridgeQuery {
            area: Some(area),
            ..query(BridgeQueryKind::Pages)
        })
        .unwrap()
        .pages;
    assert_eq!(pages[0].icon, "🧳");
}

#[test]
fn a_page_moves_inside_another_and_is_deleted_with_its_subpages_through_the_bridge() {
    let (_folder, workspace) = open("page-tree");
    let (area, lisbon, _, _) = lisbon(&workspace);
    let budget = workspace
        .apply(BridgeMutation {
            area: Some(area.clone()),
            text: Some("Budget".into()),
            ..mutation(BridgeMutationKind::CreatePage)
        })
        .unwrap()
        .page
        .unwrap();
    let pages = |workspace: &LiquidWorkspace| {
        workspace
            .query(BridgeQuery {
                area: Some(area.clone()),
                ..query(BridgeQueryKind::Pages)
            })
            .unwrap()
            .pages
    };
    workspace
        .apply(BridgeMutation {
            page: Some(budget.clone()),
            parent: Some(lisbon.clone()),
            ..mutation(BridgeMutationKind::MovePage)
        })
        .unwrap();
    assert_eq!(pages(&workspace)[1].parent, Some(lisbon.clone()));
    let inside = workspace.apply(BridgeMutation {
        page: Some(lisbon.clone()),
        parent: Some(budget.clone()),
        ..mutation(BridgeMutationKind::MovePage)
    });
    assert_eq!(inside.unwrap_err(), "a Page cannot move inside itself");

    workspace
        .apply(BridgeMutation {
            page: Some(lisbon),
            ..mutation(BridgeMutationKind::DeletePage)
        })
        .unwrap();
    assert!(pages(&workspace).is_empty());
}

#[test]
fn a_view_reports_an_app_block_and_an_unknown_kind_by_name() {
    let view = |kind| -> BridgeView {
        crate::mirror::Mirror::mirror(liquid_core::View {
            id: liquid_core::ViewId::parse("00000000000000000000000000000001").unwrap(),
            block: liquid_core::BlockId::parse("00000000000000000000000000000002").unwrap(),
            title: String::new(),
            kind,
            tabs: Vec::new(),
            tile: None,
        })
    };
    let app = view(liquid_core::BlockKind::App);
    assert_eq!((app.kind, app.kind_name), (BridgeBlockKind::App, None));
    let future = view(liquid_core::BlockKind::Unknown("future".into()));
    assert_eq!(
        (future.kind, future.kind_name.as_deref()),
        (BridgeBlockKind::Unknown, Some("future"))
    );
}
