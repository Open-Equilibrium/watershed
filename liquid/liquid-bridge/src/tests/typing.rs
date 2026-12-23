use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use liquid_core::{Action, Operation, PersonId, Workspace};

use super::opening::Memory;
use super::space::{Space, all_of, every_entry, mutation, query};
use super::workspace::{Folder, typed};
use crate::api::replica::LiquidWorkspace;
use crate::api::workspace::{BridgeChange, BridgeResource, BridgeResourceKind};
use crate::replica_store::Replica;
use crate::state::{Inner, locked};
use crate::tidy::tidy;
use crate::typing::rest;

fn is_open(workspace: &LiquidWorkspace) -> bool {
    let inner = locked(&workspace.inner);
    inner.workspace.typing_rests_in().is_some()
}

fn keys(space: &Space, text: &str) {
    for (at, key) in (1..).zip(text.chars()) {
        space.make(typed(&space.page, &space.block, at, &key.to_string()));
    }
}

fn typed_actions(workspace: &LiquidWorkspace) -> usize {
    let history = workspace.with_core(|core| core.history(None, 200).unwrap());
    let history = history.unwrap();
    history.iter().filter(|action| typed_action(action)).count()
}

fn typed_action(action: &Action) -> bool {
    let text = serde_json::to_string(&action.operation).unwrap();
    matches!(action.operation, Operation::Mutation(_)) && text.contains("EditSection")
}

fn stored_actions(workspace: &LiquidWorkspace) -> usize {
    let history = locked(&workspace.inner)
        .workspace
        .history(None, 500)
        .unwrap();
    history.iter().filter(|action| typed_action(action)).count()
}

#[test]
fn typing_ends_by_itself_after_a_rest() {
    let space = Space::new("typing-rests");
    space.rest_nothing();
    keys(&space, "Porto and Braga ");
    let until = Instant::now() + Duration::from_secs(30);
    while is_open(&space) {
        assert!(Instant::now() < until, "nothing ended the typing");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        !space.is_loaded(&space.page_id()),
        "a Page nothing follows leaves memory"
    );
    assert!((1..16).contains(&typed_actions(&space)));
    assert_eq!(space.text(&space.block), ["Porto and Braga Five days"]);
}

#[test]
fn a_call_ends_typing_first_and_the_typed_section_reads_beside_it() {
    let space = Space::new("typing-ends");
    let table = space.table("Costs");
    let shared = Arc::downgrade(&space.inner);
    let calls: [(&str, &dyn Fn()); 9] = [
        ("query", &|| drop(space.find(query!(Areas)))),
        ("history", &|| drop(space.entries(every_entry()))),
        ("pages", &|| {
            let reader = space.pages_reader(space.area.clone()).unwrap();
            drop(reader.read().unwrap());
        }),
        ("reviews", &|| drop(space.pending_reader().read().unwrap())),
        ("mutation", &|| drop(space.row(&table))),
        ("agent", &|| {
            let title = "Lisboa".to_owned();
            let page = space.page_id();
            space.as_scribe(liquid_core::Mutation::RenamePage { page, title });
        }),
        ("follow", &|| {
            drop(space.hear(7, all_of(BridgeResourceKind::Areas)));
        }),
        ("close", &|| space.close(7)),
        ("tidy", &|| tidy(&shared, || true).unwrap()),
    ];
    let mut text = "Five days".to_owned();
    for (name, call) in calls {
        let section = space
            .section_reader(space.page.clone(), space.block.clone())
            .unwrap();
        let before = typed_actions(&space);
        let open = (0..100).any(|_| {
            space.make(typed(&space.page, &space.block, 1, "x"));
            text.insert(0, 'x');
            let shown = section.read().unwrap().paragraphs;
            let [line] = &shown[..] else {
                panic!("{name}: one line, not {shown:?}")
            };
            assert_eq!(line.runs[0].text, text, "{name}");
            is_open(&space)
        });
        assert!(open, "{name}: reading its Section leaves typing open");
        call();
        assert!(!is_open(&space), "{name}");
        assert!(typed_actions(&space) > before, "{name}");
        assert_eq!(space.text(&space.block), [text.as_str()], "{name}");
    }
}

