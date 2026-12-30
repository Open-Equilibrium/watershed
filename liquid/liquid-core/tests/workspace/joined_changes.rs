use liquid_core::{
    Actor, BlockId, Cell, Created, Dependent, Error, FieldId, FieldKind, Filter, Match, Mutation,
    Origin, Permission, Place, Request, RowId, TabSetup, Template, ViewId, ViewRow,
};

use crate::common::*;
use crate::workspace::joined::Desk;

pub(crate) fn at(table: &BlockId, row: &RowId) -> ViewRow {
    ViewRow {
        table: table.clone(),
        row: row.clone(),
    }
}

pub(crate) fn move_row(desk: &mut Desk, from: ViewRow, place: Place<ViewRow>) {
    let moved = Mutation::MoveViewRow {
        page: desk.page.clone(),
        view: desk.view.clone(),
        block: from.table,
        row: from.row,
        place,
        group: None,
        from: None,
        sub: None,
    };
    apply(&mut desk.w, moved).unwrap();
}

fn act(desk: &mut Desk, actor: &Actor, mutation: Mutation) -> Result<Option<Created>, Error> {
    desk.w
        .apply(Request {
            actor: actor.clone(),
            origin: Origin::Ui,
            mutation,
        })
        .map(|applied| applied.created)
}

fn group_by_status(desk: &mut Desk) -> FieldId {
    let status = desk.column("Status").field.id;
    let tab = desk.w.view(&desk.page, &desk.view).unwrap().unwrap().tabs[0]
        .id
        .clone();
    let group = Mutation::SetTab {
        page: desk.page.clone(),
        view: desk.view.clone(),
        tab,
        change: tab_change(|it| it.group = Some(Some(status.clone()))),
    };
    apply(&mut desk.w, group).unwrap();
    status
}

#[test]
fn a_drag_moves_a_row_in_this_view_and_leaves_the_tables_order_alone() {
    let mut desk = Desk::new();
    let (tickets, requests) = (desk.tickets.id.clone(), desk.requests.id.clone());
    let [login, dark, _] = [0, 1, 2].map(|row| at(&tickets, &desk.tickets.rows[row]));
    let [printer, refund] = [0, 1].map(|row| at(&requests, &desk.requests.rows[row]));
    move_row(&mut desk, refund.clone(), Place::After(login.clone()));
    assert_eq!(
        desk.names(&all()),
        [
            "Login fails",
            "Refund",
            "Dark mode",
            "Someday",
            "Printer jams"
        ]
    );
    move_row(&mut desk, printer.clone(), Place::After(refund.clone()));
    move_row(&mut desk, dark, Place::First);
    assert_eq!(
        desk.names(&all()),
        [
            "Dark mode",
            "Login fails",
            "Refund",
            "Printer jams",
            "Someday"
        ]
    );
    move_row(&mut desk, printer, Place::After(login));
    move_row(&mut desk, refund, Place::Last);
    let order = [
        "Dark mode",
        "Login fails",
        "Printer jams",
        "Someday",
        "Refund",
    ];
    assert_eq!(desk.names(&all()), order);
    let native: Vec<RowId> = desk
        .w
        .rows(&requests, &all())
        .unwrap()
        .rows
        .into_iter()
        .map(|row| row.id)
        .collect();
    assert_eq!(native, desk.requests.rows);
    let mut held = desk.w.into_store();
    desk.w = liquid_core::Workspace::open(std::mem::take(&mut held)).unwrap();
    assert_eq!(desk.names(&all()), order);
}

