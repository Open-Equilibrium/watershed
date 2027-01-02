use liquid_core::{
    Action, Actor, AreaId, BlockId, Cell, Created, Error, FieldId, FieldKind, FieldTotal, Filter,
    Grant, JoinedColumn, JoinedRow, JoinedRows, JoinedTables, Layout, Match, Mutation, OptionId,
    Origin, PageId, Permission, Place, RowId, RowQuery, Sensitive, Sort, TabSetup, Target, Total,
    ViewId,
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
    let (id, title) = titled_table(w, area, name);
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
        let added = filled_row(w, &self.id, &self.title, Cell::Text(name.into()));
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
        .map(|area| grant(Target::Area((*area).clone()), READ))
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
        let choose = view_tables(&self.page, &self.view, tables.to_vec());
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
        grants.push(grant(Target::Area(home), EDIT));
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
            sorts: vec![sorted_by(&column.field.id, true)],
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
fn a_saved_table_filter_excludes_other_tables_when_its_table_is_closed() {
    let rows = |both: bool| {
        let mut desk = Desk::new();
        let column = desk.column("Table").field;
        let requested = column
            .options
            .iter()
            .find(|it| it.name == "Requests")
            .unwrap();
        let only = filter(&column.id, Match::Is(Cell::Select(requested.id.clone())));
        let tab = desk.w.view(&desk.page, &desk.view).unwrap().unwrap().tabs[0]
            .id
            .clone();
        let change = Mutation::SetTab {
            target: (desk.page.clone(), desk.view.clone()).into(),
            tab: tab.clone(),
            change: tab_change(|it| it.filters = Some(vec![only])),
        };
        apply(&mut desk.w, change).unwrap();
        let (product, support) = (desk.product.clone(), desk.support.clone());
        let mut areas = vec![&product];
        if both {
            areas.push(&support);
        }
        let (actor, _) = desk.scribe(&areas);
        let args = json!({"view": desk.view.to_string(), "tab": tab.to_string()});
        desk.liq(&actor, "view rows", args).unwrap()
    };
    let answer = rows(true);
    assert_eq!(answer["count"], 2);
    assert!(
        answer["rows"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["tableName"] == "Requests")
    );
    let answer = rows(false);
    assert_eq!(answer["incomplete"], true);
    assert_eq!(answer["rows"], json!([]));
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
        rename_field(&requests, &cost, "Money"),
        Mutation::RenameDatabase {
            block: requests.clone(),
            name: "Tickets".into(),
        },
        row_removal(&requests, &row),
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
    let write = |area: &AreaId| grant(Target::Area(area.clone()), EDIT);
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
        desk.w.apply(request_by(&actor, Origin::Ui, mutation))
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
    filled_row(&mut desk.w, &vault, &amount, Cell::Number(7700.25));
    for (table, formula) in [
        (
            desk.tickets.id.clone(),
            format!("SUM({{{vault}.{amount}}})"),
        ),
        (desk.requests.id.clone(), "1+1".to_owned()),
    ] {
        let score = field(&mut desk.w, &table, "Score", FieldKind::Formula);
        apply(&mut desk.w, formula_change(&table, &score, &formula)).unwrap();
    }
    let (_, reader) = desk.scribe(&[&product, &support]);
    let score = desk.column("Score").field.id;
    let query = |sorts: bool, matches: Option<Match>| RowQuery {
        sorts: sorts.then(|| sorted_by(&score, true)).into_iter().collect(),
        filters: matches
            .map(|matches| filter(&score, matches))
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
    let hidden = RowQuery {
        totals: Vec::new(),
        ..query(false, Some(Match::Above(Cell::Number(9000.0))))
    };
    let read = desk.rows(&Permission::Owner, &hidden);
    assert!(read.rows.is_empty());
    assert!(format!("{:?}", read.uses).contains(vault.as_str()));
}

#[test]
fn an_agent_neither_adds_nor_drops_a_table_it_may_not_read() {
    let mut desk = Desk::new();
    let (product, support) = (desk.product.clone(), desk.support.clone());
    let (actor, _) = desk.scribe(&[&product]);
    let choose = |desk: &mut Desk, tables: Vec<BlockId>| {
        let mutation = view_tables(&desk.page, &desk.view, tables);
        desk.w.apply(request_by(&actor, Origin::Ui, mutation))
    };
    let (tickets, requests) = (desk.tickets.id.clone(), desk.requests.id.clone());
    let dropped = choose(&mut desk, vec![tickets.clone()]);
    assert!(matches!(dropped, Err(Error::Denied { ref table, .. }) if table.is_empty()));
    desk.choose(std::slice::from_ref(&tickets));
    let added = choose(&mut desk, vec![tickets.clone(), requests.clone()]);
    assert!(matches!(added, Err(Error::Denied { ref table, .. }) if table.is_empty()));
    let mut grants = read_only(&[&product, &support]);
    grants.push(grant(Target::Area(desk_home(&mut desk.w)), EDIT));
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

    let requests = desk.requests.id.clone();
    let rename = Mutation::RenameField {
        block: requests.clone(),
        field: desk.requests.status.clone(),
        name: "Stand".into(),
    };
    apply(&mut desk.w, rename).unwrap();
    assert_eq!(desk.column("Status").members.len(), 2);

    let tickets = desk.tickets.id.clone();
    let total = field(&mut desk.w, &tickets, "Total", FieldKind::Formula);
    let set = Mutation::SetFieldFormula {
        block: tickets,
        field: total,
        formula: format!("{{{}}}*2", desk.tickets.cost),
    };
    apply(&mut desk.w, set).unwrap();
    field(&mut desk.w, &requests, "total", FieldKind::Number);
    let column = desk.column("Total");
    assert_eq!(
        (column.members.len(), column.field.kind),
        (2, FieldKind::Number)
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

fn numbered(desk: &mut Desk) -> FieldId {
    let known = [
        (desk.tickets.id.clone(), "APP"),
        (desk.requests.id.clone(), "REQ"),
    ];
    for (block, prefix) in known {
        apply(&mut desk.w, id_field(&block, prefix)).unwrap();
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
        filters: vec![filter(id, matches)],
        ..all()
    }
}

fn typed(id: &str) -> Cell {
    Cell::Text(id.into())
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
    let filter = |desk: &mut Desk, field: &FieldId, text: &str| Mutation::SetTab {
        target: (desk.page.clone(), desk.view.clone()).into(),
        tab: tab(desk).id,
        change: tab_change(|it| it.filters = Some(by_id(field, Match::Is(typed(text))).filters)),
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
    let titles: Vec<String> = crate::workspace::entries(&mut desk.w)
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
fn an_id_is_told_apart_by_the_table_it_names_in_a_joined_view() {
    let mut desk = Desk::new();
    let both = [desk.tickets.id.clone(), desk.requests.id.clone()];
    for (block, prefix) in both.iter().zip(["APP", "REQ"]) {
        let add = Mutation::AddIdField {
            block: block.clone(),
            place: Place::First,
            name: "ID".into(),
            prefix: prefix.into(),
            numbers: None,
        };
        apply(&mut desk.w, add).unwrap();
    }
    let id = desk.column("ID").field.id;
    let sorted = RowQuery {
        sorts: vec![Sort {
            field: id.clone(),
            descending: false,
        }],
        ..all()
    };
    assert_eq!(
        desk.names(&sorted),
        [
            "Login fails",
            "Dark mode",
            "Someday",
            "Printer jams",
            "Refund"
        ]
    );
    let is = |field: FieldId, text: &str| Filter {
        field,
        matches: Match::Is(Cell::Text(text.into())),
    };
    let found = RowQuery {
        filters: vec![is(id, "REQ-2")],
        ..all()
    };
    assert_eq!(desk.names(&found), ["Refund"]);

    desk.choose(&both[..1]);
    let native = desk.w.database(&both[0]).unwrap().unwrap().fields[0]
        .id
        .clone();
    let shown = desk.w.view(&desk.page, &desk.view).unwrap().unwrap();
    let filter = Mutation::SetTab {
        target: (desk.page.clone(), desk.view.clone()).into(),
        tab: shown.tabs[0].id.clone(),
        change: tab_change(|it| it.filters = Some(vec![is(native, "APP-2")])),
    };
    apply(&mut desk.w, filter).unwrap();
    desk.choose(&both);
    let shown = desk.w.view(&desk.page, &desk.view).unwrap().unwrap();
    let kept = &shown.tabs[0].setup.filters[0].matches;
    assert_eq!(*kept, Match::Is(Cell::Text("APP-2".into())));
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
fn joined_checkbox_totals_exclude_tables_without_the_field_from_filled() {
    let mut desk = Desk::new();
    let paid = field(&mut desk.w, &desk.tickets.id, "Paid", FieldKind::Checkbox);
    set_cell(
        &mut desk.w,
        &desk.tickets.id,
        &desk.tickets.rows[0],
        &paid,
        Cell::Checkbox(true),
    );
    let id = desk.column("Paid").field.id;
    for (matches, total, expected) in [
        (Match::Empty, Total::Empty, 2),
        (Match::NotEmpty, Total::Filled, 3),
    ] {
        let mut query = all();
        query.filters.push(filter(&id, matches));
        assert_eq!(desk.rows(&Permission::Owner, &query).count, expected);
        query.filters.clear();
        query.totals.push(FieldTotal {
            field: id.clone(),
            total,
        });
        let rows = desk.rows(&Permission::Owner, &query);
        assert_eq!(
            rows.totals[0].1,
            liquid_core::Value::Number(expected as f64)
        );
    }
}

#[test]
fn joined_footers_exclude_formula_errors_from_empty_and_filled() {
    let mut desk = Desk::new();
    for table in [&desk.tickets.id, &desk.requests.id] {
        let f = field(&mut desk.w, table, "Result", FieldKind::Formula);
        set_formula(&mut desk.w, table, &f, "1/0");
    }
    let field = desk.column("Result").field.id;
    let mut query = all();
    for total in [Total::Empty, Total::Filled] {
        query.totals = vec![FieldTotal {
            field: field.clone(),
            total,
        }];
        let rows = desk.rows(&Permission::Owner, &query);
        assert_eq!(rows.totals[0].1, liquid_core::Value::Number(0.));
    }
}

#[test]
fn joined_formula_errors_load_only_through_the_empty_group() {
    let mut desk = Desk::new();
    for table in [&desk.tickets.id, &desk.requests.id] {
        let rate = field(&mut desk.w, table, "Rate", FieldKind::Formula);
        set_formula(&mut desk.w, table, &rate, "1/0");
    }
    let rate = desk.column("Rate").field.id;
    let owner = Permission::Owner;
    let groups = desk.groups(&owner, &all(), &rate);
    let mut query = all();
    query.within.push(filter(&rate, Match::Empty));
    assert_eq!(desk.rows(&owner, &query).count, groups[0].group.count);
    query.filters = std::mem::take(&mut query.within);
    assert_eq!(desk.rows(&owner, &query).count, 0);
}

#[test]
fn checkbox_group_loads_the_rows_it_counts() {
    let mut desk = Desk::new();
    field(&mut desk.w, &desk.tickets.id, "Paid", FieldKind::Checkbox);
    let mut request = None;
    for (formula, unchecked) in [(None, 3), (Some("1=2"), 5), (Some("1/0=2"), 3)] {
        if let Some(formula) = formula {
            let f = request.get_or_insert_with(|| {
                field(&mut desk.w, &desk.requests.id, "Paid", FieldKind::Formula)
            });
            set_formula(&mut desk.w, &desk.requests.id, f, formula);
        }
        let id = desk.column("Paid").field.id;
        let groups = desk.groups(&Permission::Owner, &all(), &id);
        for (value, count) in [
            (Cell::Checkbox(false), unchecked),
            (Cell::Empty, 5 - unchecked),
        ] {
            let mut query = all();
            query.within.push(filter(&id, Match::Is(value.clone())));
            let group = groups.iter().find(|g| g.group.value == value);
            assert_eq!(group.map_or(0, |g| g.group.count), count);
            assert_eq!(desk.names(&query), group.map_or(&[][..], |g| &g.names));
        }
    }
}

#[test]
fn footer_tracks_the_remaining_cost_column() {
    let mut desk = Desk::new();
    let both = [desk.tickets.id.clone(), desk.requests.id.clone()];
    desk.choose(&both[..1]);
    let tab = |desk: &mut Desk| {
        desk.w
            .view(&desk.page, &desk.view)
            .unwrap()
            .unwrap()
            .tabs
            .remove(0)
    };
    let cost = desk.tickets.cost.clone();
    let change = Mutation::SetTab {
        target: (desk.page.clone(), desk.view.clone()).into(),
        tab: tab(&mut desk).id,
        change: tab_change(|it| {
            it.totals.set.push(FieldTotal {
                field: cost.clone(),
                total: Total::Formula(format!("SUM({{{cost}}})")),
            })
        }),
    };
    apply(&mut desk.w, change).unwrap();
    let footer = |desk: &mut Desk, table: &BlockId| {
        let mut query = all();
        query.totals = tab(desk).setup.totals;
        desk.w.rows(table, &query).unwrap().totals.remove(0)
    };
    desk.choose(&both);
    desk.choose(&both[..1]);
    assert_eq!(
        footer(&mut desk, &both[0]),
        (cost, liquid_core::Value::Number(8.))
    );
    desk.choose(&both);
    assert_eq!(desk.column("Cost").members.len(), 2);
    desk.choose(&both[1..]);
    let expected = (desk.requests.cost.clone(), liquid_core::Value::Number(24.));
    assert_eq!(footer(&mut desk, &both[1]), expected);
}