#[test]
fn followers_hear_each_key_once_and_not_the_end_of_typing() {
    let space = Space::new("typing-heard");
    let block = BridgeResource {
        page: Some(space.page.clone()),
        block: Some(space.block.clone()),
        ..all_of(BridgeResourceKind::Block)
    };
    let heard = space.hear(1, block);
    keys(&space, "Porto");
    assert!(typed_actions(&space) >= 1);
    let heard: Vec<_> = heard.lock().unwrap().iter().map(|one| one.seq).collect();
    assert_eq!(heard, [0, 1, 2, 3, 4, 5]);
}

#[test]
fn closing_keeps_what_was_typed_as_an_action() {
    let folder = Folder::new("typing-closed");
    let keep = Memory::default();
    let workspace = LiquidWorkspace::open_with(&folder.0, &keep).unwrap();
    let area = workspace.make(mutation!(CreateArea, text = "Trips"));
    let page = workspace.make(mutation!(CreatePage, area = area.area, text = "Lisbon"));
    let page = page.page.unwrap();
    let made = workspace.make(mutation!(AddSection, page = &page, text = ""));
    let block = made.block.unwrap();
    let mut text = "last words".to_owned();
    for (at, key) in (1..).zip(text.chars()) {
        workspace.make(typed(&page, &block, at, &key.to_string()));
    }
    let open = (0..100).any(|_| {
        workspace.make(typed(&page, &block, 1, "x"));
        text.insert(0, 'x');
        is_open(&workspace)
    });
    assert!(open, "typing is open when the Workspace closes");
    let before = stored_actions(&workspace);
    drop(workspace);
    let store = liquid_storage::Sqlite::open(
        &folder.0.join(crate::keys::DATABASE_FILE),
        &keep.only().unwrap(),
    );
    let mut store = store.unwrap();
    let left = liquid_core::Store::kept(&mut store, liquid_core::KeptKind::Typing, "section");
    assert_eq!(left, Ok(None));
    drop(store);
    let workspace = LiquidWorkspace::open_with(&folder.0, &keep).unwrap();
    assert_eq!(typed_actions(&workspace), before + 1);
    let section = query!(Section, page = &page, block = &block);
    assert_eq!(workspace.find(section).section[0].runs[0].text, text);
}

struct Failing {
    workspace: LiquidWorkspace,
    full: Arc<AtomicBool>,
    page: String,
    block: String,
    other: String,
    _folder: Folder,
}

impl Failing {
    fn new(name: &str) -> Self {
        let folder = Folder::new(name);
        std::fs::create_dir_all(&folder.0).unwrap();
        let store = liquid_storage::Sqlite::open(&folder.0.join("liquid.db"), &[7; 32]).unwrap();
        let full = Arc::new(AtomicBool::new(false));
        let store = Replica::Failing(store, full.clone());
        let core = Workspace::create(PersonId::new("owner"), store).unwrap();
        let workspace = LiquidWorkspace::around(Inner::new(core, None), false);
        let area = workspace.make(mutation!(CreateArea, text = "Trips")).area;
        let page = || {
            let made = workspace.make(mutation!(CreatePage, area = area.clone(), text = "Lisbon"));
            made.page.unwrap()
        };
        let (page, other) = (page(), page());
        let block = workspace.make(mutation!(AddSection, page = &page, text = ""));
        Self {
            block: block.block.unwrap(),
            workspace,
            full,
            page,
            other,
            _folder: folder,
        }
    }

    fn fill(&self, full: bool) {
        self.full.store(full, Ordering::SeqCst);
    }

    fn text(&self) -> String {
        let section = query!(Section, page = &self.page, block = &self.block);
        self.workspace.find(section).section[0].runs[0].text.clone()
    }

    fn told(&self) -> Option<String> {
        self.workspace.find(query!(Workspace)).unsaved
    }

