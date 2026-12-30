use crate::common;

use common::desk::Desk;
use common::*;
use liquid_core::{ActionId, BlockId, Created, Mutation, Paragraph, Passage, SectionEdit, ViewId};

struct Added {
    action: ActionId,
    block: BlockId,
}

fn add(desk: &mut Desk, after: Option<&ViewId>, text: &str) -> Added {
    let add = Mutation::AddSection {
        page: desk.page.clone(),
        after: after.cloned(),
        text: text.into(),
        id: None,
    };
    let (action, Some(Created::Block { block, .. })) = desk.act(add) else {
        panic!("a section")
    };
    Added { action, block }
}

fn edit(desk: &Desk, block: &BlockId, edit: SectionEdit) -> Mutation {
    Mutation::EditSection {
        page: desk.page.clone(),
        block: block.clone(),
        edits: vec![edit],
    }
}

fn join(desk: &mut Desk, view: &ViewId) -> ActionId {
    let page = desk.page.clone();
    let view = view.clone();
    desk.act(Mutation::JoinSection { page, view }).0
}

#[test]
fn text_a_person_typed_in_a_section_that_an_agent_broke_off_and_joined_again_stays() {
    let mut desk = Desk::new();
    let page = desk.page.clone();
    let (_, view) = section(&mut desk.w, &page, None, "First\nThen\nLast");
    let broke = Mutation::BreakSection {
        page: page.clone(),
        view,
        at: 6,
        id: None,
    };
    let (broke, Some(Created::Block { block, view })) = desk.act(broke) else {
        panic!("a section")
    };
    desk.person(splice(&page, &block, 1, 0, "At "));
    let (joined, _) = desk.act(Mutation::JoinSection { page, view });
    let both = [joined, broke];
    desk.w.revert(&owner(), &both).unwrap();
    let mut left = String::new();
    for view in desk.w.views(&desk.page, 0, 9).unwrap() {
        for paragraph in desk
            .w
            .section(&desk.page, &view.block)
            .unwrap()
            .into_iter()
            .flatten()
        {
            left += &format!("{}\n", paragraph.text());
        }
    }
    assert!(left.contains("At "), "{left}");
}

fn rewrite(desk: &mut Desk, passages: &[(&str, &str)]) -> ActionId {
    let passages = passages.iter().map(|(old, new)| Passage {
        old: (*old).into(),
        new: (*new).into(),
    });
    let edit = Mutation::EditPage {
        page: desk.page.clone(),
        read: desk.w.history(None, 1).unwrap().remove(0).id,
        passages: passages.collect(),
        hidden: Vec::new(),
    };
    desk.act(edit).0
}

#[test]
fn words_a_person_typed_in_an_added_section_stay() {
    let mut desk = Desk::new();
    let added = add(&mut desk, None, "Flights\nHotels");
    let typed = SectionEdit::Splice {
        at: 7,
        delete: 0,
        insert: " and trains".into(),
    };
    let typed = edit(&desk, &added.block, typed);
    desk.person(typed);
    desk.w.revert(&owner(), &[added.action]).unwrap();
    let page = desk.page.clone();
    let left = desk.w.section(&page, &added.block).unwrap().unwrap();
    let left: Vec<String> = left.iter().map(|paragraph| paragraph.text()).collect();
    assert_eq!(left, [" and trains"]);
}

#[test]
fn a_line_that_cannot_return_beside_words_written_since_is_named_and_undo_brings_it_back() {
    let mut desk = Desk::new();
    let page = desk.page.clone();
    let (above, upper) = section(&mut desk.w, &page, None, "Above");
    let (below, _) = section(&mut desk.w, &page, Some(&upper), "Below\nCall Anna");
    let moved = rewrite(
        &mut desk,
        &[
            ("Above", "Above\n\nCall Anna"),
            ("Below\n\nCall Anna", "Below"),
        ],
    );
    let typed = rewrite(&mut desk, &[("Below", "Below\n\nOats and milk")]);
    rewrite(
        &mut desk,
        &[("Below\n\nOats and milk", "Below\n\nBread and milk")],
    );
    let ids = [typed, moved];
    let count = |desk: &mut Desk| {
        let texts = [&above, &below].map(|block| desk.w.section(&page, block).unwrap().unwrap());
        let lines = texts.iter().flatten().map(Paragraph::text);
        lines.filter(|line| line == "Call Anna").count()
    };
    let went = desk.w.revert(&owner(), &ids).unwrap().went;
    assert_eq!(count(&mut desk), 0);
    let told = went
        .iter()
        .find(|went| went.title == "Earlier text on “Launch”");
    assert_eq!(told.unwrap().words.as_deref(), Some("“Call Anna”"));
    desk.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(count(&mut desk), 1);
}

