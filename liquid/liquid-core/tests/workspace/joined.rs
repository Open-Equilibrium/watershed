use liquid_core::{
    Action, Actor, AreaId, BlockId, Cell, ColumnMember, Created, Error, FieldId, FieldKind,
    FieldTotal, Filter, Grant, JoinedColumn, JoinedRow, JoinedRows, JoinedTables, Layout, Match,
    Mutation, OptionId, Origin, PageId, Permission, Place, Request, RowId, RowQuery, Sensitive,
    Sort, TabSetup, Target, Total, ViewId,
};
use serde_json::{Value, json};

use crate::common::*;

const CLOSED: [&str; 8] = [
    "Requests",
    "Printer jams",
    "Refund",
    "Waiting for customer",
    "Solved",
    "Customer",
    "Acme",
    "Support",
];

pub(crate) struct Desk {
    pub(crate) w: Workspace,
    pub(crate) page: PageId,
    pub(crate) view: ViewId,
    pub(crate) product: AreaId,
    pub(crate) support: AreaId,
    pub(crate) tickets: Sheet,
    pub(crate) requests: Sheet,
}

pub(crate) struct Sheet {
    pub(crate) id: BlockId,
    pub(crate) title: FieldId,
    pub(crate) status: FieldId,
    pub(crate) cost: FieldId,
    pub(crate) values: Vec<OptionId>,
    pub(crate) rows: Vec<RowId>,
}

fn sheet(
    w: &mut Workspace,
    area: &AreaId,
    name: &str,
    fields: [&str; 2],
    values: &[&str],
    rows: &[(&str, Option<usize>, Option<f64>)],
) -> Sheet {
    let id = table_in_area(w, area, name);
    let title = w.database(&id).unwrap().unwrap().fields[0].id.clone();
    let status = field(w, &id, fields[0], FieldKind::Select);
    let cost = field(w, &id, fields[1], FieldKind::Number);
    let values: Vec<OptionId> = values
        .iter()
        .map(|value| option(w, &id, &status, value))
        .collect();
    let mut sheet = Sheet {
        id,
        title,
        status,
        cost,
        values,
        rows: Vec::new(),
    };
    for (name, value, cost) in rows {
        sheet.add(w, name, *value, *cost);
    }
    sheet
}

impl Sheet {
    pub(crate) fn add(
        &mut self,
        w: &mut Workspace,
        name: &str,
        value: Option<usize>,
        cost: Option<f64>,
    ) {
        let added = row(w, &self.id);
        set_cell(w, &self.id, &added, &self.title, Cell::Text(name.into()));
        if let Some(value) = value {
            let value = Cell::Select(self.values[value].clone());
            set_cell(w, &self.id, &added, &self.status, value);
        }
        if let Some(cost) = cost {
            set_cell(w, &self.id, &added, &self.cost, Cell::Number(cost));
        }
        self.rows.push(added);
    }
}

fn everything(w: &mut Workspace, page: &PageId, table: &BlockId) -> ViewId {
    let add = Mutation::AddTableView {
        page: page.clone(),
        after: None,
        table: table.clone(),
        title: "Everything".into(),
        tabs: vec![TabSetup::of(Layout::Board)],
    };
    match created(w, add) {
        Created::Block { view, .. } => view,
        other => panic!("a View, not {other:?}"),
    }
}

fn read_only(areas: &[&AreaId]) -> Vec<Grant> {
    areas
        .iter()
        .map(|area| Grant {
            target: Target::Area((*area).clone()),
            allows: READ,
        })
        .collect()
}

impl Desk {
    pub(crate) fn new() -> Self {
        let (mut w, _, page) = private_page("Board");
        let product = area(&mut w, "Product");
        let support = area(&mut w, "Support");
        let tickets = sheet(
            &mut w,
            &product,
            "Tickets",
            ["Status", "Cost"],
            &["Backlog", "In progress", "Done"],
            &[
                ("Login fails", Some(0), Some(5.0)),
                ("Dark mode", Some(2), Some(3.0)),
                ("Someday", None, None),
            ],
        );
        let requests = sheet(
            &mut w,
            &support,
            "Requests",
            ["status ", "cost"],
            &["backlog", "Waiting for customer", "Solved"],
            &[
                ("Printer jams", Some(0), Some(4.0)),
                ("Refund", Some(1), Some(20.0)),
            ],
        );
        let customer = field(&mut w, &requests.id, "Customer", FieldKind::Text);
        let first = requests.rows[0].clone();
        set_cell(
            &mut w,
            &requests.id,
            &first,
            &customer,
            Cell::Text("Acme".into()),
        );
        let view = everything(&mut w, &page, &tickets.id);
        let mut desk = Self {
            w,
            page,
            view,
            product,
            support,
            tickets,
            requests,
        };
        desk.choose(&[desk.tickets.id.clone(), desk.requests.id.clone()]);
        desk
    }

    fn on_row_page(&mut self, table: &BlockId, row: &RowId) {
        self.page = self.w.row_page(table, row).unwrap();
        self.view = everything(&mut self.w, &self.page, &self.tickets.id);
        self.choose(&[self.tickets.id.clone(), self.requests.id.clone()]);
    }

    pub(crate) fn choose(&mut self, tables: &[BlockId]) {
        let choose = Mutation::SetViewTables {
            page: self.page.clone(),
            view: self.view.clone(),
            tables: tables.to_vec(),
        };
        apply(&mut self.w, choose).unwrap();
    }

    pub(crate) fn home(&mut self) -> AreaId {
        self.w
            .areas()
            .unwrap()
            .into_iter()
            .find(|area| area.name == "Private")
            .unwrap()
            .id
    }

