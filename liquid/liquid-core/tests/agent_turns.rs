use crate::common;

use common::desk::{Desk, text};
use common::*;
use liquid_core::{
    ActionId, BlockId, Created, Entry, EntryQuery, Error, ImportChoices, ImportedFile, Mutation,
    Origin, PageId, Place, Purge, SheetChoices, TableImport, Template,
};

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
    begin(&mut desk, "run-1");
    desk.act(desk.set(1, &name, text("resumed")));
    assert_eq!(lines(&mut desk, None)[0].len(), 3);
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

#[test]
fn a_change_deleted_for_good_stays_and_the_rest_goes_back() {
    let mut desk = Desk::new();
    let name = desk.name.clone();
    begin(&mut desk, "run-1");
    let made = new_page_by_agent(&mut desk, "Draft");
    desk.act(new_section(&made, "Secret"));
    desk.act(desk.set(0, &name, text("Kit")));
    desk.act(desk.set(1, &name, text("Prices")));
    delete_page(&mut desk.w, &made);
    desk.w.purge(&owner(), &Purge::Page(made)).unwrap();
    let mut shown = lines(&mut desk, None).into_iter();
    let every = shown.find(|line| line.len() > 1).unwrap();
    let every: Vec<ActionId> = every.into_iter().flat_map(|entry| entry.actions).collect();
    let done = desk.w.revert(&owner(), &every).unwrap();
    let stays = done.stays.iter().map(|stays| stays.count);
    assert_eq!(stays.sum::<usize>(), 2);
    let names = ["Press kit", "Pricing", "Beta"].map(text);
    assert_eq!(desk.cells(&name), names);
}

fn new_table_by_agent(desk: &mut Desk, page: Option<&PageId>) -> BlockId {
    let area = desk.w.areas().unwrap()[0].id.clone();
    let name = "Archive".to_owned();
    let Some(page) = page else {
        let id = None;
        let (_, made) = desk.act(Mutation::CreateTable { area, name, id });
        let Some(Created::Table(table)) = made else {
            panic!("a Table")
        };
        return table;
    };
    desk.act(Mutation::AddTableBlock {
        page: page.clone(),
        name,
        fields: Vec::new(),
    });
    let tables = desk.w.tables().unwrap();
    let made = tables.into_iter().find(|table| table.name == "Archive");
    made.unwrap().id
}

fn moved_by_turn(desk: &mut Desk, table: &BlockId) -> Vec<liquid_core::RowId> {
    let rows = desk.rows[..2].to_vec();
    moved_on(desk, moved_rows(&desk.table, rows, table))
}

fn moved_on(desk: &mut Desk, moving: Mutation) -> Vec<liquid_core::RowId> {
    let Some(Created::Rows(moved)) = allowed(desk, moving) else {
        panic!("rows")
    };
    moved
}

fn allowed(desk: &mut Desk, mutation: Mutation) -> Option<Created> {
    desk.act(mutation);
    let waiting = desk.w.proposals().unwrap().remove(0);
    let by = liquid_core::Permission::Owner;
    desk.w.approve(&owner(), &by, &waiting.id).unwrap().created
}

fn everything(desk: &mut Desk) -> Vec<String> {
    let mut all = Vec::new();
    for area in desk.w.areas().unwrap() {
        all.push(format!("{:?}", desk.w.library(&area.id).unwrap()));
    }
    for table in desk.w.tables().unwrap() {
        let rows = desk.w.rows(&table.id, &common::all()).unwrap().rows;
        all.push(format!("{table:?} {rows:?}"));
    }
    all
}

fn newest_turn(desk: &mut Desk) -> Vec<ActionId> {
    let mut lines = lines(desk, None).into_iter();
    ids(&lines.find(|line| line[0].turn.is_some()).unwrap())
}