#[test]
fn a_dropped_card_takes_the_columns_value_of_its_own_table() {
    let mut desk = Desk::new();
    let status = group_by_status(&mut desk);
    let requests = desk.requests.id.clone();
    let (field, backlog) = (
        desk.requests.status.clone(),
        desk.requests.values[0].clone(),
    );
    let refund = desk.requests.rows[1].clone();
    let after = at(&desk.tickets.id, &desk.tickets.rows[0]);
    let drop = Mutation::MoveViewRow {
        page: desk.page.clone(),
        view: desk.view.clone(),
        block: requests.clone(),
        row: refund.clone(),
        place: Place::After(after),
        group: Some((field.clone(), Cell::Select(backlog.clone()))),
        from: None,
        sub: None,
    };
    apply(&mut desk.w, drop).unwrap();
    let groups = desk.groups(&Permission::Owner, &all(), &status);
    assert_eq!(groups[1].names, ["Login fails", "Refund", "Printer jams"]);
    let stored = desk.w.one_row(&requests, &refund).unwrap().rows;
    assert_eq!(stored[0].cell(&field), Some(&Cell::Select(backlog)));
    desk.w.undo(&owner()).unwrap();
    let groups = desk.groups(&Permission::Owner, &all(), &status);
    assert_eq!(groups[1].names, ["Login fails", "Printer jams"]);
}

#[test]
fn a_new_row_goes_to_the_chosen_table_and_stands_where_it_was_added() {
    let mut desk = Desk::new();
    let tickets = desk.tickets.id.clone();
    let title = desk.tickets.title.clone();
    let add = |desk: &mut Desk, name: &str, place: Place<ViewRow>| {
        let add = Mutation::AddViewRow {
            page: desk.page.clone(),
            view: desk.view.clone(),
            block: tickets.clone(),
            place,
            cells: vec![(title.clone(), Cell::Text(name.into()))],
        };
        apply(&mut desk.w, add).unwrap()
    };
    add(&mut desk, "At the end", Place::Last);
    let printer = at(&desk.requests.id, &desk.requests.rows[0]);
    let below = add(&mut desk, "Below the printer", Place::After(printer));
    assert!(matches!(below.created, Some(Created::Row(_))));
    let dark = at(&tickets, &desk.tickets.rows[1]);
    add(&mut desk, "Below dark mode", Place::After(dark));
    assert_eq!(
        desk.names(&all()),
        [
            "Login fails",
            "Dark mode",
            "Below dark mode",
            "Someday",
            "Printer jams",
            "Below the printer",
            "Refund",
            "At the end"
        ]
    );
}

#[test]
fn writing_through_a_view_needs_the_rows_own_table() {
    let mut desk = Desk::new();
    let (product, support) = (desk.product.clone(), desk.support.clone());
    let (actor, _) = desk.scribe(&[&product, &support]);
    let requests = desk.requests.id.clone();
    let writes = [
        Mutation::AddViewRow {
            page: desk.page.clone(),
            view: desk.view.clone(),
            block: requests.clone(),
            place: Place::Last,
            cells: vec![],
        },
        Mutation::MoveViewRow {
            page: desk.page.clone(),
            view: desk.view.clone(),
            block: requests.clone(),
            row: desk.requests.rows[0].clone(),
            place: Place::First,
            group: None,
            from: None,
            sub: None,
        },
        Mutation::AddColumn {
            page: desk.page.clone(),
            view: desk.view.clone(),
            tables: vec![requests],
            name: "Extra".into(),
            kind: FieldKind::Text,
            column: None,
        },
    ];
    for write in writes {
        let refused = act(&mut desk, &actor, write);
        assert!(
            matches!(refused, Err(Error::Denied { ref table, .. }) if table == "Requests"),
            "{refused:?}"
        );
    }
}

