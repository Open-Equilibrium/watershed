use crate::common;

use common::*;
use liquid_channel::Failure;
use liquid_core::{
    Actor, AddressKind, Allows, AreaId, BlockId, Capability, Cell, ChartSource, ChartValue, Error,
    FieldId, FieldKind, Filter, Grant, Layout, Match, Mutation, Origin, PageId, Permission,
    Proposal, Purge, SectionEdit, Sensitive, Sort, Target, Template, Trigger,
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
        let asked = self.new_table(name, fields);
        self.liq("table new", asked)
    }

    fn new_table(&self, name: &str, fields: Value) -> Value {
        json!({"page": self.page.to_string(), "name": name, "text": fields.to_string()})
    }

    fn proposed(&mut self, command: &str, args: Value) -> Proposal {
        let before = self.w.proposals().unwrap();
        let done = self.liq(command, args).unwrap();
        let mut new = self.w.proposals().unwrap();
        new.retain(|known| before.iter().all(|old| old.id != known.id));
        let [proposal] = <[Proposal; 1]>::try_from(new).unwrap();
        assert_eq!(
            done["proposal"],
            json!(proposal.id.to_string()),
            "{command}"
        );
        proposal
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
    let read = desk.liq("table read", json!({"table": "Tickets"})).unwrap();
    let board = &read["views"][1]["tabs"][0];
    assert_eq!(
        (&board["sort"], &board["group"]),
        (&json!(["Due:desc"]), &json!("State"))
    );
    desk.liq("view set", json!({"view": view, "layout": "list"}))
        .unwrap();
    let list = desk.liq("table read", json!({"table": "Tickets"})).unwrap();
    assert_eq!(list["views"][1]["tabs"][0]["layout"], "list");
    assert_eq!(list["fields"], read["fields"]);
    desk.liq("view set", json!({"view": view, "layout": "board"}))
        .unwrap();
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
    let done = json!({"table": "Tickets", "rows": ["SUP-1"], "set": ["State=Done"]});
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
    let set = json!({"view": view, "tab": "Work", "where": ["State=Done"]});
    desk.liq("view set", set).unwrap();
    assert_eq!(rows(&mut desk), json!(1));
    let dated = json!({"page": desk.page.to_string(), "table": "Tickets", "date": "Ticket"});
    assert_eq!(desk.liq("view new", dated).unwrap_err().code, "bad_value");
    for (fields, code) in [
        (json!({}), "usage"),
        (
            json!([{"name": "A"}, {"name": "B", "kind": "formula", "formula": "1"}]),
            "unsupported",
        ),
    ] {
        assert_eq!(desk.table_new("Spare", fields).unwrap_err().code, code);
    }
}

