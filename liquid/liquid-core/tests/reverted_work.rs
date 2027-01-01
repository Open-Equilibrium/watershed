use crate::common::desk::{Desk, text};
use crate::common::*;
use liquid_core::{
    ActionId, BlockId, Cell, Created, Error, FieldId, FieldKind, Layout, Match, Mutation, PageId,
    Permission, RowId, SectionEdit, TabId, TabSetup, TextMark, ViewId,
};

#[track_caller]
fn went(desk: &mut Desk, ids: &[ActionId]) -> Vec<String> {
    let done = desk.w.revert(&owner(), ids).unwrap();
    let actions = done.went.iter().flat_map(|went| &went.actions);
    assert!(actions.into_iter().all(|id| !ids.contains(id)));
    let told = done.went.into_iter().map(|went| match went.words {
        Some(words) => format!("{}: {words}", went.title),
        None => went.title,
    });
    told.collect()
}

fn agents_row(desk: &mut Desk) -> (ActionId, RowId) {
    let add = new_row(&desk.table, vec![(desk.name.clone(), text("Mara"))]);
    let (added, Some(Created::Row(row))) = desk.act(add) else {
        panic!("a row")
    };
    (added, row)
}

fn agents_section(desk: &mut Desk, words: &str) -> (ActionId, BlockId, ViewId) {
    let add = new_section(&desk.page, words);
    let (added, Some(Created::Block { block, view, .. })) = desk.act(add) else {
        panic!("a Section")
    };
    (added, block, view)
}

fn agents_page(desk: &mut Desk) -> (ActionId, PageId) {
    let create = new_page(&desk.w.areas().unwrap().remove(0).id, None, "Notes");
    let (made, Some(Created::Page(notes))) = desk.act(create) else {
        panic!("a Page")
    };
    (made, notes)
}

fn edit(desk: &Desk, block: &BlockId, edit: SectionEdit) -> Mutation {
    section_edit(&desk.page, block, edit)
}

fn marked(range: std::ops::Range<usize>, mark: TextMark) -> SectionEdit {
    SectionEdit::Mark {
        start: range.start,
        end: range.end,
        mark,
    }
}

#[test]
fn a_revert_names_all_later_work_that_went_and_undo_brings_it_back() {
    let mut desk = Desk::new();
    let (added, effort) = desk.add_field("Effort", FieldKind::Number);
    desk.act(desk.set(0, &effort, Cell::Number(1.)));
    desk.person(desk.set(1, &effort, Cell::Number(2.)));
    desk.person(desk.set(2, &desk.name.clone(), text("Beta 2")));
    let before = desk.cells(&effort);
    let done = desk.w.revert(&owner(), &[added]).unwrap();
    assert_eq!(desk.fields(), ["Name"]);
    let [values] = &done.went[..] else {
        panic!("{:?}", done.went)
    };
    assert_eq!(values.title, "Set “Effort” on 2 rows in “Tasks”");
    assert_eq!((values.actions.len(), values.by_others), (2, true));
    desk.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(desk.cells(&effort), before);
}

#[test]
fn a_row_a_page_and_a_table_name_what_people_put_into_them() {
    let mut desk = Desk::new();
    let phone = field(&mut desk.w, &desk.table.clone(), "Phone", FieldKind::Text);
    let (added, row) = agents_row(&mut desk);
    desk.rows.push(row);
    desk.person(desk.set(3, &phone, text("0170")));
    let told = ["Set “Phone” on 1 row in “Tasks”"];
    assert_eq!(went(&mut desk, std::slice::from_ref(&added)), told);
    desk.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(went(&mut desk, &[added]), told);

    let (made, notes) = agents_page(&mut desk);
    assert!(went(&mut desk, &[made]).is_empty());
    let (made, other) = agents_page(&mut desk);
    assert_ne!(notes, other);
    section(&mut desk.w, &other, None, "Call Anna");
    desk.person(Mutation::AddComment {
        page: other,
        text: "By Friday?".into(),
        answers: None,
        id: None,
    });
    assert_eq!(
        went(&mut desk, &[made]),
        ["Edited text on “Notes”", "Commented on “Notes”"]
    );
}