#[test]
fn a_field_is_added_to_the_chosen_tables_as_one_column_and_one_action() {
    let mut desk = Desk::new();
    let (tickets, requests) = (desk.tickets.id.clone(), desk.requests.id.clone());
    let add = |desk: &mut Desk, tables: Vec<BlockId>, name: &str, column: Option<FieldId>| {
        let add = Mutation::AddColumn {
            page: desk.page.clone(),
            view: desk.view.clone(),
            tables,
            name: name.into(),
            kind: FieldKind::Text,
            column,
        };
        apply(&mut desk.w, add).unwrap()
    };
    add(&mut desk, vec![tickets.clone(), requests], "Owner", None);
    let owner_column = desk.column("Owner");
    assert_eq!((owner_column.members.len(), owner_column.shown), (2, true));
    let customer = desk.column("Customer").field.id;
    add(&mut desk, vec![tickets], "Client", Some(customer.clone()));
    let column = desk.column("Customer");
    assert_eq!((column.field.id, column.members.len()), (customer, 2));
    desk.w.undo(&owner()).unwrap();
    assert_eq!(desk.column("Customer").members.len(), 1);
}

#[test]
fn a_column_is_named_hidden_and_its_values_ordered_for_this_view_only() {
    let mut desk = Desk::new();
    let status = desk.column("Status");
    let mut order: Vec<_> = status
        .field
        .options
        .iter()
        .map(|option| option.id.clone())
        .collect();
    order.reverse();
    let (page, view, column) = (desk.page.clone(), desk.view.clone(), status.field.id);
    let table = desk.column("Table");
    assert!(table.shown);
    let table = table.field.id;
    for change in [
        Mutation::NameColumn {
            page: page.clone(),
            view: view.clone(),
            column: column.clone(),
            name: "State".into(),
        },
        Mutation::ShowColumn {
            page: page.clone(),
            view: view.clone(),
            column: column.clone(),
            shown: false,
        },
        Mutation::ShowColumn {
            page: page.clone(),
            view: view.clone(),
            column: table.clone(),
            shown: false,
        },
        Mutation::OrderValues {
            page: page.clone(),
            view: view.clone(),
            column,
            values: order.clone(),
        },
    ] {
        apply(&mut desk.w, change).unwrap();
    }
    let state = desk.column("State");
    assert!(!state.shown);
    assert!(!desk.column("Table").shown);
    let show = Mutation::ShowColumn {
        page,
        view,
        column: table,
        shown: true,
    };
    apply(&mut desk.w, show).unwrap();
    assert!(desk.column("Table").shown);
    let values: Vec<_> = state
        .field
        .options
        .into_iter()
        .map(|option| option.id)
        .collect();
    assert_eq!(values, order);
    let tickets = desk.tickets.id.clone();
    let database = desk.w.database(&tickets).unwrap().unwrap();
    assert_eq!(database.fields[1].name, "Status");
}

#[test]
fn a_column_a_person_named_stays_when_its_field_gets_the_name_of_another() {
    let mut desk = Desk::new();
    let (tickets, requests) = (desk.tickets.id.clone(), desk.requests.id.clone());
    let mut add = |block: &BlockId, name: &str| {
        let add = Mutation::AddField {
            block: block.clone(),
            place: Place::Last,
            name: name.into(),
            kind: FieldKind::Text,
        };
        let Some(Created::Field(field)) = apply(&mut desk.w, add).unwrap().created else {
            panic!("a field")
        };
        field
    };
    add(&tickets, "Place");
    let site = add(&requests, "Site");
    let name = Mutation::NameColumn {
        page: desk.page.clone(),
        view: desk.view.clone(),
        column: desk.column("Site").field.id,
        name: "Where".into(),
    };
    apply(&mut desk.w, name).unwrap();
    let rename = Mutation::RenameField {
        block: requests,
        field: site,
        name: "Place".into(),
    };
    apply(&mut desk.w, rename).unwrap();
    assert_eq!(desk.column("Where").members.len(), 1);
    assert_eq!(desk.column("Place").members.len(), 1);
}