#[test]
fn a_table_that_can_suggest_builds_waits_whole() {
    let mut desk = Desk::new(Template::CanSuggest);
    let page = desk.page.clone();
    table(&mut desk.w, &page, "Customers");
    let before = desk.w.tables().unwrap().len();
    let asked = desk.new_table("Tickets", tickets());
    let waiting = desk.proposed("table new", asked);
    assert_eq!(desk.w.tables().unwrap().len(), before);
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
        let state = |desk: &mut Desk| {
            let tables = desk.w.tables().unwrap().into_iter();
            let read = tables.map(|table| desk.w.database(&table.id).unwrap().unwrap());
            let read: Vec<_> = read.collect();
            (read, desk.w.views(&page, 0, 9).unwrap())
        };
        let before = state(&mut desk);
        desk.proposed(command, args);
        assert!(state(&mut desk) == before, "{command}");
    }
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
        ("field add", json!({"name": " "}), "usage"),
        ("field add", json!({"name": "To", "kind": "link"}), "usage"),
        ("field add", json!({"name": "Key", "kind": "id"}), "usage"),
        (
            "field add",
            json!({"name": "Two", "kind": "number", "several": true}),
            "failed",
        ),
        (
            "field add",
            json!({"name": "F", "kind": "formula", "formula": "{Name} *"}),
            "bad_value",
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
    assert!(state.unwrap().several);
    let options = state.unwrap().options.iter();
    let named: Vec<_> = options
        .map(|option| (&*option.name, option.color))
        .collect();
    assert_eq!(named, [("Won", 0), ("Gone", 1)]);
    let known = database.fields.iter().find(|field| field.id == phone);
    assert_eq!(known.unwrap().kind, FieldKind::Text);
    let rows = w.rows(&table, &all()).unwrap().rows;
    assert_eq!(rows[0].cell(&phone), Some(&Cell::Text("0660".into())));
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
    set_field_link(&mut desk.w, &tasks, &boss, &pay);
    let linked = Cell::Links(vec![row(&mut desk.w, &pay)]);
    let filled = filled_row(&mut desk.w, &tasks, &boss, linked.clone());
    let empty = row(&mut desk.w, &tasks);
    let cost = field(&mut desk.w, &tasks, "Cost", FieldKind::Formula);
    let formula = formula_change(&tasks, &cost, &format!("SUM({{{boss}}}.{{{rate}}})"));
    apply(&mut desk.w, formula).unwrap();
    let grant = grant(Target::Area(desk.area.clone()), EDIT);
    let narrow = role(&mut desk.w, vec![grant], Sensitive::ALL.into());
    allow_role(&mut desk.w, narrow);
    let actions = desk.w.history(None, 100).unwrap().len();
    for id in [filled, empty] {
        let line = json!({"id": id, "cells": {"Boss": null}});
        let args = json!({"table": "Tasks", "text": line.to_string()});
        assert_eq!(desk.liq("row set", args).unwrap_err().code, "denied");
    }
    assert_eq!(
        desk.w.rows(&tasks, &all()).unwrap().rows[0].cell(&boss),
        Some(&linked)
    );
    let formula = |formula: &str| json!({"table": "Tasks", "name": "F", "kind": "formula", "formula": formula});
    let view = json!({"page": page.to_string(), "table": "Tasks"});
    let shown = |key: &str, value: Value| {
        let mut view = view.clone();
        view[key] = value;
        view
    };
    let asked = [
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
        (
            "field set",
            json!({"table": "Tasks", "field": "Cost", "formula": "1"}),
        ),
        (
            "field set",
            json!({"table": "Tasks", "field": "Cost", "name": "Sum"}),
        ),
        ("field rm", json!({"table": "Tasks", "field": "Cost"})),
        (
            "field set",
            json!({"table": "Tasks", "field": "Boss", "name": "Lead"}),
        ),
        (
            "field set",
            json!({"table": "Tasks", "field": "Boss", "holds": "one"}),
        ),
        (
            "option add",
            json!({"table": "Tasks", "field": "Boss", "name": "Mara"}),
        ),
    ];
    let refused = |desk: &mut Desk| {
        let refused = asked.iter().map(|(command, args)| {
            let failure = desk.liq(command, args.clone()).unwrap_err();
            let told = ["not_found", "denied", "hidden"];
            assert!(told.contains(&failure.code.as_str()), "{args}: {failure:?}");
            format!("{command} {args}: {failure:?}")
        });
        refused.collect::<Vec<_>>()
    };
    let before = refused(&mut desk);
    let hidden = json!([{"name": "A"}, {"name": "B", "kind": "link", "table": "Pay"}]);
    assert_eq!(
        desk.table_new("Tickets", hidden).unwrap_err().code,
        "not_found"
    );
    assert_eq!(desk.w.history(None, 100).unwrap().len(), actions);
    apply(&mut desk.w, Mutation::DeleteTable { block: pay.clone() }).unwrap();
    assert_eq!(refused(&mut desk), before);
    desk.w.purge(&owner(), &Purge::Table(pay)).unwrap();
    assert_eq!(refused(&mut desk), before);
}

