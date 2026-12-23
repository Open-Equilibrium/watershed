#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    Actor, AgentProfileId, Allows, Cell, Created, FieldKind, Grant, Mutation, PageId, Permission,
    Place, Repository, Target, Template,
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
    for prefix in ["APP1", "APP"] {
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
    for wanted in ["ID=APP-2", "ID=2", "ID=APP-02", "ID=APP1-2"] {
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
    for named in ["APP-2", "app1-2", second.as_str()] {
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

#[test]
fn an_agent_that_can_comment_reads_answers_and_resolves_and_changes_nothing_else() {
    let (mut w, area, page) = private_page("Trip");
    let table = table_in_area(&mut w, &area, "Tickets");
    let ticket = row(&mut w, &table);
    let on = w.row_page(&table, &ticket).unwrap();
    let ask = |page: &PageId, text: &str| Mutation::AddComment {
        page: page.clone(),
        text: text.into(),
        answers: None,
        id: None,
    };
    let Created::Comment(asked) = created(&mut w, ask(&on, "Which export?")) else {
        panic!("a comment")
    };
    apply(&mut w, ask(&page, "Pack light")).unwrap();
    let actor = scribe(&mut w, Template::CanComment);
    let mut say = |command: &str, args: Value| w.cli(actor.clone(), command, args).map(|it| it.0);
    let comment = asked.to_string();
    let row = ticket.to_string();

    let reply = json!({"comment": comment, "text": "The CSV one."});
    let answer = say("comment reply", reply).unwrap();
    let added = json!({"row": row, "text": "Fixed in 2.1"});
    assert!(say("comment add", added).unwrap()["comment"].is_string());
    let listed = say("comment list", json!({"row": row})).unwrap();
    let read: Vec<(&Value, &Value, &Value, &Value)> = listed["comments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|it| (&it["text"], &it["author"], &it["agent"], &it["answers"]))
        .collect();
    let by_agent = json!("scribe for benni");
    assert_eq!(
        read,
        [
            (
                &json!("Which export?"),
                &json!("benni"),
                &json!(false),
                &Value::Null
            ),
            (
                &json!("The CSV one."),
                &by_agent,
                &json!(true),
                &json!(comment)
            ),
            (
                &json!("Fixed in 2.1"),
                &by_agent,
                &json!(true),
                &Value::Null
            ),
        ]
    );
    assert_eq!(listed["comments"][1]["id"], answer["comment"]);
    let rows = say("table rows", json!({"table": "Tickets"})).unwrap();
    assert_eq!(rows["rows"][0]["comments"], 3);
    let first = json!({"page": on.to_string(), "limit": 2});
    let first = say("comment list", first).unwrap();
    assert_eq!(
        (&first["count"], &first["cursor"]),
        (&json!(3), &json!("2"))
    );
    let rest = json!({"row": row, "limit": 2, "cursor": first["cursor"]});
    let rest = say("comment list", rest).unwrap();
    assert_eq!(rest["comments"][0]["text"], "Fixed in 2.1");
    assert_eq!(rest["cursor"], Value::Null);

    say("comment resolve", json!({"comment": answer["comment"]})).unwrap();
    let open = say("comment list", json!({"row": row, "open": true})).unwrap();
    assert_eq!(open["count"], 1);
    for (command, args, code) in [
        ("comment list", json!({}), "usage"),
        ("comment list", json!({"row": row, "page": "Trip"}), "usage"),
        ("comment list", json!({"row": row, "limit": 0}), "usage"),
        ("comment list", json!({"row": "Nope"}), "not_found"),
        ("comment add", json!({"page": "Trip"}), "usage"),
        (
            "comment add",
            json!({"page": "Trip", "text": " "}),
            "refused",
        ),
        (
            "comment reply",
            json!({"comment": row, "text": "Yes"}),
            "not_found",
        ),
        ("row add", json!({"table": "Tickets"}), "denied"),
        (
            "page new",
            json!({"title": "Mine", "under": "Trip"}),
            "denied",
        ),
    ] {
        let failure = say(command, args.clone()).unwrap_err();
        assert_eq!(failure.code, code, "{command} {args}");
    }

    let on_trip = Grant {
        target: Target::Page(page.clone()),
        allows: READ,
    };
    let narrow = role(&mut w, vec![on_trip], Vec::new());
    set_agent_role(&mut w, narrow);
    let mut say = |command: &str, args: Value| w.cli(actor.clone(), command, args).map(|it| it.0);
    let read = say("comment list", json!({"page": "Trip"})).unwrap();
    assert_eq!(read["comments"][0]["text"], "Pack light");
    let on_row = json!({"comment": comment, "text": "Yes"});
    for (command, args, code) in [
        (
            "comment add",
            json!({"page": "Trip", "text": "Yes"}),
            "denied",
        ),
        ("comment list", json!({"row": row}), "not_found"),
        ("comment reply", on_row, "not_found"),
        ("comment resolve", json!({"comment": comment}), "not_found"),
    ] {
        let failure = say(command, args.clone()).unwrap_err();
        assert_eq!(failure.code, code, "{command} {args}");
    }
}

#[test]
fn an_agent_proposes_a_move_and_learns_nothing_of_a_table_it_may_not_open() {
    let (mut w, area, page) = private_page("Support");
    let tickets = table_in_area(&mut w, &area, "Tickets");
    let requests = table_in_area(&mut w, &area, "Requests");
    let points = field(&mut w, &tickets, "Points", FieldKind::Number);
    field(&mut w, &tickets, "Notes", FieldKind::Text);
    field(&mut w, &tickets, "Internal", FieldKind::Text);
    field(&mut w, &requests, "Weight", FieldKind::Number);
    let ids = Mutation::AddIdField {
        block: tickets.clone(),
        place: Place::Last,
        name: "ID".into(),
        prefix: "APP".into(),
        numbers: None,
    };
    apply(&mut w, ids).unwrap();
    let title = w.database(&tickets).unwrap().unwrap();
    let title = title.title().unwrap().id.clone();
    let id = row(&mut w, &tickets);
    set_cell(&mut w, &tickets, &id, &title, Cell::Text("Exports".into()));
    set_cell(&mut w, &tickets, &id, &points, Cell::Number(5.0));
    let own = w.row_page(&tickets, &id).unwrap();
    section(&mut w, &own, None, "Steps");
    let (epics, _) = table(&mut w, &page, "Epics");
    let link = field(&mut w, &epics, "Ticket", FieldKind::Link);
    let target = Mutation::SetFieldLink {
        block: epics.clone(),
        field: link.clone(),
        table: Some(tickets.clone()),
    };
    apply(&mut w, target).unwrap();
    let epic = row(&mut w, &epics);
    set_cell(&mut w, &epics, &epic, &link, Cell::Links(vec![id.clone()]));
    let actor = scribe(&mut w, Template::CanEdit);

    let moving = |dry: bool| {
        json!({"row": ["APP-1"], "to": "Requests", "map": ["Points=Weight"],
            "leave-out": ["Internal"], "dry-run": dry})
    };
    let (planned, _) = w.cli(actor.clone(), "row move", moving(true)).unwrap();
    assert_eq!(
        planned["fields"],
        json!([
            {"field": "Points", "goes": "field", "to": "Weight"},
            {"field": "Notes", "goes": "page"},
            {"field": "Internal", "goes": "left_out"},
        ])
    );
    assert_eq!(planned["another_area"], json!(false));
    let asked = w.cli(actor.clone(), "row move", moving(false)).unwrap().0;
    assert!(asked["proposal"].is_string());
    let proposal = w.proposals().unwrap().remove(0).id;
    w.approve(&owner(), &Permission::Owner, &proposal).unwrap();
    for named in ["APP-1", id.as_str(), own.as_str()] {
        let read = w.cli(actor.clone(), "page read", json!({"page": named}));
        assert_eq!(read.unwrap().0["page"], own.to_string(), "{named}");
    }
    let board = |w: &mut Workspace| {
        let read = w.cli(
            actor.clone(),
            "page read",
            json!({"page": page.to_string()}),
        );
        read.unwrap().0["markdown"].to_string()
    };
    assert!(board(&mut w).contains("Exports"));

    let on = [&tickets, &epics].map(|table| Target::Table(table.clone()));
    let on = on.into_iter().chain([Target::Page(page.clone())]);
    let reads = on.map(|target| Grant {
        target,
        allows: Allows {
            read: true,
            ..Allows::default()
        },
    });
    let narrow = role(&mut w, reads.collect(), Vec::new());
    allow_role(&mut w, narrow);
    for named in ["APP-1", id.as_str(), own.as_str()] {
        let read = w.cli(actor.clone(), "page read", json!({"page": named}));
        let failure = read.unwrap_err();
        assert_eq!(failure.code, "not_found", "{named}");
        assert!(!failure.error.contains("Requests"), "{named}");
    }
    let shown = board(&mut w);
    assert!(
        shown.contains("Ticket") && !shown.contains("Exports"),
        "{shown}"
    );
}
