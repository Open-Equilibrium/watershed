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

    space.close(6);
    let nameless = all_of(BridgeResourceKind::Views);
    assert!(space.watch(6, nameless, |_| true).is_err());
    space.close(6);
    let after = space.hear(6, all_of(BridgeResourceKind::Areas));
    assert!(
        after.lock().unwrap().is_empty(),
        "that close overtook its subscription"
    );
}

#[test]
fn a_page_nothing_follows_rests_in_memory_until_there_is_no_room() {
    let space = Space::new("rest");
    let loaded = || space.is_loaded(&space.page_id());
    space.text(&space.block);
    assert!(loaded(), "for the next read");
    space.rest_nothing();
    let refused = space.apply(typed(&space.page, &space.block, 99, "x"));
    assert_eq!(refused.unwrap_err(), "text position out of range");
    assert!(!loaded(), "after a refused write");
}

#[test]
fn the_table_read_last_leaves_memory_by_itself() {
    let space = Space::new("last-table");
    let table = space.table("Costs");
    let id = BlockId::parse(&table).unwrap();
    space.rest_last_table(Duration::from_millis(300));
    space.row(&table);
    let read = Instant::now();
    while space.is_table_loaded(&id) {
        assert!(read.elapsed().as_secs() < 30, "the Table never leaves");
        std::thread::sleep(Duration::from_millis(10));
    }
}