#[test]
fn no_change_tells_an_agent_that_a_table_it_cannot_read_was_deleted() {
    let mut desk = Desk::new(Template::CanEdit);
    let secrets = area(&mut desk.w, "Secrets");
    let pay = table_in_area(&mut desk.w, &secrets, "Pay");
    let rate = field(&mut desk.w, &pay, "Rate", FieldKind::Number);
    let page = desk.page.clone();
    let (tasks, view) = table(&mut desk.w, &page, "Tasks");
    let boss = field(&mut desk.w, &tasks, "Boss", FieldKind::Link);
    set_field_link(&mut desk.w, &tasks, &boss, &pay);
    let area = desk.area.clone();
    let copied = common::page(&mut desk.w, &area, "Sums");
    let (sum, _) = section(&mut desk.w, &copied, None, "Paid");
    let value = SectionEdit::Value {
        at: 1,
        formula: format!("SUM({{{pay}.{rate}}})"),
    };
    apply(&mut desk.w, section_edit(&copied, &sum, value)).unwrap();
    let drawn = chart_block(&mut desk.w, &page);
    let grant = grant(Target::Area(area), EDIT);
    let makes = Grant {
        target: Target::Workspace,
        allows: Allows {
            apply: true,
            ..Allows::default()
        },
    };
    let narrow = role(&mut desk.w, vec![grant, makes], Sensitive::ALL.into());
    allow_role(&mut desk.w, narrow);
    let trigger = Trigger::RowAdded(tasks.clone());
    let mut setup = rule("Boss", trigger, vec![notify("New")]);
    setup.conditions = vec![filter(&boss, Match::NotEmpty)];
    let source = ChartSource::Table(pay.clone());
    let changes = [
        Mutation::CreateAutomation { setup },
        set_chart(&page, &drawn, source, ChartValue::Count),
        view_tables(&page, &view, vec![tasks.clone(), pay.clone()]),
        duplicate_page(&copied, false),
        Mutation::SetFieldLink {
            block: tasks.clone(),
            field: boss.clone(),
            table: None,
        },
        Mutation::SetFieldAddress {
            block: tasks.clone(),
            field: boss.clone(),
            address: AddressKind::Url,
        },
        remove_field(&tasks, &boss),
    ];
    let refused = |desk: &mut Desk| {
        let refused = changes.iter().map(|mutation| {
            let asked = apply_as(&mut desk.w, &desk.agent, mutation.clone());
            asked.map(|_| ()).unwrap_err()
        });
        refused.collect::<Vec<_>>()
    };
    let before = refused(&mut desk);
    let unread = |failure: &Error| matches!(failure, Error::Denied { capability: Capability::Read, table } if table.is_empty());
    assert!(before.iter().all(unread), "{before:?}");
    apply(&mut desk.w, Mutation::DeleteTable { block: pay }).unwrap();
    assert_eq!(refused(&mut desk), before);
}

#[test]
fn a_waiting_view_change_leaves_what_a_person_changed_since() {
    let mut desk = Desk::new(Template::CanSuggest);
    let page = desk.page.clone();
    let (tasks, view) = table(&mut desk.w, &page, "Tasks");
    let due = field(&mut desk.w, &tasks, "Due", FieldKind::Date);
    let state = field(&mut desk.w, &tasks, "State", FieldKind::Select);
    let done = option(&mut desk.w, &tasks, &state, "Done");
    let tab = desk.w.views(&page, 0, 9).unwrap()[0].tabs[0].id.clone();
    let set = json!({"view": view.to_string(), "sort": ["Due"]});
    desk.liq("view set", set).unwrap();
    let rename = Mutation::SetTab {
        target: (page.clone(), view.clone()).into(),
        tab: tab.clone(),
        change: tab_change(|it| it.name = Some("Mine".into())),
    };
    let open = Filter {
        field: state.clone(),
        matches: Match::IsNot(Cell::Select(done)),
    };
    let filter = Mutation::SetTab {
        target: (page.clone(), view.clone()).into(),
        tab: tab.clone(),
        change: tab_change(|it| it.filters = Some(vec![open.clone()])),
    };
    let group = Mutation::SetTab {
        target: (page.clone(), view).into(),
        tab,
        change: tab_change(|it| it.group = Some(Some(state.clone()))),
    };
    for change in [rename, filter, group] {
        apply(&mut desk.w, change).unwrap();
    }
    let waiting = desk.w.proposals().unwrap().pop().unwrap().id;
    let approved = desk.w.approve(&owner(), &Permission::Owner, &waiting);
    approved.unwrap();
    let setup = desk.w.views(&page, 0, 9).unwrap()[0].tabs[0].setup.clone();
    assert_eq!((&*setup.name, setup.group), ("Mine", Some(state)));
    assert_eq!(setup.filters, [open]);
    let sorts: Vec<_> = setup.sorts.into_iter().map(|sort| sort.field).collect();
    assert_eq!(sorts, [due]);
}

