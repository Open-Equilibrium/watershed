use std::slice::from_ref;

use liquid_core::{
    Actor, Allows, AreaId, BlockId, Cell, Changed, ChartSetup, ChartSource, Copied, CopiedPart,
    Created, Error, FieldId, FieldKind, FieldMove, Filter, Found, Grant, Match, Mutation, Origin,
    PageId, Permission, Place, ProposalId, Request, RoleId, RowId, Since, StaysBehind, Target,
    Template, ValueChange,
};

use crate::common::*;

pub(crate) struct Support {
    pub(crate) w: Workspace,
    pub(crate) area: AreaId,
    pub(crate) page: PageId,
    pub(crate) tickets: BlockId,
    pub(crate) requests: BlockId,
}

pub(crate) fn support() -> Support {
    let (mut w, area, page) = private_page("Support");
    let (tickets, _) = table(&mut w, &page, "Tickets");
    let (requests, _) = table(&mut w, &page, "Requests");
    Support {
        w,
        area,
        page,
        tickets,
        requests,
    }
}

pub(crate) fn title(w: &mut Workspace, table: &BlockId) -> FieldId {
    let database = w.database(table).unwrap().unwrap();
    database.title().unwrap().id.clone()
}

pub(crate) fn named(w: &mut Workspace, table: &BlockId, name: &str) -> RowId {
    let title = title(w, table);
    let added = Mutation::AddRow {
        block: table.clone(),
        place: Place::Last,
        cells: vec![(title, Cell::Text(name.into()))],
    };
    let Created::Row(row) = created(w, added) else {
        panic!("a row")
    };
    row
}

pub(crate) fn give_ids(w: &mut Workspace, table: &BlockId, prefix: &str) -> FieldId {
    let ids = Mutation::AddIdField {
        block: table.clone(),
        place: Place::Last,
        name: "ID".into(),
        prefix: prefix.into(),
        numbers: None,
    };
    let Created::Field(field) = created(w, ids) else {
        panic!("a field")
    };
    field
}

pub(crate) fn linking(w: &mut Workspace, table: &BlockId, name: &str, to: &BlockId) -> FieldId {
    let link = field(w, table, name, FieldKind::Link);
    let target = Mutation::SetFieldLink {
        block: table.clone(),
        field: link.clone(),
        table: Some(to.clone()),
    };
    apply(w, target).unwrap();
    link
}

pub(crate) fn moving(
    from: &BlockId,
    rows: &[RowId],
    to: &BlockId,
    fields: Vec<(FieldId, FieldMove)>,
) -> Mutation {
    Mutation::MoveRows {
        from: from.clone(),
        rows: rows.to_vec(),
        to: to.clone(),
        fields,
        apart: false,
    }
}

pub(crate) fn into(field: &FieldId) -> FieldMove {
    FieldMove::Into {
        field: field.clone(),
        options: Vec::new(),
    }
}

pub(crate) fn move_rows(
    w: &mut Workspace,
    from: &BlockId,
    rows: &[RowId],
    to: &BlockId,
    fields: Vec<(FieldId, FieldMove)>,
) -> Vec<RowId> {
    let Created::Rows(moved) = created(w, moving(from, rows, to, fields)) else {
        panic!("rows")
    };
    moved
}

pub(crate) fn titles(w: &mut Workspace, table: &BlockId) -> Vec<String> {
    let title = title(w, table);
    let rows = w.rows(table, &all()).unwrap().rows;
    rows.iter()
        .map(|row| match row.cell(&title) {
            Some(Cell::Text(text)) => text.clone(),
            _ => String::new(),
        })
        .collect()
}

fn shown_id(w: &mut Workspace, table: &BlockId, row: &RowId) -> Option<String> {
    let rows = w.rows(table, &all()).unwrap().rows;
    let row = rows.into_iter().find(|known| known.id == *row)?;
    row.cells.into_iter().find_map(|(_, cell)| match cell {
        Cell::Id(id) => Some(id.to_string()),
        _ => None,
    })
}

#[test]
fn a_moved_row_keeps_its_page_comments_and_values() {
    let mut s = support();
    let points = field(&mut s.w, &s.tickets, "Points", FieldKind::Number);
    let weight = field(&mut s.w, &s.requests, "Weight", FieldKind::Number);
    let row = named(&mut s.w, &s.tickets, "CSV export breaks");
    set_cell(&mut s.w, &s.tickets, &row, &points, Cell::Number(5.0));
    let page = s.w.row_page(&s.tickets, &row).unwrap();
    section(&mut s.w, &page, None, "Fields with commas break.");
    let said = Mutation::AddComment {
        page: page.clone(),
        text: "Seen it too.".into(),
        answers: None,
        id: None,
    };
    apply(&mut s.w, said).unwrap();

    let fields = vec![(points, into(&weight))];
    let moved = move_rows(&mut s.w, &s.tickets, from_ref(&row), &s.requests, fields);

    let mut w = Workspace::open(s.w.into_store()).unwrap();
    assert!(titles(&mut w, &s.tickets).is_empty());
    assert_eq!(titles(&mut w, &s.requests), ["CSV export breaks"]);
    let rows = w.rows(&s.requests, &all()).unwrap().rows;
    assert_eq!(rows[0].cell(&weight), Some(&Cell::Number(5.0)));
    assert!(rows[0].page);
    assert_eq!(rows[0].comments, 1);
    assert_eq!(w.row_page(&s.requests, &moved[0]).unwrap(), page);
    let place = (s.requests.clone(), moved[0].clone());
    assert_eq!(w.row_of(&page).unwrap(), Some(place));
    assert_eq!(texts(&mut w, &page), [["Fields with commas break."]]);
    assert_eq!(w.comments(&page).unwrap().len(), 1);
    assert_eq!(w.row_place(&page).unwrap().unwrap().area, s.area);
}

