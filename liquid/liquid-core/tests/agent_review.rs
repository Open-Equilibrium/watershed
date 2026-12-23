#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    ActionId, Actor, BlockId, Cell, Created, Error, FieldId, FieldKind, Mutation, OptionId, Origin,
    PageId, Place, Request, RowId, Template, WorkedOn,
};

struct Desk {
    w: Workspace,
    page: PageId,
    table: BlockId,
    name: FieldId,
    rows: Vec<RowId>,
    agent: Actor,
}

impl Desk {
    fn new() -> Self {
        let (mut w, _, page) = private_page("Launch");
        let (table, _) = table(&mut w, &page, "Tasks");
        let name = w.database(&table).unwrap().unwrap().fields[0].id.clone();
        let rows = ["Press kit", "Pricing", "Beta"].map(|title| {
            let added = row(&mut w, &table);
            set_cell(&mut w, &table, &added, &name, text(title));
            added
        });
        let agent = scribe(&mut w, Template::CanEdit);
        Self {
            w,
            page,
            table,
            name,
            rows: rows.into(),
            agent,
        }
    }

    fn act(&mut self, mutation: Mutation) -> (ActionId, Option<Created>) {
        let applied = self.w.apply(Request {
            actor: self.agent.clone(),
            origin: Origin::Cli,
            mutation,
        });
        let applied = applied.unwrap();
        (applied.action, applied.created)
    }

    fn person(&mut self, mutation: Mutation) {
        apply(&mut self.w, mutation).unwrap();
    }

    fn add_field(&mut self, name: &str, kind: FieldKind) -> (ActionId, FieldId) {
        let add = Mutation::AddField {
            block: self.table.clone(),
            place: Place::Last,
            name: name.into(),
            kind,
        };
        let (action, Some(Created::Field(field))) = self.act(add) else {
            panic!("a field")
        };
        (action, field)
    }

    fn add_option(&mut self, field: &FieldId, name: &str) -> (ActionId, OptionId) {
        let add = Mutation::AddOption {
            block: self.table.clone(),
            field: field.clone(),
            name: name.into(),
            color: 1,
        };
        let (action, Some(Created::Option(option))) = self.act(add) else {
            panic!("an option")
        };
        (action, option)
    }

    fn set(&self, row: usize, field: &FieldId, value: Cell) -> Mutation {
        Mutation::SetCell {
            block: self.table.clone(),
            row: self.rows[row].clone(),
            field: field.clone(),
            value,
        }
    }

    fn cells(&mut self, field: &FieldId) -> Vec<Cell> {
        let rows = self.w.rows(&self.table, &all()).unwrap().rows;
        let cells = rows.iter().map(|row| row.cell(field).cloned());
        cells.map(|cell| cell.unwrap_or(Cell::Empty)).collect()
    }

    fn fields(&mut self) -> Vec<String> {
        let read = self.w.database(&self.table).unwrap().unwrap();
        read.fields.into_iter().map(|field| field.name).collect()
    }

    fn pending(&mut self) -> Vec<ActionId> {
        let pending = self.w.to_review().unwrap().into_iter();
        pending.map(|pending| pending.action).collect()
    }
}

fn text(value: &str) -> Cell {
    Cell::Text(value.into())
}

#[test]
fn values_in_an_added_field_go_with_its_revert_and_come_back_with_undo() {
    let mut desk = Desk::new();
    let (added, effort) = desk.add_field("Effort", FieldKind::Number);
    desk.act(desk.set(0, &effort, Cell::Number(1.)));
    assert!(
        desk.w
            .work_reverted_with(std::slice::from_ref(&added))
            .unwrap()
            .is_empty()
    );
    desk.person(desk.set(1, &effort, Cell::Number(2.)));
    desk.person(desk.set(2, &effort, Cell::Number(3.)));
    desk.person(desk.set(2, &effort, Cell::Empty));
    let work = desk
        .w
        .work_reverted_with(std::slice::from_ref(&added))
        .unwrap();
    let told = (work[0].on, &*work[0].name, work[0].values, &*work[0].by);
    assert_eq!(told, (WorkedOn::Field, "Effort", 1, &[owner()][..]));
    let before = desk.cells(&effort);
    desk.w.revert(&owner(), &[added]).unwrap();
    assert_eq!(desk.fields(), ["Name"]);
    desk.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(desk.cells(&effort), before);
}