    pub(crate) fn scribe(&mut self, areas: &[&AreaId]) -> (Actor, Permission) {
        let mut grants = read_only(areas);
        let home = self.home();
        grants.push(Grant {
            target: Target::Area(home),
            allows: EDIT,
        });
        let role = role(&mut self.w, grants, Sensitive::ALL.into());
        allow_role(&mut self.w, role.clone());
        let actor = self
            .w
            .agent_actor(
                "desk",
                "t",
                Some(&liquid_core::AgentProfileId::new("scribe")),
                &mut vec![],
            )
            .unwrap();
        (actor, Permission::Role(role))
    }

    pub(crate) fn tables(&mut self, reader: &Permission) -> JoinedTables {
        self.w
            .joined_tables(reader, &self.page, &self.view)
            .unwrap()
    }

    pub(crate) fn column(&mut self, name: &str) -> JoinedColumn {
        self.tables(&Permission::Owner)
            .columns
            .into_iter()
            .find(|column| column.field.name == name)
            .unwrap_or_else(|| panic!("a column {name}"))
    }

    pub(crate) fn rows(&mut self, reader: &Permission, query: &RowQuery) -> JoinedRows {
        let shown = self
            .w
            .joined_rows(reader, &self.page, &self.view, query)
            .unwrap();
        let ids = shown
            .rows
            .iter()
            .map(|it| (it.table.clone(), it.row.id.clone()));
        assert_eq!(
            self.w
                .joined_row_ids(reader, &self.page, &self.view, query)
                .unwrap(),
            ids.collect::<Vec<_>>()
        );
        shown
    }

    pub(crate) fn groups(
        &mut self,
        reader: &Permission,
        query: &RowQuery,
        field: &FieldId,
    ) -> Vec<Group> {
        self.w
            .joined_groups(reader, &self.page, &self.view, query, field)
            .unwrap()
            .groups
            .into_iter()
            .map(|group| Group {
                names: titles(self, &group),
                group,
            })
            .collect()
    }

    pub(crate) fn names(&mut self, query: &RowQuery) -> Vec<String> {
        let rows = self.rows(&Permission::Owner, query);
        rows.rows
            .iter()
            .map(|row| self.title(&row.table, &row.row))
            .collect()
    }

    pub(crate) fn title(&self, table: &BlockId, row: &liquid_core::Row) -> String {
        let field = if *table == self.tickets.id {
            &self.tickets.title
        } else {
            &self.requests.title
        };
        match row.cell(field) {
            Some(Cell::Text(text)) => text.clone(),
            _ => String::new(),
        }
    }

    pub(crate) fn liq(
        &mut self,
        actor: &Actor,
        command: &str,
        args: Value,
    ) -> Result<Value, String> {
        self.w
            .cli(actor.clone(), command, args)
            .map(|(answer, _)| answer)
            .map_err(|failure| format!("{failure:?}"))
    }
}

pub(crate) struct Group {
    pub(crate) names: Vec<String>,
    pub(crate) group: liquid_core::Group<JoinedRow>,
}

fn titles(desk: &Desk, group: &liquid_core::Group<JoinedRow>) -> Vec<String> {
    group
        .rows
        .iter()
        .map(|row| desk.title(&row.table, &row.row))
        .collect()
}

fn clean(shown: &str) {
    for word in CLOSED {
        assert!(
            !shown.to_lowercase().contains(&word.to_lowercase()),
            "{word} is in {shown}"
        );
    }
}

fn everything_read(desk: &mut Desk, actor: &Actor, reader: &Permission) -> String {
    let columns = desk.tables(reader).columns;
    let mut shown = format!("{:#?}\n", desk.tables(reader));
    let totals = columns
        .iter()
        .flat_map(|column| {
            [Total::Count, Total::Filled, Total::Sum]
                .into_iter()
                .filter(|total| column.field.kind == FieldKind::Number || *total != Total::Sum)
                .map(|total| FieldTotal {
                    field: column.field.id.clone(),
                    total,
                })
        })
        .collect::<Vec<_>>();
    let summed = RowQuery { totals, ..all() };
    shown += &format!("{:#?}\n", desk.rows(reader, &summed));
    for column in &columns {
        let sorted = RowQuery {
            sorts: vec![Sort {
                field: column.field.id.clone(),
                descending: true,
            }],
            ..all()
        };
        shown += &format!("{:#?}\n", desk.rows(reader, &sorted));
        let grouped =
            desk.w
                .joined_groups(reader, &desk.page, &desk.view, &summed, &column.field.id);
        shown += &format!("{grouped:#?}\n");
    }
    for word in ["printer", "waiting", "login", "e"] {
        let found = RowQuery {
            search: Some(word.into()),
            ..all()
        };
        shown += &format!("{:#?}\n", desk.rows(reader, &found));
    }
    let view = desk.view.to_string();
    let page = desk.page.to_string();
    for (command, args) in [
        ("view rows", json!({"view": view})),
        ("view rows", json!({"view": view, "sort": ["Status:desc"]})),
        ("view rows", json!({"view": view, "where": ["Status=Done"]})),
        ("view rows", json!({"view": view, "where": ["Status=Nope"]})),
        ("view rows", json!({"view": view, "sort": ["Nope"]})),
        ("view rows", json!({"view": view, "tab": "Nope"})),
        ("table read", json!({"table": "Tickets"})),
        ("tables", json!({})),
        ("page read", json!({"page": page})),
        ("history", json!({"mine": true})),
        ("history", json!({})),
        ("proposals", json!({})),
    ] {
        let answer = desk.liq(actor, command, args.clone());
        shown += &format!("{command} {args} {answer:#?}\n");
    }
    shown
}

#[test]
fn a_closed_table_shows_in_no_answer_and_changing_it_changes_none() {
    keeps_requests_closed(Desk::new());
    let mut desk = Desk::new();
    let (tickets, login) = (desk.tickets.id.clone(), desk.tickets.rows[0].clone());
    desk.on_row_page(&tickets, &login);
    keeps_requests_closed(desk);
}