#[test]
fn what_has_no_field_in_the_target_is_written_into_the_page() {
    let mut s = support();
    let points = field(&mut s.w, &s.tickets, "Points", FieldKind::Number);
    let status = field(&mut s.w, &s.tickets, "Status", FieldKind::Select);
    let secret = field(&mut s.w, &s.tickets, "Internal", FieldKind::Text);
    let due = field(&mut s.w, &s.tickets, "Due", FieldKind::Date);
    let doing = option(&mut s.w, &s.tickets, &status, "In progress");
    let row = named(&mut s.w, &s.tickets, "CSV export breaks");
    let cells = [
        (&points, Cell::Number(5.0)),
        (&status, Cell::Select(doing)),
        (&secret, Cell::Text("Do not tell".into())),
        (&due, Cell::Date("2027-01-15".into())),
    ];
    for (field, cell) in cells {
        set_cell(&mut s.w, &s.tickets, &row, field, cell);
    }
    let page = s.w.row_page(&s.tickets, &row).unwrap();
    section(&mut s.w, &page, None, "Steps");

    let fields = vec![
        (points, FieldMove::Page),
        (secret, FieldMove::LeaveOut),
        (due, FieldMove::Add),
    ];
    let moved = move_rows(&mut s.w, &s.tickets, &[row], &s.requests, fields);

    assert_eq!(
        texts(&mut s.w, &page),
        [vec!["Points: 5", "Status: In progress"], vec!["Steps"]]
    );
    let database = s.w.database(&s.requests).unwrap().unwrap();
    let added = database.fields.iter().find(|field| field.name == "Due");
    let added = added.unwrap().id.clone();
    let rows = s.w.rows(&s.requests, &all()).unwrap().rows;
    assert_eq!(rows[0].id, moved[0]);
    assert_eq!(rows[0].cell(&added), Some(&Cell::Date("2027-01-15".into())));
    assert_eq!(s.w.search("Do not tell", Found::Row, 10).unwrap().len(), 0);
}

#[test]
fn an_open_page_hears_that_its_row_brought_what_has_no_field() {
    let mut s = support();
    let mood = field(&mut s.w, &s.tickets, "Mood", FieldKind::Text);
    let row = named(&mut s.w, &s.tickets, "Export");
    set_cell(&mut s.w, &s.tickets, &row, &mood, Cell::Text("grim".into()));
    let page = s.w.row_page(&s.tickets, &row).unwrap();
    let gone = moving(&s.tickets, &[row], &s.requests, Vec::new());
    let moved = apply(&mut s.w, gone).unwrap();
    assert_eq!(s.w.views(&page, 0, 9).unwrap().len(), 1);
    assert!(moved.changed.contains(&Changed::Views(page)));
}

#[test]
fn an_open_page_hears_that_a_chart_on_it_counts_for_another_table() {
    let mut s = support();
    let deals = table_in_area(&mut s.w, &s.area, "Deals");
    let request = field(&mut s.w, &deals, "Request", FieldKind::Link);
    let link = Mutation::SetFieldLink {
        block: deals.clone(),
        field: request.clone(),
        table: Some(s.requests.clone()),
    };
    apply(&mut s.w, link).unwrap();
    let row = named(&mut s.w, &s.tickets, "Export");
    let page = s.w.row_page(&s.tickets, &row).unwrap();
    let block = chart_block(&mut s.w, &page);
    let set = Mutation::SetChart {
        page: page.clone(),
        block: block.clone(),
        setup: ChartSetup {
            source: Some(ChartSource::Table(deals)),
            filters: vec![Filter {
                field: request,
                matches: Match::ThisRow,
            }],
            ..ChartSetup::default()
        },
    };
    apply(&mut s.w, set).unwrap();
    let gone = moving(&s.tickets, &[row], &s.requests, Vec::new());
    let moved = apply(&mut s.w, gone).unwrap();
    let back = s.w.revert(&owner(), &[moved.action]).unwrap();
    for changed in [moved.changed, back.changed] {
        assert!(changed.contains(&Changed::Block(page.clone(), block.clone())));
    }
}

#[test]
fn a_moved_row_keeps_its_id_and_is_found_by_it() {
    let mut s = support();
    let row = named(&mut s.w, &s.tickets, "CSV export breaks");
    named(&mut s.w, &s.requests, "Dark mode");
    give_ids(&mut s.w, &s.tickets, "APP");
    let ids = give_ids(&mut s.w, &s.requests, "REQ");

    let moved = move_rows(&mut s.w, &s.tickets, &[row], &s.requests, Vec::new());

    let next = named(&mut s.w, &s.requests, "Light mode");
    let mut w = Workspace::open(s.w.into_store()).unwrap();
    let place = (s.requests.clone(), moved[0].clone());
    assert_eq!(shown_id(&mut w, &s.requests, &moved[0]).unwrap(), "APP-1");
    assert_eq!(shown_id(&mut w, &s.requests, &next).unwrap(), "REQ-2");
    assert_eq!(w.rows_with_id("APP-1").unwrap(), [place]);
    assert_eq!(w.rows_with_id("REQ-1").unwrap().len(), 1);
    let mut query = all();
    query.filters.push(liquid_core::Filter {
        field: ids,
        matches: liquid_core::Match::Is(Cell::Text("REQ-1".into())),
    });
    assert_eq!(w.rows(&s.requests, &query).unwrap().count, 1);

    let gone = Mutation::DeleteTable {
        block: s.tickets.clone(),
    };
    apply(&mut w, gone).unwrap();
    let target = liquid_core::Purge::Table(s.tickets.clone());
    w.purge(&owner(), &target).unwrap();
    let (other, _) = table(&mut w, &s.page, "Apps");
    let taken = Mutation::AddIdField {
        block: other,
        place: Place::Last,
        name: "ID".into(),
        prefix: "APP".into(),
        numbers: None,
    };
    assert!(matches!(apply(&mut w, taken), Err(Error::Refused(_))));
}

#[test]
fn links_to_a_moved_row_show_where_it_is_now() {
    let mut s = support();
    let (epics, _) = table(&mut s.w, &s.page, "Epics");
    let link = linking(&mut s.w, &epics, "Tickets", &s.tickets);
    let row = named(&mut s.w, &s.tickets, "CSV export breaks");
    let epic = named(&mut s.w, &epics, "Import and export");
    let linked = Cell::Links(vec![row.clone()]);
    set_cell(&mut s.w, &epics, &epic, &link, linked);

    let moved = move_rows(&mut s.w, &s.tickets, &[row], &s.requests, Vec::new());
    let first = title(&mut s.w, &s.requests);
    let renamed = Cell::Text("Commas break the export".into());
    set_cell(&mut s.w, &s.requests, &moved[0], &first, renamed);

    let rows = s.w.rows(&epics, &all()).unwrap().rows;
    let shown = &rows[0].links[0].1;
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].name, "Commas break the export");
    assert_eq!(shown[0].moved.as_ref(), Some(&s.requests));
    let hits = s.w.search("Commas break", Found::Row, 10).unwrap();
    assert_eq!(hits.len(), 2);
}

