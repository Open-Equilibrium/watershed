use crate::common;

use common::desk::{Desk, text};
use common::*;
use liquid_core::{
    ActionId, Actor, BlockId, Cell, Created, Error, FieldId, FieldKind, Mutation, PageId, Place,
    Purge, RowId, SectionEdit, Template, TextStyle,
};

#[test]
fn rows_that_hold_an_added_option_get_it_back_with_undo() {
    let mut desk = Desk::new();
    let state = field(&mut desk.w, &desk.table.clone(), "State", FieldKind::Select);
    let (added, blocked) = desk.add_option(&state, "Blocked");
    for row in [0, 2] {
        desk.person(desk.set(row, &state, Cell::Select(blocked.clone())));
    }
    let options = |desk: &mut Desk| {
        let fields = desk.w.database(&desk.table).unwrap().unwrap().fields;
        let field = fields.into_iter().find(|field| field.id == state).unwrap();
        let options = field.options.into_iter().map(|option| option.id);
        options.collect::<Vec<_>>()
    };
    let went = desk.w.revert(&owner(), &[added]).unwrap().went;
    assert_eq!(went[0].title, "Set “State” on 2 rows in “Tasks”");
    assert_eq!(options(&mut desk), []);
    assert_eq!(desk.cells(&state), [Cell::Empty, Cell::Empty, Cell::Empty]);
    desk.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(options(&mut desk), std::slice::from_ref(&blocked));
    let held = Cell::Select(blocked);
    assert_eq!(desk.cells(&state), [held.clone(), Cell::Empty, held]);
}