    fn hear(&self) -> Arc<Mutex<Vec<BridgeChange>>> {
        let heard: Arc<Mutex<Vec<BridgeChange>>> = Arc::default();
        let sink = heard.clone();
        let all = all_of(BridgeResourceKind::Workspace);
        let deliver = move |change| {
            sink.lock().unwrap().push(change);
            true
        };
        self.workspace.watch(1, all, deliver).unwrap();
        heard
    }

    fn open_a_draft(&self) {
        locked(&self.workspace.inner).typing = Some(channel().0);
        self.workspace.make(typed(&self.page, &self.block, 1, "a"));
        assert!(is_open(&self.workspace));
    }
}

#[test]
fn a_full_disk_is_told_once_and_every_read_works() {
    let failing = Failing::new("typing-full");
    let heard = failing.hear();
    failing.open_a_draft();
    heard.lock().unwrap().clear();
    failing.fill(true);
    assert_eq!(failing.text(), "a", "the draft shows");
    let areas = failing.workspace.find(query!(Areas));
    assert_eq!(areas.count, 1);
    assert!(!is_open(&failing.workspace));
    assert_eq!(heard.lock().unwrap().len(), 1, "one change is heard");
    assert_eq!(failing.told().as_deref(), Some("the disk is full"));
    assert_eq!(failing.told(), None);
    let page = mutation!(RenamePage, page = &failing.other, text = "Braga");
    let refused = failing.workspace.apply(page.clone()).unwrap_err();
    assert_eq!(refused, "the disk is full");
    let refused = failing
        .workspace
        .apply(typed(&failing.page, &failing.block, 1, "b"));
    assert_eq!(refused.unwrap_err(), "the disk is full");
    assert_eq!(failing.told(), None, "the refused change says it itself");
    failing.fill(false);
    failing.workspace.make(page);
    assert_eq!((failing.text().as_str(), failing.told()), ("a", None));
    assert_eq!(stored_actions(&failing.workspace), 1);
}

#[test]
fn a_failed_end_of_typing_is_tried_again_after_growing_pauses() {
    let failing = Failing::new("typing-again");
    failing.open_a_draft();
    failing.fill(true);
    let shared = Arc::downgrade(&failing.workspace.inner);
    let mut pause = Duration::from_secs(1);
    while rest(&shared, &mut pause).is_some_and(|left| !left.is_zero())
        && is_open(&failing.workspace)
    {
        std::thread::sleep(Duration::from_millis(50));
    }
    let pauses: Vec<u64> = (0..7)
        .map(|_| rest(&shared, &mut pause).unwrap().as_secs())
        .collect();
    assert_eq!(pauses, [2, 4, 8, 16, 32, 60, 60]);
    failing.fill(false);
    assert_eq!(rest(&shared, &mut pause), None);
    assert_eq!(stored_actions(&failing.workspace), 1);
    failing.open_a_draft();
    let left = rest(&shared, &mut pause).unwrap();
    assert!(left <= Duration::from_secs(1));
    assert_eq!(pause, Duration::from_secs(1), "the pauses begin anew");
}

#[test]
fn a_disk_that_works_again_gets_the_draft_without_another_call() {
    let failing = Failing::new("typing-back");
    crate::typing::start(&failing.workspace.inner).unwrap();
    let heard = failing.hear();
    failing
        .workspace
        .make(typed(&failing.page, &failing.block, 1, "a"));
    failing.fill(true);
    let until = Instant::now() + Duration::from_secs(30);
    let wait = |done: &dyn Fn() -> bool| {
        while !done() {
            assert!(Instant::now() < until, "nothing happened");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    wait(&|| heard.lock().unwrap().len() > 1 || stored_actions(&failing.workspace) > 0);
    failing.fill(false);
    wait(&|| stored_actions(&failing.workspace) == 1);
}

#[test]
fn without_its_thread_each_key_is_an_action_at_once() {
    let failing = Failing::new("typing-alone");
    for at in 1..4 {
        failing
            .workspace
            .make(typed(&failing.page, &failing.block, at, "a"));
        assert!(!is_open(&failing.workspace));
        assert_eq!(stored_actions(&failing.workspace), at as usize);
    }
}