#[test]
fn a_link_to_a_moved_row_still_groups_and_counts_as_a_value() {
    let mut s = support();
    let (epics, _) = table(&mut s.w, &s.page, "Epics");
    let link = linking(&mut s.w, &epics, "Ticket", &s.tickets);
    let stays = named(&mut s.w, &s.tickets, "Import breaks");
    let goes = named(&mut s.w, &s.tickets, "CSV export breaks");
    for ticket in [&goes, &stays] {
        let epic = named(&mut s.w, &epics, "Import and export");
        let linked = Cell::Links(vec![ticket.clone()]);
        set_cell(&mut s.w, &epics, &epic, &link, linked);
    }
    named(&mut s.w, &epics, "Billing");
    let shown = |w: &mut Workspace| {
        let groups = w.groups(&epics, &all(), &link).unwrap().groups;
        let groups: Vec<_> = groups
            .iter()
            .map(|group| {
                let name = group.linked.as_ref().map(|linked| linked.name.clone());
                (name.unwrap_or_default(), group.count)
            })
            .collect();
        let mut filled = all();
        filled.filters.push(liquid_core::Filter {
            field: link.clone(),
            matches: liquid_core::Match::NotEmpty,
        });
        (groups, w.rows(&epics, &filled).unwrap().count)
    };
    let names = ["", "Import breaks", "CSV export breaks"];
    let groups: Vec<_> = names.map(|name| (name.to_owned(), 1)).into();
    assert_eq!(shown(&mut s.w), (groups.clone(), 2));

    let moved = move_rows(&mut s.w, &s.tickets, &[goes], &s.requests, Vec::new());
    assert_eq!(shown(&mut s.w), (groups.clone(), 2));

    let gone = Mutation::RemoveRows {
        block: s.requests.clone(),
        rows: moved,
    };
    apply(&mut s.w, gone).unwrap();
    assert_eq!(
        shown(&mut s.w),
        (vec![(String::new(), 2), groups[1].clone()], 1)
    );
}

#[test]
fn a_row_moved_on_and_back_is_one_row_with_one_page() {
    let mut s = support();
    let (ideas, _) = table(&mut s.w, &s.page, "Ideas");
    let points = field(&mut s.w, &s.tickets, "Points", FieldKind::Number);
    let row = named(&mut s.w, &s.tickets, "CSV export breaks");
    set_cell(&mut s.w, &s.tickets, &row, &points, Cell::Number(5.0));
    give_ids(&mut s.w, &s.tickets, "APP");
    let page = s.w.row_page(&s.tickets, &row).unwrap();
    let leave = vec![(points.clone(), FieldMove::LeaveOut)];

    let there = move_rows(&mut s.w, &s.tickets, from_ref(&row), &s.requests, leave);
    let on = move_rows(&mut s.w, &s.requests, &there, &ideas, Vec::new());
    let place = (ideas.clone(), on[0].clone());
    assert_eq!(s.w.row_of(&page).unwrap(), Some(place.clone()));
    assert_eq!(s.w.rows_with_id("APP-1").unwrap(), [place]);
    let back = move_rows(&mut s.w, &ideas, &on, &s.tickets, Vec::new());

    assert_eq!(back, from_ref(&row));
    assert_eq!(shown_id(&mut s.w, &s.tickets, &row).unwrap(), "APP-1");
    let rows = s.w.rows(&s.tickets, &all()).unwrap().rows;
    assert_eq!(rows[0].cell(&points), Some(&Cell::Number(5.0)));
    assert!(titles(&mut s.w, &s.requests).is_empty());
    assert!(titles(&mut s.w, &ideas).is_empty());
    let place = (s.tickets.clone(), row.clone());
    assert_eq!(s.w.row_of(&page).unwrap(), Some(place));
    assert_eq!(s.w.row_page(&s.tickets, &row).unwrap(), page);
}

#[test]
fn a_value_unknown_on_the_way_back_empties_the_old_one_and_stands_in_the_page() {
    let mut s = support();
    let old = field(&mut s.w, &s.tickets, "Status", FieldKind::Select);
    let new = field(&mut s.w, &s.requests, "Status", FieldKind::Select);
    let open = option(&mut s.w, &s.tickets, &old, "Open");
    option(&mut s.w, &s.requests, &new, "Open");
    let done = option(&mut s.w, &s.requests, &new, "Done");
    let row = named(&mut s.w, &s.tickets, "CSV export breaks");
    set_cell(&mut s.w, &s.tickets, &row, &old, Cell::Select(open));
    let fields = vec![(old.clone(), into(&new))];
    let there = move_rows(&mut s.w, &s.tickets, from_ref(&row), &s.requests, fields);
    set_cell(&mut s.w, &s.requests, &there[0], &new, Cell::Select(done));

    let fields = vec![(new, into(&old))];
    let back = move_rows(&mut s.w, &s.requests, &there, &s.tickets, fields);
    let rows = s.w.rows(&s.tickets, &all()).unwrap().rows;
    assert_eq!(rows[0].cell(&old), None);
    let page = s.w.row_page(&s.tickets, &back[0]).unwrap();
    assert_eq!(texts(&mut s.w, &page), [["Status: Done"]]);
}

#[test]
fn deleting_the_old_table_for_good_keeps_a_moved_row_whole() {
    let mut s = support();
    let row = named(&mut s.w, &s.tickets, "CSV export breaks");
    let page = s.w.row_page(&s.tickets, &row).unwrap();
    section(&mut s.w, &page, None, "Steps");
    move_rows(&mut s.w, &s.tickets, &[row], &s.requests, Vec::new());

    let kept = liquid_core::Purge::Table(s.tickets.clone());
    s.w.purge(&owner(), &kept).unwrap();
    assert_eq!(texts(&mut s.w, &page), [["Steps"]]);
    let gone = Mutation::DeleteTable {
        block: s.tickets.clone(),
    };
    apply(&mut s.w, gone).unwrap();
    s.w.purge(&owner(), &kept).unwrap();

    let mut w = Workspace::open(s.w.into_store()).unwrap();
    assert_eq!(texts(&mut w, &page), [["Steps"]]);
    let (table, _) = w.row_of(&page).unwrap().unwrap();
    assert_eq!(table, s.requests);
}

pub(crate) fn undone(w: &mut Workspace) {
    w.undo(&owner()).unwrap().unwrap();
}

fn moved_with_fields(s: &mut Support) -> (RowId, RowId, FieldId, FieldId, PageId) {
    let points = field(&mut s.w, &s.tickets, "Points", FieldKind::Number);
    let weight = field(&mut s.w, &s.requests, "Weight", FieldKind::Number);
    let notes = field(&mut s.w, &s.tickets, "Notes", FieldKind::Text);
    let row = named(&mut s.w, &s.tickets, "CSV export breaks");
    let cells = [
        (&points, Cell::Number(5.0)),
        (&notes, Cell::Text("Q3".into())),
    ];
    for (field, cell) in cells {
        set_cell(&mut s.w, &s.tickets, &row, field, cell);
    }
    give_ids(&mut s.w, &s.tickets, "APP");
    let page = s.w.row_page(&s.tickets, &row).unwrap();
    section(&mut s.w, &page, None, "Steps");
    let fields = vec![(points.clone(), into(&weight)), (notes, FieldMove::Page)];
    let moved = move_rows(&mut s.w, &s.tickets, from_ref(&row), &s.requests, fields);
    (row, moved[0].clone(), points, weight, page)
}

