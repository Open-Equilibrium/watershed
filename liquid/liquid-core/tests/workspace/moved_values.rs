use std::slice::from_ref;

use liquid_core::{
    Actor, Allows, BlockId, Cell, Created, Error, FieldId, FieldKind, FieldMove, Filter, Found,
    Grant, Match, Media, MovedSince, Mutation, Origin, Permission, Place, Request, RowId, RowQuery,
    Since, Target, Template,
};

use crate::common::*;
use crate::workspace::moved_rows::{give_ids, *};

fn first_field(w: &mut Workspace, table: &BlockId, name: &str, kind: FieldKind) -> FieldId {
    let first = Mutation::AddField {
        block: table.clone(),
        place: Place::First,
        name: name.into(),
        kind,
    };
    let Created::Field(field) = created(w, first) else {
        panic!("a field")
    };
    field
}

fn cell(w: &mut Workspace, table: &BlockId, row: &RowId, field: &FieldId) -> Option<Cell> {
    let rows = w.rows(table, &all()).unwrap().rows;
    let row = rows.iter().find(|known| known.id == *row).unwrap();
    row.cell(field).cloned()
}

fn refused(w: &mut Workspace, actions: &[liquid_core::ActionId]) -> MovedSince {
    match w.revert(&owner(), actions).unwrap_err() {
        Error::MovedSince(since) => *since,
        other => panic!("{other:?}"),
    }
}

fn last_action(w: &mut Workspace) -> liquid_core::ActionId {
    w.history(None, 1).unwrap()[0].id.clone()
}

#[test]
fn a_value_its_field_could_not_convert_goes_into_the_page_and_is_counted() {
    let kinds = [
        (FieldKind::Number, "5", Cell::Number(5.0)),
        (
            FieldKind::Date,
            "2027-01-15",
            Cell::Date("2027-01-15".into()),
        ),
        (FieldKind::Checkbox, "yes", Cell::Checkbox(true)),
    ];
    for (kind, known, converted) in kinds {
        for added in [false, true] {
            let mut s = support();
            let due = field(&mut s.w, &s.tickets, "Due", FieldKind::Text);
            let to = field(&mut s.w, &s.requests, "Due there", kind);
            let rows = ["First", "Second"].map(|name| named(&mut s.w, &s.tickets, name));
            for (row, text) in rows.iter().zip([known, "soon"]) {
                set_cell(&mut s.w, &s.tickets, row, &due, Cell::Text(text.into()));
            }
            let convert = Mutation::SetFieldKind {
                block: s.tickets.clone(),
                field: due.clone(),
                kind,
                several: false,
            };
            apply(&mut s.w, convert).unwrap();
            let page = s.w.row_page(&s.tickets, &rows[1]).unwrap();
            let offer = s.w.move_offer(&s.tickets, &rows, &s.requests).unwrap();
            assert_eq!(offer.fields[0].into[0].lost, 1, "{kind:?}");

            let how = if added { FieldMove::Add } else { into(&to) };
            let fields = vec![(due, how)];
            let moved = move_rows(&mut s.w, &s.tickets, &rows, &s.requests, fields);

            let landed = if added {
                let fields = s.w.database(&s.requests).unwrap().unwrap().fields;
                fields.last().unwrap().id.clone()
            } else {
                to
            };
            let first = cell(&mut s.w, &s.requests, &moved[0], &landed);
            assert_eq!(first, Some(converted.clone()), "{kind:?}");
            assert_eq!(cell(&mut s.w, &s.requests, &moved[1], &landed), None);
            assert_eq!(texts(&mut s.w, &page), [["Due: soon"]], "{kind:?}");
        }
    }
}

#[test]
fn a_first_field_that_links_elsewhere_there_goes_into_the_page() {
    let mut s = support();
    let (clients, _) = table(&mut s.w, &s.page, "Clients");
    let acme = named(&mut s.w, &clients, "Acme");
    let client = first_field(&mut s.w, &s.tickets, "Client", FieldKind::Link);
    let vendor = first_field(&mut s.w, &s.requests, "Vendor", FieldKind::Link);
    set_field_link(&mut s.w, &s.tickets, &client, &clients);
    let ticket = row(&mut s.w, &s.tickets);
    let held = Cell::Links(vec![acme]);
    set_cell(&mut s.w, &s.tickets, &ticket, &client, held);
    let moved = move_rows(&mut s.w, &s.tickets, &[ticket], &s.requests, Vec::new());
    assert_eq!(cell(&mut s.w, &s.requests, &moved[0], &vendor), None);
}

