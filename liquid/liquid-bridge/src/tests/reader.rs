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
fn parts_put_together_give_the_whole_list_in_windows() {
    let most = MAX_WINDOW as usize;
    let mut seed = 7_u64;
    let mut next = |below: usize| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 33) as usize % below
    };
    let mut now: Vec<usize> = (0..most * 2 + 10).collect();
    let (mut kept, mut shown) = (Kept::default(), Vec::new());
    for round in 0..200 {
        loop {
            let (read, items) = kept.part(round, || Ok(now.clone())).unwrap();
            assert!(items.len() <= most);
            let at = read.at as usize;
            shown.splice(at..at + read.removed as usize, items);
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

#[test]
fn a_reader_hands_over_only_what_it_has_not_given_yet() {
    let space = Space::new("reader-new");
    let versions = space.versions_reader(space.page.clone()).unwrap();
    assert!(!versions.read().unwrap().versions.is_empty());
    assert!(versions.read().unwrap().versions.is_empty());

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
fn a_reader_ends_with_its_workspace() {
    let space = Space::new("reader-ends");
    let reader = space.pages_reader(space.area.clone()).unwrap();
    drop(space);
    assert!(reader.read().is_err());
}