#[test]
fn a_waiting_view_change_gives_every_part_it_names() {
    for regrouped in [true, false] {
        let mut desk = Desk::new(Template::CanSuggest);
        let page = desk.page.clone();
        let (tasks, view) = table(&mut desk.w, &page, "Tasks");
        let mut field = |name, kind| field(&mut desk.w, &tasks, name, kind);
        let (state, phase) = (
            field("State", FieldKind::Select),
            field("Phase", FieldKind::Select),
        );
        let due = field("Due", FieldKind::Date);
        let sorts = vec![Sort {
            field: due,
            descending: false,
        }];
        let tab = desk.w.views(&page, 0, 9).unwrap()[0].tabs[0].id.clone();
        let set = |desk: &mut Desk, group: Option<&FieldId>, sorts: &[Sort]| {
            let set = Mutation::SetTab {
                target: (page.clone(), view.clone()).into(),
                tab: tab.clone(),
                change: tab_change(|it| {
                    it.group = Some(group.cloned());
                    it.sorts = Some(sorts.to_vec());
                }),
            };
            apply(&mut desk.w, set).unwrap();
        };
        set(&mut desk, Some(&state), &sorts);
        let asked =
            json!({"view": view.to_string(), "layout": "board", "group": "State", "sort": ["Due"]});
        desk.liq("view set", asked).unwrap();
        set(&mut desk, regrouped.then_some(&phase), &[]);
        let waiting = desk.w.proposals().unwrap().pop().unwrap().id;
        desk.w
            .approve(&owner(), &Permission::Owner, &waiting)
            .unwrap();
        let setup = desk.w.views(&page, 0, 9).unwrap()[0].tabs[0].setup.clone();
        assert_eq!(
            (setup.layout, setup.group, setup.sorts),
            (Layout::Board, Some(state), sorts)
        );
    }
}

#[test]
fn an_agent_adds_no_files_past_a_proposal_of_the_whole_cell() {
    let mut desk = Desk::new(Template::CanSuggest);
    let page = desk.page.clone();
    let (tasks, _) = table(&mut desk.w, &page, "Tasks");
    let files = field(&mut desk.w, &tasks, "Files", FieldKind::File);
    let cell = (tasks.clone(), row(&mut desk.w, &tasks), files);
    let asked = desk
        .w
        .change_files(desk.agent.clone(), Origin::Cli, cell, Vec::new(), None);
    assert_eq!(asked.err(), Some(Error::NotAllowed));
    assert_eq!(desk.w.proposals().unwrap(), []);
}

#[test]
fn an_id_names_its_own_field_and_option_and_a_name_only_one() {
    let mut desk = Desk::new(Template::CanManage);
    let page = desk.page.clone();
    let (tasks, _) = table(&mut desk.w, &page, "Tasks");
    let first = field(&mut desk.w, &tasks, "State", FieldKind::Select);
    let second = field(&mut desk.w, &tasks, "Phase", FieldKind::Select);
    let open = option(&mut desk.w, &tasks, &second, "Open");
    let done = option(&mut desk.w, &tasks, &second, "Done");
    let rename = |field: &liquid_core::FieldId, name: &str| rename_field(&tasks, field, name);
    apply(&mut desk.w, rename(&first, second.as_str())).unwrap();
    let named = Mutation::SetOption {
        block: tasks.clone(),
        field: second.clone(),
        option: open,
        name: done.to_string(),
        color: 0,
    };
    apply(&mut desk.w, named).unwrap();
    let args = json!({"table": "Tasks", "field": second.to_string(),
        "option": done.to_string(), "name": "Closed"});
    desk.liq("option set", args).unwrap();
    let named = |desk: &mut Desk| -> Vec<String> {
        let fields = desk.w.database(&tasks).unwrap().unwrap().fields;
        let options = fields.into_iter().find(|field| field.id == second);
        let options = options.unwrap().options.into_iter();
        options.map(|option| option.name).collect()
    };
    assert_eq!(named(&mut desk), [done.to_string(), "Closed".into()]);
    apply(&mut desk.w, rename(&first, "Phase")).unwrap();
    let args = json!({"table": "Tasks", "field": "Phase", "name": "Step"});
    let refused = desk.liq("field set", args).unwrap_err();
    assert_eq!(refused.code, "ambiguous");
}

