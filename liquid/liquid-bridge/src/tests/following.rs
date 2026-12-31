use std::time::{Duration, Instant};

use liquid_core::BlockId;

use super::space::{Space, all_of, mutation, query};
use super::workspace::section_edit;
use crate::api::section::{BridgeSectionEdit, BridgeSectionEditKind};
use crate::api::workspace::{BridgeResource, BridgeResourceKind, BridgeTextStyle};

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

#[test]
fn one_subscription_tells_of_every_heading_on_a_page() {
    let space = Space::new("outline");
    let outline = BridgeResource {
        page: Some(space.page.clone()),
        ..all_of(BridgeResourceKind::Outline)
    };
    let heard = space.hear(1, outline);
    let told = || heard.lock().unwrap().len();
    let style = BridgeSectionEdit {
        style: BridgeTextStyle::Heading2,
        ..section_edit(BridgeSectionEditKind::Style, 0, 0)
    };
    for text in ["Food", "Travel"] {
        let made = space.make(mutation!(AddSection, page = &space.page, text = text));
        let edit = mutation!(
            EditSection,
            page = &space.page,
            block = &made.block.unwrap(),
            edits = vec![style.clone()],
        );
        let before = told();
        space.make(edit);
        assert!(told() > before);
    }
    let found = space.find(query!(Outline, page = &space.page)).outline;
    let found = found
        .iter()
        .map(|heading| (heading.level, heading.text.as_str()));
    assert_eq!(found.collect::<Vec<_>>(), [(2, "Travel"), (2, "Food")]);
}
