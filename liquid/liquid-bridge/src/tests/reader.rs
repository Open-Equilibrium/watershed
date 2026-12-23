use liquid_core::Mutation;

use super::space::{Space, mutation};
use super::workspace::typed;
use crate::api::reader::{BridgePart, BridgeReader, part};
use crate::api::workspace::MAX_WINDOW;

fn places(read: &BridgePart) -> (u32, u32, usize) {
    let shown = read.pages.len() + read.paragraphs.len() + read.pending.len();
    (read.at, read.removed, shown)
}

fn read(reader: &BridgeReader) -> (u32, u32, usize) {
    places(&reader.read().unwrap())
}

#[test]
fn a_reader_hands_over_only_the_pages_that_changed() {
    let space = Space::new("reader-pages");
    let add = |title: &str| {
        let made = space.make(mutation!(CreatePage, area = &space.area, text = title));
        made.page.unwrap()
    };
    let [porto, braga, _] = ["Porto", "Braga", "Faro"].map(add);
    let place = |id: &str| {
        let pages = space.pages();
        pages.iter().position(|page| page.id == *id).unwrap() as u32
    };
    let reader = space.pages_reader(space.area.clone()).unwrap();
    let first = reader.read().unwrap();
    assert_eq!(
        (first.at, first.removed, &first.pages),
        (0, 0, &space.pages())
    );
    assert_eq!(places(&reader.read().unwrap()).2, 0);

    space.make(mutation!(RenamePage, page = &braga, text = "Bragança"));
    let renamed = reader.read().unwrap();
    assert_eq!(places(&renamed), (place(&braga), 1, 1));
    assert_eq!(renamed.pages[0].title, "Bragança");

    let sintra = add("Sintra");
    assert_eq!(read(&reader), (place(&sintra), 0, 1));
    let gone = place(&porto);
    space.make(mutation!(DeletePage, page = &porto));
    assert_eq!(read(&reader), (gone, 1, 0));

    let other = space.pages_reader(space.area.clone()).unwrap();
    assert_eq!(read(&other), (0, 0, 4));
}

#[test]
fn a_reader_hands_over_only_the_paragraphs_that_changed() {
    let space = Space::new("reader-section");
    let text = vec!["A line of a long Section"; 400].join("\n");
    let made = space.make(mutation!(AddSection, page = &space.page, text = &text));
    let block = made.block.unwrap();
    let reader = space
        .section_reader(space.page.clone(), block.clone())
        .unwrap();
    assert_eq!(read(&reader), (0, 0, 400));
    space.make(typed(&space.page, &block, 1, "One: "));
    let edited = reader.read().unwrap();
    assert_eq!(places(&edited), (0, 1, 1));
    assert_eq!(
        edited.paragraphs[0].runs[0].text,
        "One: A line of a long Section"
    );
}

#[test]
fn a_reader_hands_over_only_the_new_reviews() {
    let space = Space::new("reader-reviews");
    let rename = |title: &str| Mutation::RenamePage {
        page: space.page_id(),
        title: title.into(),
    };
    let reader = space.pending_reader();
    space.as_scribe(rename("Porto"));
    assert_eq!(read(&reader).2, 1);
    space.as_scribe(rename("Braga"));
    assert_eq!(read(&reader).2, 1);
    let waiting = space.to_review().unwrap();
    assert_eq!(waiting.len(), 2);
    space.keep(vec![waiting[0].action.clone()]).unwrap();
    assert_eq!(read(&reader), (0, 1, 0));
}

#[test]
fn a_reader_ends_with_its_workspace() {
    let space = Space::new("reader-ends");
    let reader = space.pages_reader(space.area.clone()).unwrap();
    drop(space);
    assert!(reader.read().is_err());
}

#[test]
fn parts_put_together_give_the_whole_list_in_windows() {
    let most = MAX_WINDOW as usize;
    let mut seed = 7_usize;
    let mut next = |below: usize| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 33) % below
    };
    let mut now: Vec<usize> = (0..most * 2 + 10).collect();
    let (mut given, mut shown) = (Vec::new(), Vec::new());
    for round in 0..200 {
        loop {
            let (read, items) = part(&mut given, now.clone());
            assert!(items.len() <= most);
            let at = read.at as usize;
            shown.splice(at..at + read.removed as usize, items);
            assert_eq!(shown, given);
            if !read.more {
                break;
            }
        }
        assert_eq!(shown, now, "round {round}");
        let at = next(now.len() + 1);
        let until = (at + next(4)).min(now.len());
        let added = if round % 50 == 0 { most + 3 } else { next(4) };
        now.splice(at..until, (0..added).map(|_| next(3)).collect::<Vec<_>>());
    }
}
