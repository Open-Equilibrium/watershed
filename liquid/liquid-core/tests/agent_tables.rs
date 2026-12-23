#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_channel::Failure;
use liquid_core::{
    Actor, AreaId, BlockId, Cell, FieldKind, Grant, Layout, Mutation, PageId, Permission,
    Sensitive, Target, Template,
};
use serde_json::{Value, json};

struct Desk {
    w: Workspace,
    area: AreaId,
    page: PageId,
    agent: Actor,
}

impl Desk {
    fn new(role: Template) -> Self {
        let (mut w, area, page) = private_page("Support");
        let agent = scribe(&mut w, role);
        Self {
            w,
            area,
            page,
            agent,
        }
    }

    fn liq(&mut self, command: &str, args: Value) -> Result<Value, Failure> {
        let done = self.w.cli(self.agent.clone(), command, args);
        done.map(|(done, _)| done)
    }

    fn table_new(&mut self, name: &str, fields: Value) -> Result<Value, Failure> {
        let page = self.page.to_string();
        let asked = json!({"page": page, "name": name, "text": fields.to_string()});
        self.liq("table new", asked)
    }
}

fn tickets() -> Value {
    json!([
        {"name": "ID", "kind": "id", "prefix": "SUP"},
        {"name": "Ticket"},
        {"name": "State", "kind": "select", "options": ["Open", "Waiting", "Done"]},
        {"name": "Labels", "kind": "select", "several": true, "options": ["Bug"]},
        {"name": "Customer", "kind": "link", "table": "Customers"},
        {"name": "Due", "kind": "date"},
        {"name": "Hours", "kind": "number"},
    ])
}

#[test]
fn an_agent_builds_a_ticket_system_from_general_parts() {
    let mut desk = Desk::new(Template::CanEdit);
    let customers = json!([{"name": "Customer"}, {"name": "Rate", "kind": "number"}]);
    desk.table_new("Customers", customers).unwrap();
    let made = desk.table_new("Tickets", tickets()).unwrap();
    let table = BlockId::parse(made["table"].as_str().unwrap()).unwrap();
    let read = desk.liq("table read", json!({"table": "Tickets"})).unwrap();
    let fields: Vec<_> = read["fields"].as_array().unwrap().iter().collect();
    let named: Vec<_> = fields
        .iter()
        .map(|field| {
            (
                field["name"].as_str().unwrap(),
                field["kind"].as_str().unwrap(),
            )
        })
        .collect();
    let expected = [
        ("ID", "id"),
        ("Ticket", "text"),
        ("State", "select"),
        ("Labels", "select"),
        ("Customer", "link"),
        ("Due", "date"),
        ("Hours", "number"),
    ];
    assert_eq!(named, expected);
    assert_eq!(fields[2]["options"], json!(["Open", "Waiting", "Done"]));
    assert_eq!(
        (&fields[2]["several"], &fields[3]["several"]),
        (&json!(false), &json!(true))
    );

    let price = json!({"table": "Tickets", "name": "Price", "kind": "formula",
        "formula": "{Hours} * SUM({Customer}.{Rate})"});
    desk.liq("field add", price).unwrap();
    let row = json!({"table": "Customers", "set": ["Customer=Mara", "Rate=80"]});
    desk.liq("row add", row).unwrap();
    let row = json!({"table": "Tickets",
        "set": ["Ticket=Printer", "State=Open", "Customer=Mara", "Hours=2"]});
    desk.liq("row add", row).unwrap();
    let rows = desk.liq("table rows", json!({"table": "Tickets"})).unwrap();
    let cells = &rows["rows"][0]["cells"];
    assert_eq!(
        (&cells["ID"], &cells["Price"]),
        (&json!("SUP-1"), &json!(160.0))
    );

    let view = json!({"page": desk.page.to_string(), "table": "Tickets", "layout": "board",
        "group": "State", "where": ["State!=Done"], "sort": ["Due:desc"]});
    let view = desk.liq("view new", view).unwrap()["view"].clone();
    let tab = json!({"view": view, "name": "Due", "layout": "calendar", "date": "Due"});
    desk.liq("view tab", tab).unwrap();
    let set = json!({"view": view, "tab": "Board", "name": "Work", "group": "Labels",
        "clear": ["sort"]});
    desk.liq("view set", set).unwrap();
    let shown = desk.w.views(&desk.page, 0, 100).unwrap().pop().unwrap();
    let id = |name: &str| {
        let field = fields.iter().find(|field| field["name"] == name).unwrap();
        field["id"].as_str().unwrap().to_owned()
    };
    let work = &shown.tabs[0].setup;
    assert_eq!((work.name.as_str(), work.layout), ("Work", Layout::Board));
    assert_eq!(work.group.as_ref().unwrap().as_str(), id("Labels"));
    assert_eq!((work.filters.len(), work.sorts.len()), (1, 0));
    let due = &shown.tabs[1].setup;
    assert_eq!((due.name.as_str(), due.layout), ("Due", Layout::Calendar));
    assert_eq!(due.date.as_ref().unwrap().as_str(), id("Due"));
    let rows = |desk: &mut Desk| {
        let asked = json!({"view": view, "tab": "Work"});
        desk.liq("view rows", asked).unwrap()["count"].clone()
    };
    assert_eq!(rows(&mut desk), json!(1));
    let done = json!({"table": "Tickets", "row": "SUP-1", "set": ["State=Done"]});
    desk.liq("row set", done).unwrap();
    assert_eq!(rows(&mut desk), json!(0));
    assert_eq!(
        desk.w
            .search("Tickets", liquid_core::Found::Table, 9)
            .unwrap()
            .len(),
        1
    );
    assert!(
        desk.w
            .tables()
            .unwrap()
            .iter()
            .any(|known| known.id == table)
    );
    let marked = desk.w.review_marks(&desk.page).unwrap();
    assert_eq!(marked.blocks.len(), 2);
}

