use liquid_core::Mutation;

use super::space::{Space, mutation};
use super::workspace::typed;
use crate::api::history::BridgeActorKind;
use crate::api::reader::{BridgePart, BridgeReader, Kept, STEP};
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
    let mut shown = Vec::new();
    let mut follow = |space: &Space| {
        let read = reader.read().unwrap();
        let (at, removed) = (read.at as usize, read.removed as usize);
        let handed = read.pending.len();
        shown.splice(at..at + removed, read.pending);
        assert_eq!(shown, space.to_review().unwrap());
        (removed, handed)
    };
    space.as_scribe(rename("Porto"));
    assert_eq!(follow(&space), (0, 1));
    space.as_scribe(rename("Braga"));
    assert_eq!(follow(&space), (0, 1));
    let waiting = space.to_review().unwrap();
    assert_eq!(waiting.len(), 2);
    space.keep(vec![waiting[0].action.clone()]).unwrap();
    assert_eq!(follow(&space), (1, 0));
    space.keep(vec![waiting[1].action.clone()]).unwrap();
    assert_eq!(follow(&space), (1, 0));
}

#[test]
fn a_reader_hands_over_the_versions_of_a_page_in_parts() {
    let space = Space::new("reader-versions");
    let write = || {
        space.make(mutation!(AddSection, page = &space.page, text = "Plan"));
    };
    let write_as_scribe = || {
        space.as_scribe(Mutation::AddSection {
            id: None,
            page: space.page_id(),
            after: None,
            text: "Porto".into(),
        });
    };
    write_as_scribe();
    for _ in 0..STEP {
        write();
    }
    write_as_scribe();
    let reader = space.versions_reader(space.page.clone()).unwrap();
    let read = || {
        let part = reader.read().unwrap();
        let actors: Vec<_> = part.versions.iter().map(|at| at.actor.kind).collect();
        (part.at, part.removed, actors, part.more)
    };
    use BridgeActorKind::{Agent, Person};
    assert_eq!(read(), (0, 0, vec![Agent, Person], true));
    write();
    assert_eq!(read(), (2, 0, vec![Agent, Person], false));
    assert_eq!(read(), (4, 0, vec![], false));

    let again = space.versions_reader(space.page.clone()).unwrap();
    let kinds = again.read().unwrap().versions;
    let kinds: Vec<_> = kinds.iter().map(|at| at.actor.kind).collect();
    assert_eq!(kinds, [Person, Agent, Person]);
}

#[test]
fn a_reader_ends_with_its_workspace() {
    let space = Space::new("reader-ends");
    let reader = space.pages_reader(space.area.clone()).unwrap();
    drop(space);
    assert!(reader.read().is_err());
}

#[test]
fn a_long_read_goes_on_with_its_rest_until_something_changes() {
    let most = MAX_WINDOW as usize;
    let mut kept = Kept::default();
    let mut reads = 0;
    let mut next = |changes, now: Vec<usize>| {
        let (part, items) = kept
            .part(changes, || {
                reads += 1;
                Ok(now)
            })
            .unwrap();
        (part.at as usize, items, part.more, reads)
    };
    let long: Vec<usize> = (0..most * 3).collect();
    let window = |from: usize| (from..from + most).collect::<Vec<_>>();
    assert_eq!(next(1, long.clone()), (0, window(0), true, 1));
    assert_eq!(next(1, long.clone()), (most, window(most), true, 1));
    let mut later = long;
    later[0] = 7;
    let (at, items, more, reads) = next(2, later.clone());
    assert_eq!((at, items.len(), more, reads), (0, most, true, 2));
    assert_eq!(items[0], 7);
    for from in [most, most * 2] {
        let last = from == most * 2;
        assert_eq!(next(2, later.clone()), (from, window(from), !last, 2));
    }
    assert_eq!(next(2, later), (most * 3, Vec::new(), false, 3));
}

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
