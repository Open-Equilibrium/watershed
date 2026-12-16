#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{Applied, Created, Error, Layout, Mutation, PageId, Tile, View, ViewId};

struct Page {
    workspace: Workspace,
    page: PageId,
}

impl Page {
    fn new() -> Self {
        let mut workspace = workspace();
        let Created::Area(area) = created(
            &mut workspace,
            Mutation::CreateArea {
                id: None,
                name: "Private".into(),
            },
        ) else {
            panic!("an area")
        };
        let Created::Page(page) = created(
            &mut workspace,
            Mutation::CreatePage {
                id: None,
                area,
                parent: None,
                title: "Trip to Lisbon".into(),
            },
        ) else {
            panic!("a Page")
        };
        Self { workspace, page }
    }

    fn edit(&mut self, mutation: Mutation) -> Result<Applied, Error> {
        apply(&mut self.workspace, mutation)
    }

    fn block(&mut self, add: Mutation) -> ViewId {
        let Created::Block { view, .. } = created(&mut self.workspace, add) else {
            panic!("a Block")
        };
        view
    }

    fn text(&mut self, after: Option<&ViewId>, text: &str) -> ViewId {
        self.block(Mutation::AddSection {
            id: None,
            page: self.page.clone(),
            after: after.cloned(),
            text: text.into(),
        })
    }

    fn tile(&mut self, view: &ViewId, tile: Option<Tile>) -> Result<Applied, Error> {
        self.edit(Mutation::SetTile {
            page: self.page.clone(),
            view: view.clone(),
            tile,
        })
    }

    fn section_block(&mut self, index: usize) -> liquid_core::BlockId {
        self.reopened()[index].block.clone()
    }

    fn reopened(&mut self) -> Vec<View> {
        self.workspace.close_page(&self.page);
        self.workspace.views(&self.page, 0, 100).unwrap()
    }

    fn tiles(&mut self) -> Vec<Option<Tile>> {
        self.reopened().iter().map(|view| view.tile).collect()
    }

    fn arranged(&mut self) -> bool {
        self.workspace.arranged(&self.page).unwrap()
    }
}

fn tile(column: u8, span: u8) -> Option<Tile> {
    Some(Tile {
        column,
        span,
        rows: None,
    })
}

#[test]
fn deleting_a_table_joins_the_sections_around_its_view() {
    let mut page = Page::new();
    let above = page.text(None, "Plan");
    let add = Mutation::AddDatabaseBlock {
        id: None,
        page: page.page.clone(),
        after: Some(above),
        name: "Costs".into(),
        layout: Layout::Table,
    };
    let Created::Block { block: table, view } = created(&mut page.workspace, add) else {
        panic!("a Table")
    };
    let below = page.text(Some(&view), "Ideas");
    page.tile(&below, tile(6, 6)).unwrap();
    page.edit(Mutation::DeleteTable { block: table }).unwrap();
    assert_eq!(page.tiles(), [None]);
    assert!(!page.arranged());
    let joined = page.section_block(0);
    assert_eq!(
        paragraphs(&mut page.workspace, &page.page, &joined).unwrap(),
        ["Plan", "Ideas"]
    );
}