#[test]
fn text_of_a_person_stays_and_their_marks_on_an_agents_words_go() {
    let mut desk = Desk::new();
    let (added, block, _) = agents_section(&mut desk, "From the agent");
    let more = letters(14, 0, " and me");
    desk.person(edit(&desk, &block, more));
    assert!(went(&mut desk, &[added]).is_empty());

    let (added, block, _) = agents_section(&mut desk, "From the agent");
    desk.person(edit(&desk, &block, marked(6..9, TextMark::Bold)));
    assert_eq!(
        went(&mut desk, &[added]),
        ["Edited text on “Launch”: “the”"]
    );
}

#[test]
fn text_of_a_person_that_agents_put_into_their_own_section_is_named() {
    let mut desk = Desk::new();
    let page = desk.page.clone();
    let (added, _, first) = agents_section(&mut desk, "From the agent");
    let (_, view) = section(&mut desk.w, &page, Some(&first), "Call Anna");
    desk.act(Mutation::JoinSection { page, view });
    assert_eq!(
        went(&mut desk, &[added]),
        ["Edited text on “Launch”: “Call Anna”"]
    );
}

type InTab = fn((PageId, ViewId, TabId), FieldId) -> Mutation;

#[test]
fn what_a_view_a_formula_a_link_or_an_app_used_is_named() {
    let group = |(page, view, tab), field| Mutation::SetTab {
        target: (page, view).into(),
        tab,
        change: tab_change(|it| it.group = Some(Some(field))),
    };
    let filter = |(page, view, tab), field| Mutation::SetTab {
        target: (page, view).into(),
        tab,
        change: tab_change(|it| {
            it.filters = Some(vec![crate::common::filter(
                &field,
                Match::Contains("x".into()),
            )])
        }),
    };
    let sort = |(page, view, tab), field| Mutation::SetTab {
        target: (page, view).into(),
        tab,
        change: tab_change(|it| it.sorts = Some(vec![sorted_by(&field, true)])),
    };
    let mut desk = Desk::new();
    for change in [group as InTab, filter, sort] {
        let view = desk.w.views(&desk.page, 0, 1).unwrap().remove(0);
        let (added, region) = desk.add_field("Region", FieldKind::Text);
        let within = (desk.page.clone(), view.id, view.tabs[0].id.clone());
        desk.person(change(within, region));
        assert_eq!(went(&mut desk, &[added]).len(), 1);
    }

    let tasks = desk.table.clone();
    let (added, price) = desk.add_field("Price", FieldKind::Number);
    let twice = field(&mut desk.w, &tasks, "Twice", FieldKind::Formula);
    desk.person(formula_change(&tasks, &twice, &format!("{{{price}}} * 2")));
    assert_eq!(went(&mut desk, &[added]).len(), 1);

    let (tickets, _) = table(&mut desk.w, &desk.page.clone(), "Tickets");
    let customer = field(&mut desk.w, &tickets, "Customer", FieldKind::Link);
    desk.person(link_change(&tickets, &customer, &tasks));
    let ticket = row(&mut desk.w, &tickets);
    let (added, mara) = agents_row(&mut desk);
    set_cell(
        &mut desk.w,
        &tickets,
        &ticket,
        &customer,
        Cell::Links(vec![mara]),
    );
    assert_eq!(went(&mut desk, &[added]).len(), 1);
    let (added, mara) = agents_row(&mut desk);
    set_cell(
        &mut desk.w,
        &tickets,
        &ticket,
        &customer,
        Cell::Links(vec![mara]),
    );
    set_cell(&mut desk.w, &tickets, &ticket, &customer, Cell::Empty);
    assert!(went(&mut desk, &[added]).is_empty());

    let (made, notes) = agents_page(&mut desk);
    let (words, _) = section(&mut desk.w, &desk.page.clone(), None, "See the notes");
    let link = TextMark::Link(format!("liquid://page/{notes}"));
    desk.person(edit(&desk, &words, marked(9..14, link)));
    assert_eq!(went(&mut desk, &[made]), ["Edited text on “Launch”"]);
}

const RECORDS: &str = r#"import { app, connection } from "liquid:app";
export default app({ connections: { records: connection() }, actions: {} });"#;