#[test]
fn undo_takes_a_move_back_whole_and_redo_moves_again() {
    let mut s = support();
    let (row, moved, points, weight, page) = moved_with_fields(&mut s);
    assert_eq!(texts(&mut s.w, &page), [vec!["Notes: Q3"], vec!["Steps"]]);

    undone(&mut s.w);
    assert!(titles(&mut s.w, &s.requests).is_empty());
    let rows = s.w.rows(&s.tickets, &all()).unwrap().rows;
    assert_eq!((&rows[0].id, rows.len()), (&row, 1));
    assert_eq!(rows[0].cell(&points), Some(&Cell::Number(5.0)));
    assert!(rows[0].page);
    assert_eq!(texts(&mut s.w, &page), [["Steps"]]);
    let place = (s.tickets.clone(), row.clone());
    assert_eq!(s.w.row_of(&page).unwrap(), Some(place.clone()));
    assert_eq!(s.w.rows_with_id("APP-1").unwrap(), [place]);

    s.w.redo(&owner()).unwrap().unwrap();
    let mut w = Workspace::open(s.w.into_store()).unwrap();
    assert!(titles(&mut w, &s.tickets).is_empty());
    let rows = w.rows(&s.requests, &all()).unwrap().rows;
    assert_eq!((&rows[0].id, rows.len()), (&moved, 1));
    assert_eq!(rows[0].cell(&weight), Some(&Cell::Number(5.0)));
    assert_eq!(texts(&mut w, &page), [vec!["Notes: Q3"], vec!["Steps"]]);
    let place = (s.requests.clone(), moved);
    assert_eq!(w.rows_with_id("APP-1").unwrap(), [place]);
}

#[test]
fn a_moved_row_and_one_that_returns_have_one_certain_place() {
    for _ in 0..8 {
        let mut s = support();
        let above = named(&mut s.w, &s.tickets, "Above");
        let moving = named(&mut s.w, &s.tickets, "Moving");
        named(&mut s.w, &s.tickets, "Below");
        let last = named(&mut s.w, &s.requests, "Deleted");
        let delete = Mutation::RemoveRow {
            block: s.requests.clone(),
            row: last,
        };
        let deleted = apply(&mut s.w, delete).unwrap().action;
        let moved = move_rows(&mut s.w, &s.tickets, &[moving], &s.requests, Vec::new());
        let gone = s.w.history(None, 1).unwrap()[0].id.clone();
        let add = Mutation::AddRow {
            block: s.tickets.clone(),
            place: Place::After(above),
            cells: vec![(title(&mut s.w, &s.tickets), Cell::Text("Added".into()))],
        };
        apply(&mut s.w, add).unwrap();
        s.w.revert(&owner(), &[deleted]).unwrap();
        assert_eq!(titles(&mut s.w, &s.requests)[0], "Deleted");
        s.w.revert(&owner(), from_ref(&gone)).unwrap();
        let shown = titles(&mut s.w, &s.tickets);
        assert_eq!(shown, ["Above", "Added", "Moving", "Below"]);
        s.w.undo(&owner()).unwrap().unwrap();
        move_rows(&mut s.w, &s.requests, &moved, &s.tickets, Vec::new());
        let shown = titles(&mut s.w, &s.tickets);
        assert_eq!(shown, ["Above", "Added", "Below", "Moving"]);
    }
}

#[test]
fn undo_of_a_move_refuses_once_the_row_changed_there_and_offers_the_way_back() {
    let mut s = support();
    let (_, moved, _, weight, page) = moved_with_fields(&mut s);
    let move_action = s.w.history(None, 1).unwrap()[0].id.clone();
    set_cell(&mut s.w, &s.requests, &moved, &weight, Cell::Number(8.0));
    section(&mut s.w, &page, None, "Later text");

    let refused = s.w.revert(&owner(), &[move_action]).unwrap_err();
    let Error::MovedSince(since) = refused else {
        panic!("{refused:?}")
    };
    let field = "Weight".to_owned();
    assert_eq!(since.since, Since::Changed { field });
    assert_eq!(since.by, Some(owner()));
    assert_eq!(since.table, "Requests");
    let back = since.back.unwrap();
    assert_eq!((&back.from, &back.to), (&s.requests, &s.tickets));
    assert_eq!(back.rows, [moved]);
    assert_eq!(titles(&mut s.w, &s.requests), ["CSV export breaks"]);
}

#[test]
fn undo_of_a_move_refuses_for_a_row_deleted_or_moved_on() {
    let mut s = support();
    let (ideas, _) = table(&mut s.w, &s.page, "Ideas");
    let (_, moved, ..) = moved_with_fields(&mut s);
    let first = s.w.history(None, 1).unwrap()[0].id.clone();
    let on = move_rows(&mut s.w, &s.requests, &[moved], &ideas, Vec::new());
    let second = s.w.history(None, 1).unwrap()[0].id.clone();
    let since = |w: &mut Workspace, id| match w.revert(&owner(), &[id]).unwrap_err() {
        Error::MovedSince(since) => since.since,
        other => panic!("{other:?}"),
    };
    let table = "Ideas".to_owned();
    assert_eq!(since(&mut s.w, first.clone()), Since::MovedOn { table });
    let deleted = Mutation::RemoveRow {
        block: ideas.clone(),
        row: on[0].clone(),
    };
    apply(&mut s.w, deleted).unwrap();
    assert_eq!(since(&mut s.w, second.clone()), Since::Deleted);
    undone(&mut s.w);
    s.w.revert(&owner(), &[second, first]).unwrap();
    assert_eq!(titles(&mut s.w, &s.tickets), ["CSV export breaks"]);
}

#[test]
fn undoing_what_came_before_a_move_never_brings_the_row_back_twice() {
    let mut s = support();
    let row = named(&mut s.w, &s.tickets, "CSV export breaks");
    undone(&mut s.w);
    let removal = s.w.history(None, 1).unwrap()[0].id.clone();
    s.w.redo(&owner()).unwrap().unwrap();
    move_rows(&mut s.w, &s.tickets, &[row], &s.requests, Vec::new());
    let refused = s.w.revert(&owner(), &[removal]);
    assert!(matches!(refused, Err(Error::NoChange | Error::Conflict)));
    assert!(titles(&mut s.w, &s.tickets).is_empty());
    assert_eq!(titles(&mut s.w, &s.requests), ["CSV export breaks"]);
}

