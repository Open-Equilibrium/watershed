use std::time::{Duration, Instant};

use liquid_core::BlockId;

use super::space::{Space, all_of, mutation, query};
use super::workspace::typed;
use crate::api::workspace::{BridgeResource, BridgeResourceKind};

#[test]
fn followers_hear_each_change_once_with_its_page_and_sequence() {
    let space = Space::new("heard");
    let pages = space.hear(
        1,
        BridgeResource {
            area: Some(space.area.clone()),
            ..all_of(BridgeResourceKind::Pages)
        },
    );
    let workspace = space.hear(2, all_of(BridgeResourceKind::Workspace));
    space.make(mutation!(RenamePage, page = &space.page, text = "Porto"));
    space.make(mutation!(CreatePage, area = &space.area, text = "Braga"));
    space.make(mutation!(RenameWorkspace, text = "Home"));
    space.make(mutation!(SetWorkspaceIcon, text = "🏡"));
    let heard = pages.lock().unwrap();
    let heard: Vec<_> = heard
        .iter()
        .map(|change| (change.resource.page.clone(), change.seq))
        .collect();
    assert_eq!(heard, [(None, 1), (Some(space.page.clone()), 2), (None, 3)]);
    let heard = workspace.lock().unwrap();
    let heard: Vec<_> = heard.iter().map(|change| change.seq).collect();
    assert_eq!(heard, [0, 1, 2]);
    let read = space.find(query!(Workspace));
    assert_eq!(read.text.as_deref(), Some("Home"));
    assert_eq!(read.icon.as_deref(), Some("🏡"));
}

#[test]
fn every_way_a_subscription_ends_leaves_nothing_behind() {
    let space = Space::new("ends");
    let areas = || all_of(BridgeResourceKind::Areas);
    let change = || space.make(mutation!(CreateArea, text = "Home"));
    space.watch(1, areas(), |_| false).unwrap();
    space.close(1);
    let mut first = true;
    let once = move |_| std::mem::take(&mut first);
    space.watch(2, areas(), once).unwrap();
    change();
    space.close(2);

    space.close(3);
    let heard = space.hear(3, areas());
    space.watch(4, areas(), |_| true).unwrap();
    let taken = space.watch(4, areas(), |_| true);
    assert!(taken.is_err(), "an open subscription keeps its id");
    space.close(4);
    change();
    assert!(
        heard.lock().unwrap().is_empty(),
        "a close that overtook its subscription ends it quietly"
    );

    let nameless = || all_of(BridgeResourceKind::Views);
    assert!(space.watch(5, nameless(), |_| true).is_err());
    space.close(5);
    space.close(6);
    assert!(space.watch(6, nameless(), |_| true).is_err());
    assert_eq!(space.lifecycle_markers(), 0);
}

#[test]
fn a_page_nothing_follows_rests_in_memory_with_the_text_of_now() {
    let space = Space::new("rest");
    space.text(&space.block);
    assert!(space.is_loaded(&space.page_id()), "for the next read");
    space
        .apply(typed(&space.page, &space.block, 1, "Hello "))
        .unwrap();
    assert!(space.is_loaded(&space.page_id()), "after a write");
    assert_eq!(space.text(&space.block), ["Hello Five days"]);
}

#[test]
fn a_page_nothing_follows_leaves_memory_after_each_call() {
    let space = Space::new("release");
    space.rest_nothing();
    space
        .apply(typed(&space.page, &space.block, 1, "x"))
        .unwrap();
    let loaded = || space.is_loaded(&space.page_id());
    space.find(query!(Areas));
    assert!(!loaded(), "after the end of typing");
    space.make(mutation!(AddSection, page = &space.page, text = "Braga"));
    assert!(!loaded(), "after a write");
    let views = BridgeResource {
        page: Some(space.page.clone()),
        ..all_of(BridgeResourceKind::Views)
    };
    space.watch(1, views, |_| true).unwrap();
    space.text(&space.block);
    assert!(loaded(), "while followed");
    space.close(1);
    assert!(!loaded(), "after the last follower");
    space.text(&space.block);
    assert!(!loaded(), "after a read nothing follows");
    let refused = space.apply(typed(&space.page, &space.block, 99, "x"));
    assert_eq!(refused.unwrap_err(), "text position out of range");
    assert!(!loaded(), "after a refused write");
}

#[test]
fn the_table_read_last_leaves_memory_by_itself_once_nothing_reads_it() {
    let space = Space::new("last-table");
    let table = space.table("Costs");
    let id = BlockId::parse(&table).unwrap();
    space.rest_last_table(Duration::from_secs(600));
    space.row(&table);
    assert!(space.is_table_loaded(&id), "for the next read");
    space.rest_nothing();
    space.close(1);
    assert!(!space.is_table_loaded(&id));
    space.rest_last_table(Duration::from_millis(300));
    let read = Instant::now();
    space.row(&table);
    while space.is_table_loaded(&id) {
        assert!(read.elapsed().as_secs() < 30, "the Table never leaves");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(read.elapsed().as_millis() >= 290, "it stays for a while");
}
