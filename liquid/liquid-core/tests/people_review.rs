#![allow(clippy::unwrap_used)]

mod common;

use common::desk::{Desk, text};
use common::*;
use liquid_core::{
    ActionId, Cell, Created, FieldId, FieldKind, Filter, Layout, Match, Mutation, PageId, Place,
    Reverted, RowId, Sort, TabId, ViewId, WorkedOn,
};

fn retyped(desk: &mut Desk, field: &FieldId, kind: FieldKind) -> ActionId {
    let set = Mutation::SetFieldKind {
        block: desk.table.clone(),
        field: field.clone(),
        kind,
        several: false,
    };
    desk.act(set).0
}

fn is_asked(desk: &mut Desk, ids: &[ActionId]) {
    let refused = desk.w.revert_told(&owner(), ids, None);
    assert!(matches!(refused, Ok(Reverted::Asks(_))));
    let mut stayed = desk.w.revert_all(&owner(), ids).unwrap().stayed;
    stayed.reverse();
    assert_eq!(stayed, ids);
}

#[test]
fn a_value_that_a_new_kind_spells_differently_is_still_its_persons() {
    for (typed, kind, now) in [
        ("1,200", FieldKind::Number, Cell::Number(1200.)),
        ("yes", FieldKind::Checkbox, Cell::Checkbox(true)),
        ("No", FieldKind::Checkbox, Cell::Checkbox(false)),
    ] {
        let mut desk = Desk::new();
        let (added, price) = desk.add_field("Price", FieldKind::Text);
        desk.person(desk.set(1, &price, text(typed)));
        let kind = retyped(&mut desk, &price, kind);
        assert_eq!(desk.cells(&price)[1], now);
        let work = desk.work(&added).unwrap().work;
        assert_eq!((work[0].on, work[0].values), (WorkedOn::Field, 1));
        let ids = [added.clone(), kind];
        let refused = desk.w.revert_told(&owner(), &ids, None);
        assert!(matches!(refused, Ok(Reverted::Asks(_))));
        let all = desk.w.revert_all(&owner(), &ids).unwrap();
        assert_eq!(all.stayed, [added]);
        assert_eq!(desk.cells(&price)[1], text(typed));
    }
}

#[test]
fn only_who_wrote_last_is_told() {
    let mut desk = Desk::new();
    let (added, done) = desk.add_field("Done", FieldKind::Checkbox);
    desk.person(desk.set(0, &done, Cell::Checkbox(true)));
    let unticked = desk.set(0, &done, Cell::Checkbox(false));
    desk.act(unticked);
    assert_eq!(desk.work(&added), None);
    desk.person(desk.set(0, &done, Cell::Checkbox(true)));
    assert_eq!(desk.work(&added).unwrap().work[0].values, 1);
}

#[test]
fn a_switch_a_person_turned_on_in_an_added_field_is_work() {
    let mut desk = Desk::new();
    let (added, state) = desk.add_field("State", FieldKind::Select);
    desk.person(Mutation::SetFieldSeveral {
        block: desk.table.clone(),
        field: state,
        several: true,
        rest: None,
    });
    is_asked(&mut desk, &[added]);
}

fn agents_row(desk: &mut Desk) -> (ActionId, RowId) {
    let cells = vec![(desk.name.clone(), text("Mara"))];
    let add = Mutation::AddRow {
        block: desk.table.clone(),
        place: Place::Last,
        cells,
    };
    let (added, Some(Created::Row(row))) = desk.act(add) else {
        panic!("a row")
    };
    (added, row)
}