#[test]
fn an_app_connected_to_an_added_table_and_a_view_that_joins_it_are_named() {
    let mut desk = Desk::new();
    run_apps(&mut desk.w);
    let page = desk.page.clone();
    let (app, _) = create_app(&mut desk.w, &page, RECORDS);
    let add = Mutation::AddDatabaseBlock {
        page: page.clone(),
        after: None,
        name: "Records".into(),
        layout: Layout::Table,
        id: None,
    };
    let (added, Some(Created::Block { block, .. })) = desk.act(add) else {
        panic!("a Table")
    };
    desk.person(bind_app(&page, &app, "records", &block));
    let views = desk.w.views(&page, 0, 9).unwrap().into_iter();
    let mut views = views.filter(|view| view.block == desk.table);
    let view = views.next().unwrap().id;
    desk.person(view_tables(&page, &view, vec![desk.table.clone(), block]));
    let joined = desk.w.joined_tables(&Permission::Owner, &page, &view);
    assert_eq!(joined.unwrap().tables.len(), 2);
    let told = went(&mut desk, &[added]);
    assert_eq!(told.len(), 2, "{told:?}");
}

#[test]
fn a_revert_that_cannot_be_done_says_why_and_changes_nothing() {
    let mut desk = Desk::new();
    let name = desk.name.clone();
    let set = desk.set(0, &name, text("Kit"));
    let (set, _) = desk.act(set);
    desk.person(desk.set(0, &name, text("Press")));
    let (before, last) = (desk.cells(&name), entries(&mut desk.w).remove(0).actions);
    let refused = desk.w.revert(&owner(), std::slice::from_ref(&set));
    assert!(matches!(refused, Err(Error::Conflict)), "{refused:?}");
    let agent = desk.agent.clone();
    let refused = desk.w.revert(&agent, &[set]);
    assert_eq!(refused.map(drop), Err(Error::NotAllowed));
    assert_eq!(desk.cells(&name), before);
    assert_eq!(entries(&mut desk.w).remove(0).actions, last);
}

#[test]
fn a_view_on_another_page_that_vanishes_with_its_table_is_named() {
    let mut desk = Desk::new();
    let add = Mutation::AddDatabaseBlock {
        page: desk.page.clone(),
        after: None,
        name: "Leads".into(),
        layout: Layout::Table,
        id: None,
    };
    let (made, Some(Created::Block { block, .. })) = desk.act(add) else {
        panic!("a table")
    };
    let area = desk.w.areas().unwrap().remove(0).id;
    let other = page(&mut desk.w, &area, "Other");
    desk.person(Mutation::AddTableView {
        page: other.clone(),
        after: None,
        table: block,
        title: "Mine".into(),
        tabs: vec![TabSetup::of(Layout::Table)],
    });
    assert_eq!(desk.w.views(&other, 0, 9).unwrap().len(), 1);
    let told = went(&mut desk, &[made]);
    assert_eq!(desk.w.views(&other, 0, 9).unwrap().len(), 0);
    desk.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(desk.w.views(&other, 0, 9).unwrap().len(), 1);
    assert!(!told.is_empty(), "the View on “Other” went unnamed");
}

#[test]
fn a_formula_in_text_that_turns_into_ref_is_named() {
    let mut desk = Desk::new();
    let page = desk.page.clone();
    let (added, price) = desk.add_field("Price", FieldKind::Number);
    let formula = format!("SUM({{{}.{price}}})", desk.table);
    let (block, _) = section(&mut desk.w, &page, None, "Total ");
    let edit = SectionEdit::Value { at: 7, formula };
    desk.person(section_edit(&page, &block, edit));
    let told = went(&mut desk, &[added]);
    assert_eq!(told, ["Edited text on “Launch”"]);
}

#[test]
fn a_sort_by_a_joined_column_that_goes_is_named() {
    let mut desk = Desk::new();
    let page = desk.page.clone();
    let (tickets, _) = table(&mut desk.w, &page, "Tickets");
    let views = desk.w.views(&page, 0, 9).unwrap().into_iter();
    let view = views.rev().find(|view| view.block == desk.table).unwrap();
    let (view, tab) = (view.id, view.tabs[0].id.clone());
    desk.person(view_tables(&page, &view, vec![desk.table.clone(), tickets]));
    let (added, _) = desk.add_field("Region", FieldKind::Text);
    let joined = desk.w.joined_tables(&Permission::Owner, &page, &view);
    let columns = joined.unwrap().columns;
    let column = columns.iter().find(|column| column.field.name == "Region");
    let field = column.unwrap().field.id.clone();
    desk.person(Mutation::SetTab {
        target: (page, view).into(),
        tab,
        change: tab_change(|it| it.sorts = Some(vec![sorted_by(&field, true)])),
    });
    let told = went(&mut desk, &[added]);
    assert!(!told.is_empty(), "the sort went unnamed");
}