#[test]
fn rows_that_hold_an_added_option_are_told_before_its_revert() {
    let mut desk = Desk::new();
    let state = field(&mut desk.w, &desk.table.clone(), "State", FieldKind::Select);
    let (added, blocked) = desk.add_option(&state, "Blocked");
    for row in [0, 2] {
        desk.person(desk.set(row, &state, Cell::Select(blocked.clone())));
    }
    let work = desk
        .w
        .work_reverted_with(std::slice::from_ref(&added))
        .unwrap();
    assert_eq!(
        (work[0].on, &*work[0].name, work[0].values),
        (WorkedOn::Option, "Blocked", 2)
    );
    desk.w.revert(&owner(), &[added]).unwrap();
    desk.w.undo(&owner()).unwrap().unwrap();
    let held = Cell::Select(blocked);
    assert_eq!(desk.cells(&state), [held.clone(), Cell::Empty, held]);
}

#[test]
fn reverting_all_leaves_what_people_worked_on() {
    let mut desk = Desk::new();
    let (name, state) = (desk.name.clone(), "State");
    let state = field(&mut desk.w, &desk.table.clone(), state, FieldKind::Select);
    let bug = option(&mut desk.w, &desk.table.clone(), &state, "Bug");
    let rename = |desk: &Desk, name: &str| Mutation::SetOption {
        block: desk.table.clone(),
        field: state.clone(),
        option: bug.clone(),
        name: name.into(),
        color: 1,
    };
    let (filled, effort) = desk.add_field("Effort", FieldKind::Number);
    let (empty, _) = desk.add_field("Owner", FieldKind::Text);
    let (first, _) = desk.act(desk.set(0, &name, text("Kit")));
    let (second, _) = desk.act(desk.set(1, &name, text("Prices")));
    let (renamed, _) = desk.act(rename(&desk, "Defect"));
    let (cell, _) = desk.act(desk.set(0, &effort, Cell::Number(1.)));
    desk.person(desk.set(1, &effort, Cell::Number(5.)));
    desk.person(desk.set(1, &name, text("Price list")));
    desk.person(rename(&desk, "Fault"));
    let every = desk.pending();
    assert_eq!(every.len(), 6);
    let done = desk.w.revert_all(&owner(), &every).unwrap();
    let mut stayed = done.stayed;
    stayed.sort_by_key(ToString::to_string);
    let mut wanted = vec![filled, second, renamed];
    wanted.sort_by_key(ToString::to_string);
    assert_eq!(stayed, wanted);
    let reverted = done.applied.unwrap();
    assert!(reverted.left.cells == 0);
    assert_eq!(desk.fields(), ["Name", "State", "Effort"]);
    let names = ["Press kit", "Price list", "Beta"].map(text);
    assert_eq!(desk.cells(&name), names);
    let efforts = [Cell::Empty, Cell::Number(5.), Cell::Empty];
    assert_eq!(desk.cells(&effort), efforts);
    let pending = desk.pending();
    assert!([empty, first, cell].iter().all(|id| !pending.contains(id)));
    assert_eq!(pending.len(), 3);
    desk.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(desk.pending(), every);
}

#[test]
fn a_run_over_many_pages_and_rows_goes_back_in_one_step() {
    let mut desk = Desk::new();
    let page = desk.w.row_page(&desk.table, &desk.rows[0]).unwrap();
    let add = |block: &BlockId| Mutation::AddRow {
        block: block.clone(),
        place: Place::Last,
        cells: Vec::new(),
    };
    let add = add(&desk.table);
    let mut rows = Vec::new();
    for _ in 0..3 {
        let Some(Created::Row(made)) = desk.act(add.clone()).1 else {
            panic!("a row")
        };
        rows.push(made);
    }
    let read = desk.w.history(None, 1).unwrap().remove(0).id;
    desk.act(Mutation::EditPage {
        page: page.clone(),
        read,
        passages: vec![liquid_core::Passage {
            old: String::new(),
            new: "Ask Mara".into(),
        }],
        hidden: Vec::new(),
    });
    let own = desk.w.row_page(&desk.table, &rows[1]).unwrap();
    section(&mut desk.w, &own, None, "Mine");
    let every = desk.pending();
    let done = desk.w.revert_all(&owner(), &every).unwrap();
    assert_eq!(done.stayed.len(), 1);
    assert_eq!(desk.cells(&desk.name.clone()).len(), 4);
    let views = desk.w.views(&page, 0, 9).unwrap();
    assert!(views.is_empty());
    let again = desk.w.revert_all(&owner(), &done.stayed).unwrap();
    assert_eq!((again.applied, again.stayed), (None, done.stayed.clone()));
    desk.w.revert(&owner(), &done.stayed).unwrap();
    assert_eq!(desk.cells(&desk.name.clone()).len(), 3);
    let refused = desk.w.revert_all(&desk.agent.clone(), &every);
    assert_eq!(refused.map(drop), Err(Error::NotAllowed));
}