fn keeps_requests_closed(mut desk: Desk) {
    let product = desk.product.clone();
    let (actor, reader) = desk.scribe(&[&product]);
    let before = everything_read(&mut desk, &actor, &reader);
    clean(&before);
    assert!(before.contains("Login fails") && before.contains("In progress"));

    let requests = desk.requests.id.clone();
    let (status, cost) = (desk.requests.status.clone(), desk.requests.cost.clone());
    desk.requests
        .add(&mut desk.w, "Login fails too", Some(2), Some(99.0));
    option(&mut desk.w, &requests, &status, "In progress");
    let place = field(&mut desk.w, &requests, "Nope", FieldKind::Text);
    let row = desk.requests.rows[0].clone();
    set_cell(
        &mut desk.w,
        &requests,
        &row,
        &place,
        Cell::Text("login".into()),
    );
    for change in [
        Mutation::RenameField {
            block: requests.clone(),
            field: cost,
            name: "Money".into(),
        },
        Mutation::RenameDatabase {
            block: requests.clone(),
            name: "Tickets".into(),
        },
        Mutation::RemoveRow {
            block: requests,
            row,
        },
    ] {
        apply(&mut desk.w, change).unwrap();
    }
    assert_eq!(before, everything_read(&mut desk, &actor, &reader));
}

#[test]
fn a_reader_learns_only_that_a_table_is_closed() {
    let mut desk = Desk::new();
    let product = desk.product.clone();
    let (actor, reader) = desk.scribe(&[&product]);
    let tables = desk.tables(&reader);
    assert!(tables.incomplete);
    assert_eq!(tables.tables.len(), 1);
    assert!(!desk.tables(&Permission::Owner).incomplete);
    let view = desk.view.to_string();
    let answer = desk
        .liq(&actor, "view rows", json!({"view": view}))
        .unwrap();
    assert_eq!(
        (&answer["incomplete"], &answer["count"]),
        (&json!(true), &json!(3))
    );
    let read = desk
        .liq(&actor, "page read", json!({"page": desk.page.to_string()}))
        .unwrap();
    assert_eq!(
        read["left_out"],
        json!([{"kind": "database", "name": "Everything"}])
    );
    let (closed, never) = (desk.requests.id.to_string(), "0".repeat(32));
    let refused = |desk: &mut Desk, table: &str| {
        desk.liq(&actor, "table read", json!({"table": table}))
            .unwrap_err()
            .replace(table, "")
    };
    assert_eq!(refused(&mut desk, &closed), refused(&mut desk, &never));
}

#[test]
fn a_view_whose_tables_are_all_closed_answers_nothing_but_that() {
    let mut desk = Desk::new();
    let (actor, reader) = desk.scribe(&[]);
    let tables = desk.tables(&reader);
    assert!(tables.incomplete && tables.tables.is_empty());
    assert_eq!(desk.rows(&reader, &all()).count, 0);
    let view = desk.view.to_string();
    let answer = desk
        .liq(&actor, "view rows", json!({"view": view}))
        .unwrap();
    assert_eq!(answer["rows"], json!([]));
    assert_eq!(answer["incomplete"], json!(true));
    clean(&answer.to_string());
}

#[test]
fn a_closed_page_answers_no_view_of_it() {
    let mut desk = Desk::new();
    let grants = read_only(&[&desk.product.clone(), &desk.support.clone()]);
    let role = role(&mut desk.w, grants, vec![]);
    let reader = Permission::Role(role.clone());
    let read = desk.w.joined_rows(&reader, &desk.page, &desk.view, &all());
    assert!(matches!(read, Err(Error::Denied { .. })));
    allow_role(&mut desk.w, role);
    let profile = liquid_core::AgentProfileId::new("scribe");
    let actor = desk
        .w
        .agent_actor("desk", "t", Some(&profile), &mut vec![])
        .unwrap();
    let view = desk.view.to_string();
    let refused = desk
        .liq(&actor, "view rows", json!({"view": view}))
        .unwrap_err();
    assert!(refused.contains("not_found"), "{refused}");
    let read = desk
        .liq(&actor, "table read", json!({"table": "Tickets"}))
        .unwrap();
    assert_eq!(read["views"], json!([]));
}

#[test]
fn a_view_on_a_rows_page_is_as_closed_as_the_rows_table() {
    let mut desk = Desk::new();
    let (requests, printer) = (desk.requests.id.clone(), desk.requests.rows[0].clone());
    desk.on_row_page(&requests, &printer);
    let product = desk.product.clone();
    let (actor, reader) = desk.scribe(&[&product]);
    let (page, view) = (desk.page.clone(), desk.view.clone());
    let status = desk.tickets.status.clone();
    let w = &mut desk.w;
    let both = [desk.tickets.id.clone(), requests];
    let answers = [
        w.joined_tables(&reader, &page, &view).map(|_| ()),
        w.joined_choice(&reader, &page, &view, &both).map(|_| ()),
        w.joined_rows(&reader, &page, &view, &all()).map(|_| ()),
        w.joined_groups(&reader, &page, &view, &all(), &status)
            .map(|_| ()),
    ];
    for answer in answers {
        clean(&format!("{:?}", answer.unwrap_err()));
    }
    let refused = desk
        .liq(&actor, "view rows", json!({"view": view.to_string()}))
        .unwrap_err();
    assert!(refused.contains("not_found"), "{refused}");
    let read = desk
        .liq(&actor, "table read", json!({"table": "Tickets"}))
        .unwrap();
    let listed = read["views"].as_array().unwrap();
    assert!(
        listed
            .iter()
            .all(|known| known["id"] != json!(view.to_string()))
    );
}

