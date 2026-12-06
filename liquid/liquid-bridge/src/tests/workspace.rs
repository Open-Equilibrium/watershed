use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use crate::api::database::{BridgeCell, BridgeCellKind, BridgeLayout};
use crate::api::replica::LiquidWorkspace;
use crate::api::section::{
    BridgeMark, BridgeMarkKind, BridgeParagraph, BridgeSectionEdit, BridgeSectionEditKind,
};
use crate::api::workspace::{
    BridgeBlockKind, BridgeChange, BridgeFound, BridgeMutation, BridgeMutationKind, BridgeQuery,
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
fn a_replica_opens_again_with_the_key_the_keychain_holds() {
    let folder = Folder::new("reopen");
    let keys = Memory::default();
    let (area, page, block, _) = lisbon(&LiquidWorkspace::open_with(&folder.0, &keys).unwrap());

    let workspace = LiquidWorkspace::open_with(&folder.0, &keys).unwrap();
    let areas = workspace.query(query(BridgeQueryKind::Areas)).unwrap();
    assert_eq!((areas.count, areas.areas[0].name.as_str()), (1, "Trips"));
    let pages = workspace
        .query(BridgeQuery {
            area: Some(area),
            ..query(BridgeQueryKind::Pages)
        })
        .unwrap();
    assert_eq!(pages.pages[0].title, "Lisbon");
    assert_eq!(text(&workspace, &page, &block).unwrap(), "Five days");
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
fn a_moved_replica_opens_with_its_key() {
    let (folder, keys) = seeded("moved");
    let moved = Folder::new("moved-to");
    std::fs::rename(&folder.0, &moved.0).unwrap();

    let workspace = LiquidWorkspace::open_with(&moved.0, &keys).unwrap();
    assert_eq!(areas(&workspace), 1);
    assert!(moved.0.join(KEY_NAME_FILE).is_file());
}

#[test]
fn a_replica_whose_file_is_missing_is_not_opened_as_a_new_workspace() {
    let (folder, keys) = seeded("missing-file");
    let file = folder.0.join("replica.db");
    std::fs::remove_file(&file).unwrap();

    let error = LiquidWorkspace::open_with(&folder.0, &keys).err().unwrap();
    assert!(error.contains("is missing"), "{error}");
    assert!(!file.exists());
    assert_eq!(
        LiquidWorkspace::missing_with(&folder.0, &keys).unwrap(),
        Some(file.display().to_string())
    );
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
fn a_chosen_file_replaces_the_missing_replica_file_when_the_key_opens_it() {
    let (folder, keys) = seeded("adopt");
    let elsewhere = Folder::new("adopt-elsewhere");
    std::fs::create_dir_all(&elsewhere.0).unwrap();
    let chosen = elsewhere.0.join("moved.db");
    std::fs::rename(folder.0.join("replica.db"), &chosen).unwrap();

    LiquidWorkspace::adopt_with(&folder.0, &chosen, &keys).unwrap();
    assert!(chosen.is_file(), "the chosen file is copied, not moved");
    assert_eq!(
        LiquidWorkspace::missing_with(&folder.0, &keys).unwrap(),
        None
    );
    let workspace = LiquidWorkspace::open_with(&folder.0, &keys).unwrap();
    assert_eq!(areas(&workspace), 1);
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
fn a_chosen_file_never_replaces_a_present_replica() {
    let (folder, keys) = seeded("adopt-present");
    let (other, _) = seeded("adopt-present-other");

    let error = LiquidWorkspace::adopt_with(&folder.0, &other.0.join("replica.db"), &keys)
        .err()
        .unwrap();
    assert!(error.contains("present"), "{error}");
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
fn a_path_entry_holding_another_key_is_kept() {
    let (folder, keys) = seeded("other-key");
    let path = path_name(&folder.0).unwrap();
    let other = [7; 32];
    keys.write(&path, &other).unwrap();

    assert!(LiquidWorkspace::open_with(&folder.0, &keys).is_ok());
    assert_eq!(keys.read(&path).unwrap(), Some(other));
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
fn a_write_reaches_only_the_subscribers_of_what_it_changed() {
    let (_folder, workspace) = open("notify");
    let (_, page, block, view) = lisbon(&workspace);
    let seen: Arc<Mutex<Vec<(i64, BridgeChange)>>> = Arc::default();
    let follow = |id: i64, resource: BridgeResource| {
        let seen = seen.clone();
        workspace
            .watch(id, resource, move |change| {
                seen.lock().unwrap().push((id, change));
                true
            })
            .unwrap();
    };
    follow(1, resource(BridgeResourceKind::Areas));
    follow(
        2,
        BridgeResource {
            page: Some(page.clone()),
            ..resource(BridgeResourceKind::Views)
        },
    );
    follow(
        3,
        BridgeResource {
            page: Some(page.clone()),
            block: Some(block.clone()),
            ..resource(BridgeResourceKind::Block)
        },
    );

    for insert in ["Our ", "Six "] {
        workspace.apply(typed(&page, &block, 1, insert)).unwrap();
    }
    workspace
        .apply(BridgeMutation {
            page: Some(page.clone()),
            view: Some(view),
            ..mutation(BridgeMutationKind::RemoveView)
        })
        .unwrap();

    let seen: Vec<(i64, i64)> = seen
        .lock()
        .unwrap()
        .iter()
        .map(|(id, change)| (*id, change.seq))
        .collect();
    assert_eq!(
        seen,
        [(1, 1), (2, 1), (3, 0), (3, 1), (3, 2), (2, 2), (3, 3)]
    );
    assert_eq!(text(&workspace, &page, &block), None);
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
fn a_subscription_follows_its_resource_whatever_else_it_names() {
    let (_folder, workspace) = open("normalize");
    let (area, page, _, _) = lisbon(&workspace);
    let seen: Arc<Mutex<Vec<i64>>> = Arc::default();
    let record = seen.clone();
    let views = BridgeResource {
        area: Some(area),
        page: Some(page.clone()),
        block: Some("ignored".into()),
        ..resource(BridgeResourceKind::Views)
    };
    workspace
        .watch(1, views, move |change| {
            record.lock().unwrap().push(change.seq);
            true
        })
        .unwrap();
    workspace
        .apply(BridgeMutation {
            page: Some(page),
            text: Some("Tram 28".into()),
            ..mutation(BridgeMutationKind::AddSection)
        })
        .unwrap();
    assert_eq!(*seen.lock().unwrap(), [1, 2]);
    let nameless = workspace.watch(2, resource(BridgeResourceKind::Views), |_| true);
    assert_eq!(nameless.unwrap_err(), "page is missing or no identity");
}

#[test]
fn reads_and_writes_refuse_malformed_requests() {
    let (_folder, workspace) = open("refuse");
    let (_, page, block, _) = lisbon(&workspace);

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
}

#[test]
fn a_window_never_exceeds_its_cap() {
    let (_folder, workspace) = open("window");
    let (_, page, _, mut after) = lisbon(&workspace);
    let views = BridgeResource {
        page: Some(page.clone()),
        ..resource(BridgeResourceKind::Views)
    };
    workspace.watch(1, views, |_| true).unwrap();
    for day in 0..MAX_WINDOW + 10 {
        after = workspace
            .apply(BridgeMutation {
                page: Some(page.clone()),
                after: Some(after),
                text: Some(format!("Day {day}")),
                ..mutation(BridgeMutationKind::AddSection)
            })
            .unwrap()
            .view
            .unwrap();
    }
    let views = workspace
        .query(BridgeQuery {
            page: Some(page),
            limit: i64::MAX,
            ..query(BridgeQueryKind::Views)
        })
        .unwrap();
    assert_eq!(views.views.len() as i64, MAX_WINDOW);
    assert_eq!(views.count, MAX_WINDOW + 11);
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

#[cfg(unix)]
#[test]
fn a_folder_whose_path_is_not_utf8_has_no_key_name() {
    use std::os::unix::ffi::OsStrExt;
    let folder = std::ffi::OsStr::from_bytes(b"/nonexistent/replica-\x80");
    assert!(path_name(std::path::Path::new(folder)).is_err());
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

#[derive(Default)]
struct PausedLookup {
    keys: Memory,
    paused: std::sync::atomic::AtomicBool,
    reached: Option<std::sync::Barrier>,
    resume: Option<std::sync::Barrier>,
}

impl Keys for PausedLookup {
    fn read(&self, name: &str) -> Result<Option<[u8; 32]>, String> {
        let found = self.keys.read(name);
        if !self.paused.swap(true, std::sync::atomic::Ordering::SeqCst) {
            self.reached.as_ref().unwrap().wait();
            self.resume.as_ref().unwrap().wait();
        }
        found
    }

    fn write(&self, name: &str, key: &[u8; 32]) -> Result<(), String> {
        self.keys.write(name, key)
    }

    fn delete(&self, name: &str) -> Result<(), String> {
        self.keys.delete(name)
    }
}

#[test]
fn a_second_session_cannot_make_a_key_while_the_first_is_making_one() {
    let folder = Folder::new("first-key");
    let keys = PausedLookup {
        reached: Some(std::sync::Barrier::new(2)),
        resume: Some(std::sync::Barrier::new(2)),
        ..PausedLookup::default()
    };
    let (first, second) = std::thread::scope(|scope| {
        let first = scope.spawn(|| LiquidWorkspace::open_with(&folder.0, &keys).map(drop).err());
        keys.reached.as_ref().unwrap().wait();
        let second = LiquidWorkspace::open_with(&folder.0, &keys).map(drop).err();
        keys.resume.as_ref().unwrap().wait();
        (first.join().unwrap(), second)
    });
    assert_eq!(first, None);
    assert_eq!(
        second.as_deref(),
        Some("another Liquid session holds this replica")
    );
    assert!(keys.keys.only().is_some());
    assert!(LiquidWorkspace::open_with(&folder.0, &keys.keys).is_ok());
}

#[test]
fn a_lock_held_only_for_a_moment_is_waited_for() {
    let folder = Folder::new("moment");
    std::fs::create_dir_all(&folder.0).unwrap();
    let held = std::fs::File::create(folder.0.join("replica.lock")).unwrap();
    held.lock().unwrap();
    let release = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(50));
        drop(held);
    });
    assert!(LiquidWorkspace::open_with(&folder.0, &Memory::default()).is_ok());
    release.join().unwrap();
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

#[cfg(any(unix, windows))]
#[test]
fn opening_never_writes_through_a_linked_lock_file() {
    let folder = Folder::new("link");
    std::fs::create_dir_all(&folder.0).unwrap();
    let elsewhere = folder.0.join("notes.txt");
    std::fs::write(&elsewhere, "keep me").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&elsewhere, folder.0.join("replica.lock")).unwrap();
    #[cfg(windows)]
    std::os::windows::fs::symlink_file(&elsewhere, folder.0.join("replica.lock")).unwrap();

    let opened = LiquidWorkspace::open_with(&folder.0, &Memory::default());
    assert!(opened.is_err(), "a linked lock file is refused");
    assert_eq!(std::fs::read_to_string(&elsewhere).unwrap(), "keep me");
}

#[test]
fn a_closing_workspace_keeps_its_replica_lock_until_its_database_has_closed() {
    struct Probe(PathBuf, Arc<Mutex<Option<bool>>>);
    impl Drop for Probe {
        fn drop(&mut self) {
            let lock = std::fs::File::open(self.0.join("replica.lock")).unwrap();
            let free = lock.try_lock().is_ok();
            *self.1.lock().unwrap() = Some(free);
        }
    }
    let (folder, workspace) = open("closing");
    let free: Arc<Mutex<Option<bool>>> = Arc::default();
    let probe = Probe(folder.0.clone(), free.clone());
    workspace
        .watch(1, resource(BridgeResourceKind::Areas), move |_| {
            let _ = &probe;
            true
        })
        .unwrap();
    drop(workspace);
    assert_eq!(*free.lock().unwrap(), Some(false), "the lock is still held");
}

#[test]
fn a_workspace_whose_call_failed_midway_refuses_every_later_call() {
    let (_folder, workspace) = open("poisoned");
    let mut registered = false;
    workspace
        .watch(1, resource(BridgeResourceKind::Areas), move |_| {
            assert!(!registered, "a subscriber failed");
            registered = true;
            true
        })
        .unwrap();
    let create = || BridgeMutation {
        text: Some("Trips".into()),
        ..mutation(BridgeMutationKind::CreateArea)
    };
    let failed =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| workspace.apply(create())));
    assert!(failed.is_err());

    let stopped = "the Workspace stopped after an internal error; quit and reopen Liquid";
    assert_eq!(workspace.apply(create()).err().unwrap(), stopped);
    assert_eq!(
        workspace
            .query(query(BridgeQueryKind::Areas))
            .err()
            .unwrap(),
        stopped
    );
    let watched = workspace.watch(2, resource(BridgeResourceKind::Areas), |_| true);
    assert_eq!(watched.err().unwrap(), stopped);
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
fn search_finds_pages_and_text_across_the_bridge() {
    let (_folder, workspace) = open("search");
    let (_, page, block, _) = lisbon(&workspace);
    let hits = workspace
        .query(BridgeQuery {
            search: Some("five da".into()),
            limit: 5,
            ..query(BridgeQueryKind::Search)
        })
        .unwrap()
        .hits;
    assert_eq!(
        hits.iter()
            .map(|hit| (hit.found, hit.id.as_str(), hit.page.as_deref()))
            .collect::<Vec<_>>(),
        [(BridgeFound::Text, block.as_str(), Some(page.as_str()))]
    );
    let pages = workspace
        .query(BridgeQuery {
            search: Some("lis".into()),
            ..query(BridgeQueryKind::Search)
        })
        .unwrap()
        .hits;
    assert_eq!(pages[0].found, BridgeFound::Page);
}

#[test]
fn search_finds_table_rows_across_the_bridge() {
    let (_folder, workspace) = open("search rows");
    let (_, page, _, view) = lisbon(&workspace);
    let table = workspace
        .apply(BridgeMutation {
            page: Some(page.clone()),
            after: Some(view),
            text: Some("Expenses".into()),
            ..mutation(BridgeMutationKind::AddDatabaseBlock)
        })
        .unwrap()
        .block
        .unwrap();
    let name = workspace
        .query(BridgeQuery {
            block: Some(table.clone()),
            ..query(BridgeQueryKind::Database)
        })
        .unwrap()
        .database
        .unwrap()
        .fields[0]
        .id
        .clone();
    let row = workspace
        .apply(BridgeMutation {
            block: Some(table.clone()),
            last: true,
            ..mutation(BridgeMutationKind::AddRow)
        })
        .unwrap()
        .row
        .unwrap();
    workspace
        .apply(BridgeMutation {
            block: Some(table.clone()),
            row: Some(row.clone()),
            field: Some(name),
            cell: Some(BridgeCell {
                kind: BridgeCellKind::Text,
                text: Some("Dinner".into()),
                number: 0.0,
                checked: false,
                files: Vec::new(),
                links: Vec::new(),
            }),
            ..mutation(BridgeMutationKind::SetCell)
        })
        .unwrap();
    let hits = workspace
        .query(BridgeQuery {
            search: Some("dinner".into()),
            limit: 5,
            ..query(BridgeQueryKind::Search)
        })
        .unwrap()
        .hits;
    assert_eq!(
        hits.iter()
            .map(|hit| (hit.found, hit.id.as_str(), hit.text.as_str()))
            .collect::<Vec<_>>(),
        [(
            BridgeFound::Row,
            format!("{table}/{row}").as_str(),
            "Dinner"
        )]
    );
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
    let view = |kind| {
        BridgeView::of(liquid_core::View {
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
