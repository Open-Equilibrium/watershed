#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    Applied, BlockId, Created, Error, Layout, MAX_TABS, Mutation, PageId, Tab, TabId, TabSetup,
    ViewId,
};

struct Home {
    workspace: Workspace,
    page: PageId,
}

impl Home {
    fn new() -> Self {
        let (workspace, _, page) = private_page("Household budget");
        Self { workspace, page }
    }

    fn edit(&mut self, mutation: Mutation) -> Result<Applied, Error> {
        apply(&mut self.workspace, mutation)
    }

    fn table(&mut self, name: &str, layout: Layout) -> (BlockId, ViewId) {
        let add = Mutation::AddDatabaseBlock {
            page: self.page.clone(),
            after: None,
            name: name.into(),
            layout,
        };
        let Created::Block { block, view } = created(&mut self.workspace, add) else {
            panic!("a Table")
        };
        (block, view)
    }

    fn tabs(&mut self, view: &ViewId) -> Vec<Tab> {
        self.workspace.view(&self.page, view).unwrap().unwrap().tabs
    }

    fn add_tab(&mut self, view: &ViewId, after: Option<TabId>, setup: TabSetup) -> TabId {
        let add = Mutation::AddTab {
            page: self.page.clone(),
            view: view.clone(),
            after,
            setup: Box::new(setup),
        };
        let Created::Tab(tab) = created(&mut self.workspace, add) else {
            panic!("a tab")
        };
        tab
    }
}

#[test]
fn a_view_keeps_at_least_one_and_at_most_max_tabs() {
    let mut home = Home::new();
    let (_, view) = home.table("Expenses", Layout::Table);
    let only = home.tabs(&view)[0].id.clone();
    let remove = Mutation::RemoveTab {
        page: home.page.clone(),
        view: view.clone(),
        tab: only,
    };
    assert_eq!(home.edit(remove), Err(Error::NotAllowed));
    for _ in 1..MAX_TABS {
        home.add_tab(&view, None, TabSetup::of(Layout::Board));
    }
    let one_more = Mutation::AddTab {
        page: home.page.clone(),
        view,
        after: None,
        setup: Box::new(TabSetup::of(Layout::Table)),
    };
    assert_eq!(home.edit(one_more), Err(Error::TooMany));
}

#[test]
fn actions_recorded_before_tabs_still_read() {
    for stored in [
        r#"{"SetViewSort":{"page":"p","view":"v","sort":null}}"#,
        r#"{"SetViewFilter":{"page":"p","view":"v","filter":null}}"#,
        r#"{"AddDatabaseBlock":{"page":"p","after":null,"name":"Expenses"}}"#,
        r#"{"AddTableView":{"page":"p","after":null,"table":"t","title":"T","sort":null,"filter":null}}"#,
    ] {
        let read: Result<Mutation, _> = serde_json::from_str(stored);
        assert!(read.is_ok(), "{stored}");
    }
}