#[test]
fn every_table_of_a_joined_view_tells_the_same_tabs() {
    let mut desk = Desk::new(Template::CanEdit);
    let page = desk.page.clone();
    let (tasks, view) = table(&mut desk.w, &page, "Tasks");
    let area = desk.area.clone();
    let bugs = table_in_area(&mut desk.w, &area, "Bugs");
    field(&mut desk.w, &tasks, "State", FieldKind::Select);
    field(&mut desk.w, &bugs, "Found", FieldKind::Date);
    apply(&mut desk.w, view_tables(&page, &view, vec![tasks, bugs])).unwrap();
    let set = json!({"view": view.to_string(), "group": "State", "sort": ["Found:desc"]});
    desk.liq("view set", set).unwrap();
    for name in ["Tasks", "Bugs"] {
        let read = desk.liq("table read", json!({"table": name})).unwrap();
        let tab = &read["views"][0]["tabs"][0];
        let told = (&tab["group"], &tab["sort"]);
        assert_eq!(told, (&json!("State"), &json!(["Found:desc"])), "{name}");
    }
}

#[test]
fn a_formula_that_replaces_another_waits_and_shows_both() {
    let mut desk = Desk::new(Template::CanEdit);
    let page = desk.page.clone();
    let (tasks, _) = table(&mut desk.w, &page, "Tasks");
    field(&mut desk.w, &tasks, "Hours", FieldKind::Number);
    let price = json!({"table": "Tasks", "name": "Price", "kind": "formula",
        "formula": "{Hours} * 80"});
    desk.liq("field add", price).unwrap();
    let set = json!({"table": "Tasks", "field": "Price", "formula": "{Hours} * 90"});
    let waiting = desk.proposed("field set", set);
    let loss = desk.w.proposed_loss(&waiting).unwrap().unwrap();
    let [told] = loss.fields.as_slice() else {
        panic!("one field")
    };
    assert!(told.formula && told.name == "Price");
    let shown = (&*told.shown[0].from, &*told.shown[0].to);
    assert_eq!(shown, ("{Hours} * 80", "{Hours} * 90"));
    let approved = desk.w.approve(&owner(), &Permission::Owner, &waiting.id);
    assert_eq!(approved.map(drop), Err(liquid_core::Error::Loses));

    let other = field(&mut desk.w, &tasks, "Hours", FieldKind::Number);
    let fields = desk.w.database(&tasks).unwrap().unwrap().fields;
    let price = fields.into_iter().find(|field| field.name == "Price");
    let swap = Mutation::SetFieldFormula {
        block: tasks,
        field: price.unwrap().id,
        formula: format!("{{{other}}} * 80"),
    };
    apply(&mut desk.w, swap).unwrap();
    let now = desk.w.proposed_loss(&waiting).unwrap().unwrap();
    assert_ne!(now.mark, loss.mark);
}