#[test]
fn a_table_that_can_suggest_builds_waits_whole() {
    let mut desk = Desk::new(Template::CanSuggest);
    let page = desk.page.clone();
    table(&mut desk.w, &page, "Customers");
    let before = desk.w.tables().unwrap().len();
    assert!(desk.table_new("Tickets", tickets()).unwrap()["proposal"].is_string());
    assert_eq!(desk.w.tables().unwrap().len(), before);
    let waiting = desk.w.proposals().unwrap().pop().unwrap();
    desk.w
        .approve(&owner(), &Permission::Owner, &waiting.id)
        .unwrap();
    let made = desk.w.tables().unwrap().pop().unwrap();
    assert_eq!(made.name, "Tickets");
    assert_eq!(desk.w.database(&made.id).unwrap().unwrap().fields.len(), 7);
    let view = desk
        .w
        .views(&page, 0, 9)
        .unwrap()
        .pop()
        .unwrap()
        .id
        .to_string();
    for (command, args) in [
        (
            "view new",
            json!({"page": page.to_string(), "table": "Tickets"}),
        ),
        (
            "view tab",
            json!({"view": view, "name": "Board", "layout": "board", "group": "State"}),
        ),
        ("view set", json!({"view": view, "sort": ["Due"]})),
        ("field add", json!({"table": "Tickets", "name": "Room"})),
        (
            "option add",
            json!({"table": "Tickets", "field": "State", "name": "New"}),
        ),
    ] {
        let done = desk.liq(command, args).unwrap();
        assert!(done["proposal"].is_string(), "{command}");
    }
}