#[test]
fn rows_a_person_changed_keep_the_table_and_its_place_that_the_turn_made() {
    for nested in [false, true] {
        let mut desk = Desk::new();
        begin(&mut desk, "run-1");
        let page = nested.then(|| new_page_by_agent(&mut desk, "Guide"));
        desk.act(rename_page(&desk.page, "Takeoff"));
        let table = new_table_by_agent(&mut desk, page.as_ref());
        let moved = moved_by_turn(&mut desk, &table);
        let first = first_field(&mut desk.w, &table);
        desk.person(cell_change(&table, &moved[0], &first, text("Press kit 2")));
        let turn = newest_turn(&mut desk);
        desk.w.revert(&owner(), &turn).unwrap();
        let rows = desk.w.rows(&table, &common::all()).unwrap().rows;
        assert_eq!(rows.len(), 2);
        let area = desk.w.areas().unwrap()[0].id.clone();
        let pages = desk.w.pages(&area).unwrap();
        assert!(pages.iter().all(|page| page.title != "Takeoff"));
        let home = page.is_none_or(|made| pages.iter().any(|page| page.id == made));
        assert!(home);
    }
}

#[test]
fn what_was_there_before_the_turn_keeps_the_page_a_person_put_it_in() {
    for by_agent in [false, true] {
        let mut desk = Desk::new();
        let area = desk.w.areas().unwrap()[0].id.clone();
        let plans = page(&mut desk.w, &area, "Plans");
        let table = desk.table.clone();
        begin(&mut desk, "run-1");
        let made = new_page_by_agent(&mut desk, "Guide");
        let (_, Some(Created::Page(below))) = desk.act(new_page(&area, Some(&made), "Below"))
        else {
            panic!("a Page")
        };
        let moved = |to: &PageId| Mutation::MovePage {
            page: plans.clone(),
            parent: Some(to.clone()),
            place: Place::Last,
        };
        desk.act(new_page(&area, None, "Spare"));
        if by_agent {
            desk.act(moved(&made));
        }
        desk.w.in_turn(None);
        desk.person(moved(&below));
        desk.person(Mutation::MoveTable {
            block: table.clone(),
            parent: Some(below.clone()),
            place: Place::First,
        });
        let before = everything(&mut desk);
        let turn = newest_turn(&mut desk);
        desk.w.revert(&owner(), &turn).unwrap();
        let pages = desk.w.pages(&area).unwrap();
        assert!(pages.iter().all(|page| page.title != "Spare"));
        let kept = pages.iter().find(|page| page.id == plans).unwrap();
        assert_eq!(kept.parent.as_ref(), Some(&below));
        assert!(desk.w.database(&table).unwrap().is_some());
        desk.w.undo(&owner()).unwrap().unwrap();
        assert_eq!(everything(&mut desk), before);
    }
}

#[test]
fn an_import_a_person_filled_in_keeps_the_table_the_turn_made_for_it() {
    let mut desk = Desk::new();
    begin(&mut desk, "run-1");
    let made = new_table_by_agent(&mut desk, None);
    let file = ImportedFile {
        name: "invoices.csv".into(),
        bytes: b"Name,Note\nLopez,Check\nAster,\n".to_vec(),
    };
    let import = TableImport::of(vec![file]).unwrap();
    let sheet = SheetChoices {
        into: Some(made.clone()),
        ..SheetChoices::default()
    };
    let choices = ImportChoices {
        sheets: vec![sheet],
        ..ImportChoices::default()
    };
    let by = (desk.agent.clone(), Origin::Ui);
    desk.w
        .import_tables(by, &import, (None, &choices), &region(), None)
        .unwrap();
    desk.act(rename_page(&desk.page, "Takeoff"));
    let fields = desk.w.database(&made).unwrap().unwrap().fields;
    let note = fields.iter().find(|field| field.name == "Note").unwrap();
    let last = desk.w.rows(&made, &common::all()).unwrap().rows.remove(1);
    desk.person(cell_change(&made, &last.id, &note.id, text("Paid")));
    let turn = newest_turn(&mut desk);
    desk.w.revert(&owner(), &turn).unwrap();
    let rows = desk.w.rows(&made, &common::all()).unwrap().rows;
    assert_eq!(rows[1].cell(&note.id), Some(&text("Paid")));
}

#[test]
fn one_undo_brings_back_a_table_of_the_turn_with_the_rows_moved_into_it() {
    let mut desk = Desk::new();
    begin(&mut desk, "run-1");
    let table = new_table_by_agent(&mut desk, None);
    let added = desk.act(new_row(&desk.table, vec![])).1;
    let Some(Created::Row(added)) = added else {
        panic!("a row")
    };
    desk.rows[1] = added;
    moved_by_turn(&mut desk, &table);
    let before = everything(&mut desk);
    let turn = newest_turn(&mut desk);
    desk.w.revert(&owner(), &turn).unwrap();
    assert!(desk.w.database(&table).unwrap().is_none());
    desk.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(everything(&mut desk), before);
}

