use liquid_core::Mutation;

use super::space::{Space, mutation};
use super::workspace::typed;
use crate::api::reader::Kept;
use crate::api::workspace::MAX_WINDOW;

#[test]
fn a_change_between_two_parts_of_a_long_read_is_not_lost() {
    let space = Space::new("reader-between");
    let long = |label: &str| vec![label; MAX_WINDOW as usize + 20].join("\n");
    let made = space.make(mutation!(
        AddSection,
        page = &space.page,
        text = &long("Line")
    ));
    let block = made.block.unwrap();
    let reader = space
        .section_reader(space.page.clone(), block.clone())
        .unwrap();
    let mut shown = Vec::new();
    let mut follow = || {
        let read = reader.read().unwrap();
        let at = read.at as usize;
        shown.splice(at..at + read.removed as usize, read.paragraphs);
        (read.more, shown.clone())
    };
    assert!(follow().0);
    space.make(typed(&space.page, &block, 1, "First "));
    while follow().0 {}
    let (_, shown) = follow();
    let other = space.section_reader(space.page.clone(), block).unwrap();
    let (first, second) = (other.read().unwrap(), other.read().unwrap());
    assert_eq!(shown, [first.paragraphs, second.paragraphs].concat());
    assert_ne!(shown[0], shown[1]);
}

#[test]
fn a_reader_hands_over_only_what_it_has_not_given_yet() {
    let space = Space::new("reader-new");
    let pages = space.pages_reader(space.area.clone()).unwrap();
    pages.read().unwrap();
    space.make(mutation!(CreatePage, area = &space.area, text = "Porto"));
    assert_eq!(pages.read().unwrap().pages.len(), 1);

    let pending = space.pending_reader();
    for title in ["Braga", "Faro"] {
        space.as_scribe(Mutation::RenamePage {
            page: space.page_id(),
            title: title.into(),
        });
        assert_eq!(pending.read().unwrap().pending.len(), 1);
    }

    let mut kept = Kept::default();
    let long = vec![1; MAX_WINDOW as usize + 1];
    kept.part(1, || Ok(long)).unwrap();
    assert_eq!(kept.part(2, || Ok(vec![2])).unwrap().1, [2]);
}

#[test]
fn a_title_read_before_an_agent_rename_cannot_replace_it() {
    let space = Space::new("reader-rename");
    let pages = space.pages_reader(space.area.clone()).unwrap();
    let mut mine = mutation!(RenamePage, page = &space.page, text = "Porto");
    mine.version = pages.read().unwrap().revision;
    space.as_scribe(Mutation::RenamePage {
        page: space.page_id(),
        title: "Faro".into(),
    });
    assert!(space.apply(mine).is_err());
    assert_eq!(pages.read().unwrap().pages[0].title, "Faro");
}

#[test]
fn a_reader_ends_with_its_workspace() {
    let space = Space::new("reader-ends");
    let reader = space.pages_reader(space.area.clone()).unwrap();
    drop(space);
    assert!(reader.read().is_err());
}

#[test]
fn a_new_section_only_needs_one_more_review_until_the_page_is_renamed() {
    let space = Space::new("reader-review");
    let reader = space.pending_reader();
    for _ in 0..2 {
        space.as_scribe(Mutation::AddSection {
            page: space.page_id(),
            id: None,
            after: None,
            text: "One".into(),
        });
        crate::api::reader::PENDING_READ.set(0);
        assert_eq!(reader.read().unwrap().pending.len(), 1);
        assert_eq!(crate::api::reader::PENDING_READ.get(), 1);
    }
    space.make(mutation!(RenamePage, page = &space.page, text = "Porto"));
    assert_eq!(reader.read().unwrap().pending, space.to_review().unwrap());
}

#[test]
fn a_row_title_refreshes_earlier_reviews() {
    use crate::api::database::BridgeCellKind;
    use liquid_core::{BlockId, RowId};
    let space = Space::new("reader-row");
    let table = space.table("Costs");
    let field = super::database::first_field(&space, &table);
    let row = space.row(&table);
    let page = space
        .with_core(|w| {
            w.row_page(
                &BlockId::parse(&table).unwrap(),
                &RowId::parse(&row).unwrap(),
            )
            .unwrap()
        })
        .unwrap();
    space.as_scribe(Mutation::AddSection {
        page,
        id: None,
        after: None,
        text: "One".into(),
    });
    let reader = space.pending_reader();
    reader.read().unwrap();
    space.fill(
        &table,
        &row,
        &field,
        super::space::written(BridgeCellKind::Text, "Travel"),
    );
    assert_eq!(reader.read().unwrap().pending, space.to_review().unwrap());
}
