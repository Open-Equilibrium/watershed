#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    Applied, Created, Error, Layout, MAX_TILE_ROWS, Mutation, PageId, Tile, View, ViewId,
};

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
                name: "Private".into(),
            },
        ) else {
            panic!("an area")
        };
        let Created::Page(page) = created(
            &mut workspace,
            Mutation::CreatePage {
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
            page: self.page.clone(),
            after: after.cloned(),
            text: text.into(),
        })
    }

    fn board(&mut self, after: Option<&ViewId>) -> ViewId {
        self.block(Mutation::AddWhiteboardBlock {
            page: self.page.clone(),
            after: after.cloned(),
        })
    }

    fn tile(&mut self, view: &ViewId, tile: Option<Tile>) -> Result<Applied, Error> {
        self.edit(Mutation::SetTile {
            page: self.page.clone(),
            view: view.clone(),
            tile,
        })
    }

    fn move_views(
        &mut self,
        first: &ViewId,
        last: &ViewId,
        after: Option<&ViewId>,
    ) -> Result<Applied, Error> {
        self.edit(Mutation::MoveViews {
            page: self.page.clone(),
            first: first.clone(),
            last: last.clone(),
            after: after.cloned(),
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

    fn order(&mut self) -> Vec<ViewId> {
        self.reopened().into_iter().map(|view| view.id).collect()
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

fn rows(column: u8, span: u8, rows: u16) -> Option<Tile> {
    Some(Tile {
        column,
        span,
        rows: Some(rows),
    })
}

#[test]
fn a_table_keeps_a_fixed_number_of_rows_within_bounds_until_it_returns_to_the_default() {
    let mut page = Page::new();
    let add = Mutation::AddDatabaseBlock {
        page: page.page.clone(),
        after: None,
        name: "Expenses".into(),
        layout: Layout::Table,
    };
    let table = page.block(add);
    page.tile(&table, rows(0, 6, 4)).unwrap();
    assert_eq!(page.tiles(), [rows(0, 6, 4)]);
    for wrong in [0, MAX_TILE_ROWS + 1] {
        assert_eq!(page.tile(&table, rows(0, 6, wrong)), Err(Error::OutOfRange));
    }
    assert_eq!(page.tiles(), [rows(0, 6, 4)]);
    page.tile(&table, tile(0, 6)).unwrap();
    assert_eq!(page.tiles(), [tile(0, 6)]);
}

#[test]
fn a_block_and_a_section_keep_their_column_and_span() {
    let mut page = Page::new();
    let plan = page.text(None, "Plan\nWe fly on 12 November.");
    let flight = page.text(Some(&plan), "Hotel");
    let route = page.board(Some(&flight));
    page.tile(&plan, tile(0, 5)).unwrap();
    page.tile(&route, tile(5, 7)).unwrap();
    assert_eq!(page.tiles(), [tile(0, 5), None, tile(5, 7)]);
    for wrong in [tile(0, 0), tile(0, 13), tile(8, 5)] {
        assert_eq!(page.tile(&route, wrong), Err(Error::OutOfRange));
    }
    assert!(page.arranged());
    page.tile(&plan, None).unwrap();
    page.tile(&route, None).unwrap();
    assert_eq!(page.tiles(), [None, None, None]);
    assert!(!page.arranged());
}

#[test]
fn a_run_of_views_moves_after_another_or_to_the_start() {
    let mut page = Page::new();
    let plan = page.text(None, "Plan");
    let flight = page.text(Some(&plan), "We fly on 12 November.");
    let route = page.board(Some(&flight));
    let ideas = page.text(Some(&route), "Ideas");
    page.move_views(&plan, &flight, Some(&route)).unwrap();
    assert_eq!(
        page.order(),
        [route.clone(), plan.clone(), flight.clone(), ideas.clone()]
    );
    page.move_views(&ideas, &ideas, None).unwrap();
    let expected = [ideas, route.clone(), plan.clone(), flight.clone()];
    assert_eq!(page.order(), expected);
    let refused = page.move_views(&plan, &flight, Some(&route));
    assert_eq!(refused, Err(Error::NoChange));
    let refused = page.move_views(&plan, &flight, Some(&flight));
    assert_eq!(refused, Err(Error::OutOfRange));
    let refused = page.move_views(&flight, &plan, None);
    assert_eq!(refused, Err(Error::OutOfRange));
}

#[test]
fn a_broken_section_keeps_the_width_and_a_join_keeps_the_upper_place() {
    let mut page = Page::new();
    let plan = page.text(None, "Plan\n---\nThe flat is in Alfama.");
    page.tile(&plan, tile(0, 5)).unwrap();
    let broken = Mutation::BreakSection {
        page: page.page.clone(),
        view: plan.clone(),
        at: 5,
    };
    let Created::Block { view: hotel, .. } = created(&mut page.workspace, broken) else {
        panic!("a Section")
    };
    assert_eq!(page.tiles(), [tile(0, 5), tile(0, 5)]);
    page.tile(&hotel, tile(6, 6)).unwrap();
    let join = Mutation::JoinSection {
        page: page.page.clone(),
        view: hotel,
    };
    page.edit(join).unwrap();
    assert_eq!(page.tiles(), [tile(0, 5)]);
    assert_eq!(page.order(), [plan]);
}

#[test]
fn the_rest_of_a_section_keeps_its_tile_when_its_first_paragraph_turns_into_code() {
    let mut page = Page::new();
    let board = page.board(None);
    let ideas = page.text(Some(&board), "Ideas\nDay trip to Sintra.");
    page.tile(&board, tile(0, 6)).unwrap();
    page.tile(&ideas, tile(6, 6)).unwrap();
    let code = Mutation::TurnIntoCode {
        page: page.page.clone(),
        view: ideas,
        at: 0,
    };
    page.edit(code).unwrap();
    assert_eq!(page.tiles(), [tile(0, 6), None, tile(6, 6)]);
    let rest = page.section_block(2);
    assert_eq!(
        paragraphs(&mut page.workspace, &page.page, &rest).unwrap(),
        ["Day trip to Sintra."]
    );
}

#[test]
fn deleting_a_table_joins_the_sections_around_its_view() {
    let mut page = Page::new();
    let above = page.text(None, "Plan");
    let add = Mutation::AddDatabaseBlock {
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
