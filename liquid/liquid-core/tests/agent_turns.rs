use crate::common;

use common::desk::{Desk, text};
use common::*;
use liquid_core::{ActionId, Created, Entry, EntryQuery, Error, PageId, Template};

fn begin(desk: &mut Desk, run: &str) {
    desk.w.in_turn(Some(run.into()));
}

fn new_page_by_agent(desk: &mut Desk, title: &str) -> PageId {
    let area = desk.w.areas().unwrap()[0].id.clone();
    let (_, Some(Created::Page(page))) = desk.act(new_page(&area, None, title)) else {
        panic!("a Page")
    };
    page
}

fn lines(desk: &mut Desk, page: Option<&PageId>) -> Vec<Vec<Entry>> {
    let query = EntryQuery {
        page: page.cloned(),
        ..newest(100)
    };
    let mut lines: Vec<Vec<Entry>> = Vec::new();
    for entry in desk.w.entries_by_turn(&query).unwrap().entries {
        match lines.last_mut() {
            Some(line) if line[0].cursor == entry.cursor => line.push(entry),
            _ => lines.push(vec![entry]),
        }
    }
    lines
}

fn ids(line: &[Entry]) -> Vec<ActionId> {
    let actions = line.iter().filter(|entry| entry.revertable);
    actions.flat_map(|entry| entry.actions.clone()).collect()
}

#[test]
fn a_turn_goes_back_on_every_page_and_table_and_later_changes_stay() {
    let mut desk = Desk::new();
    let (name, page) = (desk.name.clone(), desk.page.clone());
    let kept = section(&mut desk.w, &page, None, "Doors open at nine").0;
    let before = [desk.cells(&name), vec![]];
    begin(&mut desk, "run-1");
    let made = new_page_by_agent(&mut desk, "Guide");
    desk.act(new_section(&made, "Bring a vest"));
    desk.act(splice(&page, &kept, 1, 5, "Gates"));
    desk.act(desk.set(0, &name, text("Kit")));
    desk.act(desk.set(1, &name, text("Prices")));
    desk.w.in_turn(None);
    desk.person(desk.set(1, &name, text("Price list")));
    desk.person(new_section(&made, "Meet at the fountain"));

    let turn = lines(&mut desk, None).remove(2);
    assert_eq!(turn.len(), 5);
    let told = turn[0].turn.as_ref().unwrap();
    assert_eq!((told.changes, told.pages, told.tables), (5, 2, 1));
    let here = lines(&mut desk, Some(&made)).remove(1);
    assert_eq!(here.len(), 2);

    let done = desk.w.revert(&owner(), &ids(&turn)).unwrap();
    assert_eq!(done.went.len(), 1);
    assert_eq!(done.left.cells, 1);
    let mut cells = before[0].clone();
    cells[1] = text("Price list");
    assert_eq!(desk.cells(&name), cells);
    assert_eq!(texts(&mut desk.w, &page).concat()[0], "Doors open at nine");
    let area = desk.w.areas().unwrap()[0].id.clone();
    let shown = |desk: &mut Desk| {
        let pages = desk.w.pages(&area).unwrap();
        pages.iter().any(|page| page.id == made)
    };
    assert!(!shown(&mut desk));

    desk.w.undo(&owner()).unwrap().unwrap();
    assert!(shown(&mut desk));
    let words = texts(&mut desk.w, &made).concat();
    assert!(
        words.contains(&"Meet at the fountain".to_owned()),
        "{words:?}"
    );
    assert_eq!(desk.cells(&name)[0], text("Kit"));
}

#[test]
fn turns_of_one_thread_stay_apart_and_a_change_without_one_stands_alone() {
    let mut desk = Desk::new();
    let name = desk.name.clone();
    let other = other_scribe(&mut desk);
    for (run, row) in [("run-1", 0), ("run-1", 1), ("run-2", 0), ("run-2", 1)] {
        begin(&mut desk, run);
        desk.act(desk.set(row, &name, text(run)));
    }
    desk.w.in_turn(None);
    desk.act(desk.set(2, &name, text("alone")));
    begin(&mut desk, "run-2");
    desk.person(desk.set(2, &name, text("a person")));
    let set = desk.set(2, &name, text("other"));
    apply_as(&mut desk.w, &other, set).unwrap();
    let lengths: Vec<usize> = lines(&mut desk, None).iter().map(Vec::len).collect();
    assert_eq!(lengths[..5], [1, 1, 1, 2, 2]);

    let stored = desk.w.into_store();
    desk.w = liquid_core::Workspace::open(stored).unwrap();
    begin(&mut desk, "run-2");
    desk.act(desk.set(0, &name, text("after a restart")));
    let joined = lines(&mut desk, None).remove(0);
    assert_eq!(joined.len(), 3);
}

#[test]
fn an_approved_proposal_belongs_to_the_turn_that_asked() {
    let mut desk = Desk::new();
    let name = desk.name.clone();
    begin(&mut desk, "run-1");
    desk.act(desk.set(0, &name, text("Kit")));
    let row = desk.rows[2].clone();
    let table = desk.table.clone();
    desk.act(row_removal(&table, &row));
    begin(&mut desk, "run-2");
    desk.act(desk.set(1, &name, text("Prices")));
    desk.w.in_turn(None);
    let waiting = desk.w.proposals().unwrap().remove(0);
    let by = liquid_core::Permission::Owner;
    desk.w.approve(&owner(), &by, &waiting.id).unwrap();
    let turn = lines(&mut desk, None).remove(0);
    assert_eq!(turn[0].turn.as_ref().unwrap().changes, 2);
    let back = ids(&turn);
    assert_eq!(back.len(), 2);
    desk.w.revert(&owner(), &back).unwrap();
    let names = ["Press kit", "Prices", "Beta"].map(text);
    assert_eq!(desk.cells(&name), names);
}

#[test]
fn only_a_person_who_owns_the_workspace_reverts_a_turn() {
    let mut desk = Desk::new();
    let name = desk.name.clone();
    begin(&mut desk, "run-1");
    desk.act(desk.set(0, &name, text("Kit")));
    desk.act(desk.set(1, &name, text("Prices")));
    let turn = ids(&lines(&mut desk, None)[0]);
    let agent = desk.agent.clone();
    let guest = liquid_core::Actor::Person(liquid_core::PersonId::new("guest"));
    for actor in [agent, guest] {
        let refused = desk.w.revert(&actor, &turn).map(drop);
        assert_eq!(refused, Err(Error::NotAllowed));
    }
}

fn other_scribe(desk: &mut Desk) -> liquid_core::Actor {
    allow_grant(&mut desk.w, "other", Template::CanEdit, None, None);
    let profile = liquid_core::AgentProfileId::new("scribe");
    desk.w
        .agent_actor("desk", "other", Some(&profile), &mut Vec::new())
        .unwrap()
}