#[test]
fn a_moved_row_a_person_removed_since_stays_removed() {
    for changed_after in [false, true] {
        let mut desk = Desk::new();
        let area = desk.w.areas().unwrap()[0].id.clone();
        let old = table_in_area(&mut desk.w, &area, "Old");
        let first = first_field(&mut desk.w, &old);
        begin(&mut desk, "run-1");
        desk.act(rename_field(&old, &first, "Task"));
        let moved = moved_by_turn(&mut desk, &old);
        desk.person(row_removal(&old, &moved[0]));
        if changed_after {
            desk.act(rename_field(&old, &first, "Job"));
        }
        let turn = newest_turn(&mut desk);
        let done = desk.w.revert(&owner(), &turn).unwrap();
        assert_eq!(done.stays.len(), 1);
        for table in [&old, &desk.table] {
            let rows = desk.w.rows(table, &common::all()).unwrap().rows;
            assert_eq!(rows.len(), 1);
        }
    }
}

#[test]
fn moved_rows_stay_when_the_table_they_came_from_is_gone() {
    for for_good in [false, true] {
        let mut desk = Desk::new();
        let from = desk.table.clone();
        begin(&mut desk, "run-1");
        let made = new_table_by_agent(&mut desk, None);
        moved_by_turn(&mut desk, &made);
        desk.person(table_deletion(&from));
        if for_good {
            desk.w.purge(&owner(), &Purge::Table(from)).unwrap();
        }
        let area = desk.w.areas().unwrap()[0].id.clone();
        desk.act(new_page(&area, None, "Spare"));
        let turn = newest_turn(&mut desk);
        desk.w.revert(&owner(), &turn).unwrap();
        let rows = desk.w.rows(&made, &common::all()).unwrap().rows;
        assert_eq!(rows.len(), 2);
    }
}

#[test]
fn rows_a_person_put_into_a_table_of_the_turn_stay_where_an_agent_moved_them() {
    let mut desk = Desk::new();
    let area = desk.w.areas().unwrap()[0].id.clone();
    let old = table_in_area(&mut desk.w, &area, "Old");
    begin(&mut desk, "run-1");
    let made = new_table_by_agent(&mut desk, None);
    let moving = moved_rows(&desk.table, desk.rows[..1].to_vec(), &made);
    let Some(Created::Rows(mut rows)) = apply(&mut desk.w, moving).unwrap().created else {
        panic!("rows")
    };
    let first = first_field(&mut desk.w, &made);
    rows.push(filled_row(&mut desk.w, &made, &first, text("Mine")));
    moved_on(&mut desk, moved_rows(&made, rows, &old));
    let before = everything(&mut desk);
    let turn = newest_turn(&mut desk);
    desk.w.revert(&owner(), &turn).unwrap();
    assert!(desk.w.database(&made).unwrap().is_none());
    assert_eq!(desk.w.rows(&old, &common::all()).unwrap().rows.len(), 2);
    desk.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(everything(&mut desk), before);
}

#[test]
fn a_page_whose_table_the_turn_deleted_stays_below_a_page_of_the_turn() {
    let mut desk = Desk::new();
    let (home, table) = (desk.page.clone(), desk.table.clone());
    begin(&mut desk, "run-1");
    let made = new_page_by_agent(&mut desk, "Guide");
    allowed(&mut desk, table_deletion(&table));
    desk.person(Mutation::MovePage {
        page: home.clone(),
        parent: Some(made),
        place: Place::Last,
    });
    let turn = newest_turn(&mut desk);
    desk.w.revert(&owner(), &turn).unwrap();
    let area = desk.w.areas().unwrap()[0].id.clone();
    let pages = desk.w.pages(&area).unwrap();
    assert!(pages.iter().any(|page| page.id == home));
    assert!(desk.w.database(&table).unwrap().is_some());
}

#[test]
fn undo_says_that_an_older_change_went_back_when_the_revert_was_deleted_for_good() {
    let mut desk = Desk::new();
    let name = desk.name.clone();
    desk.person(desk.set(0, &name, text("Mine")));
    begin(&mut desk, "run-1");
    let made = new_page_by_agent(&mut desk, "Draft");
    desk.act(new_section(&made, "Secret"));
    let turn = newest_turn(&mut desk);
    desk.w.revert(&owner(), &turn).unwrap();
    desk.w.purge(&owner(), &Purge::Page(made)).unwrap();
    let undone = desk.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(desk.cells(&name)[0], text("Press kit"));
    assert_eq!(undone.left.notices.len(), 1);
}

