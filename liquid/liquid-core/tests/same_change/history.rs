use super::*;
use liquid_core::{ActionId, SectionEdit, TextMark};

struct Typed {
    w: Workspace,
    page: PageId,
    block: BlockId,
    actions: Vec<ActionId>,
}

impl Typed {
    fn new(paragraphs: usize, times: usize) -> Self {
        let (mut w, _, page) = private_page("Notes");
        let text = vec!["Some words about the plan"; paragraphs].join("\n");
        let (block, _) = common::section(&mut w, &page, None, &text);
        let mut typed = Self {
            w,
            page,
            block,
            actions: Vec::new(),
        };
        let mark = TextMark::Bold;
        let (start, end) = (1, 5);
        typed.edit(SectionEdit::Mark { start, end, mark });
        for at in 0..times {
            typed.edit(SectionEdit::Splice {
                at: 30 + at,
                delete: 0,
                insert: "x".into(),
            });
        }
        typed
    }

    fn edit(&mut self, change: SectionEdit) {
        let change = edit(&self.page, &self.block, change);
        let action = apply(&mut self.w, change).unwrap().action;
        self.actions.push(action);
    }
}

#[test]
fn what_many_actions_changed_is_told_without_reading_each_step() {
    let mut typed = Typed::new(200, 60);
    let some = typed.actions[1..].to_vec();
    let (_, read) = asked(|| typed.w.section(&typed.page, &typed.block).unwrap());
    let (all, cost) = asked(|| typed.w.changes(&some).unwrap());
    assert!(!all.is_empty());
    assert!(cost < read * 40, "{cost} bytes, one reading takes {read}");
}

#[test]
fn why_a_revert_is_refused_is_found_without_comparing_each_later_change() {
    let mut typed = Typed::new(200, 60);
    let first = typed.actions[0].clone();
    let (_, read) = asked(|| typed.w.section(&typed.page, &typed.block).unwrap());
    let (found, cost) = asked(|| typed.w.later_change(&[first]).unwrap());
    assert_eq!(found, None);
    assert!(cost < read * 8, "{cost} bytes, one reading takes {read}");
}