#[test]
fn changed_fields_and_options_are_marked_with_what_they_were() {
    let mut desk = Desk::new();
    let table = desk.table.clone();
    let due = field(&mut desk.w, &table, "Due", FieldKind::Text);
    let state = field(&mut desk.w, &table, "State", FieldKind::Select);
    let bug = option(&mut desk.w, &table, &state, "Bug");
    let rename = |field: &FieldId, name: &str| Mutation::RenameField {
        block: table.clone(),
        field: field.clone(),
        name: name.into(),
    };
    desk.act(rename(&due, "Until"));
    let (renamed, _) = desk.act(rename(&due, "Deadline"));
    let (added, effort) = desk.add_field("Effort", FieldKind::Text);
    let (typed, _) = desk.act(Mutation::SetFieldKind {
        block: table.clone(),
        field: effort.clone(),
        kind: FieldKind::Number,
        several: false,
    });
    let (_, blocked) = desk.add_option(&state, "Blocked");
    desk.act(Mutation::SetOption {
        block: table.clone(),
        field: state.clone(),
        option: bug.clone(),
        name: "Defect".into(),
        color: 1,
    });
    let marked = |desk: &mut Desk| {
        let marks = desk.w.review_marks(&desk.page).unwrap().fields.into_iter();
        let marks = marks.map(|mark| (mark.field, mark.option, mark.added, mark.renamed_from));
        let mut marks: Vec<_> = marks.collect();
        marks.sort_by_key(|mark| [&state, &due, &effort].iter().position(|id| **id == mark.0));
        marks
    };
    let effort_mark = (effort.clone(), None, true, None);
    let wanted = [
        (state.clone(), Some(bug), false, Some("Bug".into())),
        (state.clone(), Some(blocked), true, None),
        (due.clone(), None, false, Some("Due".into())),
        effort_mark.clone(),
    ];
    assert_eq!(marked(&mut desk), wanted);
    let every = desk.pending();
    let kept = every.iter().filter(|id| **id != added && **id != typed);
    let kept: Vec<ActionId> = kept.cloned().collect();
    assert!(kept.contains(&renamed));
    desk.w.keep(&owner(), &kept).unwrap();
    assert_eq!(marked(&mut desk), [effort_mark]);
    desk.w.keep(&owner(), &[added]).unwrap();
    assert_eq!(marked(&mut desk), [(effort, None, false, None)]);
}

fn lines(desk: &mut Desk) -> Vec<(String, usize)> {
    let threads = desk.w.changes_to_review(&desk.page).unwrap();
    let lines = threads.into_iter().flat_map(|thread| thread.lines);
    lines.map(|line| (line.title, line.actions.len())).collect()
}

#[test]
fn changes_of_one_kind_in_one_place_are_one_line() {
    let mut desk = Desk::new();
    let table = desk.table.clone();
    let state = field(&mut desk.w, &table, "State", FieldKind::Select);
    let bug = option(&mut desk.w, &table, &state, "Bug");
    let name = desk.name.clone();
    for (row, title) in [(0, "Kit"), (1, "Prices"), (0, "Press")] {
        desk.act(desk.set(row, &name, text(title)));
    }
    let (_, effort) = desk.add_field("Effort", FieldKind::Number);
    for row in [0, 1] {
        desk.act(desk.set(row, &effort, Cell::Number(2.)));
    }
    let row = Mutation::AddRow {
        block: table.clone(),
        place: Place::Last,
        cells: vec![(name.clone(), text("Beta 2"))],
    };
    let Some(Created::Row(added)) = desk.act(row.clone()).1 else {
        panic!("a row")
    };
    desk.act(row);
    desk.rows.push(added);
    desk.act(desk.set(3, &name, text("Beta 3")));
    for option in ["Blocked", "Waiting"] {
        desk.add_option(&state, option);
    }
    for name in ["Defect", "Fault"] {
        desk.act(Mutation::SetOption {
            block: table.clone(),
            field: state.clone(),
            option: bug.clone(),
            name: name.into(),
            color: 1,
        });
    }
    desk.act(Mutation::RenameField {
        block: table.clone(),
        field: state.clone(),
        name: "Status".into(),
    });
    let wanted = [
        ("Set “Name” on 2 rows in “Tasks”", 3),
        ("Added the field “Effort” to “Tasks” and filled 2 rows", 3),
        ("Added 2 rows to “Tasks”", 3),
        ("Added 2 options to “Status” in “Tasks”", 2),
        ("Renamed the option “Bug” to “Fault” in “Status”", 2),
        ("Renamed the field “State” to “Status” in “Tasks”", 1),
    ];
    let wanted = wanted.map(|(title, count)| (title.to_owned(), count));
    assert_eq!(lines(&mut desk), wanted);
    let all: usize = wanted.iter().map(|(_, count)| count).sum();
    assert_eq!(desk.pending().len(), all);
}

