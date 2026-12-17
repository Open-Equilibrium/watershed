#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{AreaId, BlockId, Created, Error, Found, Hit, Mutation, PageId, ViewId};

struct Home {
    workspace: Workspace,
    area: AreaId,
}

impl Home {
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
        Self { workspace, area }
    }

    fn page(&mut self, title: &str) -> PageId {
        let Created::Page(page) = created(
            &mut self.workspace,
            Mutation::CreatePage {
                id: None,
                area: self.area.clone(),
                parent: None,
                title: title.into(),
            },
        ) else {
            panic!("a Page")
        };
        page
    }

    fn text(&mut self, page: &PageId, text: &str) -> (BlockId, ViewId) {
        let Created::Block { block, view } = created(
            &mut self.workspace,
            Mutation::AddSection {
                id: None,
                page: page.clone(),
                after: None,
                text: text.into(),
            },
        ) else {
            panic!("a Section")
        };
        (block, view)
    }

    fn edit(&mut self, mutation: Mutation) -> Result<(), Error> {
        apply(&mut self.workspace, mutation).map(|_| ())
    }

    fn found(&mut self, query: &str, found: Found) -> Vec<Hit> {
        self.workspace.search(query, found, 10).unwrap()
    }

    fn ids(&mut self, query: &str, found: Found) -> Vec<String> {
        self.found(query, found)
            .into_iter()
            .map(|hit| hit.id)
            .collect()
    }
}

#[test]
fn text_moved_into_a_new_section_when_a_paragraph_turns_into_code_is_found() {
    let mut home = Home::new();
    let trip = home.page("Trip");
    let (_, view) = home.text(&trip, "Intro\nTurn me\nTrailing moved words");
    home.edit(Mutation::TurnIntoCode {
        id: None,
        page: trip,
        view,
        at: 6,
    })
    .unwrap();
    assert_eq!(home.ids("trailing", Found::Text).len(), 1);
}
