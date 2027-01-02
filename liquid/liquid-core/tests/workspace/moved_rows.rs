use std::slice::from_ref;

use liquid_core::{
    Actor, Allows, AreaId, BlockId, Cell, Changed, ChartSetup, ChartSource, Error, FieldId,
    FieldKind, FieldMove, Found, Match, Mutation, PageId, Permission, Place, ProposalId, RoleId,
    RowId, Since, Target, Template, ValueChange,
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
    let added = new_row(table, vec![(title, Cell::Text(name.into()))]);
    id_of!(Row, created(w, added))
}

pub(crate) fn give_ids(w: &mut Workspace, table: &BlockId, prefix: &str) -> FieldId {
    let ids = Mutation::AddIdField {
        block: table.clone(),
        place: Place::Last,
        name: "ID".into(),
        prefix: prefix.into(),
        numbers: None,
    };
    id_of!(Field, created(w, ids))
}

pub(crate) fn linking(w: &mut Workspace, table: &BlockId, name: &str, to: &BlockId) -> FieldId {
    let link = field(w, table, name, FieldKind::Link);
    set_field_link(w, table, &link, to);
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
    id_of!(Rows, created(w, moving(from, rows, to, fields)))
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
fn an_open_page_hears_that_a_chart_on_it_counts_for_another_table() {
    let mut s = support();
    let deals = table_in_area(&mut s.w, &s.area, "Deals");
    let request = field(&mut s.w, &deals, "Request", FieldKind::Link);
    set_field_link(&mut s.w, &deals, &request, &s.requests);
    let row = named(&mut s.w, &s.tickets, "Export");
    let page = s.w.row_page(&s.tickets, &row).unwrap();
    let block = chart_block(&mut s.w, &page);
    let set = Mutation::SetChart {
        page: page.clone(),
        block: block.clone(),
        setup: ChartSetup {
            source: Some(ChartSource::Table(deals)),
            filters: vec![filter(&request, Match::ThisRow)],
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
fn a_copied_table_keeps_links_to_rows_that_moved_out() {
    let mut s = support();
    let link = linking(&mut s.w, &s.tickets, "Requires", &s.tickets);
    let draft = named(&mut s.w, &s.tickets, "Draft");
    let send = named(&mut s.w, &s.tickets, "Send");
    set_cell(
        &mut s.w,
        &s.tickets,
        &send,
        &link,
        Cell::Links(vec![draft.clone()]),
    );
    let moved = move_rows(
        &mut s.w,
        &s.tickets,
        &[draft],
        &s.requests,
        vec![(link.clone(), FieldMove::LeaveOut)],
    );
    let (copy, _) = block(&mut s.w, duplicate_table(&s.page, &s.tickets, "Copy"));
    let rows = s.w.rows(&copy, &all()).unwrap().rows;
    assert_eq!(rows[0].links[0].1[0].name, "Draft");
    let page = s.w.row_page(&s.requests, &moved[0]).unwrap();
    let field = title(&mut s.w, &s.requests);
    set_cell(
        &mut s.w,
        &s.requests,
        &moved[0],
        &field,
        Cell::Text("Published".into()),
    );
    s.w = Workspace::open(s.w.into_store()).unwrap();
    assert!(s.w.search("Draft", Found::Row, 10).unwrap().is_empty());
    let (next, _) = table(&mut s.w, &s.page, "Next");
    let (last, _) = table(&mut s.w, &s.page, "Last");
    let mut filled = all();
    filled.filters.push(filter(&link, Match::NotEmpty));
    let check = |w: &mut Workspace, at: &BlockId| {
        assert_eq!(w.search("Published", Found::Row, 10).unwrap().len(), 3);
        assert_eq!(
            w.linked_from(&Permission::Owner, &page, 0, 10)
                .unwrap()
                .count,
            2
        );
        for source in [&s.tickets, &copy] {
            let rows = w.rows(source, &filled).unwrap();
            assert_eq!(rows.count, 1);
            let links = &rows.rows[0].links[0].1;
            assert_eq!(links.len(), 1);
            assert_eq!(links[0].name, "Published");
            assert_eq!(links[0].moved.as_ref(), Some(at));
            let place = w.place_of_row(source, &links[0].id).unwrap().unwrap();
            assert_eq!(&place.table, at);
            assert_eq!(place.page, page);
        }
    };
    check(&mut s.w, &s.requests);
    let there = move_rows(&mut s.w, &s.requests, &moved, &next, vec![]);
    check(&mut s.w, &next);
    move_rows(&mut s.w, &next, &there, &last, vec![]);
    check(&mut s.w, &last);
    undone(&mut s.w);
    check(&mut s.w, &next);
    let actor = scribe(&mut s.w, Template::CanView);
    for other in [&s.tickets, &next] {
        let grants = [&copy, other].map(|table| grant(Target::Table(table.clone()), READ));
        let read = role(&mut s.w, grants.to_vec(), vec![]);
        set_agent_role(&mut s.w, read.clone());
        let back =
            s.w.linked_from(&Permission::Role(read), &page, 0, 10)
                .unwrap();
        let visible = other == &next;
        assert_eq!(back.count, usize::from(visible));
        if visible {
            assert_eq!(back.links[0].id, copy.to_string());
        }
        let args = serde_json::json!({"table": copy.to_string()});
        let (shown, _) = s.w.cli(actor.clone(), "table rows", args).unwrap();
        assert_eq!(shown.to_string().contains("Published"), visible);
    }
    let trashed = delete_table(&mut s.w, &copy);
    move_rows(&mut s.w, &next, &there, &s.requests, vec![]);
    s.w.restore_trash(&owner(), &trashed).unwrap();
    s.w = Workspace::open(s.w.into_store()).unwrap();
    check(&mut s.w, &s.requests);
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

    let other = named(&mut s.w, &s.tickets, "Dark mode");
    let more = Mutation::ChangeValues {
        block: epics.clone(),
        row: epic,
        cells: Vec::new(),
        values: vec![ValueChange {
            field: link.clone(),
            add: Cell::Links(vec![other.clone()]),
            remove: Cell::Empty,
        }],
    };
    apply(&mut s.w, more).unwrap();
    let rows = s.w.rows(&epics, &all()).unwrap().rows;
    assert_eq!(rows[0].links[0].1.len(), 2);

    for (block, rows) in [(&s.tickets, vec![other]), (&s.requests, moved)] {
        let block = block.clone();
        apply(&mut s.w, Mutation::RemoveRows { block, rows }).unwrap();
    }
    let mut filled = all();
    filled.filters.push(liquid_core::Filter {
        field: link.clone(),
        matches: liquid_core::Match::NotEmpty,
    });
    assert_eq!(s.w.rows(&epics, &filled).unwrap().count, 0);
    let groups = s.w.groups(&epics, &all(), &link).unwrap().groups;
    assert!(groups.iter().all(|group| group.linked.is_none()));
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
fn deleting_the_old_table_for_good_keeps_a_moved_row_whole() {
    let mut s = support();
    let row = named(&mut s.w, &s.tickets, "CSV export breaks");
    let page = s.w.row_page(&s.tickets, &row).unwrap();
    let epics = table_in_area(&mut s.w, &s.area, "Epics");
    let link = linking(&mut s.w, &epics, "Tickets", &s.tickets);
    let epic = named(&mut s.w, &epics, "Export");
    set_cell(
        &mut s.w,
        &epics,
        &epic,
        &link,
        Cell::Links(vec![row.clone()]),
    );
    section(&mut s.w, &page, None, "Steps");
    move_rows(&mut s.w, &s.tickets, &[row], &s.requests, Vec::new());

    let mut filled = all();
    filled.filters.push(filter(&link, Match::NotEmpty));
    let check = |w: &mut Workspace, count| {
        assert_eq!(w.rows(&epics, &filled).unwrap().count, count);
        let back = w.linked_from(&Permission::Owner, &page, 0, 9).unwrap();
        assert_eq!(back.count, count);
        assert_eq!(back.links.len(), count);
    };
    check(&mut s.w, 1);
    let kept = liquid_core::Purge::Table(s.tickets.clone());
    s.w.purge(&owner(), &kept).unwrap();
    assert_eq!(texts(&mut s.w, &page), [["Steps"]]);
    apply(&mut s.w, table_deletion(&s.tickets)).unwrap();
    check(&mut s.w, 0);
    s.w.purge(&owner(), &kept).unwrap();
    check(&mut s.w, 0);

    let mut w = Workspace::open(s.w.into_store()).unwrap();
    assert_eq!(texts(&mut w, &page), [["Steps"]]);
    let (table, _) = w.row_of(&page).unwrap().unwrap();
    let by = field(&mut w, &table, "Created by", FieldKind::CreatedBy);
    assert_eq!(
        w.rows(&table, &all()).unwrap().rows[0].cell(&by),
        Some(&Cell::Text("You".into()))
    );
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
    let place = (s.tickets.clone(), row);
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
    let before = versions(&mut s.w, &s.page).remove(0);
    move_rows(&mut s.w, &s.tickets, &[row], &ideas, Vec::new());
    let first = title(&mut s.w, &s.tickets);
    let renamed = Cell::Text("Renamed".into());
    set_cell(&mut s.w, &s.tickets, &stays, &first, renamed);
    s.w.restore(&owner(), &s.page, &before).unwrap();
    assert_eq!(titles(&mut s.w, &s.tickets), ["Stays"]);
}

#[test]
fn versions_from_before_the_move_are_listed_and_give_their_values_back() {
    let mut s = support();
    let (row, moved, points, weight, page) = moved_with_fields(&mut s);
    let moves = latest(&mut s.w);
    assert!(versions(&mut s.w, &page).contains(&moves));
    undone(&mut s.w);
    set_cell(&mut s.w, &s.tickets, &row, &points, Cell::Number(3.0));
    let then = s.w.history(None, 1).unwrap()[0].id.clone();
    set_cell(&mut s.w, &s.tickets, &row, &points, Cell::Number(8.0));
    let fields = vec![(points, into(&weight))];
    let again = move_rows(&mut s.w, &s.tickets, &[row], &s.requests, fields);
    assert_ne!(again, [moved]);

    assert!(differs(&mut s.w, &page, &then).1);
    let mut past = s.w.preview(&page, &then).unwrap();
    let (table, _) = past.row_of(&page).unwrap().unwrap();
    assert_eq!(table, s.tickets);
    s.w.restore_fields(&owner(), &page, &then).unwrap();
    let rows = s.w.rows(&s.requests, &all()).unwrap().rows;
    assert_eq!(rows[0].cell(&weight), Some(&Cell::Number(3.0)));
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
        let mutation = moving(from, from_ref(&self.row), to, fields);
        let applied = apply_as(&mut self.s.w, actor, mutation)?;
        Ok(id_of!(Proposal, applied.created.unwrap()))
    }

    fn allows(&mut self, on: &[(&BlockId, Allows)]) -> RoleId {
        let on = on.iter().copied();
        let grants = on.map(|(on, allows)| grant(Target::Table(on.clone()), allows));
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
fn a_move_needs_the_rights_on_both_tables() {
    let mut a = asked();
    let (tickets, requests) = (a.s.tickets.clone(), a.s.requests.clone());
    let agent = scribe(&mut a.s.w, Template::CanManage);
    for (source, target) in [(EDIT, READ), (READ, EDIT)] {
        let narrow = a.allows(&[(&tickets, source), (&requests, target)]);
        allow_role(&mut a.s.w, narrow);
        let refused = a.ask(&agent).unwrap_err();
        assert!(matches!(refused, Error::Denied { .. }), "{refused:?}");
    }
    let both = a.allows(&[(&tickets, EDIT), (&requests, EDIT)]);
    allow_role(&mut a.s.w, both);
    let proposal = a.ask(&agent).unwrap();

    let approves = Allows {
        approve: true,
        ..EDIT
    };
    for (source, target) in [(approves, EDIT), (EDIT, approves)] {
        let narrow = a.allows(&[(&tickets, source), (&requests, target)]);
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
    let mut moved = id_of!(Rows, created(w, without));
    moved.remove(0)
}

#[test]
fn without_its_history_a_row_starts_anew_and_the_old_page_stays_closed() {
    let (mut s, _, plans) = product();
    let points = field(&mut s.w, &s.tickets, "Points", FieldKind::Number);
    let row = named(&mut s.w, &s.tickets, "CSV export breaks");
    let agent = scribe(&mut s.w, Template::CanManage);
    let first = cell_change(&s.tickets, &row, &points, Cell::Number(3.0));
    apply_as(&mut s.w, &agent, first).unwrap();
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
    assert_eq!(versions(&mut w, &new).len(), 1);
    assert_eq!(w.earlier_page(&new).unwrap().unwrap().page, old);

    let place = w.row_place(&old).unwrap().unwrap();
    assert_eq!((&place.area, &place.table), (&s.area, &s.tickets));
    assert_eq!(place.moved_to, Some((plans.clone(), moved.clone())));
    assert_eq!(texts(&mut w, &old), [["Steps"]]);
    assert_eq!(w.comments(&old).unwrap().len(), 1);
    assert!(versions(&mut w, &old).len() > 1);
    let refused = comment(&mut w, &old, "Late").unwrap_err();
    assert!(matches!(refused, Error::Refused(_)), "{refused:?}");
    let said = w.search("Not for everyone", Found::Comment, 10).unwrap();
    assert!(said.is_empty());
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
fn a_move_offers_what_fits_and_the_way_back_what_it_was() {
    let mut s = support();
    let status = field(&mut s.w, &s.tickets, "Status", FieldKind::Select);
    let state = field(&mut s.w, &s.requests, "status", FieldKind::Select);
    let doing = option(&mut s.w, &s.tickets, &status, "In progress");
    let doing_there = option(&mut s.w, &s.requests, &state, "In Progress");
    let row = named(&mut s.w, &s.tickets, "CSV export breaks");
    let matched = FieldMove::Into {
        field: state,
        options: vec![(doing.clone(), doing_there.clone())],
    };
    let fields = vec![(status.clone(), matched)];
    let there = move_rows(&mut s.w, &s.tickets, &[row], &s.requests, fields);
    let back = s.w.move_offer(&s.requests, &there, &s.tickets).unwrap();
    let way = FieldMove::Into {
        field: status,
        options: vec![(doing_there, doing)],
    };
    assert!(back.fields.into_iter().any(|field| field.how == way));
}

#[test]
fn rows_that_link_to_each_other_move_together_and_keep_the_link_in_the_page() {
    let mut s = support();
    let blocks = linking(&mut s.w, &s.tickets, "Blocks", &s.tickets);
    let first = named(&mut s.w, &s.tickets, "First");
    let second = named(&mut s.w, &s.tickets, "Second");
    let link = Cell::Links(vec![first.clone()]);
    set_cell(&mut s.w, &s.tickets, &second, &blocks, link);
    let page = s.w.row_page(&s.tickets, &second).unwrap();
    let both = [first, second];
    move_rows(&mut s.w, &s.tickets, &both, &s.requests, Vec::new());
    assert_eq!(texts(&mut s.w, &page), [["Blocks: First"]]);
}

#[test]
fn of_several_values_those_known_there_go_along_and_the_rest_stay_to_write() {
    let mut s = support();
    let from = field(&mut s.w, &s.tickets, "Labels", FieldKind::Select);
    let to = field(&mut s.w, &s.requests, "Labels", FieldKind::Select);
    several(&mut s.w, &s.tickets, &from, true);
    let export = option(&mut s.w, &s.tickets, &from, "Export");
    let customer = option(&mut s.w, &s.tickets, &from, "Customer");
    option(&mut s.w, &s.requests, &to, "Export");
    let row = named(&mut s.w, &s.tickets, "CSV export breaks");
    let labels = Cell::Options(vec![export, customer]);
    set_cell(&mut s.w, &s.tickets, &row, &from, labels);
    let offer = s.w.move_offer(&s.tickets, from_ref(&row), &s.requests);
    let offer = offer.unwrap();
    let labels = offer.fields.iter().find(|field| field.field == from);
    let landing = &labels.unwrap().into[0];
    assert_eq!((&*landing.shown, &*landing.left), ("Export", "Customer"));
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
fn rows_of_a_template_stay_in_it() {
    let mut s = support();
    let template = id_of!(Page, created(&mut s.w, duplicate_page(&s.page, true)));
    let views = s.w.views(&template, 0, 10).unwrap();
    let known = [&s.tickets, &s.requests];
    let copied = views.iter().find(|view| !known.contains(&&view.block));
    let copy = copied.unwrap().block.clone();
    let row = named(&mut s.w, &copy, "CSV export breaks");

    let out = moving(&copy, from_ref(&row), &s.requests, Vec::new());
    assert_eq!(apply(&mut s.w, out).unwrap_err(), Error::NotAllowed);
    let row = named(&mut s.w, &s.requests, "Dark mode");
    let offer = s.w.move_offer(&s.requests, from_ref(&row), &copy);
    assert_eq!(offer.unwrap_err(), Error::NotAllowed);
}

#[test]
fn reverting_a_move_keeps_a_link_copied_afterwards() {
    let mut s = support();
    let link = linking(&mut s.w, &s.tickets, "Requires", &s.tickets);
    let draft = named(&mut s.w, &s.tickets, "Draft");
    let send = named(&mut s.w, &s.tickets, "Send");
    let page = s.w.row_page(&s.tickets, &draft).unwrap();
    set_cell(
        &mut s.w,
        &s.tickets,
        &send,
        &link,
        Cell::Links(vec![draft.clone()]),
    );
    let move_it = moving(
        &s.tickets,
        &[draft],
        &s.requests,
        vec![(link, FieldMove::LeaveOut)],
    );
    let moved = apply(&mut s.w, move_it).unwrap();
    let (copy, _) = block(&mut s.w, duplicate_table(&s.page, &s.tickets, "Copy"));
    let start = s.w.into_store();
    let mut w = Workspace::open(start.clone()).unwrap();
    w.revert(&owner(), from_ref(&moved.action)).unwrap();
    let mut w = Workspace::open(w.into_store()).unwrap();
    let check = |w: &mut Workspace, at: &BlockId| {
        let rows = w.rows(&copy, &all()).unwrap().rows;
        let links = &rows[0].links[0].1;
        assert_eq!(links.len(), 1);
        let place = w.place_of_row(&copy, &links[0].id).unwrap().unwrap();
        assert_eq!((&place.table, &place.page), (at, &page));
        assert_eq!(
            w.linked_from(&Permission::Owner, &page, 0, 10)
                .unwrap()
                .count,
            2
        );
    };
    check(&mut w, &s.tickets);
    undone(&mut w);
    check(&mut w, &s.requests);

    let mut w = Workspace::open(start).unwrap();
    let deleted = delete_table(&mut w, &copy);
    w.revert(&owner(), &[moved.action]).unwrap();
    delete_table(&mut w, &s.requests);
    w.purge(&owner(), &liquid_core::Purge::Table(s.requests))
        .unwrap();
    let mut w = Workspace::open(w.into_store()).unwrap();
    w.restore_trash(&owner(), &deleted).unwrap();
    check(&mut w, &s.tickets);
}
