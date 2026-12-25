#![allow(clippy::unwrap_used)]

mod common;

use common::desk::Desk;
use common::*;
use liquid_core::{
    ActionId, BlockId, Created, Mutation, Paragraph, Passage, Reverted, SectionEdit, TextMark,
    ViewId, WorkedOn,
};

struct Added {
    action: ActionId,
    block: BlockId,
    view: ViewId,
}

fn add(desk: &mut Desk, after: Option<&ViewId>, text: &str) -> Added {
    let add = Mutation::AddSection {
        page: desk.page.clone(),
        after: after.cloned(),
        text: text.into(),
        id: None,
    };
    let (action, Some(Created::Block { block, view })) = desk.act(add) else {
        panic!("a section")
    };
    Added {
        action,
        block,
        view,
    }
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

fn is_told(desk: &mut Desk, added: &Added) {
    let taken = desk.work(&added.action).unwrap();
    assert_eq!(taken.work[0].on, WorkedOn::Block);
    assert_eq!(taken.work[0].by, [owner()]);
    assert_eq!((taken.work[0].shaped, taken.work[0].uses), (true, 0));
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
    desk.person(Mutation::EditSection {
        page: page.clone(),
        block,
        edits: vec![SectionEdit::Splice {
            at: 1,
            delete: 0,
            insert: "At ".into(),
        }],
    });
    let (joined, _) = desk.act(Mutation::JoinSection { page, view });
    assert_eq!(desk.work(&joined), None);
    let both = [joined, broke];
    assert_eq!(desk.w.work_reverted_with(&both).unwrap(), None);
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

#[test]
fn text_of_a_person_that_an_agent_joined_to_its_own_section_is_told() {
    let mut desk = Desk::new();
    let page = desk.page.clone();
    let (_, first) = section(&mut desk.w, &page, None, "First");
    let (_, view) = section(&mut desk.w, &page, Some(&first), "From a person");
    let add = Mutation::AddSection {
        page: page.clone(),
        after: Some(first),
        text: "From the agent".into(),
        id: None,
    };
    let (added, _) = desk.act(add);
    assert_eq!(desk.work(&added), None);
    let (joined, _) = desk.act(Mutation::JoinSection { page, view });
    let taken = desk.work(&added).unwrap();
    assert_eq!(taken.work[0].on, WorkedOn::Block);
    assert_eq!(taken.work[0].by, [owner()]);
    assert_eq!(desk.work(&joined), None);
    let both = [joined, added];
    assert_eq!(desk.w.work_reverted_with(&both).unwrap(), None);
    assert!(
        desk.w
            .revert_all(&owner(), &both)
            .unwrap()
            .stayed
            .is_empty()
    );
}

#[test]
fn a_persons_text_around_a_value_that_an_agent_joined_to_its_own_section_is_told() {
    let mut desk = Desk::new();
    let page = desk.page.clone();
    let added = add(&mut desk, None, "From the agent");
    let (total, view) = section(&mut desk.w, &page, Some(&added.view), "Total  EUR");
    let value = SectionEdit::Value {
        at: 7,
        formula: "1 + 1".into(),
    };
    let value = edit(&desk, &total, value);
    desk.person(value);
    assert_eq!(desk.work(&added.action), None);
    join(&mut desk, &view);
    is_told(&mut desk, &added);
}

#[test]
fn a_persons_code_of_several_lines_that_an_agent_turned_into_its_own_text_is_told() {
    let mut desk = Desk::new();
    let page = desk.page.clone();
    let added = add(&mut desk, None, "From the agent");
    let (_, view) = section(&mut desk.w, &page, Some(&added.view), "share()");
    let turn = Mutation::TurnIntoCode {
        page: page.clone(),
        view,
        at: 0,
        id: None,
    };
    let (code, _) = block(&mut desk.w, turn);
    desk.person(Mutation::EditText {
        page: page.clone(),
        block: code.clone(),
        at: 7,
        delete: 0,
        insert: "\nkeep()\nstop()".into(),
    });
    assert_eq!(desk.work(&added.action), None);
    desk.act(Mutation::TurnIntoText { page, block: code });
    is_told(&mut desk, &added);
}

#[test]
fn a_fix_of_one_letter_next_to_a_cut_moves_no_text() {
    let mut desk = Desk::new();
    let page = desk.page.clone();
    let added = add(&mut desk, None, "Meeting note");
    section(&mut desk.w, &page, None, "Bring maps and words");
    let passages = [
        ("Meeting note", "Meeting notes"),
        ("Bring maps and words", "Bring maps"),
    ];
    let passages = passages.map(|(old, new)| Passage {
        old: old.into(),
        new: new.into(),
    });
    let read = desk.w.history(None, 1).unwrap().remove(0).id;
    desk.act(Mutation::EditPage {
        page,
        read,
        passages: passages.into(),
        hidden: Vec::new(),
    });
    assert_eq!(desk.work(&added.action), None);
}

#[test]
fn moved_text_counts_only_while_some_of_it_stands() {
    let mut desk = Desk::new();
    let page = desk.page.clone();
    let added = add(&mut desk, None, "From the agent");
    let (_, view) = section(&mut desk.w, &page, Some(&added.view), "From a person");
    join(&mut desk, &view);
    is_told(&mut desk, &added);
    let cut = |delete| SectionEdit::Splice {
        at: 16,
        delete,
        insert: String::new(),
    };
    let some = edit(&desk, &added.block, cut(5));
    desk.act(some);
    is_told(&mut desk, &added);
    let rest = edit(&desk, &added.block, cut(8));
    let (rest, _) = desk.act(rest);
    assert_eq!(desk.work(&added.action), None);
    desk.w.revert(&owner(), &[rest]).unwrap();
    is_told(&mut desk, &added);
}

#[test]
fn a_persons_link_over_moved_words_of_an_agent_is_told_and_bold_is_not() {
    for (mark, is_kept) in [
        (TextMark::Bold, false),
        (TextMark::Link("https://example.org".into()), true),
    ] {
        let mut desk = Desk::new();
        let added = add(&mut desk, None, "From the agent");
        let lower = add(&mut desk, Some(&added.view), "See the notes");
        let mark = SectionEdit::Mark {
            start: 9,
            end: 14,
            mark,
        };
        let mark = edit(&desk, &lower.block, mark);
        desk.person(mark);
        join(&mut desk, &lower.view);
        if is_kept {
            is_told(&mut desk, &added);
        } else {
            assert_eq!(desk.work(&added.action), None);
        }
    }
}

#[test]
fn a_link_a_person_set_on_words_an_agent_put_into_their_section_is_told() {
    let link = |start, end| SectionEdit::Mark {
        start,
        end,
        mark: TextMark::Link("https://example.org".into()),
    };
    let is_asked = |desk: &mut Desk, action: &ActionId| {
        let taken = desk.work(action).unwrap();
        assert_eq!(taken.work.len(), 1);
        assert_eq!(taken.work[0].on, WorkedOn::Block);
        assert_eq!(taken.work[0].by, [owner()]);
        let ids = std::slice::from_ref(action);
        assert_eq!(desk.w.revert_all(&owner(), ids).unwrap().stayed, ids);
    };
    let mut desk = Desk::new();
    let page = desk.page.clone();
    let (upper, view) = section(&mut desk.w, &page, None, "First");
    let lower = add(&mut desk, Some(&view), "See the notes");
    let joined = join(&mut desk, &lower.view);
    assert_eq!(desk.work(&joined), None);
    let set = edit(&desk, &upper, link(15, 20));
    desk.person(set);
    is_asked(&mut desk, &joined);

    let (own, _) = section(&mut desk.w, &page, None, "Go to ");
    let typed = SectionEdit::Splice {
        at: 7,
        delete: 0,
        insert: "Berlin".into(),
    };
    let typed = edit(&desk, &own, typed);
    let (typed, _) = desk.act(typed);
    assert_eq!(desk.work(&typed), None);
    let set = edit(&desk, &own, link(7, 13));
    desk.act(set);
    assert_eq!(desk.work(&typed), None);
    let set = SectionEdit::Unmark {
        start: 7,
        end: 13,
        mark: TextMark::Link(String::new()),
    };
    let set = edit(&desk, &own, set);
    desk.person(set);
    let set = edit(&desk, &own, link(7, 13));
    desk.person(set);
    is_asked(&mut desk, &typed);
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
fn a_persons_line_stays_theirs_when_an_agent_reorders_it_before_and_after_a_move() {
    let mut desk = Desk::new();
    let page = desk.page.clone();
    let added = add(&mut desk, None, "From the agent\nMore of it");
    let text = "Mine at first\nThen this\nAnd that";
    let (_, view) = section(&mut desk.w, &page, Some(&added.view), text);
    let was = "Mine at first\n\nThen this\n\nAnd that";
    rewrite(
        &mut desk,
        &[(was, "Then this\n\nAnd that\n\nMine at first")],
    );
    join(&mut desk, &view);
    is_told(&mut desk, &added);
    let was = "From the agent\n\nMore of it\n\nThen this\n\nAnd that\n\nMine at first";
    let now = "Mine at first\n\nFrom the agent\n\nAnd that\n\nMore of it\n\nThen this";
    rewrite(&mut desk, &[(was, now)]);
    is_told(&mut desk, &added);
}

#[test]
fn a_moved_line_is_told_though_a_line_that_stays_holds_its_words() {
    for lines in ["Milk\nMilk and eggs", "Milk\nMilk", "1\n10"] {
        let mut desk = Desk::new();
        let page = desk.page.clone();
        let added = add(&mut desk, None, "From the agent");
        section(&mut desk.w, &page, Some(&added.view), lines);
        let (moved, stays) = lines.split_once('\n').unwrap();
        rewrite(
            &mut desk,
            &[
                (&lines.replace('\n', "\n\n"), stays),
                ("From the agent", &format!("From the agent\n\n{moved}")),
            ],
        );
        is_told(&mut desk, &added);
    }
}

#[test]
fn a_link_an_agent_put_in_place_of_a_persons_is_the_agents() {
    let mut desk = Desk::new();
    let added = add(&mut desk, None, "From the agent");
    let lower = add(&mut desk, Some(&added.view), "See the notes and the plan");
    let link = |to: &str, start, end| SectionEdit::Mark {
        start,
        end,
        mark: TextMark::Link(format!("https://example.org/{to}")),
    };
    let mark = edit(&desk, &lower.block, link("notes", 9, 14));
    desk.person(mark);
    let removed = SectionEdit::Unmark {
        start: 9,
        end: 14,
        mark: TextMark::Link(String::new()),
    };
    let removed = edit(&desk, &lower.block, removed);
    desk.person(removed);
    let mark = edit(&desk, &lower.block, link("plan", 23, 27));
    desk.act(mark);
    join(&mut desk, &lower.view);
    assert_eq!(desk.work(&added.action), None);
}

#[test]
fn a_line_whose_old_place_is_gone_is_told_before_its_move_is_taken_back() {
    let mut desk = Desk::new();
    let page = desk.page.clone();
    let (_, upper) = section(&mut desk.w, &page, None, "Above");
    let (_, lower) = section(&mut desk.w, &page, Some(&upper), "Below\nCall Anna");
    let moved = rewrite(
        &mut desk,
        &[
            ("Above", "Above\n\nCall Anna"),
            ("Below\n\nCall Anna", "Below"),
        ],
    );
    assert_eq!(desk.work(&moved), None);
    desk.person(Mutation::JoinSection { page, view: lower });
    let taken = desk.work(&moved).unwrap();
    assert_eq!(taken.work[0].on, WorkedOn::Block);
    assert_eq!(taken.work[0].by, [owner()]);
}

#[test]
fn words_a_person_typed_in_an_added_section_stay_and_are_not_told() {
    let mut desk = Desk::new();
    let added = add(&mut desk, None, "Flights\nHotels");
    let typed = SectionEdit::Splice {
        at: 7,
        delete: 0,
        insert: " and trains".into(),
    };
    let typed = edit(&desk, &added.block, typed);
    desk.person(typed);
    assert_eq!(desk.work(&added.action), None);
    let all = desk.w.revert_all(&owner(), &[added.action]).unwrap();
    assert!(all.stayed.is_empty());
    let page = desk.page.clone();
    let left = desk.w.section(&page, &added.block).unwrap().unwrap();
    let left: Vec<String> = left.iter().map(|paragraph| paragraph.text()).collect();
    assert_eq!(left, [" and trains"]);
}

#[test]
fn a_line_that_cannot_return_beside_words_written_since_is_told_before_its_move_is_taken_back() {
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
    assert_eq!(desk.work(&moved), None);
    rewrite(
        &mut desk,
        &[("Below\n\nOats and milk", "Below\n\nBread and milk")],
    );
    let ids = [typed, moved];
    let taken = desk.w.work_reverted_with(&ids).unwrap().unwrap();
    assert_eq!(taken.work[0].on, WorkedOn::Block);
    assert_eq!(taken.work[0].by, [owner()]);
    let refused = desk.w.revert_told(&owner(), &ids, None).unwrap();
    assert!(matches!(refused, Reverted::Asks(_)));
    desk.w.revert_all(&owner(), &ids).unwrap();
    let texts = [above, below].map(|block| desk.w.section(&page, &block).unwrap().unwrap());
    let lines = texts.iter().flatten().map(Paragraph::text);
    assert_eq!(lines.filter(|line| line == "Call Anna").count(), 1);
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
    assert_eq!(desk.work(&joined), None);
    desk.w.revert(&owner(), &[joined]).unwrap();
    let mut text = |block| paragraphs(&mut desk.w, &page, block).unwrap();
    assert_eq!(text(&upper), ["First"]);
    assert_eq!(text(&lower), ["Soon Call Anna"]);
    assert_eq!(text(&added.block), ["Else"]);
}