#[test]
fn parts_that_do_not_fit_change_nothing() {
    let mut desk = Desk::new(Template::CanEdit);
    let page = desk.page.clone();
    table(&mut desk.w, &page, "Customers");
    let actions = desk.w.history(None, 100).unwrap().len();
    for (fields, code) in [
        (json!({}), "usage"),
        (json!([{"name": "A", "colour": 1}]), "usage"),
        (json!([{"name": ""}]), "usage"),
        (json!([{"name": "A"}, {"name": "A"}]), "refused"),
        (json!([{"name": "A", "kind": "number"}]), "refused"),
        (
            json!([{"name": "A"}, {"name": "B", "kind": "button"}]),
            "unsupported",
        ),
        (
            json!([{"name": "A"}, {"name": "B", "kind": "link"}]),
            "usage",
        ),
        (
            json!([{"name": "A"}, {"name": "B", "kind": "link", "table": "Nope"}]),
            "not_found",
        ),
        (
            json!([{"name": "A"}, {"name": "B", "kind": "number", "several": true}]),
            "failed",
        ),
        (json!([{"name": "A"}, {"name": "B", "kind": "id"}]), "usage"),
        (
            json!([{"name": "A"}, {"name": "B", "kind": "formula", "formula": "1"}]),
            "unsupported",
        ),
    ] {
        let failure = desk.table_new("Tickets", fields.clone()).unwrap_err();
        assert_eq!(failure.code, code, "{fields}: {}", failure.error);
    }
    let page = page.to_string();
    let formula = |formula: &str| json!({"table": "Customers", "name": "F", "kind": "formula", "formula": formula});
    for (command, args, code) in [
        ("field add", formula("{Nope} * 2"), "not_found"),
        ("field add", formula("{Name} *"), "bad_value"),
        (
            "view new",
            json!({"page": page, "table": "Customers", "layout": "board"}),
            "usage",
        ),
        (
            "view new",
            json!({"page": page, "table": "Customers", "layout": "list"}),
            "usage",
        ),
        (
            "view new",
            json!({"page": page, "table": "Customers", "date": "Name"}),
            "bad_value",
        ),
        (
            "view new",
            json!({"page": page, "table": "Customers", "sort": ["Nope"]}),
            "not_found",
        ),
    ] {
        let failure = desk.liq(command, args.clone()).unwrap_err();
        assert_eq!(failure.code, code, "{command} {args}: {}", failure.error);
    }
    assert_eq!(desk.w.history(None, 100).unwrap().len(), actions);
}

#[test]
fn an_agent_changes_fields_and_options_and_a_loss_waits() {
    let (mut w, _, page) = private_page("Plan");
    let (table, _) = table(&mut w, &page, "Tasks");
    let phone = field(&mut w, &table, "Phone", FieldKind::Text);
    let mara = row(&mut w, &table);
    let value = Cell::Text("0660".into());
    set_cell(&mut w, &table, &mara, &phone, value);
    let agent = scribe(&mut w, Template::CanEdit);
    let mut liq = |command: &str, args: Value| {
        let mut asked = json!({"table": "Tasks"});
        for (key, value) in args.as_object().unwrap() {
            asked[key] = value.clone();
        }
        match w.cli(agent.clone(), command, asked) {
            Ok((done, _)) if done["proposal"].is_string() => "proposal".to_owned(),
            Ok(_) => "applied".to_owned(),
            Err(failure) => failure.code,
        }
    };
    let steps = [
        (
            "field add",
            json!({"name": "Stage", "kind": "select"}),
            "applied",
        ),
        ("field add", json!({"name": "Stage"}), "refused"),
        (
            "field add",
            json!({"name": "Sum", "kind": "formula"}),
            "usage",
        ),
        (
            "field add",
            json!({"name": "Boss", "kind": "agent"}),
            "unsupported",
        ),
        (
            "field set",
            json!({"field": "Stage", "name": "State"}),
            "applied",
        ),
        (
            "field set",
            json!({"field": "State", "holds": "several"}),
            "applied",
        ),
        ("field set", json!({"field": "State"}), "usage"),
        (
            "field set",
            json!({"field": "State", "name": "A", "kind": "text"}),
            "usage",
        ),
        (
            "option add",
            json!({"field": "State", "name": "Won"}),
            "applied",
        ),
        (
            "option add",
            json!({"field": "State", "name": "Won"}),
            "refused",
        ),
        (
            "option add",
            json!({"field": "State", "name": "Lost"}),
            "applied",
        ),
        (
            "option add",
            json!({"field": "Phone", "name": "Won"}),
            "failed",
        ),
        (
            "option set",
            json!({"field": "State", "option": "Lost", "name": "Gone"}),
            "applied",
        ),
        (
            "option rm",
            json!({"field": "State", "option": "Gone"}),
            "proposal",
        ),
        (
            "option rm",
            json!({"field": "State", "option": "Nope"}),
            "not_found",
        ),
        (
            "field set",
            json!({"field": "Phone", "kind": "number"}),
            "proposal",
        ),
        ("field rm", json!({"field": "Phone"}), "proposal"),
        ("field rm", json!({"field": "Nope"}), "not_found"),
    ];
    for (command, args, expected) in steps {
        assert_eq!(liq(command, args.clone()), expected, "{command} {args}");
    }
    let database = w.database(&table).unwrap().unwrap();
    let state = database.fields.iter().find(|field| field.name == "State");
    let options = state.unwrap().options.iter();
    let named: Vec<_> = options
        .map(|option| (&*option.name, option.color))
        .collect();
    assert_eq!(named, [("Won", 0), ("Gone", 1)]);
}