#[test]
fn values_that_a_field_no_longer_shows_after_its_kind_returned_are_named() {
    for (from, to, value, is_named) in [
        (
            FieldKind::Number,
            FieldKind::Checkbox,
            Cell::Checkbox(true),
            true,
        ),
        (FieldKind::Text, FieldKind::Number, Cell::Number(7.), true),
        (
            FieldKind::Text,
            FieldKind::Date,
            Cell::Date("2027-01-01".into()),
            false,
        ),
    ] {
        let mut desk = Desk::new();
        let block = desk.table.clone();
        let effort = field(&mut desk.w, &block, "Effort", from);
        let (turned, _) = desk.act(kind_change(&block, &effort, to));
        desk.person(desk.set(1, &effort, value));
        let told = went(&mut desk, &[turned]);
        let wanted: &[&str] = match is_named {
            true => &["Set “Effort” on 1 row in “Tasks”"],
            false => &[],
        };
        assert_eq!(told, wanted, "{from:?} to {to:?}");
    }
    let mut desk = Desk::new();
    let block = desk.table.clone();
    let state = field(&mut desk.w, &block, "State", FieldKind::Select);
    let both = ["A", "B"].map(|name| option(&mut desk.w, &block, &state, name));
    let (several, _) = desk.act(several_change(&block, &state, true));
    desk.person(desk.set(1, &state, Cell::Options(both.to_vec())));
    let told = went(&mut desk, &[several]);
    assert_eq!(told, ["Set “State” on 1 row in “Tasks”"]);
    let (added, third) = desk.add_option(&state, "C");
    desk.person(desk.set(0, &state, Cell::Select(third.clone())));
    let told = went(&mut desk, &[added]);
    assert_eq!(told, ["Set “State” on 1 row in “Tasks”"]);
    desk.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(desk.cells(&state)[0], Cell::Select(third));
}

#[test]
fn work_that_the_agent_wrote_over_before_both_went_is_named() {
    let mut desk = Desk::new();
    for kind in [FieldKind::Number, FieldKind::Select] {
        let (added, effort) = desk.add_field("Effort", kind);
        let [first, second] = ["5", "7"].map(|name| match kind {
            FieldKind::Number => Cell::Number(name.parse().unwrap()),
            _ => Cell::Select(option(&mut desk.w, &desk.table.clone(), &effort, name)),
        });
        let (early, _) = desk.act(desk.set(0, &effort, second.clone()));
        desk.person(desk.set(1, &effort, first.clone()));
        let (over, _) = desk.act(desk.set(1, &effort, second.clone()));
        for both in [&[over.clone()][..], &[over.clone(), early.clone()]] {
            assert_eq!(went(&mut desk, both), [""; 0]);
            assert_eq!(desk.cells(&effort)[1], first);
            desk.w.undo(&owner()).unwrap().unwrap();
        }
        let told = went(&mut desk, &[over, early, added]);
        assert!(
            told.contains(&"Set “Effort” on 1 row in “Tasks”".into()),
            "{told:?}"
        );
        desk.w.undo(&owner()).unwrap().unwrap();
        assert_eq!(desk.cells(&effort)[1], second);
    }

    let (made, notes) = agents_page(&mut desk);
    let add = new_section(&notes, "Hotels");
    let (added, Some(Created::Block { block, .. })) = desk.act(add) else {
        panic!("a Section")
    };
    desk.person(splice(&notes, &block, 7, 0, " and trains"));
    let (over, _) = desk.act(splice(&notes, &block, 1, 17, "Boats"));
    let told = went(&mut desk, &[over, added, made]);
    assert_eq!(told, ["Edited text on “Notes”"]);
}

