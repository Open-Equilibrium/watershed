use liquid_core::{
    ActionId, AreaId, Document, Found, MemoryStore, Mutation, PageId, Place, Purge, SourceEntry,
    SourceId, Store,
};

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

    fn does(&mut self, mutation: Mutation) -> ActionId {
        apply(&mut self.w, mutation).unwrap().action
    }

    fn reverts(&mut self, action: &ActionId) {
        let action = std::slice::from_ref(action);
        self.w.revert(&owner(), action).unwrap();
    }

    fn moves(&mut self, source: &SourceId, parent: Option<&PageId>, place: Place<SourceId>) {
        self.does(Mutation::MoveSource {
            source: source.clone(),
            parent: parent.cloned(),
            place,
        });
    }
}

fn holds(store: &mut MemoryStore, document: &Document) -> bool {
    !store.chunks(document).unwrap().is_empty()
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
fn what_was_removed_from_an_area_can_be_deleted_for_good_once_the_area_is_gone() {
    let mut work = Work::new("purged-in-area");
    let plan = page(&mut work.w, &work.area.clone(), "Plan");
    section(&mut work.w, &plan, None, "Salaries");
    let costs = work.source(None, "costs.csv");
    work.does(Mutation::RemoveSource {
        source: costs.clone(),
    });
    work.does(Mutation::DeletePage { page: plan.clone() });
    let made = work.made.clone();
    work.reverts(&made);
    let listed = entries(&mut work.w);
    assert!(
        listed
            .iter()
            .any(|entry| entry.deleted_page.as_ref() == Some(&plan))
    );
    assert!(
        listed
            .iter()
            .any(|entry| entry.deleted_source.as_ref() == Some(&costs))
    );
    let [page, source] = [Purge::Page(plan.clone()), Purge::Source(costs.clone())];
    work.w.purge(&owner(), &page).unwrap();
    work.w.purge(&owner(), &source).unwrap();
    let mut store = work.w.into_store();
    assert!(!holds(&mut store, &Document::Page(plan)));
    assert!(!holds(&mut store, &Document::Source(costs)));
    work.w = Workspace::open(store).unwrap();
    work.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(work.w.areas().unwrap().len(), 2);
    assert!(work.sources().is_empty());
    assert!(work.w.pages(&work.area).unwrap().is_empty());
}

#[test]
fn a_source_put_back_under_a_deleted_page_stands_at_the_top_level() {
    let mut work = Work::new("source-under-gone-page");
    let plan = page(&mut work.w, &work.area.clone(), "Plan");
    let costs = work.source(Some(&plan), "costs.csv");
    work.moves(&costs, None, Place::Last);
    let moved = work.w.history(None, 1).unwrap()[0].id.clone();
    let deleted = work.does(Mutation::DeletePage { page: plan.clone() });
    work.reverts(&moved);
    assert_eq!(work.sources()[0].parent, None);

    let trips = work.source(None, "trips.csv");
    work.moves(&trips, None, Place::First);
    work.moves(&trips, None, Place::After(costs.clone()));
    let order: Vec<SourceId> = work.sources().into_iter().map(|source| source.id).collect();
    assert_eq!(order, [costs.clone(), trips]);

    work.reverts(&deleted);
    let listed = work.sources();
    let back = listed.iter().find(|source| source.id == costs).unwrap();
    assert_eq!(back.parent, Some(plan));
}

#[test]
fn a_page_moves_beside_one_whose_page_above_was_deleted() {
    let mut work = Work::new("page-beside-gone");
    let area = work.area.clone();
    let [plan, notes, ideas] =
        ["Plan", "Notes", "Ideas"].map(|title| page(&mut work.w, &area, title));
    let place = |page: &PageId, parent: Option<&PageId>, place| Mutation::MovePage {
        page: page.clone(),
        parent: parent.cloned(),
        place,
    };
    work.does(place(&notes, Some(&plan), Place::Last));
    let moved = work.does(place(&notes, None, Place::Last));
    work.does(Mutation::DeletePage { page: plan });
    work.reverts(&moved);
    work.does(place(&ideas, None, Place::After(notes.clone())));
    let order: Vec<PageId> = work
        .w
        .pages(&area)
        .unwrap()
        .into_iter()
        .map(|page| page.id)
        .collect();
    assert_eq!(order, [notes, ideas]);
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
fn a_page_put_back_into_an_area_that_is_gone_returns_with_it() {
    let mut work = Work::new("page-in-gone-area");
    let area = work.area.clone();
    let plan = page(&mut work.w, &area, "Plan");
    section(&mut work.w, &plan, None, "Hotel");
    work.w.undo(&owner()).unwrap().unwrap();
    let taken = work.w.undo(&owner()).unwrap().unwrap().action;
    let made = work.made.clone();
    work.reverts(&made);
    let hidden = work.w.history(None, 1).unwrap()[0].id.clone();
    let found = |work: &mut Work| {
        let title = work.w.search("Plan", Found::Page, 5).unwrap().len();
        let text = work.w.search("Hotel", Found::Text, 5).unwrap().len();
        (title, text)
    };
    let written = work.w.history(None, 3).unwrap()[2].id.clone();
    work.reverts(&taken);
    assert_eq!(found(&mut work), (0, 0));
    work.reverts(&written);
    assert_eq!(found(&mut work), (0, 0));
    work.reverts(&hidden);
    assert_eq!(found(&mut work), (1, 1));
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
    let shown = |w: &mut Workspace| (w.apps().unwrap().len(), w.tables().unwrap().len());
    assert_eq!(shown(&mut w), (1, 1));
    let gone = w.revert(&owner(), &[back]).unwrap().action;
    assert_eq!(shown(&mut w), (0, 0));
    w.revert(&owner(), &[gone]).unwrap();
    assert_eq!(shown(&mut w), (1, 1));
}
