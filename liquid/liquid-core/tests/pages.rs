#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    Applied, AreaId, BlockId, Changed, ChartKind, ChartSetup, ChartSource, ChartValue, Created,
    EntryQuery, Error, Found, Mutation, PageId, Place, Purge, Shown, SourceKind, ViewId,
};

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

    fn child(&mut self, parent: &PageId, title: &str) -> PageId {
        let Created::Page(page) = created(
            &mut self.workspace,
            Mutation::CreatePage {
                area: self.area.clone(),
                parent: Some(parent.clone()),
                title: title.into(),
            },
        ) else {
            panic!("a Page")
        };
        page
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

    fn ids(&mut self, query: &str, found: Found) -> Vec<String> {
        self.workspace
            .search(query, found, 10)
            .unwrap()
            .into_iter()
            .map(|hit| hit.id)
            .collect()
    }
}

fn table_view(workspace: &mut Workspace, page: &PageId, table: &BlockId) -> ViewId {
    let Created::Block { view, .. } = created(
        workspace,
        Mutation::AddTableView {
            page: page.clone(),
            after: None,
            table: table.clone(),
            title: String::new(),
            tabs: Vec::new(),
        },
    ) else {
        panic!("a View")
    };
    view
}

#[test]
fn deleting_a_page_takes_its_subpages_and_sources_as_one_action_that_revert_restores() {
    let mut home = Home::new();
    let trip = home.page("Trip");
    let packing = home.child(&trip, "Packing");
    home.child(&packing, "List");
    home.page("Budget");
    let area = home.area.clone();
    home.edit(Mutation::AddSource {
        area: area.clone(),
        parent: Some(packing.clone()),
        name: "list.txt".into(),
        kind: SourceKind::File,
    })
    .unwrap();

    let deleted = home
        .edit(Mutation::DeletePage { page: trip.clone() })
        .unwrap();
    assert!(deleted.changed.contains(&Changed::Pages(area.clone())));
    assert_eq!(home.titles(), ["Budget"]);
    assert!(home.workspace.sources(&area).unwrap().is_empty());

    home.workspace
        .revert(&owner(), std::slice::from_ref(&deleted.action))
        .unwrap();
    assert_eq!(home.titles(), ["Trip", "Packing", "List", "Budget"]);
    let sources = home.workspace.sources(&area).unwrap();
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0].parent, Some(packing));
}

#[test]
fn a_deleted_page_leaves_the_search_and_returns_with_undo() {
    let mut home = Home::new();
    let trip = home.page("Trip to Lisbon");
    let (block, _) = section(&mut home.workspace, &trip, None, "Pack the socks");
    assert_eq!(home.ids("lisbon", Found::Page), [trip.to_string()]);

    home.edit(Mutation::DeletePage { page: trip.clone() })
        .unwrap();
    assert!(home.ids("lisbon", Found::Page).is_empty());
    assert!(home.ids("socks", Found::Text).is_empty());

    home.workspace.undo(&owner()).unwrap().unwrap();
    assert_eq!(home.ids("lisbon", Found::Page), [trip.to_string()]);
    assert_eq!(home.ids("socks", Found::Text), [block.to_string()]);
}