#[test]
fn deleting_a_table_takes_it_out_of_its_views_and_undo_brings_both_back() {
    let mut desk = Desk::new();
    let page = desk.page.clone();
    let tickets = desk.tickets.id.clone();
    let requests = desk.requests.id.clone();
    let third = table_in_area(&mut desk.w, &desk.support.clone(), "Ideas");
    desk.choose(&[tickets.clone(), requests.clone(), third.clone()]);
    let moved = at(&requests, &desk.requests.rows[1]);
    move_row(&mut desk, moved, Place::First);
    let before = format!("{:?}", desk.tables(&Permission::Owner));
    let names = desk.names(&all());
    assert_eq!(
        desk.w.table_dependents(&tickets).unwrap(),
        [Dependent::View("Everything".into())]
    );
    for gone in [&third, &tickets] {
        let delete = Mutation::DeleteTable {
            block: gone.clone(),
        };
        apply(&mut desk.w, delete).unwrap();
        let left: Vec<BlockId> = desk
            .tables(&Permission::Owner)
            .tables
            .into_iter()
            .map(|table| table.id)
            .collect();
        assert!(!left.contains(gone) && left.contains(&requests));
        let first = if *gone == third {
            "Refund"
        } else {
            "Printer jams"
        };
        assert_eq!(desk.names(&all())[0], first);
    }
    let single = desk.w.view(&page, &desk.view).unwrap().unwrap();
    assert!(single.joined.is_none() && single.block == requests);
    assert_eq!(desk.w.table_views(&requests).unwrap().len(), 1);
    assert_eq!(desk.w.rows(&requests, &all()).unwrap().count, 2);
    for _ in 0..2 {
        desk.w.undo(&owner()).unwrap();
    }
    assert_eq!(before, format!("{:?}", desk.tables(&Permission::Owner)));
    assert_eq!(names, desk.names(&all()));
}

#[test]
fn a_view_back_on_one_table_keeps_its_tabs_on_that_tables_fields() {
    let mut desk = Desk::new();
    let status = group_by_status(&mut desk);
    let requests = desk.requests.id.clone();
    let waiting = desk
        .column("Status")
        .values
        .into_iter()
        .find(|value| value.option == desk.requests.values[1])
        .unwrap()
        .value;
    let tab = desk.w.view(&desk.page, &desk.view).unwrap().unwrap().tabs[0]
        .id
        .clone();
    let filter = Mutation::SetTab {
        page: desk.page.clone(),
        view: desk.view.clone(),
        tab,
        change: tab_change(|it| {
            it.filters = Some(vec![Filter {
                field: status,
                matches: Match::Is(Cell::Select(waiting)),
            }])
        }),
    };
    apply(&mut desk.w, filter).unwrap();
    desk.choose(std::slice::from_ref(&requests));
    let shown = desk.w.view(&desk.page, &desk.view).unwrap().unwrap();
    assert_eq!((&shown.block, shown.joined.is_none()), (&requests, true));
    let setup: &TabSetup = &shown.tabs[0].setup;
    assert_eq!(setup.group.as_ref(), Some(&desk.requests.status));
    assert_eq!(
        setup.filters,
        [Filter {
            field: desk.requests.status.clone(),
            matches: Match::Is(Cell::Select(desk.requests.values[1].clone())),
        }]
    );
}

#[test]
fn restoring_a_page_brings_the_view_back_and_leaves_its_tables_rows() {
    let mut desk = Desk::new();
    let page = desk.page.clone();
    let version = desk.w.history(None, 1).unwrap()[0].id.clone();
    let names = desk.names(&all());
    let extra = section(&mut desk.w, &page, None, "Notes").1;
    let tickets = desk.tickets.id.clone();
    desk.choose(std::slice::from_ref(&tickets));
    let remove = Mutation::RemoveView {
        page: page.clone(),
        view: desk.view.clone(),
    };
    apply(&mut desk.w, remove).unwrap();
    desk.requests.add(&mut desk.w, "Written later", None, None);
    let preview = desk.w.preview(&page, &version).unwrap();
    let now = std::mem::replace(&mut desk.w, preview);
    assert_eq!(desk.names(&all()).len(), names.len() + 1);
    desk.w = now;
    desk.w.restore(&owner(), &page, &version).unwrap();
    assert!(desk.w.view(&page, &extra).unwrap().is_none());
    let mut expected = names;
    expected.push("Written later".into());
    assert_eq!(desk.names(&all()), expected);
    let views = desk.w.table_views(&tickets).unwrap();
    assert_eq!(views, [(page, desk.view.clone())]);
}