#[test]
fn what_an_agent_made_is_one_line_with_all_it_put_into_it() {
    let mut desk = Desk::new();
    let made = desk.act(Mutation::AddDatabaseBlock {
        page: desk.page.clone(),
        after: None,
        name: "Tickets".into(),
        layout: liquid_core::Layout::Table,
        id: None,
    });
    let Some(Created::Block { block, .. }) = made.1 else {
        panic!("a Table")
    };
    let old = std::mem::replace(&mut desk.table, block);
    let (_, state) = desk.add_field("State", FieldKind::Select);
    desk.add_option(&state, "Open");
    desk.act(Mutation::AddRow {
        block: desk.table.clone(),
        place: Place::Last,
        cells: Vec::new(),
    });
    desk.table = old;
    desk.add_field("Effort", FieldKind::Number);
    let line = |title: &str, count| (title.to_owned(), count);
    let wanted = [
        line("Created the Table “Tickets” with 1 row", 4),
        line("Added the field “Effort” to “Tasks”", 1),
    ];
    assert_eq!(lines(&mut desk), wanted);
}

#[test]
fn a_line_tells_what_people_did_since() {
    let mut desk = Desk::new();
    let name = desk.name.clone();
    let (added, effort) = desk.add_field("Effort", FieldKind::Number);
    for (row, title) in [(0, "Kit"), (1, "Prices"), (2, "Beta 2")] {
        desk.act(desk.set(row, &name, text(title)));
    }
    desk.person(desk.set(1, &name, text("Price list")));
    desk.person(desk.set(1, &effort, Cell::Number(5.)));
    let other = w_page(&mut desk);
    let agent = desk.agent.clone();
    let created = desk.w.changes_to_review(&other).unwrap();
    assert_eq!((created[0].lines.len(), created[0].elsewhere.len()), (1, 4));
    let threads = desk.w.changes_to_review(&desk.page).unwrap();
    assert_eq!((threads.len(), &threads[0].actor), (1, &agent));
    assert_eq!(threads[0].elsewhere.len(), 1);
    let [field, names] = threads[0].lines.as_slice() else {
        panic!("two lines")
    };
    assert_eq!(field.actions, [added]);
    assert_eq!((field.work.len(), field.work[0].values), (1, 1));
    assert_eq!((names.places, names.lost, names.work.len()), (3, 1, 0));
    assert_eq!(names.by, [owner()]);
}

fn w_page(desk: &mut Desk) -> PageId {
    let area = desk.w.areas().unwrap().remove(0).id;
    let create = Mutation::CreatePage {
        area,
        parent: None,
        title: "Notes".into(),
        id: None,
        table: None,
    };
    let Some(Created::Page(page)) = desk.act(create).1 else {
        panic!("a Page")
    };
    page
}

#[test]
fn text_lines_name_the_heading_they_stand_under() {
    let mut desk = Desk::new();
    let plan = "# Goal\n\nWe launch in January.\n\nBudget is open until the board meets.";
    let edit = |desk: &mut Desk, (old, new): (&str, &str)| Mutation::EditPage {
        page: desk.page.clone(),
        read: desk.w.history(None, 1).unwrap().remove(0).id,
        passages: vec![liquid_core::Passage {
            old: old.into(),
            new: new.into(),
        }],
        hidden: Vec::new(),
    };
    let start = edit(&mut desk, ("", plan));
    desk.person(start);
    let edits = [
        ("in January", "on January 27"),
        ("\n\nBudget is open until the board meets.", ""),
        ("27.", "27.\n\nThree countries.\n\nOne number."),
        ("# Goal", "# Goals"),
    ];
    for passage in edits {
        let change = edit(&mut desk, passage);
        desk.act(change);
    }
    desk.act(desk.set(1, &desk.name.clone(), text("Prices")));
    let lines: Vec<String> = lines(&mut desk).into_iter().map(|line| line.0).collect();
    let wanted = [
        "Changed a paragraph under “Goal”",
        "Deleted the paragraph “Budget is open until the board meets.” under “Goal”",
        "Added 2 paragraphs under “Goal”",
        "Changed the heading “Goals”",
        "Set “Name” of “Prices” to “Prices” in “Tasks”",
    ];
    assert_eq!(lines, wanted);
}