#[test]
fn a_value_left_out_on_the_way_back_empties_the_old_field() {
    let mut s = support();
    let points = field(&mut s.w, &s.tickets, "Points", FieldKind::Number);
    let weight = field(&mut s.w, &s.requests, "Weight", FieldKind::Number);
    let row = named(&mut s.w, &s.tickets, "Exports");
    set_cell(&mut s.w, &s.tickets, &row, &points, Cell::Number(5.0));
    let fields = vec![(points.clone(), into(&weight))];
    let there = move_rows(&mut s.w, &s.tickets, &[row], &s.requests, fields);
    let fields = vec![(weight, FieldMove::LeaveOut)];
    let back = move_rows(&mut s.w, &s.requests, &there, &s.tickets, fields);
    assert_eq!(cell(&mut s.w, &s.tickets, &back[0], &points), None);
}

#[test]
fn the_way_back_from_a_return_names_every_row_that_returned() {
    let mut s = support();
    let rows = ["First", "Second"].map(|name| named(&mut s.w, &s.tickets, name));
    let there = move_rows(&mut s.w, &s.tickets, &rows, &s.requests, Vec::new());
    move_rows(&mut s.w, &s.requests, &there, &s.tickets, Vec::new());
    let returned = last_action(&mut s.w);
    let name = title(&mut s.w, &s.tickets);
    let renamed = Cell::Text("Renamed".into());
    set_cell(&mut s.w, &s.tickets, &rows[0], &name, renamed);
    let back = refused(&mut s.w, &[returned]).back.unwrap();
    assert_eq!(back.rows.len(), 2);
}

#[test]
fn files_in_the_first_field_go_into_the_page() {
    let mut s = support();
    let report = first_field(&mut s.w, &s.tickets, "Report", FieldKind::File);
    let ticket = row(&mut s.w, &s.tickets);
    let mut upload = s.w.begin_upload(&owner(), 3).unwrap();
    s.w.upload(&mut upload, b"123").unwrap();
    let file = Media {
        name: "tax.txt".into(),
        media_type: "text/plain".into(),
        attachment: s.w.finish_upload(upload).unwrap().id,
        size: 3,
    };
    let files = Cell::Files(vec![file.clone()]);
    set_cell(&mut s.w, &s.tickets, &ticket, &report, files);
    let page = s.w.row_page(&s.tickets, &ticket).unwrap();
    let offer = s.w.move_offer(&s.tickets, from_ref(&ticket), &s.requests);
    assert_eq!(offer.unwrap().title.lost, 1);

    move_rows(&mut s.w, &s.tickets, &[ticket], &s.requests, Vec::new());

    assert_eq!(titles(&mut s.w, &s.requests), [""]);
    let views = s.w.views(&page, 0, 9).unwrap();
    let kept = s.w.media(&page, &views[0].block).unwrap().unwrap();
    assert_eq!(kept.attachment, file.attachment);
}

#[test]
fn a_title_with_no_place_there_is_offered_as_such() {
    let mut s = support();
    let number = first_field(&mut s.w, &s.requests, "Number", FieldKind::Number);
    let rows = ["Exports", "Imports"].map(|name| named(&mut s.w, &s.tickets, name));
    let offer = s.w.move_offer(&s.tickets, &rows, &s.requests).unwrap();
    let title = offer.title;
    assert_eq!(
        (&*title.shown, &*title.into, &*title.left, title.lost),
        ("Exports", "Number", "Exports", 2)
    );
    let page = s.w.row_page(&s.tickets, &rows[0]).unwrap();
    let moved = move_rows(&mut s.w, &s.tickets, &rows, &s.requests, Vec::new());
    assert_eq!(cell(&mut s.w, &s.requests, &moved[0], &number), None);
    assert_eq!(texts(&mut s.w, &page), [["Name: Exports"]]);
}

#[test]
fn undo_of_two_moves_refuses_for_a_page_that_closed_with_a_change() {
    let (mut s, _, plans) = product();
    let vendors = area(&mut s.w, "Vendors");
    let deals = table_in_area(&mut s.w, &vendors, "Deals");
    let ticket = named(&mut s.w, &s.tickets, "CSV export breaks");
    let there = move_apart(&mut s.w, &s.tickets, &ticket, &plans);
    let page = s.w.row_page(&plans, &there).unwrap();
    comment(&mut s.w, &page, "Seen in Product").unwrap();
    move_apart(&mut s.w, &plans, &there, &deals);
    let moves = s.w.history(None, 3).unwrap();
    let both = [moves[0].id.clone(), moves[2].id.clone()];

    let since = refused(&mut s.w, &both);

    assert_eq!(since.since, Since::PageChanged);
    assert_eq!(titles(&mut s.w, &deals), ["CSV export breaks"]);
}