#[test]
fn a_restored_page_leaves_moved_rows_where_they_are_now() {
    let mut s = support();
    let second = page(&mut s.w, &s.area, "Second");
    let (ideas, _) = table(&mut s.w, &second, "Ideas");
    let stays = named(&mut s.w, &s.tickets, "Stays");
    let row = named(&mut s.w, &s.tickets, "Goes");
    let before = s.w.versions(&s.page).unwrap()[0].after.clone();
    let there = move_rows(&mut s.w, &s.tickets, &[row], &ideas, Vec::new());
    let page = s.w.row_page(&ideas, &there[0]).unwrap();
    let new = named(&mut s.w, &ideas, "Comes");
    move_rows(&mut s.w, &ideas, &[new], &s.tickets, Vec::new());
    let first = title(&mut s.w, &s.tickets);
    set_cell(
        &mut s.w,
        &s.tickets,
        &stays,
        &first,
        Cell::Text("Renamed".into()),
    );

    s.w.restore(&owner(), &s.page, &before).unwrap();

    let mut w = Workspace::open(s.w.into_store()).unwrap();
    assert_eq!(titles(&mut w, &s.tickets), ["Stays", "Comes"]);
    assert_eq!(titles(&mut w, &ideas), ["Goes"]);
    let place = (ideas, there[0].clone());
    assert_eq!(w.row_of(&page).unwrap(), Some(place));
}

#[test]
fn versions_from_before_the_move_are_listed_and_give_their_values_back() {
    let mut s = support();
    let (row, moved, points, weight, page) = moved_with_fields(&mut s);
    let versions = s.w.versions(&page).unwrap();
    let moves = s.w.history(None, 1).unwrap()[0].id.clone();
    assert!(versions.iter().any(|version| version.after == moves));
    undone(&mut s.w);
    set_cell(&mut s.w, &s.tickets, &row, &points, Cell::Number(3.0));
    let then = s.w.history(None, 1).unwrap()[0].id.clone();
    set_cell(&mut s.w, &s.tickets, &row, &points, Cell::Number(8.0));
    let fields = vec![(points, into(&weight))];
    let again = move_rows(&mut s.w, &s.tickets, &[row], &s.requests, fields);
    assert_ne!(again, [moved]);

    assert!(s.w.row_version(&page, &then).unwrap().fields);
    let mut past = s.w.preview(&page, &then).unwrap();
    let (table, _) = past.row_of(&page).unwrap().unwrap();
    assert_eq!(table, s.tickets);
    s.w.restore_fields(&owner(), &page, &then).unwrap();
    let rows = s.w.rows(&s.requests, &all()).unwrap().rows;
    assert_eq!(rows[0].cell(&weight), Some(&Cell::Number(3.0)));
}

#[test]
fn deleting_a_moved_row_for_good_takes_its_page_from_everywhere() {
    let mut s = support();
    let (_, moved, _, _, page) = moved_with_fields(&mut s);
    let gone = Mutation::RemoveRow {
        block: s.requests.clone(),
        row: moved,
    };
    apply(&mut s.w, gone).unwrap();
    let stays = StaysBehind {
        table: Some("Tickets".into()),
        rows: 1,
    };
    assert_eq!(s.w.stays_behind(&s.requests).unwrap(), [stays]);
    assert!(s.w.stays_behind(&s.tickets).unwrap().is_empty());
    let source = liquid_core::Purge::Table(s.tickets.clone());
    s.w.purge(&owner(), &source).unwrap();
    undone(&mut s.w);
    assert_eq!(titles(&mut s.w, &s.requests), ["CSV export breaks"]);
    assert_eq!(texts(&mut s.w, &page).len(), 2);
}

struct Asked {
    s: Support,
    row: RowId,
    points: FieldId,
    weight: FieldId,
    secret: FieldId,
}

fn asked() -> Asked {
    let mut s = support();
    let points = field(&mut s.w, &s.tickets, "Points", FieldKind::Number);
    let secret = field(&mut s.w, &s.tickets, "Internal", FieldKind::Text);
    let weight = field(&mut s.w, &s.requests, "Weight", FieldKind::Number);
    let row = named(&mut s.w, &s.tickets, "CSV export breaks");
    set_cell(&mut s.w, &s.tickets, &row, &points, Cell::Number(5.0));
    give_ids(&mut s.w, &s.tickets, "APP");
    Asked {
        s,
        row,
        points,
        weight,
        secret,
    }
}

impl Asked {
    fn ask(&mut self, actor: &Actor) -> Result<ProposalId, Error> {
        let fields = vec![
            (self.points.clone(), into(&self.weight)),
            (self.secret.clone(), FieldMove::LeaveOut),
        ];
        let (from, to) = (&self.s.tickets, &self.s.requests);
        let applied = self.s.w.apply(Request {
            actor: actor.clone(),
            origin: Origin::Cli,
            mutation: moving(from, std::slice::from_ref(&self.row), to, fields),
        })?;
        let Some(Created::Proposal(proposal)) = applied.created else {
            panic!("a proposal")
        };
        Ok(proposal)
    }

    fn allows(&mut self, on: &[(&BlockId, Allows)]) -> RoleId {
        let grants = on.iter().map(|(table, allows)| Grant {
            target: Target::Table((*table).clone()),
            allows: *allows,
        });
        role(&mut self.s.w, grants.collect(), Vec::new())
    }
}

#[test]
fn an_agent_only_proposes_a_move_and_it_takes_the_values_of_the_approval() {
    let mut a = asked();
    let agent = scribe(&mut a.s.w, Template::CanManage);
    let proposal = a.ask(&agent).unwrap();
    assert_eq!(titles(&mut a.s.w, &a.s.requests), Vec::<String>::new());
    let described = a.s.w.proposals().unwrap().remove(0).description;
    assert_eq!(
        described,
        "Moved APP-1 from “Tickets” to “Requests” — 1 field matched, left out: “Internal” \
         (“Points” → “Weight”)"
    );
    let points = a.points.clone();
    set_cell(&mut a.s.w, &a.s.tickets, &a.row, &points, Cell::Number(8.0));
    a.s.w
        .approve(&owner(), &Permission::Owner, &proposal)
        .unwrap();
    let rows = a.s.w.rows(&a.s.requests, &all()).unwrap().rows;
    assert_eq!(rows[0].cell(&a.weight), Some(&Cell::Number(8.0)));
}

#[test]
fn a_proposed_move_lapses_with_a_field_it_was_to_fill() {
    let mut a = asked();
    let agent = scribe(&mut a.s.w, Template::CanManage);
    let proposal = a.ask(&agent).unwrap();
    let gone = Mutation::RemoveField {
        block: a.s.requests.clone(),
        field: a.weight.clone(),
    };
    apply(&mut a.s.w, gone).unwrap();
    let refused = a.s.w.approve(&owner(), &Permission::Owner, &proposal);
    let reason = "A row, field or Table of this move no longer exists.";
    assert_eq!(refused.unwrap_err(), Error::Refused(reason.into()));
    assert_eq!(titles(&mut a.s.w, &a.s.tickets), ["CSV export breaks"]);
    a.s.w.deny(&owner(), &Permission::Owner, &proposal).unwrap();
    assert!(a.s.w.proposals().unwrap().is_empty());
}