#[test]
fn a_view_on_a_rows_page_changes_no_table_its_writer_may_only_read() {
    let mut desk = Desk::new();
    let (tickets, login) = (desk.tickets.id.clone(), desk.tickets.rows[0].clone());
    desk.on_row_page(&tickets, &login);
    let (product, support) = (desk.product.clone(), desk.support.clone());
    let write = |area: &AreaId| Grant {
        target: Target::Area(area.clone()),
        allows: EDIT,
    };
    let mut grants = read_only(&[&support]);
    grants.push(write(&product));
    let role = role(&mut desk.w, grants, vec![]);
    allow_role(&mut desk.w, role);
    let profile = liquid_core::AgentProfileId::new("scribe");
    let actor = desk
        .w
        .agent_actor("desk", "t", Some(&profile), &mut vec![])
        .unwrap();
    let (page, view) = (desk.page.clone(), desk.view.clone());
    let mut add = |block: BlockId| {
        let mutation = Mutation::AddViewRow {
            page: page.clone(),
            view: view.clone(),
            block,
            place: Place::Last,
            cells: vec![],
        };
        desk.w.apply(Request {
            actor: actor.clone(),
            origin: Origin::Ui,
            mutation,
        })
    };
    assert!(matches!(
        add(desk.requests.id.clone()),
        Err(Error::Denied { .. })
    ));
    add(tickets).unwrap();
}

#[test]
fn a_withheld_field_filters_sorts_and_groups_without_telling_its_value() {
    let mut desk = Desk::new();
    let (product, support) = (desk.product.clone(), desk.support.clone());
    let secrets = area(&mut desk.w, "Secrets");
    let vault = table_in_area(&mut desk.w, &secrets, "Vault");
    let amount = field(&mut desk.w, &vault, "Amount", FieldKind::Number);
    let held = row(&mut desk.w, &vault);
    set_cell(&mut desk.w, &vault, &held, &amount, Cell::Number(7700.25));
    for (table, formula) in [
        (
            desk.tickets.id.clone(),
            format!("SUM({{{vault}.{amount}}})"),
        ),
        (desk.requests.id.clone(), "1+1".to_owned()),
    ] {
        let score = field(&mut desk.w, &table, "Score", FieldKind::Formula);
        let set = Mutation::SetFieldFormula {
            block: table,
            field: score,
            formula,
        };
        apply(&mut desk.w, set).unwrap();
    }
    let (_, reader) = desk.scribe(&[&product, &support]);
    let score = desk.column("Score").field.id;
    let query = |sorts: bool, matches: Option<Match>| RowQuery {
        sorts: sorts
            .then(|| Sort {
                field: score.clone(),
                descending: true,
            })
            .into_iter()
            .collect(),
        filters: matches
            .map(|matches| Filter {
                field: score.clone(),
                matches,
            })
            .into_iter()
            .collect(),
        totals: vec![FieldTotal {
            field: score.clone(),
            total: Total::Sum,
        }],
        ..all()
    };
    let requests = desk.requests.id.clone();
    for matches in [
        Match::Empty,
        Match::NotEmpty,
        Match::Above(Cell::Number(50.0)),
    ] {
        let rows = desk.rows(&reader, &query(false, Some(matches)));
        assert!(rows.rows.iter().all(|row| row.table == requests));
    }
    let sorted = desk.rows(&reader, &query(true, None));
    assert_eq!(sorted.count, 5);
    assert!(sorted.rows[..2].iter().all(|row| row.table == requests));
    assert_eq!(sorted.partial, vec![score.clone()]);
    assert!(sorted.rows[2..].iter().all(|row| {
        row.hidden.len() == 1 && row.row.computed.is_empty() && row.table != requests
    }));
    assert!(!format!("{sorted:?}").contains("7700.25"));
    let groups = desk.groups(&reader, &all(), &score);
    assert_eq!(
        groups.iter().map(|group| group.group.count).sum::<usize>(),
        2
    );
}

#[test]
fn an_agent_neither_adds_nor_drops_a_table_it_may_not_read() {
    let mut desk = Desk::new();
    let (product, support) = (desk.product.clone(), desk.support.clone());
    let (actor, _) = desk.scribe(&[&product]);
    let choose = |desk: &mut Desk, tables: Vec<BlockId>| {
        let mutation = Mutation::SetViewTables {
            page: desk.page.clone(),
            view: desk.view.clone(),
            tables,
        };
        desk.w.apply(Request {
            actor: actor.clone(),
            origin: Origin::Ui,
            mutation,
        })
    };
    let (tickets, requests) = (desk.tickets.id.clone(), desk.requests.id.clone());
    let dropped = choose(&mut desk, vec![tickets.clone()]);
    assert!(matches!(dropped, Err(Error::Denied { ref table, .. }) if table.is_empty()));
    desk.choose(std::slice::from_ref(&tickets));
    let added = choose(&mut desk, vec![tickets.clone(), requests.clone()]);
    assert!(matches!(added, Err(Error::Denied { ref table, .. }) if table.is_empty()));
    let mut grants = read_only(&[&product, &support]);
    grants.push(Grant {
        target: Target::Area(desk_home(&mut desk.w)),
        allows: EDIT,
    });
    let role = role(&mut desk.w, grants, vec![]);
    allow_role(&mut desk.w, role);
    choose(&mut desk, vec![tickets, requests]).unwrap();
}

fn desk_home(w: &mut Workspace) -> AreaId {
    let areas = w.areas().unwrap();
    areas
        .into_iter()
        .find(|area| area.name == "Private")
        .unwrap()
        .id
}