#[test]
fn undo_of_two_moves_refuses_for_what_changed_between_them() {
    let mut s = support();
    let (ideas, _) = table(&mut s.w, &s.page, "Ideas");
    let ticket = named(&mut s.w, &s.tickets, "CSV export breaks");
    let there = move_rows(&mut s.w, &s.tickets, &[ticket], &s.requests, Vec::new());
    let first = last_action(&mut s.w);
    let name = title(&mut s.w, &s.requests);
    let renamed = Cell::Text("CSV import breaks".into());
    set_cell(&mut s.w, &s.requests, &there[0], &name, renamed);
    move_rows(&mut s.w, &s.requests, &there, &ideas, Vec::new());
    let second = last_action(&mut s.w);

    let since = refused(&mut s.w, &[second, first]);

    let field = "Name".to_owned();
    assert_eq!(since.since, Since::Changed { field });
    assert_eq!(titles(&mut s.w, &ideas), ["CSV import breaks"]);
}

#[test]
fn the_way_back_is_suggested_only_where_the_rows_went_the_same_way() {
    let mut s = support();
    let [low, high] =
        ["Low", "High"].map(|name| field(&mut s.w, &s.tickets, name, FieldKind::Number));
    let [weight, points] =
        ["Weight", "Points"].map(|name| field(&mut s.w, &s.requests, name, FieldKind::Number));
    let ways = [
        vec![(low.clone(), into(&weight)), (high.clone(), into(&points))],
        vec![(high, into(&weight)), (low, into(&points))],
    ];
    let there = ways.map(|fields| {
        let row = named(&mut s.w, &s.tickets, "Exports");
        move_rows(&mut s.w, &s.tickets, &[row], &s.requests, fields).remove(0)
    });
    let offer = s.w.move_offer(&s.requests, &there, &s.tickets).unwrap();
    let suggested: Vec<_> = offer.fields.into_iter().map(|field| field.how).collect();
    assert_eq!(suggested, [FieldMove::Page, FieldMove::Page]);
}

#[test]
fn this_row_of_a_joined_view_finds_links_to_where_the_row_was() {
    let mut s = support();
    let [epics, both] = ["Epics", "Both"].map(|name| table(&mut s.w, &s.page, name));
    let ticket = named(&mut s.w, &s.tickets, "CSV export breaks");
    let page = s.w.row_page(&s.tickets, &ticket).unwrap();
    for table in [&epics.0, &both.0] {
        let link = linking(&mut s.w, table, "Ticket", &s.tickets);
        let from = named(&mut s.w, table, "Export");
        let held = Cell::Links(vec![ticket.clone()]);
        set_cell(&mut s.w, table, &from, &link, held);
    }
    move_rows(&mut s.w, &s.tickets, &[ticket], &s.requests, Vec::new());
    let view = both.1;
    let choose = Mutation::SetViewTables {
        page: s.page.clone(),
        view: view.clone(),
        tables: vec![epics.0, both.0],
    };
    apply(&mut s.w, choose).unwrap();
    let shown = s.w.joined_tables(&Permission::Owner, &s.page, &view);
    let mut columns = shown.unwrap().columns.into_iter();
    let column = columns.find(|column| column.field.name == "Ticket");
    let copied = Mutation::CopyBlock {
        page: page.clone(),
        source: s.page.clone(),
        view,
        after: None,
    };
    let Created::Block { view, .. } = created(&mut s.w, copied) else {
        panic!("a View")
    };
    let query = RowQuery {
        filters: vec![Filter {
            field: column.unwrap().field.id,
            matches: Match::ThisRow,
        }],
        ..all()
    };
    let read = s.w.joined_rows(&Permission::Owner, &page, &view, &query);
    assert_eq!(read.unwrap().count, 2);
}