#[test]
fn a_move_needs_the_rights_on_both_tables() {
    let mut a = asked();
    let reads = Allows {
        read: true,
        ..Allows::default()
    };
    let writes = Allows {
        apply: true,
        ..reads
    };
    let (tickets, requests) = (a.s.tickets.clone(), a.s.requests.clone());
    let agent = scribe(&mut a.s.w, Template::CanManage);
    for (source, target) in [(&writes, &reads), (&reads, &writes)] {
        let narrow = a.allows(&[(&tickets, *source), (&requests, *target)]);
        allow_role(&mut a.s.w, narrow);
        let refused = a.ask(&agent).unwrap_err();
        assert!(matches!(refused, Error::Denied { .. }), "{refused:?}");
    }
    let both = a.allows(&[(&tickets, writes), (&requests, writes)]);
    allow_role(&mut a.s.w, both);
    let proposal = a.ask(&agent).unwrap();

    let approves = Allows {
        approve: true,
        ..writes
    };
    for (source, target) in [(&approves, &writes), (&writes, &approves)] {
        let narrow = a.allows(&[(&tickets, *source), (&requests, *target)]);
        let by = Permission::Role(narrow);
        let refused = a.s.w.approve(&owner(), &by, &proposal).unwrap_err();
        assert!(matches!(refused, Error::Denied { .. }), "{refused:?}");
    }
}

pub(crate) fn product() -> (Support, PageId, BlockId) {
    let mut s = support();
    let other = area(&mut s.w, "Product");
    let board = page(&mut s.w, &other, "Board");
    let (plans, _) = table(&mut s.w, &board, "Plans");
    (s, board, plans)
}

pub(crate) fn comment(
    w: &mut Workspace,
    page: &PageId,
    text: &str,
) -> Result<liquid_core::Applied, Error> {
    let said = Mutation::AddComment {
        page: page.clone(),
        text: text.into(),
        answers: None,
        id: None,
    };
    apply(w, said)
}

pub(crate) fn move_apart(w: &mut Workspace, from: &BlockId, row: &RowId, to: &BlockId) -> RowId {
    let mut without = moving(from, std::slice::from_ref(row), to, Vec::new());
    if let Mutation::MoveRows { apart, .. } = &mut without {
        *apart = true;
    }
    let Created::Rows(mut moved) = created(w, without) else {
        panic!("rows")
    };
    moved.remove(0)
}

#[test]
fn without_its_history_a_row_starts_anew_and_the_old_page_stays_closed() {
    let (mut s, _, plans) = product();
    let points = field(&mut s.w, &s.tickets, "Points", FieldKind::Number);
    let row = named(&mut s.w, &s.tickets, "CSV export breaks");
    let agent = scribe(&mut s.w, Template::CanManage);
    let first = Mutation::SetCell {
        block: s.tickets.clone(),
        row: row.clone(),
        field: points.clone(),
        value: Cell::Number(3.0),
    };
    let first = Request {
        actor: agent,
        origin: Origin::Cli,
        mutation: first,
    };
    s.w.apply(first).unwrap();
    set_cell(&mut s.w, &s.tickets, &row, &points, Cell::Number(5.0));
    let old = s.w.row_page(&s.tickets, &row).unwrap();
    section(&mut s.w, &old, None, "Steps");
    comment(&mut s.w, &old, "Not for everyone").unwrap();

    let moved = move_apart(&mut s.w, &s.tickets, &row, &plans);

    let mut w = Workspace::open(s.w.into_store()).unwrap();
    let new = w.row_page(&plans, &moved).unwrap();
    assert_ne!(new, old);
    assert_eq!(texts(&mut w, &new), [vec!["Points: 5"], vec!["Steps"]]);
    assert!(w.comments(&new).unwrap().is_empty());
    assert_eq!(w.versions(&new).unwrap().len(), 1);
    assert_eq!(w.earlier_page(&new).unwrap().unwrap().page, old);

    let place = w.row_place(&old).unwrap().unwrap();
    assert_eq!((&place.area, &place.table), (&s.area, &s.tickets));
    assert_eq!(place.moved_to, Some((plans.clone(), moved.clone())));
    assert_eq!(texts(&mut w, &old), [["Steps"]]);
    assert_eq!(w.comments(&old).unwrap().len(), 1);
    assert!(w.versions(&old).unwrap().len() > 1);
    let refused = comment(&mut w, &old, "Late").unwrap_err();
    assert!(matches!(refused, Error::Refused(_)), "{refused:?}");
    let said = w.search("Not for everyone", Found::Comment, 10).unwrap();
    assert!(said.is_empty());
}

#[test]
fn undo_without_history_refuses_once_the_new_page_changed() {
    let (mut s, _, plans) = product();
    let row = named(&mut s.w, &s.tickets, "CSV export breaks");
    let old = s.w.row_page(&s.tickets, &row).unwrap();
    section(&mut s.w, &old, None, "Steps");
    let moved = move_apart(&mut s.w, &s.tickets, &row, &plans);
    let moves = s.w.history(None, 1).unwrap()[0].id.clone();
    undone(&mut s.w);
    assert_eq!(s.w.row_place(&old).unwrap().unwrap().moved_to, None);
    comment(&mut s.w, &old, "Open again").unwrap();
    undone(&mut s.w);
    s.w.redo(&owner()).unwrap().unwrap();
    undone(&mut s.w);
    let again = move_apart(&mut s.w, &s.tickets, &row, &plans);
    assert_ne!(again, moved);
    let last = s.w.history(None, 1).unwrap()[0].id.clone();
    let new = s.w.row_page(&plans, &again).unwrap();
    comment(&mut s.w, &new, "Seen in Product").unwrap();
    let refused = s.w.revert(&owner(), &[last]).unwrap_err();
    let Error::MovedSince(since) = refused else {
        panic!("{refused:?}")
    };
    assert_eq!(since.since, Since::PageChanged);
    let back = since.back.unwrap();
    let home = move_rows(&mut s.w, &back.from, &back.rows, &back.to, Vec::new());
    assert_ne!(home, [row]);
    assert_eq!(s.w.row_page(&s.tickets, &home[0]).unwrap(), new);
    assert_eq!(titles(&mut s.w, &s.tickets), ["CSV export breaks"]);
    assert_ne!(moves, s.w.history(None, 1).unwrap()[0].id);
}