#[test]
fn a_purged_change_does_not_mask_a_conflict_on_the_rest_of_a_turn() {
    let mut desk = Desk::new();
    begin(&mut desk, "run-1");
    let table = new_table_by_agent(&mut desk, None);
    let draft = new_page_by_agent(&mut desk, "Draft");
    desk.w.in_turn(None);
    desk.person(moved_rows(&desk.table, vec![desk.rows[0].clone()], &table));
    delete_page(&mut desk.w, &draft);
    desk.w.purge(&owner(), &Purge::Page(draft)).unwrap();
    let turn = lines(&mut desk, None)
        .into_iter()
        .find(|line| line[0].turn.is_some())
        .unwrap();
    let actions: Vec<_> = turn.into_iter().flat_map(|entry| entry.actions).collect();
    assert_eq!(
        desk.w.revert(&owner(), &actions).map(drop),
        Err(Error::Conflict)
    );
    assert_eq!(desk.w.rows(&table, &all()).unwrap().count, 1);
}

#[test]
fn a_late_approval_does_not_split_the_current_turn_after_reopening() {
    let mut desk = Desk::new();
    let name = desk.name.clone();
    begin(&mut desk, "old");
    desk.act(row_removal(&desk.table, &desk.rows[2]));
    begin(&mut desk, "current");
    desk.act(desk.set(0, &name, text("One")));
    desk.w.in_turn(None);
    let waiting = desk.w.proposals().unwrap().remove(0);
    desk.w
        .approve(&owner(), &liquid_core::Permission::Owner, &waiting.id)
        .unwrap();
    desk.w = liquid_core::Workspace::open(desk.w.into_store()).unwrap();
    begin(&mut desk, "current");
    desk.act(desk.set(1, &name, text("Two")));
    let turn = ids(&lines(&mut desk, None)[0]);
    desk.w.in_turn(None);
    desk.w.revert(&owner(), &turn).unwrap();
    assert_eq!(desk.cells(&name), ["Press kit", "Pricing"].map(text));
}

#[test]
fn a_live_run_stays_together_after_many_other_actions() {
    let mut desk = Desk::new();
    let name = desk.name.clone();
    for i in 0..1_999 {
        begin(&mut desk, &i.to_string());
        desk.act(desk.set(2, &name, text(&i.to_string())));
    }
    begin(&mut desk, "current");
    let first = desk.act(desk.set(0, &name, text("One"))).0;
    for i in 0..1_000 {
        desk.person(desk.set(2, &name, text(&i.to_string())));
    }
    desk.act(desk.set(1, &name, text("Two")));
    assert!(ids(&lines(&mut desk, None)[0]).contains(&first));
}

#[test]
fn a_late_approval_recovers_a_run_older_than_recent_history() {
    let mut desk = Desk::new();
    let name = desk.name.clone();
    begin(&mut desk, "old");
    desk.act(desk.set(0, &name, text("One")));
    desk.act(row_removal(&desk.table, &desk.rows[2]));
    desk.w.in_turn(None);
    let note = field(
        &mut desk.w,
        &desk.table,
        "Note",
        liquid_core::FieldKind::Text,
    );
    for i in 0..1_000 {
        desk.person(desk.set(0, &note, text(&i.to_string())));
    }
    desk.w = liquid_core::Workspace::open(desk.w.into_store()).unwrap();
    begin(&mut desk, "new");
    desk.act(desk.set(0, &note, text("New")));
    desk.w.in_turn(None);
    let waiting = desk.w.proposals().unwrap().remove(0);
    desk.w
        .approve(&owner(), &liquid_core::Permission::Owner, &waiting.id)
        .unwrap();
    begin(&mut desk, "old");
    desk.act(desk.set(1, &name, text("Two")));
    let turn = ids(&lines(&mut desk, None)[0]);
    desk.w.in_turn(None);
    desk.w.revert(&owner(), &turn).unwrap();
    assert_eq!(
        desk.cells(&name),
        ["Press kit", "Pricing", "Beta"].map(text)
    );
}
