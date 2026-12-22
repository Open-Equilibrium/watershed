#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    Actor, AgentProfileId, AreaId, Cell, Created, FieldKind, Grant, Mutation, PageId, Repository,
    Target, Template,
};
use serde_json::{Value, json};

#[test]
fn liq_refuses_with_a_code_an_agent_can_act_on_and_changes_nothing() {
    let (mut w, area, page) = private_page("Trip");
    let table = table_in_area(&mut w, &area, "Costs");
    let status = field(&mut w, &table, "Status", FieldKind::Select);
    option(&mut w, &table, &status, "Open");
    field(&mut w, &table, "Paid", FieldKind::Checkbox);
    field(&mut w, &table, "Cost", FieldKind::Number);
    field(&mut w, &table, "Receipt", FieldKind::File);
    let row = row(&mut w, &table).to_string();
    let actor = scribe(&mut w, Template::CanEdit);
    let set = |cell: &str| json!({"table": "Costs", "row": row, "set": [cell]});

    for cell in ["Cost=12.5", "Status=Open", "Paid=true"] {
        let (done, _) = w.cli(actor.clone(), "row set", set(cell)).unwrap();
        assert!(done["action"].is_string(), "{cell}");
    }
    let rows = json!({"table": table.to_string(), "where": ["Status=Open", "Paid=true"]});
    let (rows, _) = w.cli(actor.clone(), "table rows", rows).unwrap();
    let cells = &rows["rows"][0]["cells"];
    assert_eq!(
        (&cells["Cost"], &cells["Paid"]),
        (&json!(12.5), &json!(true))
    );

    let before = w.history(None, 100).unwrap().len();
    let costs = |key: &str, value: Value| json!({"table": "Costs", key: value});
    let cases = [
        ("row set", set("Cost=much"), "bad_value"),
        ("row set", set("Paid=maybe"), "bad_value"),
        ("row set", set("Status=Lost"), "bad_value"),
        ("row set", set("Receipt=a.pdf"), "unsupported"),
        ("row set", set("Cost"), "usage"),
        ("row set", set("Nope=1"), "not_found"),
        ("row rm", costs("row", json!("no-id")), "not_found"),
        ("row add", costs("set", json!("Cost=1")), "usage"),
        ("row add", costs("set", json!([1])), "usage"),
        ("table rows", costs("limit", json!(0)), "usage"),
        ("table rows", costs("limit", json!(1_000_000)), "limit"),
        ("table rows", costs("cursor", json!("next")), "usage"),
        (
            "table rows",
            costs("sort", json!(["Nope:desc"])),
            "not_found",
        ),
        ("table read", json!({"table": "Nope"}), "not_found"),
        ("table read", json!({}), "usage"),
        ("page read", json!({"page": "Nope"}), "not_found"),
        ("page new", json!({}), "usage"),
        ("history", json!({"limit": 1_000_000}), "limit"),
        ("page burn", json!({}), "unknown_command"),
    ];
    for (command, args, code) in cases {
        let failure = w.cli(actor.clone(), command, args.clone()).unwrap_err();
        assert_eq!(failure.code, code, "{command} {args}");
        if code == "limit" {
            assert_eq!(failure.command.as_deref(), Some(command));
        }
    }
    assert_eq!(w.history(None, 100).unwrap().len(), before);

    let repositories = Mutation::AddRepositories {
        area,
        parent: None,
        repositories: vec![Repository {
            owner: "Open-Equilibrium".into(),
            name: "watershed".into(),
        }],
    };
    apply(&mut w, repositories).unwrap();
    for narrowed in [false, true] {
        if narrowed {
            let read_page = Grant {
                target: Target::Page(page.clone()),
                allows: READ,
            };
            let narrow = role(&mut w, vec![read_page], Vec::new());
            set_agent_role(&mut w, narrow);
        }
        let others = usize::from(!narrowed);
        let (listed, _) = w.cli(actor.clone(), "pages", json!({})).unwrap();
        assert_eq!(listed["count"], 1);
        for (command, count) in [("tables", others), ("sources", others)] {
            let (listed, _) = w.cli(actor.clone(), command, json!({})).unwrap();
            assert_eq!(listed.as_array().unwrap().len(), count, "{command}");
        }
    }
    let whole = w.cli(actor.clone(), "history", json!({})).unwrap_err();
    assert_eq!(whole.code, "denied");

    let suggest_rows = Grant {
        target: Target::Table(table),
        allows: SUGGEST,
    };
    let suggests = role(&mut w, vec![suggest_rows], Vec::new());
    allow_role(&mut w, suggests);
    let (answer, _) = w.cli(actor.clone(), "row set", set("Cost=9")).unwrap();
    allow_grant(&mut w, "another", Template::CanView, None, None);
    let mut other = actor.clone();
    if let Actor::Agent { thread, .. } = &mut other {
        *thread = "another".into();
    }
    let (own, _) = w.cli(actor, "proposals", json!({})).unwrap();
    let (none, _) = w.cli(other, "proposals", json!({})).unwrap();
    assert_eq!((&own[0]["id"], none), (&answer["proposal"], json!([])));
}