#[test]
fn the_closed_page_goes_for_good_with_its_table_and_with_its_row() {
    for whole in [true, false] {
        let (mut s, _, plans) = product();
        let row = named(&mut s.w, &s.tickets, "CSV export breaks");
        let old = s.w.row_page(&s.tickets, &row).unwrap();
        section(&mut s.w, &old, None, "Steps");
        comment(&mut s.w, &old, "Internal words").unwrap();
        let moved = move_apart(&mut s.w, &s.tickets, &row, &plans);
        let new = s.w.row_page(&plans, &moved).unwrap();
        let source = liquid_core::Purge::Table(s.tickets.clone());
        s.w.purge(&owner(), &source).unwrap();
        assert_eq!(texts(&mut s.w, &old), [["Steps"]]);
        let gone = match whole {
            true => Mutation::DeleteTable {
                block: s.tickets.clone(),
            },
            false => Mutation::RemoveRow {
                block: plans.clone(),
                row: moved,
            },
        };
        apply(&mut s.w, gone).unwrap();
        s.w.purge(&owner(), &source).unwrap();
        let store = s.w.into_store();
        let mut w = Workspace::open(store).unwrap();
        assert!(w.comments(&old).is_err());
        assert_eq!(w.row_place(&old).unwrap(), None);
        if whole {
            assert_eq!(texts(&mut w, &new), [["Steps"]]);
        }
    }
}

#[test]
fn a_closed_page_outlives_the_table_its_row_began_in() {
    let (mut s, _, plans) = product();
    let row = named(&mut s.w, &s.tickets, "CSV export breaks");
    let old = s.w.row_page(&s.tickets, &row).unwrap();
    section(&mut s.w, &old, None, "Steps");
    comment(&mut s.w, &old, "Internal words").unwrap();
    let there = move_rows(&mut s.w, &s.tickets, &[row], &s.requests, Vec::new());
    let moved = move_apart(&mut s.w, &s.requests, &there[0], &plans);
    let new = s.w.row_page(&plans, &moved).unwrap();
    let for_good = |w: &mut Workspace, table: &BlockId| {
        let block = table.clone();
        apply(w, Mutation::DeleteTable { block }).unwrap();
        let table = liquid_core::Purge::Table(table.clone());
        w.purge(&owner(), &table).unwrap();
    };

    for_good(&mut s.w, &s.tickets);
    for _ in 0..2 {
        let place = (s.requests.clone(), there[0].clone());
        assert_eq!(s.w.row_of(&old).unwrap(), Some(place));
        assert_eq!(texts(&mut s.w, &old), [["Steps"]]);
        assert_eq!(s.w.comments(&old).unwrap().len(), 1);
        let earlier = s.w.earlier_page(&new).unwrap().unwrap();
        assert_eq!(earlier.page, old);
        s.w = Workspace::open(s.w.into_store()).unwrap();
    }

    for_good(&mut s.w, &s.requests);
    assert_eq!(s.w.row_of(&old).unwrap(), None);
    assert!(s.w.comments(&old).is_err());
    assert_eq!(titles(&mut s.w, &plans), ["CSV export breaks"]);
}

#[test]
fn a_closed_page_outlives_the_undone_move_that_first_took_it_there() {
    let (mut s, _, plans) = product();
    let row = named(&mut s.w, &s.tickets, "CSV export breaks");
    let old = s.w.row_page(&s.tickets, &row).unwrap();
    section(&mut s.w, &old, None, "Steps");
    comment(&mut s.w, &old, "Internal words").unwrap();
    let rows = std::slice::from_ref(&row);
    move_rows(&mut s.w, &s.tickets, rows, &s.requests, Vec::new());
    s.w.undo(&owner()).unwrap().unwrap();
    let there = move_rows(&mut s.w, &s.tickets, rows, &s.requests, Vec::new());
    move_apart(&mut s.w, &s.requests, &there[0], &plans);

    let requests = liquid_core::Purge::Table(s.requests.clone());
    s.w.purge(&owner(), &requests).ok();
    let mut w = Workspace::open(s.w.into_store()).unwrap();
    assert_eq!(texts(&mut w, &old), [["Steps"]]);
    assert_eq!(w.comments(&old).unwrap().len(), 1);
}

#[test]
fn a_move_offers_what_fits_and_the_way_back_what_it_was() {
    let mut s = support();
    let status = field(&mut s.w, &s.tickets, "Status", FieldKind::Select);
    let state = field(&mut s.w, &s.requests, "status", FieldKind::Select);
    let points = field(&mut s.w, &s.tickets, "Points", FieldKind::Number);
    let weight = field(&mut s.w, &s.requests, "Weight", FieldKind::Number);
    let doing = option(&mut s.w, &s.tickets, &status, "In progress");
    let done = option(&mut s.w, &s.tickets, &status, "Done");
    let doing_there = option(&mut s.w, &s.requests, &state, "In Progress");
    let row = named(&mut s.w, &s.tickets, "CSV export breaks");
    let other = named(&mut s.w, &s.tickets, "Dark mode");
    set_cell(&mut s.w, &s.tickets, &row, &points, Cell::Number(5.0));
    set_cell(
        &mut s.w,
        &s.tickets,
        &row,
        &status,
        Cell::Select(doing.clone()),
    );
    set_cell(&mut s.w, &s.tickets, &other, &status, Cell::Select(done));
    let page = s.w.row_page(&s.tickets, &row).unwrap();
    comment(&mut s.w, &page, "Seen it too").unwrap();
    let (epics, _) = table(&mut s.w, &s.page, "Epics");
    let link = linking(&mut s.w, &epics, "Tickets", &s.tickets);
    let epic = named(&mut s.w, &epics, "Export");
    set_cell(
        &mut s.w,
        &epics,
        &epic,
        &link,
        Cell::Links(vec![row.clone()]),
    );

    let rows = [row.clone(), other];
    let offer = s.w.move_offer(&s.tickets, &rows, &s.requests).unwrap();
    assert_eq!(offer.name, "2 rows");
    assert_eq!(offer.title.shown, "CSV export breaks");
    assert_eq!((offer.linking, offer.comments), (1, 1));
    assert_eq!((offer.leaves_area, offer.enters_area), (None, None));
    let shown: Vec<_> = offer
        .fields
        .iter()
        .map(|field| (field.name.as_str(), field.shown.as_str(), field.filled))
        .collect();
    assert_eq!(shown, [("Status", "In progress", 2), ("Points", "5", 1)]);
    let matched = FieldMove::Into {
        field: state.clone(),
        options: vec![(doing.clone(), doing_there.clone())],
    };
    assert_eq!(offer.fields[0].how, matched);
    assert_eq!(offer.fields[0].into[0].shown, "In Progress");
    assert_eq!(offer.fields[0].into[0].lost, 1);
    assert_eq!(offer.fields[1].how, FieldMove::Page);
    assert_eq!(offer.fields[1].into[0].field, weight);

    let fields = vec![(status.clone(), matched), (points.clone(), into(&weight))];
    let there = move_rows(&mut s.w, &s.tickets, &[row], &s.requests, fields);
    let back = s.w.move_offer(&s.requests, &there, &s.tickets).unwrap();
    let how: Vec<_> = back.fields.into_iter().map(|field| field.how).collect();
    let options = vec![(doing_there, doing)];
    let field = status;
    assert!(how.contains(&FieldMove::Into { field, options }));
    assert!(how.contains(&into(&points)));
}

