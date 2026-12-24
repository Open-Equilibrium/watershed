use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use liquid_core::{
    Action, BlockId, Document, Mutation, Operation, Origin, PageId, PersonId, Request, Store,
    Workspace,
};

use super::opening::Memory;
use super::space::{Space, all_of, every_entry, mutation, query};
use super::workspace::{Folder, typed};
use crate::api::replica::LiquidWorkspace;
use crate::api::templates::BridgeCopied;
use crate::api::workspace::{BridgeChange, BridgeResource, BridgeResourceKind};
use crate::replica_store::{Fails, Replica};
use crate::state::{Inner, locked};
use crate::tidy::tidy;
use crate::typing::{Retry, rest};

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
    let (table, other) = (space.table("Costs"), space.table("Bills"));
    let row = space.row(&table);
    let shared = Arc::downgrade(&space.inner);
    let calls: [(&str, &dyn Fn()); 25] = [
        ("query", &|| drop(space.find(query!(Areas)))),
        ("history", &|| drop(space.entries(every_entry()))),
        ("pages", &|| {
            let reader = space.pages_reader(space.area.clone()).unwrap();
            drop(reader.read().unwrap());
        }),
        ("reviews", &|| drop(space.pending_reader().read().unwrap())),
        ("versions", &|| {
            let reader = space.versions_reader(space.page.clone()).unwrap();
            assert!(!reader.read().unwrap().versions.is_empty());
        }),
        ("chart", &|| {
            let asked = query!(Chart, page = &space.page, block = &space.block);
            assert!(space.find(asked).chart.is_none());
        }),
        ("zone", &|| space.set_zone(Vec::new()).unwrap()),
        ("picture", &|| {
            let (page, block) = (space.page.clone(), space.block.clone());
            space.app_picture(page, block, "a.png".into()).unwrap_err();
        }),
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
        ("comments", &|| {
            let asked = space.find(query!(Comments, page = &space.page));
            assert!(asked.comments.is_some());
        }),
        ("mention", &|| {
            let said = space.mention(space.page.clone(), "Seen".into(), None);
            assert!(said.unwrap().comment.is_some());
        }),
        ("accept mention", &|| {
            assert!(!space.accept_mention("none".into()).unwrap());
        }),
        ("known agents", &|| drop(space.known_agents().unwrap())),
        ("move offer", &|| {
            let rows = vec![row.clone()];
            space
                .move_offer(table.clone(), rows, other.clone())
                .unwrap();
        }),
        ("stays behind", &|| {
            assert!(space.stays_behind(table.clone()).unwrap().is_empty());
        }),
        ("workers", &|| {
            let none = "0".repeat(32);
            space.proposed_workers(none).unwrap_err();
        }),
        ("known hosts", &|| {
            assert!(space.known_hosts().unwrap().linked.is_empty());
        }),
        ("forgotten hosts", &|| {
            space.unlink_forgotten_hosts().unwrap()
        }),
        ("pairing", &|| {
            space.choose_pairing("0".repeat(32)).unwrap_err();
        }),
        ("templates", &|| drop(space.templates().unwrap())),
        ("template along", &|| {
            let copied = BridgeCopied {
                pages: false,
                parts: Vec::new(),
            };
            space.template_along(space.page.clone(), copied).unwrap();
        }),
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

pub(super) struct Failing {
    pub(super) workspace: LiquidWorkspace,
    fails: Arc<Mutex<Fails>>,
    pub(super) area: String,
    pub(super) page: String,
    pub(super) block: String,
    pub(super) other: String,
    _folder: Folder,
}

impl Failing {
    pub(super) fn new(name: &str) -> Self {
        let folder = Folder::new(name);
        std::fs::create_dir_all(&folder.0).unwrap();
        let store = liquid_storage::Sqlite::open(&folder.0.join("liquid.db"), &[7; 32]).unwrap();
        let fails = Arc::new(Mutex::new(Fails::Nothing));
        let store = Replica::Failing(store, fails.clone());
        let core = Workspace::create(PersonId::new("owner"), store).unwrap();
        let workspace = LiquidWorkspace::around(Inner::new(core, None), false);
        let area = workspace.make(mutation!(CreateArea, text = "Trips"));
        let area = area.area.unwrap();
        let page = || {
            let made = workspace.make(mutation!(CreatePage, area = &area, text = "Lisbon"));
            made.page.unwrap()
        };
        let (page, other) = (page(), page());
        let block = workspace.make(mutation!(AddSection, page = &page, text = ""));
        Self {
            block: block.block.unwrap(),
            workspace,
            area,
            fails,
            page,
            other,
            _folder: folder,
        }
    }

    pub(super) fn fail(&self, fails: Fails) {
        *self.fails.lock().unwrap() = fails;
    }

    pub(super) fn fails(&self) -> Fails {
        *self.fails.lock().unwrap()
    }

    fn text(&self) -> String {
        let section = query!(Section, page = &self.page, block = &self.block);
        self.workspace.find(section).section[0].runs[0].text.clone()
    }

    pub(super) fn told(&self) -> Option<String> {
        self.workspace.find(query!(Workspace)).unsaved
    }

    fn hear(&self, resource: BridgeResource) -> Arc<Mutex<Vec<BridgeChange>>> {
        let heard: Arc<Mutex<Vec<BridgeChange>>> = Arc::default();
        let sink = heard.clone();
        let deliver = move |change| {
            sink.lock().unwrap().push(change);
            true
        };
        self.workspace.watch(1, resource, deliver).unwrap();
        heard.lock().unwrap().clear();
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
    let heard = failing.hear(all_of(BridgeResourceKind::Workspace));
    failing.open_a_draft();
    failing.fail(Fails::EveryWrite);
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
    failing.fail(Fails::Nothing);
    failing.workspace.make(page);
    assert_eq!((failing.text().as_str(), failing.told()), ("a", None));
    assert_eq!(stored_actions(&failing.workspace), 1);
}

#[test]
fn other_places_are_written_while_a_draft_waits_and_its_failure_is_told_once() {
    let failing = Failing::new("typing-waits");
    let heard = failing.hear(all_of(BridgeResourceKind::Workspace));
    failing.open_a_draft();
    failing.fail(Fails::PageWrites);
    for _ in 0..3 {
        locked(&failing.workspace.inner)
            .finish_typing()
            .unwrap_err();
    }
    assert_eq!(heard.lock().unwrap().len(), 1);
    let rename = |page: &str, title: &str| Mutation::RenamePage {
        page: PageId::parse(page).unwrap(),
        title: title.into(),
    };
    let applied = failing.workspace.change(|workspace, owner| {
        workspace.apply(Request {
            actor: owner.clone(),
            origin: Origin::Ui,
            mutation: rename(&failing.other, "Braga"),
        })
    });
    applied.unwrap();
    assert_eq!(failing.told().as_deref(), Some("the disk is full"));
    assert_eq!(failing.told(), None);
    assert_eq!(stored_actions(&failing.workspace), 0);
}

#[test]
fn a_change_that_is_refused_with_the_draft_says_it_alone() {
    let failing = Failing::new("typing-alone-told");
    failing.open_a_draft();
    failing.fail(Fails::EveryWrite);
    let page = mutation!(RenamePage, page = &failing.other, text = "Braga");
    let refused = failing.workspace.apply(page).unwrap_err();
    assert_eq!(refused, "the disk is full");
    assert_eq!(failing.told(), None);
}

#[test]
fn a_text_that_comes_back_with_another_change_is_announced() {
    let failing = Failing::new("typing-announced");
    failing.open_a_draft();
    let page = Document::Page(PageId::parse(&failing.page).unwrap());
    let mut store = {
        let mut inner = locked(&failing.workspace.inner);
        inner.workspace.replace_store(Replica::Closed)
    };
    let chunks = store.chunks(&page).unwrap();
    assert!(store.replace(&page, &chunks, b"spoiled".into()).unwrap());
    failing.fail(Fails::EveryWrite);
    let core = Workspace::open(store).unwrap();
    let failing = Failing {
        workspace: LiquidWorkspace::around(Inner::new(core, None), false),
        ..failing
    };
    locked(&failing.workspace.inner).typing = Some(channel().0);
    let heard = failing.hear(BridgeResource {
        area: Some(failing.area.clone()),
        ..all_of(BridgeResourceKind::Pages)
    });
    failing.fail(Fails::Nothing);
    failing
        .workspace
        .make(mutation!(RenameWorkspace, text = "Home"));
    assert!(!heard.lock().unwrap().is_empty());
}

#[test]
fn a_failed_end_of_typing_is_tried_again_after_growing_pauses() {
    let failing = Failing::new("typing-again");
    failing.open_a_draft();
    failing.fail(Fails::EveryWrite);
    let shared = Arc::downgrade(&failing.workspace.inner);
    let mut retry = Retry::default();
    let mut now = Instant::now();
    while rest(&shared, &mut retry, now).is_some_and(|left| !left.is_zero())
        && is_open(&failing.workspace)
    {
        std::thread::sleep(Duration::from_millis(50));
    }
    let mut left = rest(&shared, &mut retry, now).unwrap();
    assert_eq!(left, Duration::from_secs(1));
    let mut again = || {
        now += left;
        left = rest(&shared, &mut retry, now).unwrap();
        left.as_secs()
    };
    let pauses: Vec<u64> = (0..7).map(|_| again()).collect();
    assert_eq!(pauses, [2, 4, 8, 16, 32, 60, 60]);
    failing.fail(Fails::Nothing);
    now += left;
    assert_eq!(rest(&shared, &mut retry, now), None);
    assert_eq!(stored_actions(&failing.workspace), 1);
    failing.open_a_draft();
    let left = rest(&shared, &mut retry, now).unwrap();
    assert!(left <= Duration::from_secs(1));
    failing.fail(Fails::EveryWrite);
    locked(&failing.workspace.inner)
        .finish_typing()
        .unwrap_err();
    let left = rest(&shared, &mut retry, now).unwrap();
    assert_eq!(left, Duration::from_secs(1), "the pauses begin anew");
}

#[test]
fn reads_of_a_big_table_leave_a_held_draft_its_pause() {
    let failing = Failing::new("typing-beside-a-table");
    let workspace = &failing.workspace;
    let table = workspace.make(mutation!(CreateTable, area = &failing.area, text = "Costs"));
    let table = BlockId::parse(&table.block.unwrap()).unwrap();
    failing.open_a_draft();
    failing.fail(Fails::PageWrites);
    locked(&workspace.inner).finish_typing().unwrap_err();
    workspace.rest_last_table(Duration::from_secs(600));
    crate::typing::start(&workspace.inner).unwrap();
    for _ in 0..12 {
        let mut inner = locked(&workspace.inner);
        inner.workspace.database(&table).unwrap();
        inner.release_unfollowed();
        drop(inner);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(workspace.is_table_loaded(&table));
    failing.fail(Fails::Nothing);
    let read = Instant::now();
    while stored_actions(workspace) == 0 {
        assert!(read.elapsed().as_secs() < 20, "the draft waits too long");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_held_draft_is_not_tried_before_its_pause_is_over() {
    let failing = Failing::new("typing-not-early");
    failing.open_a_draft();
    failing.fail(Fails::EveryWrite);
    locked(&failing.workspace.inner)
        .finish_typing()
        .unwrap_err();
    failing.fail(Fails::Nothing);
    let shared = Arc::downgrade(&failing.workspace.inner);
    let (mut retry, now) = (Retry::default(), Instant::now());
    for passed in [0, 300, 999] {
        let now = now + Duration::from_millis(passed);
        let left = rest(&shared, &mut retry, now);
        assert_eq!(left, Some(Duration::from_millis(1_000 - passed)));
        assert_eq!(stored_actions(&failing.workspace), 0);
    }
    let left = rest(&shared, &mut retry, now + Duration::from_secs(1));
    assert_eq!((left, stored_actions(&failing.workspace)), (None, 1));
}

#[test]
fn a_disk_that_works_again_gets_the_draft_without_another_call() {
    let failing = Failing::new("typing-back");
    crate::typing::start(&failing.workspace.inner).unwrap();
    let heard = failing.hear(all_of(BridgeResourceKind::Workspace));
    failing.fail(Fails::PageWrites);
    failing
        .workspace
        .make(typed(&failing.page, &failing.block, 1, "a"));
    let until = Instant::now() + Duration::from_secs(30);
    let wait = |done: &dyn Fn() -> bool| {
        while !done() {
            assert!(Instant::now() < until, "nothing happened");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    wait(&|| !heard.lock().unwrap().is_empty());
    assert_eq!(stored_actions(&failing.workspace), 0);
    failing.fail(Fails::Nothing);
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
