#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    AreaId, BlockId, Created, Error, Found, Hit, Layout, Mutation, PageId, Purge, ViewId,
};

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
fn titles_names_and_text_are_found_by_the_start_of_their_words() {
    let mut home = Home::new();
    let trip = home.page("Trip to Lisbon");
    let budget = home.page("Household budget");
    let (block, _) = home.text(&trip, "We expect rain on Tuesday.");
    let Created::Block { block: table, .. } = created(
        &mut home.workspace,
        Mutation::AddDatabaseBlock {
            page: budget,
            after: None,
            name: "Expenses".into(),
            layout: Layout::Table,
        },
    ) else {
        panic!("a Table")
    };
    assert_eq!(home.ids("lis", Found::Page), [trip.to_string()]);
    assert_eq!(home.ids("exp", Found::Table), [table.to_string()]);
    let text = home.found("exp", Found::Text);
    assert_eq!(text.len(), 1);
    assert_eq!(
        (text[0].id.as_str(), text[0].page.as_ref()),
        (block.as_str(), Some(&trip))
    );
    assert!(text[0].text.contains("expect"));
    assert!(
        home.ids("pect", Found::Text).is_empty(),
        "words match from their start"
    );
    assert_eq!(home.ids("RAIN tues", Found::Text), [block.to_string()]);
    assert!(home.ids("rain monday", Found::Text).is_empty());
    assert!(home.ids("  ", Found::Page).is_empty());
    assert!(home.ids("\"", Found::Page).is_empty());
}

#[test]
fn a_deleted_page_s_media_names_leave_search_until_undo_and_for_good_after_purge() {
    let mut home = Home::new();
    let trip = home.page("Trip to Lisbon");
    let mut upload = home.workspace.begin_upload(&owner(), 7).unwrap();
    home.workspace.upload(&mut upload, b"%PDF-1.").unwrap();
    let attachment = home.workspace.finish_upload(upload).unwrap();
    created(
        &mut home.workspace,
        Mutation::AddMediaBlock {
            page: trip.clone(),
            after: None,
            name: "Rental agreement.pdf".into(),
            media_type: "application/pdf".into(),
            attachment: attachment.id,
        },
    );
    assert_eq!(home.ids("agreement", Found::Media).len(), 1);

    home.edit(Mutation::DeletePage { page: trip.clone() })
        .unwrap();
    assert!(home.ids("agreement", Found::Media).is_empty());

    home.workspace.undo(&owner()).unwrap().unwrap();
    assert_eq!(home.ids("agreement", Found::Media).len(), 1);
    home.workspace.redo(&owner()).unwrap().unwrap();
    assert!(home.ids("agreement", Found::Media).is_empty());

    home.workspace.purge(&owner(), &Purge::Page(trip)).unwrap();
    assert!(home.ids("agreement", Found::Media).is_empty());
}

#[test]
fn text_moved_into_a_new_section_when_a_paragraph_turns_into_code_is_found() {
    let mut home = Home::new();
    let trip = home.page("Trip");
    let (_, view) = home.text(&trip, "Intro\nTurn me\nTrailing moved words");
    home.edit(Mutation::TurnIntoCode {
        page: trip,
        view,
        at: 6,
    })
    .unwrap();
    assert_eq!(home.ids("trailing", Found::Text).len(), 1);
}