fn below(w: &mut Workspace, area: &AreaId, parent: &PageId, title: &str) -> PageId {
    let Created::Page(page) = created(
        w,
        Mutation::CreatePage {
            id: None,
            area: area.clone(),
            parent: Some(parent.clone()),
            title: title.into(),
        },
    ) else {
        panic!("a Page")
    };
    page
}

fn titles(listed: &Value) -> Vec<&str> {
    let pages = listed["pages"].as_array().unwrap();
    pages
        .iter()
        .map(|page| page["title"].as_str().unwrap())
        .collect()
}

#[test]
fn an_agent_finds_a_page_by_its_title_or_text_and_learns_nothing_of_the_others() {
    let (mut w, area, home) = private_page("Home");
    let hidden = common::area(&mut w, "Payroll");
    for number in 0..40 {
        let secret = page(&mut w, &hidden, &format!("Budget {number}"));
        section(&mut w, &secret, None, "The budget nobody may see.");
    }
    let trips = below(&mut w, &area, &home, "Trips");
    let lisbon = below(&mut w, &area, &trips, "Lisbon");
    section(&mut w, &lisbon, None, "Flights fit the budget of May.");
    let budget = page(&mut w, &area, "Budget");
    let (table, _) = table(&mut w, &home, "Tickets");
    let row = row(&mut w, &table);
    let name = w.database(&table).unwrap().unwrap().fields[0].id.clone();
    set_cell(&mut w, &table, &row, &name, Cell::Text("Refund".into()));
    let note = w.row_page(&table, &row).unwrap();
    section(&mut w, &note, None, "Goes back to the budget.");
    allow_grant(&mut w, "t", Template::CanView, Some(area.clone()), None);
    let actor = w
        .agent_actor(
            "desk",
            "t",
            Some(&AgentProfileId::new("scribe")),
            &mut vec![],
        )
        .unwrap();
    let mut pages = |args: Value| {
        w.cli(actor.clone(), "pages", args)
            .map(|(listed, _)| listed)
    };

    let found = pages(json!({"search": "budg"})).unwrap();
    assert!(found.get("cursor").is_none(), "{found}");
    let mut names = titles(&found);
    assert_eq!(names.remove(0), "Budget", "a title comes before a text");
    names.sort();
    assert_eq!(names, ["Lisbon", "Refund"]);
    let entries = found["pages"].as_array().unwrap();
    let entry = |id: &PageId| entries.iter().find(|entry| entry["id"] == id.as_str());
    assert_eq!(entry(&budget).unwrap().get("text"), None);
    let text = entry(&lisbon).unwrap()["text"].as_str().unwrap();
    assert!(text.contains("budget"), "{text}");
    assert_eq!(entry(&note).unwrap()["table"], table.as_str());

    let mut seen = Vec::new();
    let mut cursor = Value::Null;
    for left in (0..3).rev() {
        let args = json!({"search": "budget", "limit": 1, "cursor": cursor});
        let page = pages(args).unwrap();
        seen.push(titles(&page).concat());
        cursor = page.get("cursor").cloned().unwrap_or_default();
        assert_eq!(cursor.is_null(), left == 0, "{page}");
    }
    seen.sort();
    assert_eq!(seen, ["Budget", "Lisbon", "Refund"]);

    let under = pages(json!({"search": "budget", "under": "Home"})).unwrap();
    assert_eq!(titles(&under), ["Lisbon"]);
    let under = pages(json!({"under": "Home"})).unwrap();
    assert_eq!(
        (titles(&under), &under["count"]),
        (vec!["Trips", "Lisbon"], &json!(2))
    );
    let first = pages(json!({"limit": 1})).unwrap();
    assert_eq!(
        (&first["count"], &first["cursor"]),
        (&json!(4), &json!("1"))
    );
    let rest = pages(json!({"cursor": "1"})).unwrap();
    assert_eq!(titles(&rest).len(), 3);
    assert!(rest.get("cursor").is_none());
    for (args, code) in [
        (json!({"search": "?!"}), "usage"),
        (json!({"limit": 0}), "usage"),
        (json!({"limit": 501}), "limit"),
        (json!({"under": "Budget 1"}), "not_found"),
    ] {
        assert_eq!(pages(args.clone()).unwrap_err().code, code, "{args}");
    }
}