#[test]
fn reverting_several_leaves_what_people_wrote_over() {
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
    desk.act(desk.set(1, &name, text("Prices")));
    desk.act(rename(&desk, "Defect"));
    let (cell, _) = desk.act(desk.set(0, &effort, Cell::Number(1.)));
    desk.person(desk.set(1, &effort, Cell::Number(5.)));
    desk.person(desk.set(1, &name, text("Price list")));
    desk.person(rename(&desk, "Fault"));
    let every = desk.pending();
    assert_eq!(every.len(), 6);
    let refused = desk.w.revert(&owner(), &every).map(drop);
    assert_eq!(refused, Err(Error::Conflict));
    let gone = [filled, empty, first, cell];
    let reverted = desk.w.revert(&owner(), &gone).unwrap();
    assert_eq!(reverted.left.cells, 0);
    assert_eq!(reverted.went[0].title, "Set “Effort” on 1 row in “Tasks”");
    assert_eq!(desk.fields(), ["Name", "State"]);
    let names = ["Press kit", "Price list", "Beta"].map(text);
    assert_eq!(desk.cells(&name), names);
    let fields = desk.w.database(&desk.table).unwrap().unwrap().fields;
    assert_eq!(fields[1].options[0].name, "Fault");
    let pending = desk.pending();
    assert!(gone.iter().all(|id| !pending.contains(id)));
    assert_eq!(pending.len(), 2);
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
    let went = desk.w.revert(&owner(), &every).unwrap().went;
    assert_eq!(went[0].title, "Edited text on “Untitled”");
    let left = desk.w.rows(&desk.table, &all()).unwrap().rows.into_iter();
    let left: Vec<RowId> = left.map(|row| row.id).collect();
    assert_eq!(left, desk.rows);
    let views = desk.w.views(&page, 0, 9).unwrap();
    assert!(views.is_empty());
    let refused = desk.w.revert(&desk.agent.clone(), &every);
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
    let made: [&[usize]; 6] = [
        &[0, 1, 2],
        &[3, 4, 5],
        &[6, 7, 8],
        &[9, 10],
        &[11, 12],
        &[13],
    ];
    let mut every = desk.pending();
    every.reverse();
    let told = desk.w.changes_to_review(&desk.page).unwrap().remove(0);
    for (line, made) in told.lines.iter().zip(made) {
        let made: Vec<ActionId> = made.iter().map(|at| every[*at].clone()).collect();
        assert_eq!(line.actions, made, "{}", line.title);
    }
    assert_eq!((told.lines.len(), every.len()), (6, 14));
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
    assert_eq!((names.places, names.lost), (3, 1));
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

#[test]
fn a_rename_names_what_the_agent_wrote_after_a_person_renamed_it_again() {
    let mut desk = Desk::new();
    let table = desk.table.clone();
    let state = field(&mut desk.w, &table, "State", FieldKind::Select);
    let bug = option(&mut desk.w, &table, &state, "Bug");
    let of_field = |name: &str| Mutation::RenameField {
        block: table.clone(),
        field: state.clone(),
        name: name.into(),
    };
    let of_option = |name: &str| Mutation::SetOption {
        block: table.clone(),
        field: state.clone(),
        option: bug.clone(),
        name: name.into(),
        color: 1,
    };
    for renamed in [
        of_field("Step"),
        of_field("Phase"),
        of_option("Fault"),
        of_option("Defect"),
    ] {
        desk.act(renamed);
    }
    desk.person(of_field("Where"));
    desk.person(of_option("Broken"));
    let titles: Vec<String> = lines(&mut desk).into_iter().map(|line| line.0).collect();
    let wanted = [
        "Renamed the field “State” to “Phase” in “Tasks”",
        "Renamed the option “Bug” to “Defect” in “Where”",
    ];
    assert_eq!(titles, wanted);
}

#[test]
fn a_text_that_was_deleted_since_names_no_heading_of_another() {
    let mut desk = Desk::new();
    let page = desk.page.clone();
    let (gone, view) = section(&mut desk.w, &page, None, "Five days");
    let (budget, _) = section(&mut desk.w, &page, Some(&view), "Budget");
    desk.person(Mutation::EditSection {
        page: page.clone(),
        block: budget,
        edits: vec![SectionEdit::Style {
            at: 0,
            style: TextStyle::Heading(1),
        }],
    });
    desk.act(splice(&page, &gone, 1, 0, "About "));
    desk.person(Mutation::RemoveView { page, view });
    assert_eq!(lines(&mut desk)[0].0, "Changed a paragraph");
}

#[test]
fn an_app_view_an_agent_changed_marks_its_app() {
    let mut desk = Desk::new();
    let page = desk.page.clone();
    run_apps(&mut desk.w);
    let source = "import {app} from \"liquid:app\"; export default app({queries:{},actions:{}});";
    let (app, view) = create_app(&mut desk.w, &page, source);
    desk.act(Mutation::RenameView {
        page: page.clone(),
        view,
        title: "Board".into(),
    });
    let marks = desk.w.review_marks(&page).unwrap().blocks;
    assert!(marks.iter().any(|(block, _)| *block == app), "{marks:?}");
}

#[test]
fn a_line_names_the_value_its_own_change_set() {
    let mut desk = Desk::new();
    let name = desk.name.clone();
    let mine = desk.agent.clone();
    let Actor::Agent {
        profile,
        for_person,
        host,
        thread,
        ..
    } = mine.clone()
    else {
        panic!("an agent")
    };
    desk.act(desk.set(0, &name, text("Kit")));
    desk.agent = Actor::Agent {
        profile: profile.clone(),
        for_person: for_person.clone(),
        host: host.clone(),
        host_name: "Studio".into(),
        thread,
    };
    desk.act(desk.set(1, &name, text("Tent")));
    desk.agent = Actor::Agent {
        profile,
        for_person,
        host,
        host_name: String::new(),
        thread: "another".into(),
    };
    allow_grant(&mut desk.w, "another", Template::CanEdit, None, None);
    desk.act(desk.set(0, &name, text("Press")));
    let threads = desk.w.changes_to_review(&desk.page).unwrap();
    let told = threads
        .iter()
        .map(|thread| (&thread.actor, &*thread.lines[0].title));
    let wanted = [
        (&mine, "Set “Name” on 2 rows in “Tasks”"),
        (&desk.agent, "Set “Name” of “Press” to “Press” in “Tasks”"),
    ];
    assert_eq!(told.collect::<Vec<_>>(), wanted);
}

#[test]
fn a_row_page_marks_the_fields_of_the_tables_it_shows() {
    let mut desk = Desk::new();
    let page = desk.w.row_page(&desk.table, &desk.rows[0]).unwrap();
    section(&mut desk.w, &page, None, "Notes");
    let (costs, _) = table(&mut desk.w, &page, "Costs");
    desk.add_field("Effort", FieldKind::Number);
    desk.table = costs;
    let (_, rate) = desk.add_field("Rate", FieldKind::Number);
    let marks = desk.w.review_marks(&page).unwrap().fields.into_iter();
    assert_eq!(marks.map(|mark| mark.field).collect::<Vec<_>>(), [rate]);
}

#[test]
fn a_change_whose_content_was_deleted_for_good_is_refused_as_such() {
    let mut desk = Desk::new();
    let page = desk.page.clone();
    let (written, _) = desk.act(Mutation::AddSection {
        id: None,
        page: page.clone(),
        after: None,
        text: "By an agent.".into(),
    });
    desk.person(Mutation::DeletePage { page: page.clone() });
    desk.w.purge(&owner(), &Purge::Page(page)).unwrap();
    let refused = desk.w.revert(&owner(), &[written]);
    assert_eq!(refused.unwrap_err(), Error::Purged);
}
