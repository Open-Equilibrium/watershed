#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{Applied, AreaId, EntryQuery, Error, Mutation, PageId, Place, Purge};

struct Home {
    workspace: Workspace,
    area: AreaId,
}

impl Home {
    fn new() -> Self {
        let mut workspace = workspace();
        let area = area(&mut workspace, "Private");
        Self { workspace, area }
    }

    fn page(&mut self, title: &str) -> PageId {
        page(&mut self.workspace, &self.area, title)
    }

    fn edit(&mut self, mutation: Mutation) -> Result<Applied, Error> {
        apply(&mut self.workspace, mutation)
    }

    fn tree(&mut self) -> Vec<(String, Option<PageId>)> {
        self.workspace
            .pages(&self.area)
            .unwrap()
            .into_iter()
            .map(|entry| (entry.title, entry.parent))
            .collect()
    }

    fn titles(&mut self) -> Vec<String> {
        self.tree().into_iter().map(|(title, _)| title).collect()
    }
}

#[test]
fn a_deleted_page_offers_deleting_for_good_until_it_is_purged() {
    let mut home = Home::new();
    let trip = home.page("Trip");
    let deleted = home
        .edit(Mutation::DeletePage { page: trip.clone() })
        .unwrap()
        .action;
    let entry = |home: &mut Home| {
        home.workspace
            .entries(&EntryQuery {
                page: None,
                actor: None,
                origin: None,
                before: None,
                block: None,
                limit: 100,
            })
            .unwrap()
            .entries
            .into_iter()
            .find(|entry| entry.actions.contains(&deleted))
            .unwrap()
    };
    assert_eq!(entry(&mut home).deleted_page, Some(trip.clone()));

    home.workspace
        .purge(&owner(), &Purge::Page(trip.clone()))
        .unwrap();
    let purged = entry(&mut home);
    assert!(purged.purged);
    assert_eq!(purged.deleted_page, None);
}

#[test]
fn a_deleted_page_can_be_deleted_for_good_with_its_renames() {
    let mut home = Home::new();
    let trip = home.page("Trip to Lisbon");
    let renamed = home
        .edit(Mutation::RenamePage {
            page: trip.clone(),
            title: "Trip to Porto".into(),
        })
        .unwrap()
        .action;
    home.edit(Mutation::DeletePage { page: trip.clone() })
        .unwrap();
    assert_eq!(
        home.edit(Mutation::DeletePage { page: trip.clone() })
            .unwrap_err(),
        Error::NotFound
    );

    home.workspace.purge(&owner(), &Purge::Page(trip)).unwrap();
    let entries = home
        .workspace
        .entries(&EntryQuery {
            page: None,
            actor: None,
            origin: None,
            before: None,
            block: None,
            limit: 100,
        })
        .unwrap()
        .entries;
    let rename = entries
        .iter()
        .find(|entry| entry.actions.contains(&renamed))
        .unwrap();
    assert!(rename.purged);
    assert!(!rename.title.contains("Porto"));
}

#[test]
fn a_revert_that_makes_two_pages_each_other_s_parent_keeps_both_listed() {
    let mut home = Home::new();
    let first = home.page("First");
    let second = home.page("Second");
    let move_page = |page: &PageId, parent: Option<&PageId>| Mutation::MovePage {
        page: page.clone(),
        parent: parent.cloned(),
        place: Place::Last,
    };
    home.edit(move_page(&first, Some(&second))).unwrap();
    let to_top = home.edit(move_page(&first, None)).unwrap().action;
    home.edit(move_page(&second, Some(&first))).unwrap();

    home.workspace
        .revert(&owner(), std::slice::from_ref(&to_top))
        .unwrap();
    let mut titles = home.titles();
    titles.sort();
    assert_eq!(titles, ["First", "Second"]);
}

#[test]
fn a_deleted_page_refuses_block_writes_until_undo_brings_it_back() {
    let mut home = Home::new();
    let trip = home.page("Trip");
    let (plan, _) = section(&mut home.workspace, &trip, None, "Plan");
    home.edit(Mutation::DeletePage { page: trip.clone() })
        .unwrap();
    assert_eq!(
        home.edit(splice(&trip, &plan, 1, 0, "Our ")).unwrap_err(),
        Error::NotFound
    );

    home.workspace.undo(&owner()).unwrap().unwrap();
    home.edit(splice(&trip, &plan, 1, 0, "Our ")).unwrap();
    assert_eq!(home.titles(), ["Trip"]);
}
