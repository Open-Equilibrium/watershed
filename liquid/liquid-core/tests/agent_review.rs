#![allow(clippy::unwrap_used)]

mod common;

use common::desk::{Desk, text};
use common::*;
use liquid_core::{
    ActionId, Actor, AreaId, BlockId, Cell, Created, Error, FieldId, FieldKind, Layout, Mutation,
    PageId, Place, Purge, Reverted, RowId, SectionEdit, Sort, TabSetup, Template, TextStyle,
    WorkedOn,
};

#[test]
fn values_in_an_added_field_go_with_its_revert_and_come_back_with_undo() {
    let mut desk = Desk::new();
    let (added, effort) = desk.add_field("Effort", FieldKind::Number);
    desk.act(desk.set(0, &effort, Cell::Number(1.)));
    assert_eq!(desk.work(&added), None);
    desk.person(desk.set(1, &effort, Cell::Number(2.)));
    desk.person(desk.set(2, &effort, Cell::Number(3.)));
    desk.person(desk.set(2, &effort, Cell::Empty));
    let work = desk.work(&added).unwrap().work;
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
    let work = desk.work(&added).unwrap().work;
    assert_eq!(
        (work[0].on, &*work[0].name, work[0].values),
        (WorkedOn::Option, "Blocked", 2)
    );
    let options = |desk: &mut Desk| {
        let fields = desk.w.database(&desk.table).unwrap().unwrap().fields;
        let field = fields.into_iter().find(|field| field.id == state).unwrap();
        let options = field.options.into_iter().map(|option| option.id);
        options.collect::<Vec<_>>()
    };
    desk.w.revert(&owner(), &[added]).unwrap();
    assert_eq!(options(&mut desk), []);
    assert_eq!(desk.cells(&state), [Cell::Empty, Cell::Empty, Cell::Empty]);
    desk.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(options(&mut desk), std::slice::from_ref(&blocked));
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
    let fields = desk.w.database(&desk.table).unwrap().unwrap().fields;
    assert_eq!(fields[1].options[0].name, "Fault");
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
    let left = desk.w.rows(&desk.table, &all()).unwrap().rows.into_iter();
    let left: Vec<RowId> = left.map(|row| row.id).collect();
    assert_eq!(left, [&desk.rows[..], &rows[1..2]].concat());
    assert_eq!(texts(&mut desk.w, &own), [["Mine"]]);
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
    desk.act(Mutation::EditSection {
        page: page.clone(),
        block: gone,
        edits: vec![SectionEdit::Splice {
            at: 1,
            delete: 0,
            insert: "About ".into(),
        }],
    });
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
fn a_revert_is_refused_when_other_work_goes_with_it_than_was_told() {
    let mut desk = Desk::new();
    let (added, effort) = desk.add_field("Effort", FieldKind::Number);
    let revert = |desk: &mut Desk, told: Option<&str>| {
        let ids = std::slice::from_ref(&added);
        match desk.w.revert_told(&owner(), ids, told).unwrap() {
            Reverted::Asks(taken) => Some(taken.mark),
            Reverted::Applied(_) => None,
        }
    };
    desk.person(desk.set(0, &effort, Cell::Number(5.)));
    let mut told = revert(&mut desk, None).unwrap();
    for effort_now in [6., 7.] {
        desk.person(desk.set(1, &effort, Cell::Number(effort_now)));
        let now = revert(&mut desk, Some(&told)).unwrap();
        assert_ne!(now, told);
        told = now;
    }
    let efforts = [Cell::Number(5.), Cell::Number(7.), Cell::Empty];
    assert_eq!(desk.cells(&effort), efforts);
    assert_eq!(revert(&mut desk, Some(&told)), None);
    assert_eq!(desk.fields(), ["Name"]);
}

#[test]
fn reverting_all_tells_what_stayed_when_nothing_else_is_left_to_revert() {
    let mut desk = Desk::new();
    let (added, effort) = desk.add_field("Effort", FieldKind::Number);
    desk.person(desk.set(0, &effort, Cell::Number(5.)));
    let page = desk.page.clone();
    let (note, _) = section(&mut desk.w, &page, None, "Launch");
    let (typed, _) = desk.act(splice(&page, &note, 1, 0, "Big "));
    desk.person(splice(&page, &note, 1, 4, ""));
    let done = desk.w.revert_all(&owner(), &[added.clone(), typed]);
    let done = done.unwrap();
    assert_eq!((done.applied, done.stayed), (None, vec![added]));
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
fn work_in_an_added_tab_and_under_a_changed_kind_is_told_before_their_revert() {
    let mut desk = Desk::new();
    let block = desk.table.clone();
    let effort = field(&mut desk.w, &block, "Effort", FieldKind::Text);
    let (kind, _) = desk.act(Mutation::SetFieldKind {
        block,
        field: effort.clone(),
        kind: FieldKind::Number,
        several: false,
    });
    let (page, view) = (desk.page.clone(), desk.w.views(&desk.page, 0, 1).unwrap());
    let view = view[0].id.clone();
    let mut setup = TabSetup::of(Layout::Table);
    setup.name = "Open".into();
    let (added, _) = desk.act(Mutation::AddTab {
        page: page.clone(),
        view: view.clone(),
        after: None,
        setup: Box::new(setup),
    });
    assert_eq!((desk.work(&kind), desk.work(&added)), (None, None));
    desk.person(desk.set(1, &effort, Cell::Number(2.)));
    let tabs = desk.w.view(&page, &view).unwrap().unwrap().tabs;
    let tab = tabs.iter().find(|tab| tab.setup.name == "Open");
    let tab = tab.unwrap().id.clone();
    let sort = Sort {
        field: desk.name.clone(),
        descending: true,
    };
    desk.person(Mutation::SetTabSort {
        page,
        view,
        tab,
        sorts: vec![sort],
    });
    let mut told = |id| {
        let work = desk.work(id).unwrap().work.remove(0);
        (work.on, work.name, work.values)
    };
    assert_eq!(told(&kind), (WorkedOn::Kind, "Effort".into(), 1));
    assert_eq!(told(&added), (WorkedOn::Tab, "Open".into(), 0));
    let both = [kind, added];
    let stayed = desk.w.revert_all(&owner(), &both).unwrap().stayed;
    assert_eq!(stayed.len(), 2);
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
    let refused = desk.w.revert_told(&owner(), &[written], None);
    assert_eq!(refused.unwrap_err(), Error::Purged);
}

#[test]
fn a_value_typed_before_its_option_was_renamed_is_told_before_its_field_goes() {
    typed_then_renamed(FieldKind::Text, text("Open"));
    typed_then_renamed(FieldKind::Number, Cell::Number(1005.0));
}

fn typed_then_renamed(kind: FieldKind, typed: Cell) {
    let mut desk = Desk::new();
    let (added, state) = desk.add_field("State", kind);
    desk.person(desk.set(0, &state, typed));
    let block = desk.table.clone();
    desk.act(Mutation::SetFieldKind {
        block: block.clone(),
        field: state.clone(),
        kind: FieldKind::Select,
        several: false,
    });
    let fields = desk.w.database(&block).unwrap().unwrap().fields;
    let field = fields.into_iter().find(|field| field.id == state).unwrap();
    desk.act(Mutation::SetOption {
        block,
        field: state,
        option: field.options[0].id.clone(),
        name: "To do".into(),
        color: 1,
    });
    let work = desk.work(&added).unwrap().work;
    assert_eq!((work[0].on, work[0].values), (WorkedOn::Field, 1));
    let refused = desk.w.revert_told(&owner(), &[added], None);
    assert!(matches!(refused, Ok(Reverted::Asks(_))));
}

#[test]
fn a_new_name_for_an_added_table_and_a_comment_on_an_added_row_are_told_before_their_revert() {
    let mut desk = Desk::new();
    let (copied, made) = desk.act(Mutation::DuplicateTable {
        page: desk.page.clone(),
        after: None,
        table: desk.table.clone(),
        name: "Costs".into(),
        tabs: vec![TabSetup::of(Layout::Table)],
        id: None,
    });
    let Some(Created::Block { block, .. }) = made else {
        panic!("a Table")
    };
    let (added, made) = desk.act(Mutation::AddRow {
        block: desk.table.clone(),
        place: Place::Last,
        cells: vec![(desk.name.clone(), text("Tent"))],
    });
    let Some(Created::Row(row)) = made else {
        panic!("a row")
    };
    assert_eq!((desk.work(&copied), desk.work(&added)), (None, None));
    desk.person(Mutation::RenameDatabase {
        block,
        name: "Budget".into(),
    });
    let page = desk.w.row_page(&desk.table, &row).unwrap();
    desk.person(Mutation::AddComment {
        page,
        text: "Which one?".into(),
        answers: None,
        id: None,
    });
    let told = [&copied, &added].map(|action| {
        let work = desk.work(action).unwrap().work.remove(0);
        (work.on, work.name)
    });
    let wanted = [(WorkedOn::Table, "Budget"), (WorkedOn::Row, "Tent")];
    assert_eq!(told, wanted.map(|(on, name)| (on, name.to_owned())));
    let every = [copied, added];
    let done = desk.w.revert_all(&owner(), &every).unwrap();
    assert_eq!((done.applied, done.stayed.len()), (None, 2));
}

#[test]
fn pages_people_keep_inside_an_added_page_or_area_are_told_before_its_revert() {
    let mut desk = Desk::new();
    let mut areas = desk.w.areas().unwrap().into_iter();
    let area = areas.find(|area| area.name == "Private").unwrap().id;
    let new = |area: &AreaId, parent: Option<&PageId>, title: &str| Mutation::CreatePage {
        area: area.clone(),
        parent: parent.cloned(),
        title: title.into(),
        id: None,
        table: None,
    };
    let (added, trips) = desk.act(new(&area, None, "Trips"));
    let Some(Created::Page(trips)) = trips else {
        panic!("a Page")
    };
    let (moved, _) = desk.act(Mutation::MovePage {
        page: desk.page.clone(),
        parent: Some(trips.clone()),
        place: Place::Last,
    });
    let told = |desk: &mut Desk, ids: &[ActionId]| {
        let work = desk.w.work_reverted_with(ids).unwrap()?.work.remove(0);
        Some((work.on, work.name, work.shaped))
    };
    let of = |on, name: &str| Some((on, name.to_owned(), true));
    let one = [added.clone()];
    assert_eq!(told(&mut desk, &one), of(WorkedOn::Page, "Trips"));
    assert_eq!(told(&mut desk, &[added.clone(), moved.clone()]), None);
    desk.w.revert(&owner(), &[moved]).unwrap();
    assert_eq!(told(&mut desk, &one), None);
    desk.person(new(&area, Some(&trips), "Hut"));
    assert_eq!(told(&mut desk, &one), of(WorkedOn::Page, "Trips"));
    let (added, made) = desk.act(Mutation::CreateArea {
        name: "Porto".into(),
        id: None,
    });
    let Some(Created::Area(porto)) = made else {
        panic!("an area")
    };
    let one = [added];
    assert_eq!(told(&mut desk, &one), None);
    desk.person(new(&porto, None, "Quay"));
    assert_eq!(told(&mut desk, &one), of(WorkedOn::Area, "Porto"));
}