#[test]
fn a_copied_view_shows_the_same_rows_and_owns_its_order() {
    let mut desk = Desk::new();
    let copy = Mutation::CopyBlock {
        page: desk.page.clone(),
        after: None,
        source: desk.page.clone(),
        view: desk.view.clone(),
    };
    let Created::Block { view, .. } = created(&mut desk.w, copy) else {
        panic!("a View")
    };
    let first: ViewId = std::mem::replace(&mut desk.view, view);
    let refund = at(&desk.requests.id, &desk.requests.rows[1]);
    move_row(&mut desk, refund, Place::First);
    assert_eq!(desk.names(&all())[0], "Refund");
    desk.view = first;
    assert_eq!(desk.names(&all())[4], "Refund");
}

#[test]
fn an_exported_page_holds_the_rows_of_every_table_of_a_view() {
    let mut desk = Desk::new();
    let export = desk.w.export_markdown(&desk.page, false).unwrap();
    let text = &export.files[0].text;
    assert!(export.left_out.is_empty());
    for part in [
        "| Name | Table | Status | Cost |",
        "| Refund | Requests | Waiting for customer | 20 |",
        "| Dark mode | Tickets | Done | 3 |",
    ] {
        assert!(text.contains(part), "{part} in {text}");
    }
}

#[test]
fn an_automation_runs_for_a_row_added_and_moved_through_a_view() {
    let mut desk = Desk::new();
    let requests = desk.requests.id.clone();
    let title = desk.requests.title.clone();
    let customer = desk.column("Customer").members[0].field.clone();
    for (trigger, text) in [
        (
            liquid_core::Trigger::RowAdded(requests.clone()),
            "New customer",
        ),
        (
            liquid_core::Trigger::FieldChanged(requests.clone(), desk.requests.status.clone()),
            "Moved",
        ),
    ] {
        let setup = liquid_core::AutomationSetup {
            name: text.into(),
            trigger: Some(trigger),
            conditions: vec![],
            steps: vec![
                liquid_core::Step::Set {
                    field: customer.clone(),
                    value: Cell::Text(text.into()),
                }
                .into(),
            ],
            outside: false,
        };
        let on = Mutation::CreateAutomation {
            setup: Box::new(setup),
        };
        apply(&mut desk.w, on).unwrap();
    }
    let add = Mutation::AddViewRow {
        page: desk.page.clone(),
        view: desk.view.clone(),
        block: requests.clone(),
        place: Place::Last,
        cells: vec![(title, Cell::Text("New".into()))],
    };
    let Created::Row(row) = created(&mut desk.w, add) else {
        panic!("a row")
    };
    let customer_of = |desk: &mut Desk| {
        desk.w.one_row(&requests, &row).unwrap().rows[0]
            .cell(&customer)
            .cloned()
    };
    assert_eq!(
        customer_of(&mut desk),
        Some(Cell::Text("New customer".into()))
    );
    let drop = Mutation::MoveViewRow {
        page: desk.page.clone(),
        view: desk.view.clone(),
        block: requests.clone(),
        row: row.clone(),
        place: Place::First,
        group: Some((
            desk.requests.status.clone(),
            Cell::Select(desk.requests.values[1].clone()),
        )),
        from: None,
        sub: None,
    };
    apply(&mut desk.w, drop).unwrap();
    assert_eq!(customer_of(&mut desk), Some(Cell::Text("Moved".into())));
}