#[test]
fn links_to_an_added_row_are_told_before_it_goes() {
    let mut desk = Desk::new();
    let (tickets, _) = table(&mut desk.w, &desk.page.clone(), "Tickets");
    let customer = field(&mut desk.w, &tickets, "Customer", FieldKind::Link);
    desk.person(Mutation::SetFieldLink {
        block: tickets.clone(),
        field: customer.clone(),
        table: Some(desk.table.clone()),
    });
    let (added, mara) = agents_row(&mut desk);
    let rows = [row(&mut desk.w, &tickets), row(&mut desk.w, &tickets)];
    assert_eq!(desk.work(&added), None);
    for ticket in &rows {
        let mara = Cell::Links(vec![mara.clone()]);
        set_cell(&mut desk.w, &tickets, ticket, &customer, mara);
    }
    is_asked(&mut desk, std::slice::from_ref(&added));
    let work = desk.work(&added).unwrap().work;
    assert_eq!((work[0].on, work[0].uses), (WorkedOn::Row, 2));
    set_cell(&mut desk.w, &tickets, &rows[0], &customer, Cell::Empty);
    assert_eq!(desk.work(&added).unwrap().work[0].uses, 1);
    set_cell(&mut desk.w, &tickets, &rows[1], &customer, Cell::Empty);
    assert_eq!(desk.work(&added), None);
}

fn first_view(desk: &mut Desk) -> (ViewId, TabId) {
    let view = desk.w.views(&desk.page, 0, 1).unwrap().remove(0);
    (view.id, view.tabs[0].id.clone())
}

type InTab = fn((PageId, ViewId, TabId), FieldId) -> Mutation;

#[test]
fn a_view_that_groups_filters_or_sorts_by_an_added_field_is_told() {
    let group = |(page, view, tab), field| Mutation::SetTabGroup {
        page,
        view,
        tab,
        group: Some(field),
    };
    let filter = |(page, view, tab), field| Mutation::SetTabFilter {
        page,
        view,
        tab,
        filters: vec![Filter {
            field,
            matches: Match::Contains("x".into()),
        }],
    };
    let sort = |(page, view, tab), field| Mutation::SetTabSort {
        page,
        view,
        tab,
        sorts: vec![Sort {
            field,
            descending: true,
        }],
    };
    for change in [group as InTab, filter, sort] {
        let mut desk = Desk::new();
        let (view, tab) = first_view(&mut desk);
        let (added, region) = desk.add_field("Region", FieldKind::Text);
        desk.person(change((desk.page.clone(), view, tab), region));
        is_asked(&mut desk, std::slice::from_ref(&added));
        assert_eq!(desk.work(&added).unwrap().work[0].uses, 1);
    }
}

const RECORDS: &str = r#"import { app, connection } from "liquid:app";
export default app({ connections: { records: connection() }, actions: {} });"#;

#[test]
fn an_app_that_a_person_connected_to_an_added_table_is_told() {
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
    assert_eq!(desk.work(&added), None);
    desk.person(Mutation::BindAppConnection {
        page,
        block: app,
        alias: "records".into(),
        table: block,
    });
    let work = desk.work(&added).unwrap().work;
    assert_eq!((work[0].on, work[0].uses), (WorkedOn::Table, 1));
    is_asked(&mut desk, &[added]);
}

#[test]
fn a_link_in_text_and_a_formula_that_use_what_an_agent_added_are_told() {
    let mut desk = Desk::new();
    let area = desk.w.areas().unwrap().remove(0).id;
    let create = Mutation::CreatePage {
        area,
        parent: None,
        title: "Notes".into(),
        id: None,
        table: None,
    };
    let (made, Some(Created::Page(notes))) = desk.act(create) else {
        panic!("a Page")
    };
    let (text, _) = section(&mut desk.w, &desk.page.clone(), None, "See the notes");
    desk.person(Mutation::EditSection {
        page: desk.page.clone(),
        block: text,
        edits: vec![liquid_core::SectionEdit::Mark {
            start: 9,
            end: 14,
            mark: liquid_core::TextMark::Link(format!("liquid://page/{notes}")),
        }],
    });
    let (added, price) = desk.add_field("Price", FieldKind::Number);
    let twice = field(
        &mut desk.w,
        &desk.table.clone(),
        "Twice",
        FieldKind::Formula,
    );
    desk.person(Mutation::SetFieldFormula {
        block: desk.table.clone(),
        field: twice,
        formula: format!("{{{price}}} * 2"),
    });
    for id in [made, added] {
        assert_eq!(desk.work(&id).unwrap().work[0].uses, 1);
        is_asked(&mut desk, &[id]);
    }
}