#[test]
fn a_field_filters_rows_and_views_by_the_same_rules() {
    let mut desk = Desk::new(Template::CanEdit);
    let fields = json!([{"name": "Ticket"}, {"name": "Done"}, {"name": "Done!"}, {"name": "New!"}]);
    desk.table_new("Tickets", fields).unwrap();
    for ticket in [
        json!(["Ticket=Printer", "Done=yes", "Done!=no", "New!=yes"]),
        json!(["Ticket=Door", "Done=no", "Done!=yes"]),
    ] {
        let ticket = json!({"table": "Tickets", "set": ticket});
        desk.liq("row add", ticket).unwrap();
    }
    let read = desk.liq("table read", json!({"table": "Tickets"})).unwrap();
    let ids = [1, 2].map(|at| read["fields"][at]["id"].as_str().unwrap().to_owned());
    let view = json!({"page": desk.page.to_string(), "table": "Tickets"});
    let view = desk.liq("view new", view).unwrap()["view"].clone();
    let mut found = |wanted: &str| {
        let rows = json!({"table": "Tickets", "where": [wanted]});
        let rows = desk.liq("table rows", rows);
        let set = json!({"view": view, "tab": "Table", "where": [wanted]});
        let shown = desk.liq("view set", set);
        let shown =
            shown.and_then(|_| desk.liq("view rows", json!({"view": view, "tab": "Table"})));
        let [rows, shown] = [rows, shown].map(|rows| {
            let rows = rows.map_err(|failure| failure.code)?;
            let rows = rows["rows"].as_array().unwrap().iter();
            Ok(rows
                .map(|row| row["cells"]["Ticket"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>())
        });
        assert_eq!(rows, shown, "{wanted}");
        rows
    };
    let only = |ticket: &str| Ok::<_, String>(vec![ticket.to_owned()]);
    let [done, marked] = &ids;
    assert_eq!(found("Ticket!=Door"), only("Printer"));
    assert_eq!(found("Done!=yes"), Err("ambiguous".into()));
    assert_eq!(found(&format!("{done}!=yes")), only("Door"));
    assert_eq!(found(&format!("{marked}=yes")), only("Door"));
    assert_eq!(found(&format!("{marked}!=yes")), only("Printer"));
    assert_eq!(found("New!=yes"), only("Printer"));
}

#[test]
fn an_agent_finds_rows_by_size_by_days_and_by_a_part_of_a_text() {
    let mut desk = Desk::new(Template::CanEdit);
    let fields = json!([{"name": "Item"}, {"name": "Amount", "kind": "number"},
        {"name": "Due", "kind": "date"}, {"name": "Paid", "kind": "checkbox"},
        {"name": "State", "kind": "select", "options": ["Open"]}, {"name": "Item:above"}]);
    desk.table_new("Costs", fields).unwrap();
    let double = json!({"table": "Costs", "name": "Double", "kind": "formula",
        "formula": "{Amount} * 2"});
    desk.liq("field add", double).unwrap();
    for (item, amount, due) in [
        ("Office rent", 5000, "2026-01-31"),
        ("Shop rent", 7000, "2026-02-01"),
        ("Power", 96, "2026-02-28"),
        ("Water", 5001, "2026-03-01"),
    ] {
        let set = json!([
            format!("Item={item}"),
            format!("Amount={amount}"),
            format!("Due={due}")
        ]);
        desk.liq("row add", json!({"table": "Costs", "set": set}))
            .unwrap();
    }
    let view = json!({"page": desk.page.to_string(), "table": "Costs"});
    let view = desk.liq("view new", view).unwrap()["view"].clone();
    let mut found = |wanted: &[&str]| {
        let rows = json!({"table": "Costs", "where": wanted, "total": ["Amount:sum"], "limit": 1});
        let rows = desk.liq("table rows", rows);
        let set = json!({"view": view, "tab": "Table", "where": wanted});
        let shown = desk.liq("view set", set);
        let read = json!({"view": view, "tab": "Table", "where": wanted});
        let shown = shown.and_then(|_| desk.liq("view rows", read));
        match (rows, shown) {
            (Ok(rows), Ok(shown)) => {
                assert_eq!(rows["count"], shown["count"], "{wanted:?}");
                Ok((rows["count"].clone(), rows["totals"]["Amount:sum"].clone()))
            }
            (rows, shown) => {
                let (rows, shown) = (rows.unwrap_err(), shown.unwrap_err());
                assert_eq!(rows.code, shown.code, "{wanted:?}");
                Err(rows)
            }
        }
    };
    for (wanted, count, sum) in [
        (&["Amount:above=5000"][..], 2, 12001.0),
        (&["Amount:below=5000"], 1, 96.0),
        (&["Amount:above=96", "Amount:below=7000"], 2, 10001.0),
        (&["Double:above=10000"], 2, 12001.0),
        (&["Due:above=2026-02-28"], 1, 5001.0),
        (&["Due:between=2026-02-01..2026-02-28"], 2, 7096.0),
        (&["Item:contains=RENT", "Amount:above=5000"], 1, 7000.0),
    ] {
        let told = found(wanted).unwrap();
        assert_eq!(told, (json!(count), json!(sum)), "{wanted:?}");
    }
    for (wanted, code, told) in [
        ("Paid:above=1", "bad_value", "number"),
        ("State:contains=Op", "bad_value", "text"),
        ("Amount:between=1..5", "bad_value", ":above"),
        ("Due:between=2026-02-01", "bad_value", ".."),
        ("Amount:above=much", "bad_value", "much"),
        ("Item:above=x", "ambiguous", "id"),
        ("Nope:above=1", "not_found", "Nope"),
    ] {
        let refused = found(&[wanted]).unwrap_err();
        assert_eq!(refused.code, code, "{wanted}: {}", refused.error);
        assert!(refused.error.contains(told), "{wanted}: {}", refused.error);
    }
}

#[test]
fn an_id_says_which_field_a_condition_turns_round() {
    let mut desk = Desk::new(Template::CanEdit);
    desk.table_new("Tickets", json!([{"name": "Ticket"}, {"name": "State"}]))
        .unwrap();
    let read = desk.liq("table read", json!({"table": "Tickets"})).unwrap();
    let state = read["fields"][1]["id"].as_str().unwrap().to_owned();
    for name in ["State!".to_owned(), format!("{state}!")] {
        let add = json!({"table": "Tickets", "name": name});
        desk.liq("field add", add).unwrap();
    }
    for (ticket, held) in [("Printer", "Open"), ("Door", "Done")] {
        let set = json!([format!("Ticket={ticket}"), format!("{state}={held}")]);
        let ticket = json!({"table": "Tickets", "set": set});
        desk.liq("row add", ticket).unwrap();
    }
    let rows = json!({"table": "Tickets", "where": [format!("{state}!=Open")]});
    let rows = desk.liq("table rows", rows).unwrap();
    assert_eq!(rows["rows"].as_array().unwrap().len(), 1);
    assert_eq!(rows["rows"][0]["cells"]["Ticket"], "Door");
}

#[test]
fn empty_filters_use_presence_in_tables_and_views() {
    let mut d = Desk::new(Template::CanEdit);
    d.table_new(
        "Jobs",
        json!([{"name":"Job"},{"name":"Cost","kind":"number"}]),
    )
    .unwrap();
    for set in ["Job=", "Cost=0"] {
        d.liq("row add", json!({"table":"Jobs","set":[set]}))
            .unwrap();
    }
    let view = d
        .liq(
            "view new",
            json!({"page":"Support","table":"Jobs","where":["Cost="]}),
        )
        .unwrap()["view"]
        .clone();
    for (command, args) in [
        ("table rows", json!({"table":"Jobs","where":["Cost!="]})),
        ("table rows", json!({"table":"Jobs","where":["Job="]})),
        (
            "view rows",
            json!({"view":view,"tab":"Table","where":["Job!="]}),
        ),
    ] {
        assert_eq!(d.liq(command, args).unwrap()["count"], 1);
    }
}

#[test]
fn view_rows_uses_the_only_tab_and_requires_a_choice_for_several() {
    let mut d = Desk::new(Template::CanEdit);
    let (table, view) = table(&mut d.w, &d.page, "Jobs");
    let cost = field(&mut d.w, &table, "Cost", FieldKind::Number);
    for n in [1., 3., 2.] {
        filled_row(&mut d.w, &table, &cost, Cell::Number(n));
    }
    let view = view.to_string();
    d.liq(
        "view set",
        json!({"view":view,"where":["Cost:above=1"],"sort":["Cost:desc"]}),
    )
    .unwrap();
    let rows = d.liq("view rows", json!({"view":view})).unwrap();
    assert_eq!(rows["count"], 2);
    assert_eq!(rows["rows"][0]["cells"]["Cost"], 3.);
    d.liq("view tab", json!({"view":view,"name":"All"}))
        .unwrap();
    assert_eq!(
        d.liq("view rows", json!({"view":view})).unwrap_err().code,
        "usage"
    );
}

#[test]
fn duplicate_names_keep_both_values_in_rows() {
    let mut d = Desk::new(Template::CanEdit);
    let (table, view) = table(&mut d.w, &d.page, "Jobs");
    let a = field(&mut d.w, &table, "Cost", FieldKind::Number);
    let b = field(&mut d.w, &table, "Cost", FieldKind::Number);
    let read = d.liq("table read", json!({"table":"Jobs"})).unwrap();
    for field in read["fields"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|field| field["name"] == "Cost")
    {
        assert_eq!(field["cell_key"], field["id"]);
    }
    let row = filled_row(&mut d.w, &table, &a, Cell::Number(1.));
    set_cell(&mut d.w, &table, &row, &b, Cell::Number(2.));
    for (command, args) in [
        ("table rows", json!({"table":"Jobs"})),
        ("view rows", json!({"view":view.to_string()})),
    ] {
        let read = d.liq(command, args).unwrap();
        let cells = &read["rows"][0]["cells"];
        assert_eq!(cells[a.as_str()], 1.);
        assert_eq!(cells[b.as_str()], 2.);
    }
}

#[test]
fn rename_preserves_implicit_board_and_calendar_fields() {
    let mut d = Desk::new(Template::CanEdit);
    let (_, view) = table(&mut d.w, &d.page, "Jobs");
    let tab = d.w.views(&d.page, 0, 9).unwrap()[0].tabs[0].id.clone();
    for (layout, key) in [(Layout::Board, "group"), (Layout::Calendar, "date")] {
        apply(
            &mut d.w,
            Mutation::SetTab {
                target: (d.page.clone(), view.clone()).into(),
                tab: tab.clone(),
                change: tab_change(|it| it.layout = Some(layout)),
            },
        )
        .unwrap();
        d.liq("view set", json!({"view":view.to_string(),"name":key}))
            .unwrap();
        assert!(
            d.liq("view set", json!({"view":view.to_string(),"clear":[key]}))
                .is_err()
        );
    }
}

#[test]
fn a_role_cannot_remove_or_replace_hidden_view_settings() {
    for joined in [false, true] {
        let mut desk = Desk::new(Template::CanEdit);
        let page = desk.page.clone();
        let (tasks, view) = table(&mut desk.w, &page, "Tasks");
        let secrets = area(&mut desk.w, "Secrets");
        let pay = table_in_area(&mut desk.w, &secrets, "Pay");
        let rate = field(&mut desk.w, &pay, "Rate", FieldKind::Number);
        let boss = field(&mut desk.w, &tasks, "Boss", FieldKind::Link);
        set_field_link(&mut desk.w, &tasks, &boss, &pay);
        let cost = field(&mut desk.w, &tasks, "Cost", FieldKind::Formula);
        let formula = formula_change(&tasks, &cost, &format!("SUM({{{pay}.{rate}}})"));
        apply(&mut desk.w, formula).unwrap();
        field(&mut desk.w, &tasks, "Hours", FieldKind::Number);
        if joined {
            let bugs = table_in_area(&mut desk.w, &desk.area, "Bugs");
            apply(&mut desk.w, view_tables(&page, &view, vec![tasks, bugs])).unwrap();
        }
        let setup =
            json!({"view": view, "group": "Boss", "where": ["Cost:above=1"], "sort": ["Cost"]});
        desk.liq("view set", setup).unwrap();
        let grant = grant(Target::Area(desk.area.clone()), EDIT);
        let narrow = role(&mut desk.w, vec![grant], vec![]);
        allow_role(&mut desk.w, narrow);
        let before = desk.w.view(&page, &view).unwrap().unwrap().tabs;
        for (key, value) in [
            ("where", json!(["Hours=1"])),
            ("sort", json!(["Hours"])),
            ("group", json!("Hours")),
        ] {
            for args in [
                json!({"view": view, "clear": [key]}),
                json!({"view": view, (key): value}),
            ] {
                assert_eq!(desk.liq("view set", args).unwrap_err().code, "denied");
            }
        }
        assert_eq!(desk.w.view(&page, &view).unwrap().unwrap().tabs, before);
    }
}

#[test]
fn a_page_omits_the_name_of_an_unreadable_table_view() {
    for joined in [false, true] {
        let mut desk = Desk::new(Template::CanEdit);
        let secrets = area(&mut desk.w, "Secrets");
        let payroll = table_in_area(&mut desk.w, &secrets, "Payroll");
        let made = desk
            .liq("view new", json!({"page": desk.page, "table": "Payroll"}))
            .unwrap();
        if joined {
            let view = liquid_core::ViewId::parse(made["view"].as_str().unwrap()).unwrap();
            let tasks = table_in_area(&mut desk.w, &desk.area, "Tasks");
            let page = desk.page.clone();
            apply(&mut desk.w, view_tables(&page, &view, vec![payroll, tasks])).unwrap();
        }
        let grant = grant(Target::Area(desk.area.clone()), EDIT);
        let narrow = role(&mut desk.w, vec![grant], vec![]);
        allow_role(&mut desk.w, narrow);
        let read = desk.liq("page read", json!({"page": desk.page})).unwrap();
        assert_eq!(read["left_out"].as_array().unwrap().len(), 1);
        assert!(!read.to_string().contains("Payroll"));
    }
}

#[test]
fn a_pending_field_cannot_take_a_name_since_used() {
    let mut d = Desk::new(Template::CanSuggest);
    let (tasks, _) = table(&mut d.w, &d.page, "Tasks");
    let args = json!({"table": "Tasks", "name": "Due", "kind": "date"});
    let first = d.proposed("field add", args.clone());
    let second = d.proposed("field add", args.clone());
    d.w.approve(&owner(), &Permission::Owner, &first.id)
        .unwrap();
    assert_eq!(d.liq("field add", args).unwrap_err().code, "refused");
    assert!(matches!(
        d.w.approve(&owner(), &Permission::Owner, &second.id),
        Err(Error::Refused(_))
    ));
    let fields = d.w.database(&tasks).unwrap().unwrap().fields;
    assert_eq!(fields.iter().filter(|f| f.name == "Due").count(), 1);
}