#[test]
fn a_view_refuses_what_only_one_table_can_have() {
    let mut desk = Desk::new();
    let (page, view) = (desk.page.clone(), desk.view.clone());
    let requests = desk.requests.id.clone();
    let title = desk.column("Name").field.id;
    let points = desk.requests.cost.clone();
    let status = desk.column("Status").field.id;
    let refused = [
        Mutation::SetViewTable {
            page: page.clone(),
            view: view.clone(),
            table: requests.clone(),
        },
        Mutation::JoinField {
            page: page.clone(),
            view: view.clone(),
            table: requests.clone(),
            field: points,
            column: Some(status),
        },
        Mutation::JoinField {
            page: page.clone(),
            view: view.clone(),
            table: requests.clone(),
            field: desk.requests.title.clone(),
            column: None,
        },
        Mutation::ShowColumn {
            page: page.clone(),
            view: view.clone(),
            column: title,
            shown: false,
        },
    ];
    for refused in refused {
        assert_eq!(
            apply(&mut desk.w, refused.clone()).unwrap_err(),
            Error::WrongKind,
            "{refused:?}"
        );
    }
    let many = (0..liquid_core::MAX_VIEW_TABLES).map(|_| BlockId::new().unwrap());
    let too_many = Mutation::SetViewTables {
        page,
        view,
        tables: std::iter::once(requests).chain(many).collect(),
    };
    assert!(apply(&mut desk.w, too_many).is_err());
}

fn last_action(desk: &mut Desk) -> liquid_core::ActionId {
    desk.w.history(None, 1).unwrap()[0].id.clone()
}

#[test]
fn a_version_after_a_view_went_back_to_one_table_still_shows_it() {
    let mut desk = Desk::new();
    let page = desk.page.clone();
    let tickets = desk.tickets.id.clone();
    desk.choose(std::slice::from_ref(&tickets));
    let version = last_action(&mut desk);
    section(&mut desk.w, &page, None, "Notes");
    let mut preview = desk.w.preview(&page, &version).unwrap();
    assert!(preview.view(&page, &desk.view).unwrap().is_some());
    desk.w.restore(&owner(), &page, &version).unwrap();
    let view = desk.w.view(&page, &desk.view).unwrap().unwrap();
    assert_eq!((view.block, view.joined.is_none()), (tickets, true));
}

#[test]
fn a_restored_view_with_a_deleted_table_takes_other_tables_and_leaves_it_out() {
    let mut desk = Desk::new();
    let page = desk.page.clone();
    let (tickets, requests) = (desk.tickets.id.clone(), desk.requests.id.clone());
    let area = desk.support.clone();
    let [ideas, bugs] = ["Ideas", "Bugs"].map(|name| table_in_area(&mut desk.w, &area, name));
    desk.choose(&[tickets.clone(), requests.clone(), ideas.clone()]);
    let version = last_action(&mut desk);
    for change in [
        Mutation::RemoveView {
            page: page.clone(),
            view: desk.view.clone(),
        },
        Mutation::DeleteTable {
            block: ideas.clone(),
        },
    ] {
        apply(&mut desk.w, change).unwrap();
    }
    desk.w.restore(&owner(), &page, &version).unwrap();
    desk.choose(&[
        tickets.clone(),
        requests.clone(),
        ideas.clone(),
        bugs.clone(),
    ]);
    let view = desk.w.view(&page, &desk.view).unwrap().unwrap();
    assert_eq!(view.tables(), [tickets.clone(), requests, bugs]);
    let unknown = Mutation::SetViewTables {
        page,
        view: desk.view.clone(),
        tables: vec![tickets, ideas],
    };
    assert_eq!(apply(&mut desk.w, unknown), Err(Error::NotFound));
}

