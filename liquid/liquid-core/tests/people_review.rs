#![allow(clippy::unwrap_used)]

mod common;

use common::desk::{Desk, text};
use common::*;
use liquid_core::{
    ActionId, Actor, BlockId, Cell, ChartSetup, ChartSource, ChartValue, Created, FieldId,
    FieldKind, Filter, Layout, LineSetup, LineStyle, Match, Mutation, PageId, Permission, Place,
    Reverted, RowId, SectionEdit, Sort, TabId, TextMark, ViewId, WorkedOn,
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

fn customer(desk: &mut Desk) -> (BlockId, FieldId) {
    let (tickets, _) = table(&mut desk.w, &desk.page.clone(), "Tickets");
    let customer = field(&mut desk.w, &tickets, "Customer", FieldKind::Link);
    desk.person(Mutation::SetFieldLink {
        block: tickets.clone(),
        field: customer.clone(),
        table: Some(desk.table.clone()),
    });
    (tickets, customer)
}

fn link_new_tickets(tickets: &BlockId, customer: &FieldId, to: &RowId) -> Mutation {
    let step = serde_json::json!({"Set": {"field": customer, "value": {"Links": [to]}}});
    let setup = serde_json::json!({"name": "Link", "conditions": [], "steps": [step],
        "trigger": {"RowAdded": tickets}});
    Mutation::CreateAutomation {
        setup: serde_json::from_value(setup).unwrap(),
    }
}

#[test]
fn a_row_that_an_automation_linked_is_told() {
    let mut desk = Desk::new();
    let (tickets, customer) = customer(&mut desk);
    let (added, mara) = agents_row(&mut desk);
    desk.person(link_new_tickets(&tickets, &customer, &mara));
    assert_eq!(desk.work(&added).unwrap().work[0].uses, 1);
    row(&mut desk.w, &tickets);
    let work = desk.work(&added).unwrap().work.remove(0);
    assert_eq!((work.on, work.uses), (WorkedOn::Row, 2));
    assert!(work.by.iter().any(|by| matches!(by, Actor::Automation(_))));
}

#[test]
fn a_person_who_rewrites_an_agents_formula_or_filter_uses_what_it_names() {
    let mut desk = Desk::new();
    let (added, price) = desk.add_field("Price", FieldKind::Number);
    let page = desk.page.clone();
    let table = desk.table.clone();
    let twice = field(&mut desk.w, &table, "Twice", FieldKind::Formula);
    let times = |times: u8| Mutation::SetFieldFormula {
        block: table.clone(),
        field: twice.clone(),
        formula: format!("{{{price}}} * {times}"),
    };
    let (view, tab) = first_view(&mut desk);
    let above = |least: f64| Mutation::SetTabFilter {
        page: page.clone(),
        view: view.clone(),
        tab: tab.clone(),
        filters: vec![Filter {
            field: price.clone(),
            matches: Match::Above(Cell::Number(least)),
        }],
    };
    desk.act(times(2));
    desk.act(above(1.));
    assert_eq!(desk.work(&added), None);
    desk.person(times(3));
    assert_eq!(desk.work(&added).unwrap().work[0].uses, 1);
    desk.person(above(2.));
    assert_eq!(desk.work(&added).unwrap().work[0].uses, 2);
    desk.act(times(4));
    assert_eq!(desk.work(&added).unwrap().work[0].uses, 2);
}

fn noted(desk: &mut Desk) -> (ActionId, PageId) {
    let create = Mutation::CreatePage {
        area: desk.w.areas().unwrap().remove(0).id,
        parent: None,
        title: "Notes".into(),
        id: None,
        table: None,
    };
    let (made, Some(Created::Page(notes))) = desk.act(create) else {
        panic!("a Page")
    };
    (made, notes)
}

fn linked_to(desk: &Desk, (block, at): (&BlockId, usize), to: &PageId) -> Mutation {
    Mutation::EditSection {
        page: desk.page.clone(),
        block: block.clone(),
        edits: vec![SectionEdit::Mark {
            start: at,
            end: at + 5,
            mark: TextMark::Link(format!("liquid://page/{to}")),
        }],
    }
}

#[test]
fn a_link_that_moves_to_another_section_stays_its_persons() {
    let mut desk = Desk::new();
    let page = desk.page.clone();
    let (made, notes) = noted(&mut desk);
    let (_, view) = section(&mut desk.w, &page, None, "First");
    let (_, lower) = section(&mut desk.w, &page, Some(&view), "Then\nSee the notes");
    let views = desk.w.views(&page, 0, 50).unwrap();
    let second = views.into_iter().find(|view| view.id == lower).unwrap();
    let link = linked_to(&desk, (&second.block, 14), &notes);
    desk.person(link);
    let uses = |desk: &mut Desk| desk.work(&made).map(|taken| taken.work[0].uses);
    desk.act(Mutation::JoinSection {
        page: page.clone(),
        view: lower,
    });
    assert_eq!(uses(&mut desk), Some(1));
    desk.act(Mutation::BreakSection {
        page,
        view,
        at: 6,
        id: None,
    });
    assert_eq!(uses(&mut desk), Some(1));
}

#[test]
fn a_person_who_breaks_a_section_uses_the_links_that_move() {
    let mut desk = Desk::new();
    let page = desk.page.clone();
    let (made, notes) = noted(&mut desk);
    let (text, view) = section(&mut desk.w, &page, None, "First\nThen\nSee the notes");
    let link = linked_to(&desk, (&text, 20), &notes);
    desk.act(link);
    assert_eq!(desk.work(&made), None);
    desk.person(Mutation::BreakSection {
        page,
        view,
        at: 6,
        id: None,
    });
    assert_eq!(desk.work(&made).unwrap().work[0].uses, 1);
}

#[test]
fn a_view_that_joins_an_added_table_or_names_an_added_column_is_told() {
    let mut desk = Desk::new();
    let page = desk.page.clone();
    let add = Mutation::AddTableBlock {
        page: page.clone(),
        name: "Leads".into(),
        fields: Vec::new(),
    };
    let (made, Some(Created::Block { block: leads, .. })) = desk.act(add) else {
        panic!("a Table")
    };
    let views = desk.w.views(&page, 0, 9).unwrap().into_iter();
    let mut views = views.filter(|view| view.block == desk.table);
    let view = views.next().unwrap().id;
    desk.person(Mutation::SetViewTables {
        page: page.clone(),
        view: view.clone(),
        tables: vec![desk.table.clone(), leads],
    });
    assert_eq!(desk.work(&made).unwrap().work[0].uses, 1);
    let (added, _) = desk.add_field("Price", FieldKind::Number);
    assert_eq!(desk.work(&added), None);
    let columns = desk
        .w
        .joined_tables(&Permission::Owner, &page, &view)
        .unwrap()
        .columns;
    let price = columns.iter().find(|column| column.field.name == "Price");
    desk.person(Mutation::NameColumn {
        page,
        view,
        column: price.unwrap().field.id.clone(),
        name: "Cost".into(),
    });
    assert_eq!(desk.work(&added).unwrap().work[0].uses, 1);
}

#[test]
fn a_person_whose_only_link_an_agent_replaced_uses_nothing() {
    let mut desk = Desk::new();
    let page = desk.page.clone();
    let add = Mutation::AddTableBlock {
        page: page.clone(),
        name: "Clients".into(),
        fields: Vec::new(),
    };
    let (made, Some(Created::Block { block: clients, .. })) = desk.act(add) else {
        panic!("a Table")
    };
    let of = field(&mut desk.w, &desk.table.clone(), "Of", FieldKind::Link);
    let link = |table: &BlockId| Mutation::SetFieldLink {
        block: desk.table.clone(),
        field: of.clone(),
        table: Some(table.clone()),
    };
    let link = link(&clients);
    desk.act(link);
    let mut client = || {
        let add = Mutation::AddRow {
            block: clients.clone(),
            place: Place::Last,
            cells: Vec::new(),
        };
        let (_, Some(Created::Row(row))) = desk.act(add) else {
            panic!("a row")
        };
        row
    };
    let [mara, noor] = [client(), client()];
    let set = desk.set(0, &of, Cell::Links(vec![mara]));
    desk.person(set);
    assert_eq!(desk.work(&made).unwrap().work[0].uses, 1);
    let set = desk.set(0, &of, Cell::Links(vec![noor]));
    desk.act(set);
    assert_eq!(desk.work(&made), None);
}

#[test]
fn a_link_to_the_page_is_no_use_of_a_block_on_it() {
    let mut desk = Desk::new();
    let page = desk.page.clone();
    let add = Mutation::AddSection {
        page: page.clone(),
        after: None,
        text: "From the agent".into(),
        id: None,
    };
    let (added, _) = desk.act(add);
    let (text, _) = section(&mut desk.w, &page, None, "See the notes");
    let link = linked_to(&desk, (&text, 9), &page);
    desk.person(link);
    assert_eq!(desk.work(&added), None);
}

#[test]
fn work_that_did_not_change_keeps_its_mark() {
    let mut desk = Desk::new();
    let (tickets, customer) = customer(&mut desk);
    let page = desk.page.clone();
    let add = Mutation::DuplicateTable {
        page,
        after: None,
        table: desk.table.clone(),
        name: "Guests".into(),
        tabs: Vec::new(),
        id: None,
    };
    let (made, Some(Created::Block { block: guests, .. })) = desk.act(add) else {
        panic!("a Table")
    };
    desk.person(Mutation::SetFieldLink {
        block: tickets.clone(),
        field: customer.clone(),
        table: Some(guests.clone()),
    });
    let guests = [row(&mut desk.w, &guests), row(&mut desk.w, &guests)];
    let linked = row(&mut desk.w, &tickets);
    let to = Cell::Links(vec![guests[0].clone()]);
    set_cell(&mut desk.w, &tickets, &linked, &customer, to);
    desk.person(link_new_tickets(&tickets, &customer, &guests[1]));
    row(&mut desk.w, &tickets);
    let first = desk.work(&made).unwrap();
    assert!(first.work[0].by.len() > 1);
    for _ in 0..20 {
        assert_eq!(desk.work(&made).unwrap(), first);
    }
}

fn price_uses(table: &BlockId, price: &FieldId) -> [(&'static str, Option<ChartSetup>, String); 3] {
    let chart = ChartSetup {
        source: Some(ChartSource::Table(table.clone())),
        value: ChartValue::Sum(price.clone()),
        ..ChartSetup::default()
    };
    let sum = format!("SUM({{{table}.{price}}})");
    [
        ("chart", Some(chart), String::new()),
        ("line", None, sum.clone()),
        ("text", None, sum),
    ]
}

fn used_by_a_person(desk: &mut Desk, (kind, chart, formula): (&str, Option<ChartSetup>, String)) {
    let page = desk.page.clone();
    match (kind, chart) {
        (_, Some(setup)) => {
            let add = Mutation::AddChartBlock {
                page: page.clone(),
                after: None,
                id: None,
            };
            let (block, _) = block(&mut desk.w, add);
            desk.person(Mutation::SetChart { page, block, setup });
        }
        ("line", _) => {
            let (block, line) = calculation(&mut desk.w, &page);
            let setup = LineSetup {
                label: "Sum".into(),
                formula,
                style: LineStyle::Plain,
            };
            desk.person(Mutation::SetLine {
                page,
                block,
                line,
                setup,
            });
        }
        _ => {
            let (block, _) = section(&mut desk.w, &page, None, "Total ");
            let value = SectionEdit::Value { at: 7, formula };
            desk.person(Mutation::EditSection {
                page,
                block,
                edits: vec![value],
            });
        }
    }
}

#[test]
fn what_uses_a_table_is_no_use_of_its_copy() {
    let mut desk = Desk::new();
    let price = field(&mut desk.w, &desk.table.clone(), "Price", FieldKind::Number);
    let (tickets, customer) = customer(&mut desk);
    let add = Mutation::DuplicateTable {
        page: desk.page.clone(),
        after: None,
        table: desk.table.clone(),
        name: "Copy".into(),
        tabs: Vec::new(),
        id: None,
    };
    let (made, Some(Created::Block { block: copy, .. })) = desk.act(add) else {
        panic!("a Table")
    };
    let on_price = |table: &BlockId| {
        let condition = serde_json::json!({"field": price, "matches": "NotEmpty"});
        let setup = serde_json::json!({"name": "Price", "conditions": [condition], "steps": [],
            "trigger": {"RowAdded": table}});
        Mutation::CreateAutomation {
            setup: serde_json::from_value(setup).unwrap(),
        }
    };
    let views = desk.w.views(&desk.page, 0, 9).unwrap().into_iter();
    let mut views = views.filter(|view| view.block == tickets);
    let view = views.next().unwrap();
    let to_first = Mutation::SetTabFilter {
        page: desk.page.clone(),
        view: view.id,
        tab: view.tabs[0].id.clone(),
        filters: vec![Filter {
            field: customer.clone(),
            matches: Match::Is(Cell::Links(vec![desk.rows[0].clone()])),
        }],
    };
    for used in price_uses(&desk.table.clone(), &price) {
        used_by_a_person(&mut desk, used);
    }
    desk.person(on_price(&desk.table));
    desk.person(to_first.clone());
    let first = desk.rows[0].clone();
    desk.person(link_new_tickets(&tickets, &customer, &first));
    assert_eq!(desk.work(&made), None);

    let uses = |desk: &mut Desk| desk.work(&made).map_or(0, |taken| taken.work[0].uses);
    for (at, used) in price_uses(&copy, &price).into_iter().enumerate() {
        used_by_a_person(&mut desk, used);
        assert_eq!(uses(&mut desk), at + 1);
    }
    desk.person(on_price(&copy));
    assert_eq!(uses(&mut desk), 4);
    desk.person(Mutation::SetFieldLink {
        block: tickets,
        field: customer,
        table: Some(copy),
    });
    assert_eq!(uses(&mut desk), 7);
}

#[test]
fn a_reference_a_person_removed_and_an_agent_wrote_again_is_the_agents() {
    let mut desk = Desk::new();
    let (tickets, customer) = customer(&mut desk);
    let (added, mara) = agents_row(&mut desk);
    let ticket = row(&mut desk.w, &tickets);
    let to = |value: Cell| Mutation::SetCell {
        block: tickets.clone(),
        row: ticket.clone(),
        field: customer.clone(),
        value,
    };
    let mara = Cell::Links(vec![mara]);
    desk.person(to(mara.clone()));
    assert_eq!(desk.work(&added).unwrap().work[0].uses, 1);
    let removed = apply(&mut desk.w, to(Cell::Empty)).unwrap().action;
    assert_eq!(desk.work(&added), None);
    let (again, _) = desk.act(to(mara));
    assert_eq!(desk.work(&added), None);
    desk.w.revert(&owner(), &[again]).unwrap();
    assert_eq!(desk.work(&added), None);
    desk.w.revert(&owner(), &[removed]).unwrap();
    assert_eq!(desk.work(&added).unwrap().work[0].uses, 1);
}

#[test]
fn a_link_that_a_revert_brings_back_after_everyone_removed_it_is_told() {
    let mut desk = Desk::new();
    let (tickets, customer) = customer(&mut desk);
    let (added, mara) = agents_row(&mut desk);
    let ticket = row(&mut desk.w, &tickets);
    let to = |value: Cell| Mutation::SetCell {
        block: tickets.clone(),
        row: ticket.clone(),
        field: customer.clone(),
        value,
    };
    let mara = Cell::Links(vec![mara]);
    desk.person(to(mara.clone()));
    let (removed, _) = desk.act(to(Cell::Empty));
    desk.person(to(mara.clone()));
    desk.person(to(Cell::Empty));
    assert_eq!(desk.work(&added), None);
    desk.w.revert(&owner(), &[removed]).unwrap();
    let rows = desk.w.rows(&tickets, &all()).unwrap().rows;
    let stands = rows[0].cell(&customer) == Some(&mara);
    let uses = desk.work(&added).map(|taken| taken.work[0].uses);
    assert_eq!(uses, stands.then_some(1));
}

#[test]
fn a_formula_that_reaches_a_field_through_a_link_uses_it() {
    let mut desk = Desk::new();
    let (tickets, customer) = customer(&mut desk);
    let (added, price) = desk.add_field("Price", FieldKind::Number);
    let through = format!("SUM({{{tickets}.{customer}}}.{{{price}}})");
    used_by_a_person(&mut desk, ("text", None, through.clone()));
    assert_eq!(desk.work(&added).unwrap().work[0].uses, 1);
    used_by_a_person(&mut desk, ("line", None, through));
    assert_eq!(desk.work(&added).unwrap().work[0].uses, 2);
}

#[test]
fn a_reference_an_agent_moves_away_and_back_stays_the_persons() {
    let mut desk = Desk::new();
    let (tickets, customer) = customer(&mut desk);
    let (added, mara) = agents_row(&mut desk);
    let rows = [row(&mut desk.w, &tickets), row(&mut desk.w, &tickets)];
    let set = |at: usize, value: Cell| Mutation::SetCell {
        block: tickets.clone(),
        row: rows[at].clone(),
        field: customer.clone(),
        value,
    };
    let mara = Cell::Links(vec![mara]);
    desk.person(set(0, mara.clone()));
    for (at, value, uses) in [
        (1, mara.clone(), 1),
        (0, Cell::Empty, 1),
        (0, mara.clone(), 2),
        (1, Cell::Empty, 1),
        (0, Cell::Empty, 0),
        (1, mara, 1),
    ] {
        desk.act(set(at, value.clone()));
        let told = desk.work(&added);
        let told = told.map_or(0, |taken| taken.work[0].uses);
        assert_eq!(told, uses, "{at} {value:?}");
    }
}
