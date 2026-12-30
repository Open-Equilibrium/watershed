use liquid_core::{ActionId, AreaId, Found, Mutation, PageId, Place, Purge, SourceEntry, SourceId};

use super::entries;
use crate::common::*;

struct Work {
    w: Workspace,
    folder: Folder,
    area: AreaId,
    made: ActionId,
}

impl Work {
    fn new(name: &str) -> Self {
        let (mut w, _, _) = private_page("Trip");
        let area = area(&mut w, "Work");
        let made = w.history(None, 1).unwrap()[0].id.clone();
        Self {
            w,
            folder: Folder::new(name),
            area,
            made,
        }
    }

    fn source(&mut self, parent: Option<&PageId>, name: &str) -> SourceId {
        let path = self.folder.0.join(name);
        std::fs::write(&path, "City,Cost\nLisbon,900\n").unwrap();
        let path = path.to_str().unwrap();
        let added = self.w.add_source(&owner(), &self.area, parent, path);
        let Some(liquid_core::Created::Source(source)) = added.unwrap().created else {
            panic!("a Source")
        };
        source
    }

    fn sources(&mut self) -> Vec<SourceEntry> {
        self.w.sources(&self.area).unwrap()
    }

    fn reverts(&mut self, action: &ActionId) {
        let action = std::slice::from_ref(action);
        self.w.revert(&owner(), action).unwrap();
    }
}

#[test]
fn an_area_with_a_source_goes_and_comes_back_every_time() {
    let mut work = Work::new("area-with-source");
    let plan = page(&mut work.w, &work.area.clone(), "Plan");
    let costs = work.source(Some(&plan), "costs.csv");
    let made = work.made.clone();
    work.reverts(&made);
    assert_eq!(work.w.areas().unwrap().len(), 1);
    for _ in 0..2 {
        work.w.undo(&owner()).unwrap().unwrap();
        assert_eq!(work.w.areas().unwrap().len(), 2);
        assert_eq!(work.sources()[0].id, costs);
        work.w.redo(&owner()).unwrap().unwrap();
        assert_eq!(work.w.areas().unwrap().len(), 1);
        assert!(work.w.source_users(&costs).is_err());
    }
}

#[test]
fn an_app_made_after_its_area_came_back_goes_with_the_area() {
    let (mut w, _, _) = app_workspace();
    let area = area(&mut w, "Work");
    let made = w.history(None, 1).unwrap()[0].id.clone();
    let plan = page(&mut w, &area, "Plan");
    let gone = w.revert(&owner(), &[made]).unwrap().action;
    let back = w.revert(&owner(), &[gone]).unwrap().action;
    let source = r#"import { app, table, text } from "liquid:app";
const habits = table("Habits", { name: text() });
export default app({ tables: { habits }, queries: {}, actions: {} });"#;
    create_app(&mut w, &plan, source);
    w.revert(&owner(), &[back]).unwrap();
    assert_eq!(w.apps().unwrap().len(), 0);
}

#[test]
fn what_left_with_its_area_is_no_longer_found() {
    let mut work = Work::new("table-in-area");
    let area = work.area.clone();
    let costs = table_in_area(&mut work.w, &area, "Costs");
    let hotel = page(&mut work.w, &area, "Costs of the hotel");
    work.source(None, "costs.csv");
    let found = |work: &mut Work| {
        [Found::Table, Found::Page, Found::Source]
            .map(|kind| work.w.search("costs", kind, 5).unwrap().len())
    };
    assert_eq!(found(&mut work), [1, 1, 1]);
    let made = work.made.clone();
    work.reverts(&made);
    assert_eq!(found(&mut work), [0, 0, 0]);
    work.w.purge(&owner(), &Purge::Table(costs)).unwrap();
    work.w.purge(&owner(), &Purge::Page(hotel)).unwrap();
    assert_eq!(found(&mut work), [0, 0, 0]);
}

#[test]
fn a_table_put_back_into_an_area_that_is_gone_returns_with_it() {
    let mut work = Work::new("table-in-gone-area");
    let area = work.area.clone();
    let costs = table_in_area(&mut work.w, &area, "Costs");
    let taken = work.w.undo(&owner()).unwrap().unwrap().action;
    let made = work.made.clone();
    work.reverts(&made);
    let hidden = work.w.history(None, 1).unwrap()[0].id.clone();
    let found = |work: &mut Work| {
        let listed = work.w.tables().unwrap().len();
        let hits = work.w.search("Costs", Found::Table, 5).unwrap().len();
        (listed, hits, work.w.database(&costs).unwrap().is_some())
    };
    work.reverts(&taken);
    assert_eq!(found(&mut work), (0, 0, false));
    work.reverts(&hidden);
    assert_eq!(found(&mut work), (1, 1, true));
}

#[test]
fn an_area_that_is_gone_keeps_what_was_removed_from_it_and_what_is_put_back_into_it() {
    let mut work = Work::new("purged-in-area");
    let area = work.area.clone();
    let costs = work.source(None, "costs.csv");
    let remove = Mutation::RemoveSource {
        source: costs.clone(),
    };
    apply(&mut work.w, remove).unwrap();
    page(&mut work.w, &area, "Plan");
    let taken = work.w.undo(&owner()).unwrap().unwrap().action;
    let made = work.made.clone();
    work.reverts(&made);
    let listed = entries(&mut work.w);
    let mut deleted = listed.iter().map(|entry| entry.deleted_source.as_ref());
    assert!(deleted.any(|source| source == Some(&costs)));
    work.reverts(&taken);
    assert!(work.w.search("Plan", Found::Page, 5).unwrap().is_empty());
}

#[test]
fn what_is_put_back_under_a_deleted_page_stands_at_the_top_level() {
    let mut work = Work::new("under-gone-page");
    let area = work.area.clone();
    let [plan, notes, ideas] =
        ["Plan", "Notes", "Ideas"].map(|title| page(&mut work.w, &area, title));
    let costs = work.source(Some(&plan), "costs.csv");
    let place = |page: &PageId, parent: Option<&PageId>, place| Mutation::MovePage {
        page: page.clone(),
        parent: parent.cloned(),
        place,
    };
    let under = place(&notes, Some(&plan), Place::Last);
    apply(&mut work.w, under).unwrap();
    let up = place(&notes, None, Place::Last);
    let moved = apply(&mut work.w, up).unwrap().action;
    let up = Mutation::MoveSource {
        source: costs,
        parent: None,
        place: Place::Last,
    };
    let sourced = apply(&mut work.w, up).unwrap().action;
    apply(&mut work.w, Mutation::DeletePage { page: plan }).unwrap();
    work.reverts(&moved);
    work.reverts(&sourced);
    assert_eq!(work.sources()[0].parent, None);
    let beside = place(&ideas, None, Place::After(notes));
    apply(&mut work.w, beside).unwrap();
}