#[test]
fn work_that_undo_or_redo_brought_back_is_named() {
    let mut desk = Desk::new();
    let (added, block, _) = agents_section(&mut desk, "Go to Berlin");
    desk.person(edit(&desk, &block, marked(7..13, TextMark::Bold)));
    desk.w.undo(&owner()).unwrap().unwrap();
    desk.w.redo(&owner()).unwrap().unwrap();
    let (made, notes) = agents_page(&mut desk);
    let (block, _) = section(&mut desk.w, &notes, None, "One\nTwo\nThree");
    desk.person(splice(&notes, &block, 4, 4, ""));
    desk.w.undo(&owner()).unwrap().unwrap();
    for (action, named) in [
        (added, "Edited text on “Launch”"),
        (made, "Edited text on “Notes”"),
    ] {
        let done = desk.w.revert(&owner(), &[action]).unwrap();
        let mut titles = done.went.iter().map(|went| &went.title);
        assert!(titles.any(|title| title == named), "{named}: {done:?}");
        assert!(!done.left.unnamed, "{named}");
    }
}

#[test]
fn reversing_a_reversal_keeps_an_older_page_moved_in_since() {
    for redo in [true, false] {
        let mut desk = Desk::new();
        let (made, notes) = agents_page(&mut desk);
        let back = if redo {
            desk.w.revert(&owner(), &[made]).unwrap();
            desk.w.undo(&owner()).unwrap().unwrap().action
        } else {
            let removed = delete_page(&mut desk.w, &notes);
            desk.w.revert(&owner(), &[removed]).unwrap().action
        };
        desk.act(Mutation::MovePage {
            page: desk.page.clone(),
            parent: Some(notes),
            place: liquid_core::Place::Last,
        });
        let result = if redo {
            desk.w.redo(&owner())
        } else {
            desk.w.revert(&owner(), &[back]).map(Some)
        };
        assert_eq!(result.map(drop), Err(Error::Conflict));
        let area = desk.w.areas().unwrap().remove(0).id;
        let pages = desk.w.pages(&area).unwrap();
        assert!(pages.iter().any(|page| page.id == desk.page));
    }
}

#[test]
fn a_value_lost_with_its_option_is_only_reported_as_gone() {
    let mut desk = Desk::new();
    let (kind, _) = desk.act(kind_change(&desk.table, &desk.name, FieldKind::Select));
    let name = desk.name.clone();
    let existing = desk.w.database(&desk.table).unwrap().unwrap().fields[0].options[1]
        .id
        .clone();
    let value = desk.set(0, &name, Cell::Select(existing));
    let later = apply(&mut desk.w, value).unwrap();
    let choice = option(&mut desk.w, &desk.table, &name, "Late");
    let added = latest(&mut desk.w);
    desk.person(desk.set(1, &name, Cell::Select(choice)));
    let picked = latest(&mut desk.w);
    let done = desk.w.revert(&owner(), &[kind]).unwrap();
    for action in [added, picked, later.action] {
        assert!(
            done.went.iter().any(|gone| gone.actions.contains(&action)),
            "{done:?}"
        );
    }
    assert!(done.stays.is_empty(), "{done:?}");
    assert_eq!(done.left.cells, 0);
}

#[test]
fn a_removed_arrival_still_needs_its_destination_for_undo() {
    let mut desk = Desk::new();
    let area = desk.w.areas().unwrap().remove(0).id;
    let old = table_in_area(&mut desk.w, &area, "Old");
    let made = latest(&mut desk.w);
    let moved = moved_rows(&desk.table, vec![desk.rows[0].clone()], &old);
    let Created::Rows(rows) = created(&mut desk.w, moved) else {
        panic!()
    };
    remove_row(&mut desk.w, &old, &rows[0]);
    assert_eq!(
        desk.w.revert(&owner(), &[made]).map(drop),
        Err(Error::Conflict)
    );
    assert!(desk.w.rows(&old, &all()).unwrap().rows.is_empty());
    desk.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(desk.w.rows(&old, &all()).unwrap().rows[0].id, rows[0]);
    assert_eq!(desk.cells(&desk.name.clone()).len(), 2);
}

#[test]
fn undoing_a_revert_brings_back_the_deleted_table_placeholder() {
    let mut d = Desk::new();
    let area = d.w.areas().unwrap().remove(0).id;
    let other = page(&mut d.w, &area, "Other");
    let (shown, _) = d.act(show_table(&other, &d.table));
    let deleted = delete_table(&mut d.w, &d.table);
    let before = texts(&mut d.w, &other);
    d.w.revert(&owner(), &[shown]).unwrap();
    d.w.undo(&owner()).unwrap().unwrap();
    let after = texts(&mut d.w, &other);
    d.w.restore_trash(&owner(), &deleted).unwrap();
    assert_eq!(texts(&mut d.w, &other), before);
    assert_eq!(after, before);
}
