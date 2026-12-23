use std::sync::Arc;
use std::time::{Duration, Instant};

use liquid_core::{Action, Operation};

use super::opening::Memory;
use super::space::{Space, all_of, every_entry, mutation, query};
use super::workspace::{Folder, typed};
use crate::api::replica::LiquidWorkspace;
use crate::api::workspace::{BridgeResource, BridgeResourceKind};
use crate::state::locked;
use crate::tidy::tidy;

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
    let typed = |action: &Action| {
        let text = serde_json::to_string(&action.operation).unwrap();
        matches!(action.operation, Operation::Mutation(_)) && text.contains("EditSection")
    };
    let history = history.unwrap();
    history.iter().filter(|action| typed(action)).count()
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
    assert!(typed_actions(&space) < 16);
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
            if let [line] = &shown[..] {
                assert_eq!(line.runs[0].text, text, "{name}");
            }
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
    workspace.make(typed(&page, &block, 1, "last words"));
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
    assert_eq!(typed_actions(&workspace), 1);
    let section = query!(Section, page = &page, block = &block);
    let text = &workspace.find(section).section[0].runs[0].text;
    assert_eq!(text, "last words");
}
