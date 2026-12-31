use liquid_core::{
    BlockId, BlockTurn, Document, Mutation, PageId, SectionEdit, Template, TextStyle, ViewId,
};

use crate::common::*;

fn turned(w: &mut Workspace, page: &PageId, view: &ViewId, turn: BlockTurn) {
    let mutation = Mutation::TurnBlocks {
        page: page.clone(),
        views: vec![view.clone()],
        turn,
    };
    apply(w, mutation).unwrap();
}

fn lines(w: &mut Workspace, page: &PageId, block: &BlockId) -> Vec<String> {
    match w.code(page, block).unwrap() {
        Some(code) => code.text.split('\n').map(str::to_owned).collect(),
        None => paragraphs(w, page, block).unwrap(),
    }
}

#[test]
fn a_block_two_devices_turn_or_split_at_once_keeps_each_line_once() {
    for (splits, kept) in [(false, vec!["one", "two"]), (true, vec!["on", "e", "two"])] {
        let (mut w, _, page) = private_page("Trip");
        let (block, view) = section(&mut w, &page, None, "one\ntwo");
        let [mut a, mut b] = devices(w);
        turned(&mut a, &page, &view, BlockTurn::Code);
        if splits {
            let split = SectionEdit::Split {
                at: 3,
                style: TextStyle::Bullet,
            };
            apply(&mut b, section_edit(&page, &block, split)).unwrap();
        } else {
            turned(&mut b, &page, &view, BlockTurn::Code);
        }
        exchange(&mut a, &mut b, [Document::Page(page.clone())]);
        for w in [&mut a, &mut b] {
            assert_eq!(lines(w, &page, &block), kept);
            turned(w, &page, &view, BlockTurn::Quote);
            assert_eq!(lines(w, &page, &block), kept);
        }
    }
}

#[test]
fn undoing_a_turn_keeps_what_an_agent_wrote_in_the_block_since() {
    let (mut w, _, page) = private_page("Trip");
    let (block, view) = section(&mut w, &page, None, "one\ntwo");
    let agent = scribe(&mut w, Template::CanManage);
    let before = w.section(&page, &block).unwrap();
    turned(&mut w, &page, &view, BlockTurn::Code);
    let typed = Mutation::EditText {
        page: page.clone(),
        block: block.clone(),
        at: 7,
        delete: 0,
        insert: "!".into(),
    };
    apply_as(&mut w, &agent, typed).unwrap();
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(lines(&mut w, &page, &block), ["one", "two!"]);
    let mut after = w.section(&page, &block).unwrap().unwrap();
    after[1].runs[0].text.pop();
    assert_eq!(Some(after), before);
}