#[test]
fn a_view_writes_only_into_its_own_tables() {
    let mut desk = Desk::new();
    let area = desk.support.clone();
    let ideas = table_in_area(&mut desk.w, &area, "Ideas");
    let name = desk.w.database(&ideas).unwrap().unwrap().fields[0]
        .id
        .clone();
    let idea = row(&mut desk.w, &ideas);
    let (page, view) = (desk.page.clone(), desk.view.clone());
    let cell = (name.clone(), Cell::Text("Changed".into()));
    let moved = |place, row: &ViewRow| Mutation::MoveViewRow {
        page: page.clone(),
        view: view.clone(),
        block: row.table.clone(),
        row: row.row.clone(),
        place,
        group: (row.table == ideas).then(|| cell.clone()),
        from: None,
        sub: None,
    };
    let outside = at(&ideas, &idea);
    let inside = at(&desk.tickets.id, &desk.tickets.rows[0]);
    let refused = [
        moved(Place::After(outside.clone()), &outside),
        moved(Place::First, &outside),
        moved(Place::After(outside.clone()), &inside),
        Mutation::AddViewRow {
            page: page.clone(),
            view: view.clone(),
            block: ideas.clone(),
            place: Place::Last,
            cells: vec![cell.clone()],
        },
        Mutation::AddColumn {
            page: page.clone(),
            view: view.clone(),
            tables: vec![ideas.clone()],
            name: "Extra".into(),
            kind: FieldKind::Text,
            column: None,
        },
        Mutation::JoinField {
            page: page.clone(),
            view: view.clone(),
            table: ideas.clone(),
            field: name.clone(),
            column: None,
        },
    ];
    for write in refused {
        assert_eq!(
            apply(&mut desk.w, write.clone()),
            Err(Error::NotFound),
            "{write:?}"
        );
    }
    let rows = desk.w.rows(&ideas, &all()).unwrap().rows;
    assert_eq!((rows.len(), rows[0].cell(&name)), (1, None));
}

#[test]
fn moved_rows_of_several_tables_keep_their_order_when_a_filter_hides_a_row_between() {
    let mut desk = Desk::new();
    let (tickets, requests) = (desk.tickets.id.clone(), desk.requests.id.clone());
    let [_, dark, someday] = [0, 1, 2].map(|row| at(&tickets, &desk.tickets.rows[row]));
    let [printer, refund] = [0, 1].map(|row| at(&requests, &desk.requests.rows[row]));
    move_row(&mut desk, dark, Place::After(someday));
    move_row(&mut desk, refund, Place::First);
    let refund = at(&requests, &desk.requests.rows[1]);
    move_row(&mut desk, refund, Place::After(printer));
    let every = desk.names(&all());
    assert_eq!(
        every,
        [
            "Login fails",
            "Someday",
            "Dark mode",
            "Printer jams",
            "Refund"
        ]
    );
    let status = desk.column("Status");
    let backlog = status.field.options[0].id.clone();
    let filtered = liquid_core::RowQuery {
        filters: vec![Filter {
            field: status.field.id,
            matches: Match::IsNot(Cell::Select(backlog)),
        }],
        ..all()
    };
    assert_eq!(desk.names(&filtered), ["Someday", "Dark mode", "Refund"]);
}

#[test]
fn an_agents_change_in_any_table_of_a_view_is_marked_on_its_page() {
    let mut desk = Desk::new();
    let agent = scribe(&mut desk.w, Template::CanManage);
    let (page, requests) = (desk.page.clone(), desk.requests.id.clone());
    let change = cell_change(
        &requests,
        &desk.requests.rows[1],
        &desk.requests.title,
        Cell::Text("Refund now".into()),
    );
    act(&mut desk, &agent, change).unwrap();
    let [pending] = desk.w.to_review().unwrap().try_into().unwrap();
    assert_eq!(pending.pages, std::slice::from_ref(&page));
    let marks = desk.w.review_marks(&page).unwrap();
    assert_eq!(
        marks.cells,
        [(
            requests,
            desk.requests.rows[1].clone(),
            desk.requests.title.clone(),
            pending.action
        )]
    );
}