#[test]
fn rows_that_link_to_each_other_move_together_and_none_moves_twice() {
    let mut s = support();
    let blocks = linking(&mut s.w, &s.tickets, "Blocks", &s.tickets);
    let first = named(&mut s.w, &s.tickets, "First");
    let second = named(&mut s.w, &s.tickets, "Second");
    let link = Cell::Links(vec![first.clone()]);
    set_cell(&mut s.w, &s.tickets, &second, &blocks, link);
    let twice = [first.clone(), first.clone()];
    let refused = apply(
        &mut s.w,
        moving(&s.tickets, &twice, &s.requests, Vec::new()),
    );
    assert_eq!(refused.unwrap_err(), Error::NotFound);
    assert_eq!(titles(&mut s.w, &s.tickets), ["First", "Second"]);

    let page = s.w.row_page(&s.tickets, &second).unwrap();
    let both = [first, second];
    move_rows(&mut s.w, &s.tickets, &both, &s.requests, Vec::new());

    assert!(titles(&mut s.w, &s.tickets).is_empty());
    assert_eq!(titles(&mut s.w, &s.requests), ["First", "Second"]);
    assert_eq!(texts(&mut s.w, &page), [["Blocks: First"]]);
}

pub(crate) fn several(w: &mut Workspace, table: &BlockId, field: &FieldId, several: bool) {
    let holds = Mutation::SetFieldSeveral {
        block: table.clone(),
        field: field.clone(),
        several,
        rest: None,
    };
    apply(w, holds).unwrap();
}

#[test]
fn of_several_values_those_known_there_go_along_and_the_rest_into_the_page() {
    let mut s = support();
    let from = field(&mut s.w, &s.tickets, "Labels", FieldKind::Select);
    let to = field(&mut s.w, &s.requests, "Labels", FieldKind::Select);
    let (epics, _) = table(&mut s.w, &s.page, "Epics");
    let all_epics = linking(&mut s.w, &s.tickets, "Epics", &epics);
    let one_epic = linking(&mut s.w, &s.requests, "Epic", &epics);
    several(&mut s.w, &s.tickets, &from, true);
    several(&mut s.w, &s.requests, &to, true);
    several(&mut s.w, &s.requests, &one_epic, false);
    let export = option(&mut s.w, &s.tickets, &from, "Export");
    let customer = option(&mut s.w, &s.tickets, &from, "Customer");
    let there = option(&mut s.w, &s.requests, &to, "Export");
    let linked = ["Import", "Sign-in"].map(|name| named(&mut s.w, &epics, name));
    let row = named(&mut s.w, &s.tickets, "CSV export breaks");
    let labels = Cell::Options(vec![export, customer]);
    set_cell(&mut s.w, &s.tickets, &row, &from, labels);
    let links = Cell::Links(linked.to_vec());
    set_cell(&mut s.w, &s.tickets, &row, &all_epics, links);
    let page = s.w.row_page(&s.tickets, &row).unwrap();

    let offer = s.w.move_offer(&s.tickets, from_ref(&row), &s.requests);
    let offer = offer.unwrap();
    let labels = offer.fields.iter().find(|field| field.field == from);
    let landing = &labels.unwrap().into[0];
    assert_eq!((&*landing.shown, &*landing.left), ("Export", "Customer"));

    let fields = vec![(from, into(&to)), (all_epics, into(&one_epic))];
    move_rows(&mut s.w, &s.tickets, &[row], &s.requests, fields);

    let rows = s.w.rows(&s.requests, &all()).unwrap().rows;
    assert_eq!(rows[0].cell(&to), Some(&Cell::Options(vec![there])));
    assert_eq!(rows[0].cell(&one_epic), None);
    assert_eq!(
        texts(&mut s.w, &page),
        [["Labels: Customer", "Epics: Import, Sign-in"]]
    );
}

#[test]
fn a_link_to_a_moved_row_stays_when_another_is_taken_out_or_only_one_may_stay() {
    let mut s = support();
    let (epics, _) = table(&mut s.w, &s.page, "Epics");
    let link = linking(&mut s.w, &epics, "Tickets", &s.tickets);
    let [first, second] = ["First", "Second"].map(|name| named(&mut s.w, &s.tickets, name));
    let epic = named(&mut s.w, &epics, "Export");
    let both = Cell::Links(vec![first.clone(), second.clone()]);
    set_cell(&mut s.w, &epics, &epic, &link, both);
    move_rows(
        &mut s.w,
        &s.tickets,
        from_ref(&first),
        &s.requests,
        Vec::new(),
    );

    let taken_out = Mutation::ChangeValues {
        block: epics.clone(),
        row: epic,
        cells: Vec::new(),
        values: vec![ValueChange {
            field: link.clone(),
            add: Cell::Empty,
            remove: Cell::Links(vec![second]),
        }],
    };
    apply(&mut s.w, taken_out).unwrap();
    several(&mut s.w, &epics, &link, false);

    let rows = s.w.rows(&epics, &all()).unwrap().rows;
    assert_eq!(rows[0].links[0].1[0].id, first);
    assert_eq!(rows[0].links[0].1[0].moved, Some(s.requests));
}

#[test]
fn rows_of_a_template_stay_in_it() {
    let mut s = support();
    named(&mut s.w, &s.tickets, "CSV export breaks");
    let save = Mutation::DuplicatePage {
        id: None,
        page: s.page.clone(),
        template: true,
        with: Copied {
            tables: vec![CopiedPart {
                part: s.tickets.clone(),
                rows: true,
            }],
            ..Copied::default()
        },
    };
    let Created::Page(template) = created(&mut s.w, save) else {
        panic!("a template")
    };
    let views = s.w.views(&template, 0, 10).unwrap();
    let known = [&s.tickets, &s.requests];
    let copied = views.iter().find(|view| !known.contains(&&view.block));
    let copy = copied.unwrap().block.clone();
    let row = s.w.rows(&copy, &all()).unwrap().rows[0].id.clone();

    let out = moving(&copy, from_ref(&row), &s.requests, Vec::new());
    assert_eq!(apply(&mut s.w, out).unwrap_err(), Error::NotAllowed);
    let row = named(&mut s.w, &s.requests, "Dark mode");
    let offer = s.w.move_offer(&s.requests, from_ref(&row), &copy);
    assert_eq!(offer.unwrap_err(), Error::NotAllowed);
}
