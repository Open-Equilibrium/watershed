use super::page_template::{Customers, sets};
use super::*;
use liquid_core::{Actor, AgentProfileId, Grant, Origin, Request, Target};

impl Customers {
    pub(super) fn again(&self, rows: Vec<RowId>) -> Mutation {
        StartPagesAgain {
            block: self.table.clone(),
            rows,
            template: None,
        }
    }

    fn texts_of(&mut self, row: &RowId) -> Vec<String> {
        let page = self.w.row_page(&self.table, row).unwrap();
        texts(&mut self.w, &page).concat()
    }

    fn write_on(&mut self, row: &RowId, text: &str) {
        let page = self.w.row_page(&self.table, row).unwrap();
        let views = self.w.views(&page, 0, usize::MAX).unwrap();
        let add = AddSection {
            id: None,
            page,
            after: views.last().map(|view| view.id.clone()),
            text: text.into(),
        };
        apply(&mut self.w, add).unwrap();
    }
}

#[test]
fn a_written_page_starts_again_from_what_the_template_shows_now() {
    let mut c = Customers::new();
    c.write("Called on Monday");
    c.change_template("Who pays them");
    let before = c.texts();
    assert_eq!(before, ["# Contact", "Who calls them", "Called on Monday"]);
    let steps = c.steps();

    let again = c.again(vec![c.row.clone()]);
    let done = apply(&mut c.w, again).unwrap();
    assert_eq!(c.texts(), ["# Contact", "Who pays them"]);
    assert!(c.written());
    assert_eq!(c.steps(), steps + 1);
    let history = c.w.history(None, 1).unwrap();
    assert_eq!(history[0].id, done.action);

    c.change_template("Who visits them");
    assert_eq!(c.texts(), ["# Contact", "Who pays them"]);
    c.open_again();
    assert_eq!(c.texts(), ["# Contact", "Who pays them"]);

    c.w.revert(&owner(), &[done.action]).unwrap();
    assert_eq!(c.texts(), before);
}

#[test]
fn several_pages_start_again_as_one_step_and_the_unwritten_ones_stay() {
    let mut c = Customers::new();
    let table = c.table.clone();
    let rows = [
        c.row.clone(),
        common::row(&mut c.w, &table),
        common::row(&mut c.w, &table),
    ];
    let untouched = c.again([&rows[..], &rows[..1]].concat());
    let refused = apply(&mut c.w, untouched.clone());
    assert!(matches!(refused, Err(Error::Refused(_))), "{refused:?}");
    c.write_on(&rows[0], "One");
    c.write_on(&rows[2], "Three");
    let done = apply(&mut c.w, untouched).unwrap();
    for row in &rows {
        assert_eq!(c.texts_of(row), ["# Contact", "Who calls them"]);
    }
    let shown = c.w.rows(&table, &all()).unwrap().rows;
    let written: Vec<_> = shown.iter().map(|row| row.page).collect();
    assert_eq!(written, [true, false, true]);
    c.w.revert(&owner(), &[done.action]).unwrap();
    assert_eq!(c.texts_of(&rows[0]).last().unwrap(), "One");
    assert_eq!(c.texts_of(&rows[2]).last().unwrap(), "Three");
}

#[test]
fn a_page_that_lost_all_its_blocks_starts_again() {
    let mut c = Customers::new();
    c.write("Called on Monday");
    let page = c.page();
    let views = c.w.views(&page, 0, usize::MAX).unwrap();
    let gone = RemoveViews {
        page,
        first: views[0].id.clone(),
        last: views[2].id.clone(),
    };
    apply(&mut c.w, gone).unwrap();
    assert_eq!(c.texts(), Vec::<String>::new());
    let again = c.again(vec![c.row.clone()]);
    apply(&mut c.w, again).unwrap();
    assert_eq!(c.texts(), ["# Contact", "Who calls them"]);
}

#[test]
fn no_page_starts_again_without_a_template() {
    let mut c = Customers::new();
    c.write("Called on Monday");
    let before = c.texts();
    let none = sets(&c.table, None);
    apply(&mut c.w, none).unwrap();
    let again = c.again(vec![c.row.clone()]);
    assert!(matches!(apply(&mut c.w, again), Err(Error::Refused(_))));
    assert_eq!(c.texts(), before);
}

#[test]
fn an_agent_starts_no_page_again_from_a_template_it_may_not_read() {
    let mut c = Customers::new();
    c.write("Called on Monday");
    let grants = vec![Grant {
        target: Target::Table(c.table.clone()),
        allows: EDIT,
    }];
    let role = role(&mut c.w, grants, Vec::new());
    allow_role(&mut c.w, role);
    let profile = AgentProfileId::new("scribe");
    let agent: Actor =
        c.w.agent_actor("desk", "t", Some(&profile), &mut vec![])
            .unwrap();
    let mutation = c.again(vec![c.row.clone()]);
    let refused = c.w.apply(Request {
        actor: agent,
        origin: Origin::Cli,
        mutation,
    });
    assert!(matches!(refused, Err(Error::Denied { .. })), "{refused:?}");
}

#[test]
fn only_written_pages_count_among_the_many_chosen_ones() {
    let mut c = Customers::new();
    let table = c.table.clone();
    let rows: Vec<_> = (0..101).map(|_| common::row(&mut c.w, &table)).collect();
    for row in &rows[..100] {
        c.write_on(row, "Mine");
    }
    let again = c.again(rows.clone());
    let done = apply(&mut c.w, again.clone()).unwrap();
    assert_eq!(c.texts_of(&rows[99]), ["# Contact", "Who calls them"]);
    c.w.revert(&owner(), &[done.action]).unwrap();
    c.write_on(&rows[100], "Mine");
    let refused = apply(&mut c.w, again).unwrap_err();
    let told = "At most 100 of these Pages at once.";
    assert_eq!(refused, Error::Refused(told.into()));
}

#[test]
fn pages_with_too_many_blocks_together_do_not_start_again_at_once() {
    let mut c = Customers::new();
    let table = c.table.clone();
    let rows: Vec<_> = (0..12).map(|_| common::row(&mut c.w, &table)).collect();
    for row in &rows[1..] {
        c.write_on(row, "Mine");
    }
    let template = c.template.clone();
    let mut last = c.w.views(&template, 0, 10).unwrap()[1].id.clone();
    for _ in 2..200 {
        last = section(&mut c.w, &template, Some(&last), "More").1;
    }
    let told = "At most 10 of these Pages at once: each has 200 Blocks.";
    let again = c.again(rows.clone());
    let refused = apply(&mut c.w, again);
    assert_eq!(refused.unwrap_err(), Error::Refused(told.into()));
    assert_eq!(
        c.texts_of(&rows[1]),
        ["# Contact", "Who calls them", "Mine"]
    );

    let again = c.again([&rows[..2], &rows[1..2]].concat());
    apply(&mut c.w, again).unwrap();
    assert_eq!(c.texts_of(&rows[1]).len(), 200);
}