#[test]
fn an_agent_builds_nothing_on_a_table_its_role_cannot_read() {
    let mut desk = Desk::new(Template::CanEdit);
    let secrets = area(&mut desk.w, "Secrets");
    let pay = table_in_area(&mut desk.w, &secrets, "Pay");
    let rate = field(&mut desk.w, &pay, "Rate", FieldKind::Number);
    let page = desk.page.clone();
    let (tasks, _) = table(&mut desk.w, &page, "Tasks");
    let boss = field(&mut desk.w, &tasks, "Boss", FieldKind::Link);
    let link = Mutation::SetFieldLink {
        block: tasks.clone(),
        field: boss.clone(),
        table: Some(pay.clone()),
    };
    apply(&mut desk.w, link).unwrap();
    let cost = field(&mut desk.w, &tasks, "Cost", FieldKind::Formula);
    let formula = Mutation::SetFieldFormula {
        block: tasks,
        field: cost,
        formula: format!("SUM({{{boss}}}.{{{rate}}})"),
    };
    apply(&mut desk.w, formula).unwrap();
    let grant = Grant {
        target: Target::Area(desk.area.clone()),
        allows: EDIT,
    };
    let narrow = role(&mut desk.w, vec![grant], Sensitive::ALL.into());
    allow_role(&mut desk.w, narrow);
    let actions = desk.w.history(None, 100).unwrap().len();
    let formula = |formula: &str| json!({"table": "Tasks", "name": "F", "kind": "formula", "formula": formula});
    let view = json!({"page": page.to_string(), "table": "Tasks"});
    let shown = |key: &str, value: Value| {
        let mut view = view.clone();
        view[key] = value;
        view
    };
    for (command, args) in [
        (
            "field add",
            json!({"table": "Tasks", "name": "To", "kind": "link", "to": "Pay"}),
        ),
        ("field add", formula("SUM({Boss}.{Rate})")),
        ("field add", formula("{Cost} * 1")),
        ("view new", shown("sort", json!(["Cost"]))),
        ("view new", shown("where", json!(["Cost=1"]))),
        (
            "view new",
            json!({"page": page.to_string(), "table": "Pay"}),
        ),
    ] {
        let failure = desk.liq(command, args.clone()).unwrap_err();
        let told = ["not_found", "denied", "hidden"];
        assert!(told.contains(&failure.code.as_str()), "{args}: {failure:?}");
    }
    let hidden = json!([{"name": "A"}, {"name": "B", "kind": "link", "table": "Pay"}]);
    assert_eq!(
        desk.table_new("Tickets", hidden).unwrap_err().code,
        "not_found"
    );
    assert_eq!(desk.w.history(None, 100).unwrap().len(), actions);
}