#[test]
fn a_join_taken_back_alone_returns_the_words_beside_words_an_agent_wrote_since() {
    let mut desk = Desk::new();
    let page = desk.page.clone();
    let (upper, view) = section(&mut desk.w, &page, None, "First");
    let (lower, view) = section(&mut desk.w, &page, Some(&view), "Call Anna");
    let joined = join(&mut desk, &view);
    let added = add(&mut desk, None, "Else");
    let both = [added.action.clone(), joined.clone()];
    desk.w.revert(&owner(), &both).unwrap();
    let soon = SectionEdit::Splice {
        at: 1,
        delete: 0,
        insert: "Soon ".into(),
    };
    let soon = edit(&desk, &lower, soon);
    desk.act(soon);
    let undone = desk.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(undone.left.blocks, 1);
    let mut text = |block| paragraphs(&mut desk.w, &page, block).unwrap();
    assert_eq!(text(&upper), ["First", "Call Anna"]);
    assert_eq!(text(&lower), ["Soon "]);
    desk.w.revert(&owner(), &[joined]).unwrap();
    let mut text = |block| paragraphs(&mut desk.w, &page, block).unwrap();
    assert_eq!(text(&upper), ["First"]);
    assert_eq!(text(&lower), ["Soon Call Anna"]);
    assert_eq!(text(&added.block), ["Else"]);
}

#[test]
fn a_moved_line_is_told_though_a_line_that_stays_holds_its_words() {
    for lines in ["Milk\nMilk and eggs", "Milk\nMilk", "1\n10"] {
        let mut desk = Desk::new();
        let page = desk.page.clone();
        let from = "From the agent";
        let add = Mutation::AddSection {
            page: page.clone(),
            after: None,
            text: from.into(),
            id: None,
        };
        let (added, Some(Created::Block { view, .. })) = desk.act(add) else {
            panic!("a section")
        };
        section(&mut desk.w, &page, Some(&view), lines);
        let (moved, stays) = lines.split_once('\n').unwrap();
        rewrite(
            &mut desk,
            &[
                (&lines.replace('\n', "\n\n"), stays),
                (from, &format!("{from}\n\n{moved}")),
            ],
        );
        let went = desk.w.revert(&owner(), &[added]).unwrap().went;
        assert_eq!(went[0].words, Some(format!("“{moved}”")), "{went:?}");
    }
}

#[test]
fn a_persons_line_that_finds_no_place_is_named_beside_a_line_that_holds_its_words() {
    for extra in ["Something else", "Call Anna", "Please Call Anna tomorrow"] {
        let mut desk = Desk::new();
        let page = desk.page.clone();
        let (_, top) = section(&mut desk.w, &page, None, extra);
        let (_, upper) = section(&mut desk.w, &page, Some(&top), "Above");
        section(&mut desk.w, &page, Some(&upper), "Below\nCall Anna");
        let moved = rewrite(
            &mut desk,
            &[
                ("Above", "Above\n\nCall Anna"),
                ("Below\n\nCall Anna", "Below"),
            ],
        );
        let typed = rewrite(&mut desk, &[("Below", "Below\n\nOats and milk")]);
        rewrite(
            &mut desk,
            &[("Below\n\nOats and milk", "Below\n\nBread and milk")],
        );
        let told = desk.w.revert(&owner(), &[typed, moved]).unwrap().went;
        assert!(
            told.iter()
                .any(|went| went.words.as_deref() == Some("“Call Anna”")),
            "“Call Anna” went unnamed beside “{extra}”: {told:?}"
        );
    }
}
