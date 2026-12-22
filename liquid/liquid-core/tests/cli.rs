#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    Actor, AgentProfileId, FieldKind, Grant, Mutation, Place, Repository, Target, Template,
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
        for (command, count) in [("pages", 1), ("tables", others), ("sources", others)] {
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

#[test]
fn liq_names_a_row_by_its_id() {
    let (mut w, area, page) = private_page("Requests");
    let table = table_in_area(&mut w, &area, "Requests");
    let closed = table_in_area(&mut w, &area, "Contracts");
    for (table, prefix) in [(&table, "APP"), (&closed, "LAW")] {
        let numbered = Mutation::AddIdField {
            block: table.clone(),
            place: Place::First,
            name: "ID".into(),
            prefix: prefix.into(),
            numbers: None,
        };
        apply(&mut w, numbered).unwrap();
    }
    let first = row(&mut w, &table);
    let second = row(&mut w, &table);
    row(&mut w, &closed);
    let numbered = w.database(&table).unwrap().unwrap().fields[0].id.clone();
    for prefix in ["APP2", "APP"] {
        let renamed = Mutation::SetPrefix {
            block: table.clone(),
            field: numbered.clone(),
            prefix: prefix.into(),
        };
        apply(&mut w, renamed).unwrap();
    }
    let grants = vec![Grant {
        target: Target::Table(table.clone()),
        allows: EDIT,
    }];
    let narrow = role(&mut w, grants, Vec::new());
    allow_role(&mut w, narrow);
    let actor = w
        .agent_actor(
            "desk",
            "t",
            Some(&AgentProfileId::new("scribe")),
            &mut vec![],
        )
        .unwrap();
    let mut run = |command: &str, args: Value| {
        w.cli(actor.clone(), command, args)
            .map(|(answer, _)| answer)
            .map_err(|failure| failure.code)
    };
    let read = run("table read", json!({"table": "Requests"})).unwrap();
    assert_eq!(
        (&read["fields"][0]["kind"], &read["fields"][0]["prefix"]),
        (&json!("id"), &json!("APP"))
    );
    let set = json!({"table": "Requests", "row": "app 2", "set": ["Name=Quotes"]});
    assert!(run("row set", set).unwrap()["action"].is_string());
    for wanted in ["ID=APP-2", "ID=2", "ID=APP-02", "ID=APP2-2"] {
        let rows = json!({"table": "Requests", "where": [wanted]});
        let rows = run("table rows", rows).unwrap();
        assert_eq!(rows["count"], 1, "{wanted}");
        assert_eq!(rows["rows"][0]["id"], json!(second.to_string()));
        assert_eq!(rows["rows"][0]["cells"]["ID"], "APP-2");
    }
    let refused = [
        (
            "table rows",
            json!({"table": "Requests", "where": ["ID=LAW-1"]}),
            "bad_value",
        ),
        (
            "row set",
            json!({"table": "Requests", "row": "APP-2", "set": ["ID=APP-9"]}),
            "unsupported",
        ),
        (
            "row rm",
            json!({"table": "Requests", "row": "APP-3"}),
            "not_found",
        ),
        (
            "row rm",
            json!({"table": "Requests", "row": "LAW-1"}),
            "not_found",
        ),
        (
            "row rm",
            json!({"table": "Requests", "row": "2"}),
            "not_found",
        ),
        ("page read", json!({"page": "LAW-1"}), "not_found"),
    ];
    for (command, args, code) in refused {
        assert_eq!(
            run(command, args.clone()).unwrap_err(),
            code,
            "{command} {args}"
        );
    }
    for named in ["APP-2", "app2-2", second.as_str()] {
        let read = run("page read", json!({"page": named})).unwrap();
        assert!(
            read["markdown"].as_str().unwrap().contains("Quotes"),
            "{named}: {read}"
        );
    }
    run("row rm", json!({"table": "Requests", "row": "APP-2"})).unwrap();
    let left = w.rows(&table, &all()).unwrap().rows;
    let left: Vec<_> = left.into_iter().map(|row| row.id).collect();
    assert_eq!(left, [first]);
    drop(page);
}