#[test]
fn fields_and_values_of_one_name_join_and_the_first_field_is_the_title() {
    let mut desk = Desk::new();
    let tables = desk.tables(&Permission::Owner);
    let shown: Vec<(&str, FieldKind, usize, bool)> = tables
        .columns
        .iter()
        .map(|column| {
            (
                column.field.name.as_str(),
                column.field.kind,
                column.members.len(),
                column.shown,
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            ("Name", FieldKind::Text, 2, true),
            ("Table", FieldKind::Select, 0, true),
            ("Status", FieldKind::Select, 2, true),
            ("Cost", FieldKind::Number, 2, true),
            ("Customer", FieldKind::Text, 1, false),
        ]
    );
    let status = desk.column("Status");
    assert_eq!(status.field.id, desk.tickets.status);
    let values: Vec<&str> = status
        .field
        .options
        .iter()
        .map(|option| option.name.as_str())
        .collect();
    assert_eq!(
        values,
        [
            "Backlog",
            "In progress",
            "Done",
            "Waiting for customer",
            "Solved"
        ]
    );
    let groups = desk.groups(&Permission::Owner, &all(), &status.field.id);
    let names: Vec<Vec<String>> = groups.into_iter().map(|group| group.names).collect();
    assert_eq!(
        names,
        [
            vec!["Someday"],
            vec!["Login fails", "Printer jams"],
            vec![],
            vec!["Dark mode"],
            vec!["Refund"],
            vec![],
        ]
    );
}

#[test]
fn a_choice_of_tables_tells_what_it_joins_before_it_is_saved() {
    let mut desk = Desk::new();
    let both = [desk.tickets.id.clone(), desk.requests.id.clone()];
    desk.choose(&both[..1]);
    let before = desk.tables(&Permission::Owner);
    let (page, view) = (desk.page.clone(), desk.view.clone());
    let told = desk
        .w
        .joined_choice(&Permission::Owner, &page, &view, &both)
        .unwrap();
    assert_eq!(desk.tables(&Permission::Owner), before);
    let product = desk.product.clone();
    let (_, reader) = desk.scribe(&[&product]);
    let less = desk.w.joined_choice(&reader, &page, &view, &both).unwrap();
    assert!(less.incomplete);
    clean(&format!("{less:#?}"));
    desk.choose(&both);
    assert_eq!(desk.tables(&Permission::Owner), told);
}

#[test]
fn a_rename_leaves_joined_fields_and_values_together() {
    let mut desk = Desk::new();
    let requests = desk.requests.id.clone();
    let status = desk.requests.status.clone();
    for change in [
        Mutation::RenameField {
            block: requests.clone(),
            field: status.clone(),
            name: "Stand".into(),
        },
        Mutation::SetOption {
            block: requests,
            field: status,
            option: desk.requests.values[0].clone(),
            name: "Neu".into(),
            color: 3,
        },
    ] {
        apply(&mut desk.w, change).unwrap();
    }
    let column = desk.column("Status");
    assert_eq!(column.members.len(), 2);
    let groups = desk.groups(&Permission::Owner, &all(), &column.field.id);
    assert_eq!(groups[1].names, ["Login fails", "Printer jams"]);
}

#[test]
fn a_field_of_another_type_stays_apart_until_someone_decides() {
    let mut desk = Desk::new();
    let (tickets, requests) = (desk.tickets.id.clone(), desk.requests.id.clone());
    field(&mut desk.w, &tickets, "Points", FieldKind::Number);
    let points = field(&mut desk.w, &requests, "points", FieldKind::Text);
    let apart = |desk: &mut Desk| -> Vec<(String, bool)> {
        desk.tables(&Permission::Owner)
            .columns
            .into_iter()
            .filter(|column| column.field.name.to_lowercase().starts_with("points"))
            .map(|column| (column.field.name, column.check))
            .collect()
    };
    assert_eq!(
        apart(&mut desk),
        [("Points".into(), false), ("points (Requests)".into(), true)]
    );
    let keep = Mutation::JoinField {
        page: desk.page.clone(),
        view: desk.view.clone(),
        table: requests.clone(),
        field: points.clone(),
        column: None,
    };
    apply(&mut desk.w, keep).unwrap();
    assert!(!apart(&mut desk)[1].1);
    let convert = Mutation::SetFieldKind {
        block: requests.clone(),
        field: points.clone(),
        kind: FieldKind::Number,
        several: false,
    };
    apply(&mut desk.w, convert).unwrap();
    assert_eq!(apart(&mut desk).len(), 2);
    let column = desk.column("Points").field.id;
    let join = Mutation::JoinField {
        page: desk.page.clone(),
        view: desk.view.clone(),
        table: requests.clone(),
        field: points.clone(),
        column: Some(column),
    };
    apply(&mut desk.w, join).unwrap();
    let joined = desk.column("Points");
    assert_eq!(
        joined.members[1],
        ColumnMember {
            table: requests,
            field: points
        }
    );
}

#[test]
fn values_placed_together_share_a_group_and_the_rest_keeps_its_own() {
    let mut desk = Desk::new();
    let solved = desk.requests.values[2].clone();
    let done = desk.tickets.values[2].clone();
    let place = Mutation::JoinValue {
        page: desk.page.clone(),
        view: desk.view.clone(),
        table: desk.requests.id.clone(),
        option: solved.clone(),
        value: Some(done.clone()),
    };
    apply(&mut desk.w, place).unwrap();
    desk.requests.add(&mut desk.w, "Paid back", Some(2), None);
    let status = desk.column("Status").field.id;
    let shown = RowQuery {
        filters: vec![Filter {
            field: status,
            matches: Match::Is(Cell::Select(done)),
        }],
        ..all()
    };
    assert_eq!(desk.names(&shown), ["Dark mode", "Paid back"]);
    let status = desk.requests.status.clone();
    let rows = desk.rows(&Permission::Owner, &shown);
    assert_eq!(rows.rows[1].row.cell(&status), Some(&Cell::Select(solved)));
}

#[test]
fn rows_of_all_tables_filter_sort_search_and_total_as_one() {
    let mut desk = Desk::new();
    let (cost, table) = (desk.column("Cost").field.id, desk.column("Table").field.id);
    let by_cost = |descending| Sort {
        field: cost.clone(),
        descending,
    };
    let query = RowQuery {
        sorts: vec![by_cost(false)],
        ..all()
    };
    assert_eq!(
        desk.names(&query),
        [
            "Dark mode",
            "Printer jams",
            "Login fails",
            "Refund",
            "Someday"
        ]
    );
    let query = RowQuery {
        sorts: vec![by_cost(true)],
        start: 1,
        limit: 2,
        totals: vec![
            FieldTotal {
                field: cost.clone(),
                total: Total::Sum,
            },
            FieldTotal {
                field: table.clone(),
                total: Total::Count,
            },
        ],
        ..all()
    };
    assert_eq!(desk.names(&query), ["Login fails", "Printer jams"]);
    let read = desk.rows(&Permission::Owner, &query);
    assert_eq!(read.count, 5);
    let totals: Vec<_> = read.totals.into_iter().map(|(_, total)| total).collect();
    assert_eq!(
        totals,
        [
            liquid_core::Value::Number(32.0),
            liquid_core::Value::Number(5.0)
        ]
    );
    let search = RowQuery {
        search: Some("WAITING".into()),
        ..all()
    };
    assert_eq!(desk.names(&search), ["Refund"]);
    let requests = OptionId::parse(desk.requests.id.as_str()).unwrap();
    let only = RowQuery {
        filters: vec![Filter {
            field: table.clone(),
            matches: Match::Is(Cell::Select(requests)),
        }],
        ..all()
    };
    assert_eq!(desk.names(&only), ["Printer jams", "Refund"]);
    let customer = desk.column("Customer").field.id;
    let missing = RowQuery {
        filters: vec![Filter {
            field: customer.clone(),
            matches: Match::Empty,
        }],
        sorts: vec![Sort {
            field: customer,
            descending: true,
        }],
        ..all()
    };
    assert_eq!(desk.names(&missing).len(), 4);
    let groups = desk.groups(&Permission::Owner, &all(), &table);
    assert_eq!(
        groups
            .iter()
            .map(|group| group.names.len())
            .collect::<Vec<_>>(),
        [3, 2]
    );
}

fn numbered(desk: &mut Desk) -> FieldId {
    let known = [
        (desk.tickets.id.clone(), "APP"),
        (desk.requests.id.clone(), "REQ"),
    ];
    for (block, prefix) in known {
        let add = Mutation::AddIdField {
            block,
            place: Place::First,
            name: "ID".into(),
            prefix: prefix.into(),
            numbers: None,
        };
        apply(&mut desk.w, add).unwrap();
    }
    let column = desk.column("ID");
    assert_eq!(
        (column.members.len(), column.field.kind),
        (2, FieldKind::Id)
    );
    column.field.id
}

fn by_id(id: &FieldId, matches: Match) -> RowQuery {
    RowQuery {
        filters: vec![Filter {
            field: id.clone(),
            matches,
        }],
        ..all()
    }
}

fn typed(id: &str) -> Cell {
    Cell::Text(id.into())
}

#[test]
fn a_row_in_a_joined_view_shows_the_id_and_the_title_of_its_own_table() {
    let mut desk = Desk::new();
    let id = numbered(&mut desk);
    let shown = desk.tables(&Permission::Owner);
    let titles = [&desk.tickets.title, &desk.requests.title];
    let members = shown.columns[0].members.iter().map(|member| &member.field);
    assert!(members.eq(titles));
    let known = |desk: &mut Desk, query: &RowQuery| -> Vec<String> {
        let rows = desk.rows(&Permission::Owner, query).rows;
        rows.iter()
            .map(|row| {
                let mut cells = row.row.cells.iter();
                let shown = cells.find_map(|(_, cell)| match cell {
                    Cell::Id(id) => Some(id.to_string()),
                    _ => None,
                });
                format!("{} {}", shown.unwrap(), desk.title(&row.table, &row.row))
            })
            .collect()
    };
    let sorted = |descending| RowQuery {
        sorts: vec![Sort {
            field: id.clone(),
            descending,
        }],
        ..all()
    };
    let mut every = [
        "APP-1 Login fails",
        "APP-2 Dark mode",
        "APP-3 Someday",
        "REQ-1 Printer jams",
        "REQ-2 Refund",
    ];
    assert_eq!(known(&mut desk, &sorted(false)), every);
    every.reverse();
    assert_eq!(known(&mut desk, &sorted(true)), every);

    for block in [desk.tickets.id.clone(), desk.requests.id.clone()] {
        let row = Mutation::AddColumn {
            page: desk.page.clone(),
            view: desk.view.clone(),
            tables: vec![block],
            name: "Second".into(),
            kind: FieldKind::Id,
            column: None,
        };
        assert_eq!(apply(&mut desk.w, row).unwrap_err(), Error::WrongKind);
    }
}

#[test]
fn an_id_finds_only_the_row_of_the_table_it_names_in_a_joined_view() {
    let mut desk = Desk::new();
    let id = numbered(&mut desk);
    let mut found = |matches| desk.names(&by_id(&id, matches));
    assert_eq!(found(Match::Is(typed("app 2"))), ["Dark mode"]);
    assert_eq!(found(Match::Is(typed("REQ-2"))), ["Refund"]);
    assert_eq!(found(Match::Is(typed("2"))), ["Dark mode", "Refund"]);
    assert_eq!(
        found(Match::Above(typed("APP-1"))),
        ["Dark mode", "Someday"]
    );
    assert_eq!(
        found(Match::IsNot(typed("APP-2"))),
        ["Login fails", "Someday", "Printer jams", "Refund"]
    );
    assert_eq!(found(Match::Contains("req2".into())), ["Refund"]);
    assert_eq!(
        found(Match::Contains("REQ".into())),
        ["Printer jams", "Refund"]
    );

    let (block, field) = {
        let known = desk.w.database(&desk.tickets.id).unwrap().unwrap();
        (desk.tickets.id.clone(), known.fields[0].id.clone())
    };
    let prefix = "NEW".into();
    apply(
        &mut desk.w,
        Mutation::SetPrefix {
            block,
            field,
            prefix,
        },
    )
    .unwrap();
    for text in ["app-2", "new2"] {
        let search = RowQuery {
            search: Some(text.into()),
            ..all()
        };
        assert_eq!(desk.names(&search), ["Dark mode"]);
        let filter = by_id(&id, Match::Is(typed(text)));
        assert_eq!(desk.names(&filter), ["Dark mode"]);
    }
}

#[test]
fn a_filter_by_id_keeps_its_row_when_the_view_takes_or_leaves_a_table() {
    let mut desk = Desk::new();
    let both = [desk.tickets.id.clone(), desk.requests.id.clone()];
    numbered(&mut desk);
    desk.choose(&both[..1]);
    let tab = |desk: &mut Desk| {
        let shown = desk.w.view(&desk.page, &desk.view).unwrap().unwrap();
        shown.tabs[0].clone()
    };
    let field = desk.w.database(&both[0]).unwrap().unwrap().fields[0]
        .id
        .clone();
    let filter = |desk: &mut Desk, field: &FieldId, text: &str| Mutation::SetTabFilter {
        page: desk.page.clone(),
        view: desk.view.clone(),
        tab: tab(desk).id,
        filters: by_id(field, Match::Is(typed(text))).filters,
    };
    let two = filter(&mut desk, &field, "APP-2");
    apply(&mut desk.w, two).unwrap();
    assert_eq!(
        tab(&mut desk).setup.filters[0].matches,
        Match::Is(Cell::Number(2.0))
    );

    desk.choose(&both);
    let kept = tab(&mut desk).setup.filters;
    assert_eq!(kept[0].matches, Match::Is(typed("APP-2")));
    let query = RowQuery {
        filters: kept,
        ..all()
    };
    assert_eq!(desk.names(&query), ["Dark mode"]);
    let column = desk.column("ID").field.id;
    let nonsense = filter(&mut desk, &column, "soon");
    assert_eq!(
        apply(&mut desk.w, nonsense).unwrap_err(),
        Error::Refused("“soon” is no ID.".into())
    );

    desk.choose(&both[..1]);
    let back = tab(&mut desk).setup.filters;
    assert_eq!(back, by_id(&field, Match::Is(Cell::Number(2.0))).filters);
}

#[test]
fn a_changed_cell_shows_at_once_in_a_joined_view() {
    let mut desk = Desk::new();
    let cost = desk.column("Cost").field.id;
    let query = RowQuery {
        sorts: vec![Sort {
            field: cost,
            descending: false,
        }],
        limit: 1,
        ..all()
    };
    assert_eq!(desk.names(&query), ["Dark mode"]);
    let row = desk.requests.rows[1].clone();
    let (table, field) = (desk.requests.id.clone(), desk.requests.cost.clone());
    set_cell(&mut desk.w, &table, &row, &field, Cell::Number(1.0));
    assert_eq!(desk.names(&query), ["Refund"]);
    desk.w.undo(&owner()).unwrap();
    assert_eq!(desk.names(&query), ["Dark mode"]);
}

#[test]
fn a_formula_joins_the_column_of_its_result() {
    let mut desk = Desk::new();
    let tickets = desk.tickets.id.clone();
    let requests = desk.requests.id.clone();
    let total = field(&mut desk.w, &tickets, "Total", FieldKind::Formula);
    let set = Mutation::SetFieldFormula {
        block: tickets.clone(),
        field: total,
        formula: format!("{{{}}}*2", desk.tickets.cost),
    };
    apply(&mut desk.w, set).unwrap();
    let plain = field(&mut desk.w, &requests, "total", FieldKind::Number);
    let row = desk.requests.rows[0].clone();
    set_cell(&mut desk.w, &requests, &row, &plain, Cell::Number(7.0));
    let column = desk.column("Total");
    assert_eq!(
        (column.members.len(), column.field.kind),
        (2, FieldKind::Number)
    );
    let query = RowQuery {
        sorts: vec![Sort {
            field: column.field.id.clone(),
            descending: true,
        }],
        filters: vec![Filter {
            field: column.field.id,
            matches: Match::Above(Cell::Number(6.0)),
        }],
        ..all()
    };
    assert_eq!(desk.names(&query), ["Login fails", "Printer jams"]);
}

#[test]
fn a_group_by_a_yes_or_no_formula_reads_the_rows_it_counts() {
    let mut desk = Desk::new();
    let [tickets, requests] = [&desk.tickets, &desk.requests].map(|sheet| sheet.id.clone());
    let cheap = field(&mut desk.w, &tickets, "Cheap", FieldKind::Formula);
    let set = Mutation::SetFieldFormula {
        block: tickets.clone(),
        field: cheap,
        formula: format!("1/{{{}}} > 0.3", desk.tickets.cost),
    };
    apply(&mut desk.w, set).unwrap();
    desk.choose(&[requests.clone(), tickets]);
    let others = ["Printer jams", "Refund"];
    let grouped = |desk: &mut Desk, kind| {
        let column = desk.column("Cheap").field;
        assert_eq!(column.kind, kind);
        let groups = desk.groups(&Permission::Owner, &all(), &column.id);
        for Group { names, group } in &groups {
            let matches = match &group.value {
                Cell::Empty => Match::Empty,
                value => Match::Is(value.clone()),
            };
            let within = Filter {
                field: column.id.clone(),
                matches,
            };
            let query = RowQuery {
                within: vec![within],
                ..all()
            };
            assert_eq!(&desk.names(&query), names, "{:?}", group.value);
        }
        let shown = groups.into_iter();
        shown
            .map(|group| (group.group.value, group.names))
            .collect::<Vec<_>>()
    };
    let named = |names: &[&str]| names.iter().map(ToString::to_string).collect::<Vec<_>>();
    assert_eq!(
        grouped(&mut desk, FieldKind::Formula),
        [
            (Cell::Empty, named(&[others[0], others[1], "Someday"])),
            (Cell::Checkbox(false), named(&["Login fails"])),
            (Cell::Checkbox(true), named(&["Dark mode"])),
        ]
    );
    field(&mut desk.w, &requests, "Cheap", FieldKind::Checkbox);
    assert_eq!(
        grouped(&mut desk, FieldKind::Checkbox),
        [
            (
                Cell::Checkbox(false),
                named(&[others[0], others[1], "Login fails", "Someday"])
            ),
            (Cell::Checkbox(true), named(&["Dark mode"])),
        ]
    );
}

#[test]
fn liq_reads_a_view_by_its_columns_and_names_each_rows_table() {
    let mut desk = Desk::new();
    let (product, support) = (desk.product.clone(), desk.support.clone());
    let (actor, _) = desk.scribe(&[&product, &support]);
    let view = desk.view.to_string();
    let answer = desk
        .liq(
            &actor,
            "view rows",
            json!({"view": view, "where": ["Status=Backlog"], "sort": ["Cost"], "limit": 1}),
        )
        .unwrap();
    assert_eq!(
        (&answer["count"], &answer["incomplete"], &answer["cursor"]),
        (&json!(2), &json!(false), &json!("1"))
    );
    let row = &answer["rows"][0];
    assert_eq!(row["tableName"], json!("Requests"));
    assert_eq!(row["id"], json!(desk.requests.rows[0].to_string()));
    assert_eq!(
        row["cells"],
        json!({"Name": "Printer jams", "Status": "backlog", "Cost": 4.0, "Customer": "Acme"})
    );
    let wrong = desk
        .liq(
            &actor,
            "view rows",
            json!({"view": view, "where": ["Status=Lost"]}),
        )
        .unwrap_err();
    assert!(
        wrong.contains("bad_value") && wrong.contains("Waiting for customer"),
        "{wrong}"
    );
    let plain = desk
        .liq(&actor, "table read", json!({"table": "Requests"}))
        .unwrap();
    assert_eq!(plain["views"][0]["tables"], json!(["Tickets", "Requests"]));
    let (_, single) = table(&mut desk.w, &desk.page.clone(), "Notes");
    let owner_role = liquid_core::Template::CanManage;
    let manager = scribe(&mut desk.w, owner_role);
    let one = desk
        .liq(&manager, "view rows", json!({"view": single.to_string()}))
        .unwrap();
    assert_eq!(
        (&one["count"], &one["incomplete"]),
        (&json!(0), &json!(false))
    );
}

#[test]
fn an_action_on_a_joined_view_names_no_table() {
    let mut desk = Desk::new();
    let titles: Vec<String> = crate::entries(&mut desk.w)
        .into_iter()
        .map(|entry| entry.title)
        .collect();
    let chosen = titles
        .iter()
        .find(|title| title.contains("the Tables of"))
        .unwrap();
    assert!(!chosen.contains("Requests"), "{chosen}");
    let kept: Vec<Action> = desk.w.history(None, 1).unwrap();
    assert_eq!(kept.len(), 1);
}

#[test]
fn a_formula_that_hides_every_row_still_names_what_the_view_reads() {
    let mut desk = Desk::new();
    let tickets = desk.tickets.id.clone();
    let vault = table_in_area(&mut desk.w, &desk.support.clone(), "Vault");
    let amount = field(&mut desk.w, &vault, "Amount", FieldKind::Number);
    let score = field(&mut desk.w, &tickets, "Score", FieldKind::Formula);
    let set = Mutation::SetFieldFormula {
        block: tickets,
        field: score,
        formula: format!("SUM({{{vault}.{amount}}})"),
    };
    apply(&mut desk.w, set).unwrap();
    let score = desk.column("Score").field.id;
    let hidden = RowQuery {
        filters: vec![Filter {
            field: score.clone(),
            matches: Match::Above(Cell::Number(1.0)),
        }],
        ..all()
    };
    let summed = RowQuery {
        limit: 0,
        totals: vec![FieldTotal {
            field: score,
            total: Total::Sum,
        }],
        ..all()
    };
    for query in [hidden, summed] {
        let read = desk.rows(&Permission::Owner, &query);
        assert!(read.rows.is_empty());
        let named = format!("{:?}", read.uses);
        assert!(named.contains(vault.as_str()), "{named}");
        assert_eq!(read.uses.len(), 1);
    }
}

#[test]
fn an_unknown_sort_direction_is_refused() {
    let mut desk = Desk::new();
    let (product, support) = (desk.product.clone(), desk.support.clone());
    let (actor, _) = desk.scribe(&[&product, &support]);
    let view = desk.view.to_string();
    for (command, named) in [
        ("view rows", json!({"view": view})),
        ("table rows", json!({"table": "Tickets"})),
    ] {
        let first = |desk: &mut Desk, sort: &str| {
            let mut args = named.clone();
            args["sort"] = json!([sort]);
            args["limit"] = json!(1);
            let read = desk.liq(&actor, command, args)?;
            Ok::<_, String>(read["rows"][0]["cells"]["Cost"].clone())
        };
        let refused = first(&mut desk, "Cost:dsec").unwrap_err();
        assert!(
            refused.contains("usage") && refused.contains("dsec"),
            "{refused}"
        );
        let lowest = first(&mut desk, "Cost").unwrap();
        assert_eq!(first(&mut desk, "Cost:asc").unwrap(), lowest);
        assert_ne!(first(&mut desk, "Cost:desc").unwrap(), lowest);
    }
}

#[test]
fn a_formula_joins_a_field_only_when_every_answer_of_it_is_of_that_kind() {
    let mut desk = Desk::new();
    let ideas = table_in_area(&mut desk.w, &desk.support.clone(), "Ideas");
    let cost = field(&mut desk.w, &ideas, "Cost", FieldKind::Formula);
    let both = [desk.tickets.id.clone(), ideas.clone()];
    desk.choose(&both);
    for (formula, joins) in [
        ("IF(FALSE, 42, 7)", true),
        ("IF(FALSE, 42)", false),
        ("IF(FALSE, \"none\")", false),
    ] {
        let set = Mutation::SetFieldFormula {
            block: ideas.clone(),
            field: cost.clone(),
            formula: formula.into(),
        };
        apply(&mut desk.w, set).unwrap();
        let column = desk.column("Cost");
        assert_eq!(column.members.len() == 2, joins, "{formula}");
    }
}