#[test]
fn a_filter_by_an_id_a_row_brought_along_finds_it() {
    let mut s = support();
    give_ids(&mut s.w, &s.tickets, "APP");
    let ids = give_ids(&mut s.w, &s.requests, "REQ");
    let ticket = named(&mut s.w, &s.tickets, "CSV export breaks");
    for name in ["Dark mode", "Sign-in"] {
        named(&mut s.w, &s.requests, name);
    }
    let moved = move_rows(&mut s.w, &s.tickets, &[ticket], &s.requests, Vec::new());
    let found = |w: &mut Workspace, matches| {
        let filter = Filter {
            field: ids.clone(),
            matches,
        };
        let query = RowQuery {
            filters: vec![filter],
            ..all()
        };
        let rows = w.rows(&s.requests, &query).unwrap().rows;
        rows.into_iter().map(|row| row.id).collect::<Vec<_>>()
    };
    let brought = |typed: &str| Cell::Text(typed.into());
    for typed in ["APP-1", "app-1"] {
        assert_eq!(found(&mut s.w, Match::Is(brought(typed))), moved);
    }
    assert_eq!(found(&mut s.w, Match::IsNot(brought("APP-1"))).len(), 2);
    assert_eq!(found(&mut s.w, Match::Is(brought("REQ-1"))).len(), 1);

    let views = s.w.views(&s.page, 0, 9).unwrap();
    let view = views.into_iter().find(|view| view.block == s.requests);
    let view = view.unwrap();
    let kept = |w: &mut Workspace| {
        let shown = w.view(&s.page, &view.id).unwrap().unwrap();
        shown.tabs[0].clone()
    };
    let filter = Filter {
        field: ids.clone(),
        matches: Match::Is(brought("app-1")),
    };
    let set = Mutation::SetTab {
        page: s.page.clone(),
        view: view.id.clone(),
        tab: kept(&mut s.w).id,
        change: tab_change(|it| it.filters = Some(vec![filter])),
    };
    apply(&mut s.w, set).unwrap();
    let setup = kept(&mut s.w).setup;
    let again = Mutation::AddTableView {
        page: s.page.clone(),
        after: None,
        table: s.requests.clone(),
        title: "Again".into(),
        tabs: vec![setup.clone()],
    };
    let (_, again) = block(&mut s.w, again);
    let copy = Mutation::DuplicateTable {
        page: s.page.clone(),
        after: None,
        table: s.requests.clone(),
        name: "Requests copy".into(),
        tabs: vec![setup],
        id: None,
    };
    block(&mut s.w, copy);
    for view in [&view.id, &again] {
        let tabs = s.w.view(&s.page, view).unwrap().unwrap().tabs;
        let query = RowQuery {
            filters: tabs[0].setup.filters.clone(),
            ..all()
        };
        let query = s.w.on_page(None, &s.requests, query).unwrap();
        assert_eq!(query.filters.len(), 1);
        let rows = s.w.rows(&s.requests, &query).unwrap().rows;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, moved[0]);
    }

    let agent = scribe(&mut s.w, Template::CanEdit);
    let on_view = serde_json::json!({"page": s.page.to_string(), "view": view.id.to_string()});
    let on_table = serde_json::json!({"table": s.requests.to_string()});
    for (command, mut asked) in [("table rows", on_table), ("view rows", on_view)] {
        asked["where"] = serde_json::json!(["ID=APP-1"]);
        let (read, _) = s.w.cli(agent.clone(), command, asked).unwrap();
        assert_eq!(read["count"], 1, "{command}");
    }
}

#[test]
fn a_row_named_twice_is_refused_in_the_offer_and_in_the_move() {
    let mut s = support();
    let row = named(&mut s.w, &s.tickets, "First");
    let twice = [row.clone(), row];
    let offered = s.w.move_offer(&s.tickets, &twice, &s.requests);
    let moved = apply(
        &mut s.w,
        moving(&s.tickets, &twice, &s.requests, Vec::new()),
    );
    assert_eq!(offered.unwrap_err(), Error::NotFound);
    assert_eq!(moved.unwrap_err(), Error::NotFound);
}

struct Told {
    s: Support,
    clients: BlockId,
    client: FieldId,
    acme: RowId,
    ticket: RowId,
    text: FieldId,
    agent: Actor,
}

const WRITES: Allows = Allows {
    read: true,
    comment: true,
    propose: true,
    apply: true,
    approve: false,
    manage: false,
};

fn told(first: bool) -> Told {
    let mut s = support();
    let (clients, _) = table(&mut s.w, &s.page, "Clients");
    let acme = named(&mut s.w, &clients, "Acme");
    let client = match first {
        true => first_field(&mut s.w, &s.tickets, "Client", FieldKind::Link),
        false => field(&mut s.w, &s.tickets, "Client", FieldKind::Link),
    };
    set_field_link(&mut s.w, &s.tickets, &client, &clients);
    let text = field(&mut s.w, &s.requests, "Who", FieldKind::Text);
    let ticket = row(&mut s.w, &s.tickets);
    let held = Cell::Links(vec![acme.clone()]);
    set_cell(&mut s.w, &s.tickets, &ticket, &client, held);
    let agent = scribe(&mut s.w, Template::CanEdit);
    Told {
        s,
        clients,
        client,
        acme,
        ticket,
        text,
        agent,
    }
}