#[test]
fn deleting_a_page_removes_its_table_views_and_keeps_the_table() {
    let mut home = Home::new();
    let trip = home.page("Trip");
    let budget = home.page("Budget");
    let (expenses, _) = table(&mut home.workspace, &trip, "Expenses");
    table_view(&mut home.workspace, &budget, &expenses);
    assert_eq!(home.workspace.table_views(&expenses).unwrap().len(), 2);

    home.edit(Mutation::DeletePage { page: trip }).unwrap();
    let views = home.workspace.table_views(&expenses).unwrap();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].0, budget);
    assert_eq!(home.workspace.tables().unwrap()[0].id, expenses);

    home.edit(Mutation::DeletePage { page: budget }).unwrap();
    assert!(home.workspace.table_views(&expenses).unwrap().is_empty());
    assert_eq!(home.workspace.tables().unwrap()[0].id, expenses);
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
fn a_page_moves_between_and_into_pages_as_one_action_that_revert_restores() {
    let mut home = Home::new();
    let trip = home.page("Trip");
    let budget = home.page("Budget");
    let notes = home.page("Notes");
    let first = home
        .edit(Mutation::MovePage {
            page: notes.clone(),
            parent: None,
            place: Place::First,
        })
        .unwrap();
    assert_eq!(home.titles(), ["Notes", "Trip", "Budget"]);
    assert!(first.changed.contains(&Changed::Pages(home.area.clone())));

    let nested = home
        .edit(Mutation::MovePage {
            page: budget.clone(),
            parent: Some(trip.clone()),
            place: Place::Last,
        })
        .unwrap();
    assert_eq!(home.tree()[2], ("Budget".into(), Some(trip.clone())));

    home.workspace
        .revert(&owner(), std::slice::from_ref(&nested.action))
        .unwrap();
    assert_eq!(home.tree()[2], ("Budget".into(), None));
    home.workspace
        .revert(&owner(), std::slice::from_ref(&first.action))
        .unwrap();
    assert_eq!(home.titles(), ["Trip", "Budget", "Notes"]);
}

#[test]
fn a_page_cannot_move_into_its_own_subtree_or_another_area() {
    let mut home = Home::new();
    let trip = home.page("Trip");
    let packing = home.child(&trip, "Packing");
    let work = area(&mut home.workspace, "Work");
    let elsewhere = page(&mut home.workspace, &work, "Elsewhere");
    let move_page = |page: &PageId, parent: &PageId| Mutation::MovePage {
        page: page.clone(),
        parent: Some(parent.clone()),
        place: Place::Last,
    };
    assert_eq!(
        home.edit(move_page(&trip, &packing)).unwrap_err(),
        Error::Nested
    );
    assert_eq!(
        home.edit(move_page(&trip, &trip)).unwrap_err(),
        Error::Nested
    );
    assert_eq!(
        home.edit(move_page(&trip, &elsewhere)).unwrap_err(),
        Error::NotFound
    );
    assert_eq!(home.tree()[1], ("Packing".into(), Some(trip)));
}

#[test]
fn a_title_rename_changes_only_its_page_in_its_area() {
    let mut home = Home::new();
    let trip = home.page("Trip to Lisbon");
    let renamed = home
        .edit(Mutation::RenamePage {
            page: trip.clone(),
            title: "Trip to Porto".into(),
        })
        .unwrap();
    assert_eq!(
        renamed.changed,
        [Changed::PageTitle(home.area.clone(), trip)]
    );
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
fn deleting_a_page_takes_its_charts_off_their_source_and_undo_brings_them_back() {
    let dir = std::env::temp_dir().join(format!("liquid-pages-chart-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("bank.csv");
    std::fs::write(&path, "Date,Amount\n2026-10-24,3200\n").unwrap();
    let mut home = Home::new();
    let trip = home.page("Trip");
    let area = home.area.clone();
    let applied = home
        .workspace
        .add_source(&owner(), &area, None, path.to_str().unwrap())
        .unwrap();
    let Some(Created::Source(source)) = applied.created else {
        panic!("a Source")
    };
    let Shown::Table(bank) = home.workspace.source_file(&source, "").unwrap().shown else {
        panic!("a table")
    };
    let (chart, _) = block(
        &mut home.workspace,
        Mutation::AddChartBlock {
            page: trip.clone(),
            after: None,
        },
    );
    home.edit(Mutation::SetChart {
        page: trip.clone(),
        block: chart,
        setup: ChartSetup {
            kind: ChartKind::Bar,
            source: Some(ChartSource::Source(source.clone())),
            group: Some(bank.columns[0].id.clone()),
            value: ChartValue::Count,
        },
    })
    .unwrap();
    assert_eq!(home.workspace.source_users(&source).unwrap().len(), 1);

    let deleted = home.edit(Mutation::DeletePage { page: trip }).unwrap();
    assert!(home.workspace.source_users(&source).unwrap().is_empty());
    home.workspace
        .revert(&owner(), std::slice::from_ref(&deleted.action))
        .unwrap();
    assert_eq!(home.workspace.source_users(&source).unwrap().len(), 1);
    std::fs::remove_dir_all(&dir).unwrap();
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