impl Told {
    fn allow(&mut self, tables: &[&BlockId]) {
        let grants = tables.iter().map(|table| Grant {
            target: Target::Table((*table).clone()),
            allows: WRITES,
        });
        let narrow = role(&mut self.s.w, grants.collect(), Vec::new());
        allow_role(&mut self.s.w, narrow);
    }

    fn ask(&mut self, fields: Vec<(FieldId, FieldMove)>) -> Result<(), Error> {
        let (from, to) = (&self.s.tickets, &self.s.requests);
        let mutation = moving(from, from_ref(&self.ticket), to, fields);
        let asked = Request {
            actor: self.agent.clone(),
            origin: Origin::Cli,
            mutation,
        };
        self.s.w.apply(asked).map(drop)
    }
}

#[test]
fn an_agent_cannot_propose_a_move_that_writes_down_names_it_may_not_read() {
    let mut t = told(false);
    let (tickets, requests) = (t.s.tickets.clone(), t.s.requests.clone());
    let clients = t.clients.clone();
    let there = linking(&mut t.s.w, &requests, "Client", &clients);
    several(&mut t.s.w, &requests, &there, false);
    let to = |how: FieldMove, t: &Told| vec![(t.client.clone(), how)];
    let telling = [
        Vec::new(),
        to(FieldMove::Page, &t),
        to(into(&t.text), &t),
        to(into(&there), &t),
    ];
    t.allow(&[&tickets, &requests]);
    for fields in telling.clone() {
        let refused = t.ask(fields.clone()).unwrap_err();
        assert!(matches!(refused, Error::Denied { .. }), "{fields:?}");
    }
    for how in [FieldMove::LeaveOut, FieldMove::Add] {
        let fields = to(how, &t);
        t.ask(fields).unwrap();
    }
    t.allow(&[&tickets, &requests, &clients]);
    for fields in telling {
        t.ask(fields).unwrap();
    }

    let mut t = told(true);
    let (tickets, requests) = (t.s.tickets.clone(), t.s.requests.clone());
    t.allow(&[&tickets, &requests]);
    let refused = t.ask(Vec::new()).unwrap_err();
    assert!(matches!(refused, Error::Denied { .. }));
}

#[test]
fn a_proposed_move_never_tells_a_hidden_moved_row_from_a_deleted_one() {
    let mut answers = Vec::new();
    for moved in [true, false] {
        let mut t = told(false);
        let private = area(&mut t.s.w, "Private");
        let archive = table_in_area(&mut t.s.w, &private, "Archive");
        let (tickets, requests) = (t.s.tickets.clone(), t.s.requests.clone());
        let clients = t.clients.clone();
        t.allow(&[&tickets, &requests, &clients]);
        if moved {
            let gone = from_ref(&t.acme);
            move_rows(&mut t.s.w, &clients, gone, &archive, Vec::new());
        } else {
            let gone = Mutation::RemoveRow {
                block: clients,
                row: t.acme.clone(),
            };
            apply(&mut t.s.w, gone).unwrap();
        }
        let fields = vec![(t.client.clone(), FieldMove::Page)];
        answers.push(t.ask(fields).unwrap_err());
        let fields = vec![(t.client.clone(), FieldMove::LeaveOut)];
        t.ask(fields).unwrap();
    }
    assert_eq!(answers[0], answers[1]);
}

#[test]
fn a_name_that_went_out_of_the_agents_reach_since_stops_the_approval() {
    let mut t = told(false);
    let private = area(&mut t.s.w, "Private");
    let archive = table_in_area(&mut t.s.w, &private, "Archive");
    let (tickets, requests) = (t.s.tickets.clone(), t.s.requests.clone());
    let clients = t.clients.clone();
    t.allow(&[&tickets, &requests, &clients]);
    let fields = vec![(t.client.clone(), FieldMove::Page)];
    t.ask(fields).unwrap();
    let proposal = t.s.w.proposals().unwrap().remove(0).id;
    let gone = from_ref(&t.acme);
    move_rows(&mut t.s.w, &clients, gone, &archive, Vec::new());
    let approved = t.s.w.approve(&owner(), &Permission::Owner, &proposal);
    assert!(approved.is_err());
    assert_eq!(titles(&mut t.s.w, &tickets).len(), 1);
    assert!(t.s.w.search("Acme", Found::Text, 9).unwrap().is_empty());
}
