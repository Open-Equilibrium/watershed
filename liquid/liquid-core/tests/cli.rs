#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    ActionId, Actor, AgentProfileId, Allows, AreaId, BlockId, Cell, ChartEdge, ChartSetup,
    ChartSource, ChartValue, Created, Error, FieldKind, Filter, Found, Grant, GroupUnit,
    MAX_MOVED_ROWS, MarkdownFile, Match, Mutation, Origin, PageId, Permission, Place, ProposalId,
    Purge, Repository, Request, RowId, Target, Template,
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
    let set = |cell: &str| json!({"table": "Costs", "rows": [row], "set": [cell]});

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
        ("row rm", costs("rows", json!(["no-id"])), "not_found"),
        ("row add", costs("set", json!("Cost=1")), "usage"),
        ("row add", costs("set", json!([1])), "usage"),
        (
            "row add",
            costs("text", json!("{\"id\":\"x\",\"cells\":{}}")),
            "not_found",
        ),
        ("row add", costs("text", json!("[]")), "usage"),
        ("row add", costs("text", json!("\n")), "usage"),
        ("row set", costs("rows", json!([])), "usage"),
        ("row rm", costs("rows", json!([])), "usage"),
        ("table rows", costs("limit", json!(0)), "usage"),
        ("table rows", costs("limit", json!(1_000_000)), "limit"),
        ("table rows", costs("cursor", json!("next")), "usage"),
        ("table rows", costs("limit", json!(-1)), "usage"),
        ("table rows", costs("limit", json!("2")), "usage"),
        ("table rows", costs("limit", json!(1.5)), "usage"),
        ("table rows", costs("cursor", json!(1)), "usage"),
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
        ("history", json!({"limit": -1}), "usage"),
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
    let set = json!({"table": "Requests", "rows": ["app 2"], "set": ["Name=Quotes"]});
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
            json!({"table": "Requests", "rows": ["APP-2"], "set": ["ID=APP-9"]}),
            "unsupported",
        ),
        (
            "row rm",
            json!({"table": "Requests", "rows": ["APP-3"]}),
            "not_found",
        ),
        (
            "row rm",
            json!({"table": "Requests", "rows": ["LAW-1"]}),
            "not_found",
        ),
        (
            "row rm",
            json!({"table": "Requests", "rows": ["2"]}),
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
    run("row rm", json!({"table": "Requests", "rows": ["APP-2"]})).unwrap();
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
    let added = say("comment add", added).unwrap()["comment"].clone();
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
    let ids = |listed: &Value| -> Vec<Value> {
        let all = listed["comments"].as_array().unwrap().iter();
        all.map(|it| it["id"].clone()).collect()
    };
    assert_eq!(ids(&first), [json!(comment), answer["comment"].clone()]);
    assert_eq!(ids(&rest), std::slice::from_ref(&added));
    assert_eq!(rest["cursor"], Value::Null);

    say("comment resolve", json!({"comment": answer["comment"]})).unwrap();
    let open = say("comment list", json!({"row": row, "open": true})).unwrap();
    assert_eq!((&open["count"], ids(&open)), (&json!(1), vec![added]));
    for (command, args, code) in [
        ("comment list", json!({}), "usage"),
        ("comment list", json!({"row": row, "page": "Trip"}), "usage"),
        ("comment list", json!({"row": row, "limit": 0}), "usage"),
        ("comment list", json!({"row": row, "limit": -1}), "usage"),
        ("comment list", json!({"row": row, "cursor": 1}), "usage"),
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
    let notes = field(&mut w, &tickets, "Notes", FieldKind::Text);
    let internal = field(&mut w, &tickets, "Internal", FieldKind::Text);
    let weight = field(&mut w, &requests, "Weight", FieldKind::Number);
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
    let text = |text: &str| Cell::Text(text.into());
    set_cell(&mut w, &tickets, &id, &points, Cell::Number(5.0));
    set_cell(&mut w, &tickets, &id, &notes, text("Since June"));
    set_cell(&mut w, &tickets, &id, &internal, text("Third time"));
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
            {"field": "Name", "goes": "field", "to": "Name"},
            {"field": "Points", "goes": "field", "to": "Weight"},
            {"field": "Notes", "goes": "page"},
            {"field": "Internal", "goes": "left_out"},
        ])
    );
    assert_eq!(planned["another_area"], json!(false));
    let steps = w.history(None, 100).unwrap().len();
    assert!(w.proposals().unwrap().is_empty());
    assert_eq!(w.rows(&tickets, &all()).unwrap().count, 1);
    assert_eq!(w.rows(&requests, &all()).unwrap().count, 0);
    w.cli(actor.clone(), "row move", moving(true)).unwrap();
    assert_eq!(w.history(None, 100).unwrap().len(), steps);
    let asked = w.cli(actor.clone(), "row move", moving(false)).unwrap().0;
    let proposal = asked["proposal"].as_str().and_then(ProposalId::parse);
    let moved = w.approve(&owner(), &Permission::Owner, &proposal.unwrap());
    let moved = moved.unwrap().action;
    let there = w.rows(&requests, &all()).unwrap().rows;
    assert_eq!(there[0].cell(&weight), Some(&Cell::Number(5.0)));
    let read = w.cli(actor.clone(), "page read", json!({"page": "APP-1"}));
    let read = read.unwrap().0["markdown"].to_string();
    assert!(read.contains("Notes: Since June") && !read.contains("Third time"));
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
    let listed = |w: &mut Workspace| {
        let asked = json!({"table": epics.to_string()});
        let read = w.cli(actor.clone(), "table rows", asked);
        read.unwrap().0["rows"][0]["cells"].to_string()
    };
    assert!(listed(&mut w).contains("Exports"));
    let found = |w: &mut Workspace| {
        let read = w.cli(actor.clone(), "pages", json!({"search": "Steps"}));
        read.unwrap().0["pages"].as_array().unwrap().len()
    };
    assert_eq!(found(&mut w), 1);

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
    let there = Grant {
        target: Target::Table(requests.clone()),
        allows: Allows {
            read: true,
            ..Allows::default()
        },
    };
    let there = role(&mut w, vec![there], Vec::new());
    allow_role(&mut w, there);
    assert_eq!(found(&mut w), 1);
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
    assert_eq!(listed(&mut w), "{}");
    assert_eq!(found(&mut w), 0);
    w.revert(&owner(), &[moved]).unwrap();
    assert!(listed(&mut w).contains("Exports"));
    assert_eq!(found(&mut w), 1);
    let back = w.rows(&tickets, &all()).unwrap().rows.remove(0);
    let held = [&points, &notes, &internal].map(|field| back.cell(field).cloned());
    let before = [Cell::Number(5.0), text("Since June"), text("Third time")];
    assert_eq!(held, before.map(Some));
}

#[test]
fn history_names_a_row_that_went_out_of_reach_like_a_deleted_one() {
    let (mut w, area, _) = private_page("Support");
    let [tickets, requests, deals] =
        ["Tickets", "Requests", "Deals"].map(|name| table_in_area(&mut w, &area, name));
    let title = |w: &mut Workspace, table: &BlockId| {
        let database = w.database(table).unwrap().unwrap();
        database.title().unwrap().id.clone()
    };
    let name = title(&mut w, &tickets);
    let ticket = row(&mut w, &tickets);
    set_cell(
        &mut w,
        &tickets,
        &ticket,
        &name,
        Cell::Text("Exports".into()),
    );
    let actor = scribe(&mut w, Template::CanEdit);
    let own = w.row_page(&tickets, &ticket).unwrap();
    let words = json!({"row": ticket.to_string(), "text": "Third time"});
    w.cli(actor.clone(), "comment add", words).unwrap();
    let moving = json!({"row": [ticket.to_string()], "to": "Requests"});
    let asked = w.cli(actor.clone(), "row move", moving).unwrap().0;
    let proposal = asked["proposal"].as_str().and_then(ProposalId::parse);
    w.approve(&owner(), &Permission::Owner, &proposal.unwrap())
        .unwrap();
    let on = [&tickets, &requests].map(|table| Grant {
        target: Target::Table(table.clone()),
        allows: Allows {
            read: true,
            ..Allows::default()
        },
    });
    let narrow = role(&mut w, on.into(), Vec::new());
    allow_role(&mut w, narrow);
    let mine = |w: &mut Workspace| {
        let listed = w.cli(actor.clone(), "history", json!({"mine": true}));
        let listed = listed.unwrap().0;
        let titles = listed.as_array().unwrap().iter();
        let titles = titles.map(|entry| entry["title"].as_str().unwrap().to_owned());
        titles.collect::<Vec<_>>().join("\n")
    };
    let known = mine(&mut w);
    assert!(known.contains("Moved “Exports” from") && known.contains("on “Exports”"));

    let moving = |from: &BlockId, row: &RowId, to: &BlockId| Mutation::MoveRows {
        from: from.clone(),
        rows: vec![row.clone()],
        to: to.clone(),
        fields: Vec::new(),
        apart: false,
    };
    let there = w.row_of(&own).unwrap().unwrap().1;
    apply(&mut w, moving(&requests, &there, &deals)).unwrap();
    let now = w.row_of(&own).unwrap().unwrap().1;
    let name = title(&mut w, &deals);
    let secret = Cell::Text("Secret deal".into());
    set_cell(&mut w, &deals, &now, &name, secret);
    let hidden = mine(&mut w);
    set_cell(&mut w, &deals, &now, &name, Cell::Text("Exports".into()));
    apply(&mut w, moving(&deals, &now, &requests)).unwrap();
    assert_eq!(mine(&mut w), known);
    let block = requests.clone();
    apply(&mut w, Mutation::RemoveRow { block, row: there }).unwrap();
    assert!(!hidden.contains("Secret"), "{hidden}");
    assert_eq!(hidden, mine(&mut w));
}

#[test]
fn a_proposed_move_stores_no_name_and_tells_it_only_to_who_may_read_it() {
    let (mut w, area, _) = private_page("Support");
    let [tickets, requests, secrets] =
        ["Tickets", "Requests", "Secrets"].map(|name| table_in_area(&mut w, &area, name));
    let secret = row(&mut w, &secrets);
    let name = w.database(&secrets).unwrap().unwrap();
    let name = name.title().unwrap().id.clone();
    set_cell(
        &mut w,
        &secrets,
        &secret,
        &name,
        Cell::Text("Secret deal".into()),
    );
    let first = [&tickets, &requests].map(|table| {
        let first = Mutation::AddField {
            block: table.clone(),
            place: Place::First,
            name: "Deal".into(),
            kind: FieldKind::Link,
        };
        let Created::Field(field) = created(&mut w, first) else {
            panic!("a field")
        };
        let target = Mutation::SetFieldLink {
            block: table.clone(),
            field: field.clone(),
            table: Some(secrets.clone()),
        };
        apply(&mut w, target).unwrap();
        field
    });
    let ticket = row(&mut w, &tickets);
    set_cell(
        &mut w,
        &tickets,
        &ticket,
        &first[0],
        Cell::Links(vec![secret]),
    );
    let on = [&tickets, &requests].map(|table| Grant {
        target: Target::Table(table.clone()),
        allows: Allows {
            read: true,
            propose: true,
            ..Allows::default()
        },
    });
    let narrow = role(&mut w, on.into(), Vec::new());
    allow_role(&mut w, narrow);
    let scribe = AgentProfileId::new("scribe");
    let actor = w.agent_actor("desk", "t", Some(&scribe), &mut Vec::new());
    let actor = actor.unwrap();
    let moving = json!({"row": [ticket.to_string()], "to": "Requests"});
    w.cli(actor.clone(), "row move", moving).unwrap();
    let told = "from “Tickets” to “Requests”";
    let shown = w.proposals().unwrap().remove(0).description;
    assert!(shown.starts_with(&format!("Moved “Secret deal” {told}")));
    for (command, field) in [("proposals", "description"), ("history", "title")] {
        let asked = match command {
            "history" => json!({"mine": true}),
            _ => json!({}),
        };
        let listed = w.cli(actor.clone(), command, asked).unwrap().0;
        let listed = listed[0][field].as_str().unwrap();
        assert!(listed.contains(&format!("Moved a row {told}")), "{listed}");
    }
    let stored = format!("{:?}", w.history(None, 1).unwrap()[0].operation);
    assert!(!stored.contains("Secret"), "{stored}");
}

#[test]
fn history_never_tells_a_title_that_reads_a_table_out_of_reach() {
    let (mut w, area, _) = private_page("Support");
    let secrets = table_in_area(&mut w, &area, "Secrets");
    let secret = row(&mut w, &secrets);
    let name = w.database(&secrets).unwrap().unwrap();
    let name = name.title().unwrap().id.clone();
    let deal = Cell::Text("Secret deal".into());
    set_cell(&mut w, &secrets, &secret, &name, deal);
    let worth = field(&mut w, &secrets, "Worth", FieldKind::Number);
    set_cell(&mut w, &secrets, &secret, &worth, Cell::Number(4711.5));
    let actor = scribe(&mut w, Template::CanEdit);
    let mut on = Vec::new();
    for kind in [FieldKind::Link, FieldKind::Formula] {
        let block = table_in_area(&mut w, &area, "Tickets");
        let first = Mutation::AddField {
            block: block.clone(),
            place: Place::First,
            name: "Deal".into(),
            kind,
        };
        let Created::Field(first) = created(&mut w, first) else {
            panic!("a field")
        };
        let ticket = row(&mut w, &block);
        if kind == FieldKind::Link {
            let target = Mutation::SetFieldLink {
                block: block.clone(),
                field: first.clone(),
                table: Some(secrets.clone()),
            };
            apply(&mut w, target).unwrap();
            let linked = Cell::Links(vec![secret.clone()]);
            set_cell(&mut w, &block, &ticket, &first, linked);
        } else {
            let formula = Mutation::SetFieldFormula {
                block: block.clone(),
                field: first,
                formula: format!("SUM({{{secrets}.{worth}}})"),
            };
            apply(&mut w, formula).unwrap();
        }
        let words = json!({"row": ticket.to_string(), "text": "Third time"});
        w.cli(actor.clone(), "comment add", words).unwrap();
        on.push(Grant {
            target: Target::Table(block),
            allows: Allows {
                read: true,
                ..Allows::default()
            },
        });
    }
    let narrow = role(&mut w, on, Vec::new());
    allow_role(&mut w, narrow);
    let listed = w.cli(actor, "history", json!({"mine": true})).unwrap().0;
    let told = listed.to_string();
    assert_eq!(told.matches("on “Untitled”").count(), 2, "{told}");
    assert!(
        !told.contains("Secret") && !told.contains("4711.5"),
        "{told}"
    );
}

fn told_to(w: &mut Workspace, actor: &Actor) -> String {
    let mut told = Vec::new();
    for (command, field) in [("history", "title"), ("proposals", "description")] {
        let asked = match command {
            "history" => json!({"mine": true}),
            _ => json!({}),
        };
        let listed = w.cli(actor.clone(), command, asked).unwrap().0;
        let listed = listed.as_array().unwrap().iter();
        told.extend(listed.map(|entry| entry[field].as_str().unwrap().to_owned()));
    }
    told.join("\n")
}

#[test]
fn an_agent_is_told_no_name_of_what_went_out_of_its_reach_and_the_person_every_one() {
    let (mut w, area, plans) = private_page("Plans");
    let deals = table_in_area(&mut w, &area, "Deals");
    let folder = Folder::new("told-names");
    let path = folder.0.join("bank.csv");
    std::fs::write(&path, "Date,Amount\n2026-11-01,3\n").unwrap();
    let path = path.to_str().unwrap();
    let source = w.add_source(&owner(), &area, None, path).unwrap().created;
    let Some(Created::Source(source)) = source else {
        panic!("a Source")
    };
    let actor = scribe(&mut w, Template::CanEdit);
    let steps = [
        Mutation::SetPageIcon {
            page: plans.clone(),
            icon: "💶".into(),
        },
        Mutation::SetTableIcon {
            block: deals.clone(),
            icon: "🧾".into(),
        },
        Mutation::DeletePage {
            page: plans.clone(),
        },
        Mutation::DeleteTable {
            block: deals.clone(),
        },
        Mutation::RemoveSource {
            source: source.clone(),
        },
    ];
    for mutation in steps.clone() {
        let request = Request {
            actor: actor.clone(),
            origin: Origin::Cli,
            mutation,
        };
        w.apply(request).unwrap();
    }
    assert_eq!(w.proposals().unwrap().len(), 3);
    let known = told_to(&mut w, &actor);
    for name in ["Plans", "Deals", "bank"] {
        assert_eq!(known.matches(name).count(), 3 - usize::from(name == "bank"));
    }

    let narrow = role(&mut w, Vec::new(), Vec::new());
    allow_role(&mut w, narrow);
    let secret = [
        Mutation::RenamePage {
            page: plans,
            title: "Secret plans".into(),
        },
        Mutation::RenameDatabase {
            block: deals,
            name: "Secret deals".into(),
        },
        Mutation::RenameSource {
            source,
            name: "Secret bank".into(),
        },
    ];
    for mutation in secret {
        apply(&mut w, mutation).unwrap();
    }
    let hidden = told_to(&mut w, &actor);
    for name in ["Secret", "Plans", "Deals", "bank"] {
        assert!(!hidden.contains(name), "{hidden}");
    }
    let mut shown = w.proposals().unwrap().into_iter();
    assert!(shown.all(|proposal| proposal.description.contains("Secret")));
    let history = w.history(None, 100).unwrap().into_iter();
    let stored = history.filter(|action| action.actor == actor);
    let stored = format!("{:?}", stored.collect::<Vec<_>>());
    for name in ["Plans", "Deals", "bank"] {
        assert!(!stored.contains(name), "{stored}");
    }

    for mutation in steps.into_iter().skip(2) {
        apply(&mut w, mutation).unwrap();
    }
    allow_role(&mut w, Template::CanEdit.id());
    assert_eq!(told_to(&mut w, &actor), hidden);
}

#[test]
fn a_title_that_poses_as_words_of_liquid_stays_between_its_quotes() {
    let (mut w, area, _) = private_page("Plans");
    let secrets = table_in_area(&mut w, &area, "Secret deals");
    let actor = scribe(&mut w, Template::CanEdit);
    let request = Request {
        actor: actor.clone(),
        origin: Origin::Cli,
        mutation: Mutation::CreatePage {
            table: None,
            id: None,
            area,
            parent: None,
            title: format!("Q4” under “Team\n\u{202e}\u{2}{{\"Table\":\"{secrets}\"}}\u{3}"),
        },
    };
    w.apply(request).unwrap();
    let told = told_to(&mut w, &actor);
    let shown = format!("Q4\" under \"Team {{\"Table\":\"{secrets}\"}}");
    assert_eq!(told, format!("Created the Page “{shown}”"));
}

#[test]
fn a_move_is_refused_in_its_dry_run_for_what_would_refuse_it() {
    let (mut w, area, _) = private_page("Support");
    let tickets = table_in_area(&mut w, &area, "Tickets");
    let requests = table_in_area(&mut w, &area, "Requests");
    let [low, _] = ["Low", "High"].map(|name| field(&mut w, &tickets, name, FieldKind::Text));
    field(&mut w, &requests, "Weight", FieldKind::Number);
    field(&mut w, &requests, "Why", FieldKind::Text);
    let rows = [0, 1].map(|_| row(&mut w, &tickets).to_string());
    let soon = Cell::Text("soon".into());
    set_cell(
        &mut w,
        &tickets,
        &RowId::parse(&rows[0]).unwrap(),
        &low,
        soon,
    );
    let convert = Mutation::SetFieldKind {
        block: tickets,
        field: low,
        kind: FieldKind::Number,
        several: false,
    };
    apply(&mut w, convert).unwrap();
    let actor = scribe(&mut w, Template::CanEdit);
    let mut say = |given: Value, dry: bool| {
        let mut asked = json!({"row": rows, "to": "Requests", "dry-run": dry});
        for (key, value) in given.as_object().unwrap() {
            asked[key] = value.clone();
        }
        w.cli(actor.clone(), "row move", asked).map(|it| it.0)
    };
    let many: Vec<String> = (0..=MAX_MOVED_ROWS)
        .map(|at| format!("{at:032x}"))
        .collect();
    let refused = [
        (json!({"row": [rows[0], rows[0]]}), "named twice"),
        (json!({"row": many}), "at most 1000 rows"),
        (
            json!({"map": ["Low=Weight"], "leave-out": ["Low"]}),
            "two ways",
        ),
        (json!({"page": ["High"], "add": ["High"]}), "two ways"),
        (json!({"map": ["High=Why", "Low=Why"]}), "go into Why"),
        (json!({"map": ["High=Weight"]}), "does not fit"),
    ];
    for (given, told) in refused {
        for dry in [true, false] {
            let failure = say(given.clone(), dry).unwrap_err();
            assert!(failure.error.contains(told), "{given} {}", failure.error);
        }
    }
    let planned = say(json!({"map": ["Low=Weight"]}), true).unwrap();
    assert_eq!(
        planned["fields"][1],
        json!({"field": "Low", "goes": "field", "to": "Weight", "rows_into_page": 1})
    );
}

#[test]
fn liq_reads_what_a_chart_shows() {
    let (mut w, area, page) = private_page("Clinic");
    let table = table_in_area(&mut w, &area, "Visits");
    let day = field(&mut w, &table, "Day", FieldKind::Date);
    for date in ["2026-01-05", "2026-01-07", "2026-01-07", ""] {
        let visit = row(&mut w, &table);
        if !date.is_empty() {
            set_cell(&mut w, &table, &visit, &day, Cell::Date(date.into()));
        }
    }
    let along = ChartSetup {
        source: Some(ChartSource::Table(table.clone())),
        group: Some(day),
        unit: GroupUnit::Day,
        ..Default::default()
    };
    let left = ChartSetup {
        source: Some(ChartSource::Table(table)),
        unit: GroupUnit::Month,
        over_time: true,
        even: true,
        ..Default::default()
    };
    let blocks = [chart_block(&mut w, &page), chart_block(&mut w, &page)];
    let mut set = |block: &BlockId, setup: &ChartSetup| {
        let set = Mutation::SetChart {
            page: page.clone(),
            block: block.clone(),
            setup: setup.clone(),
        };
        apply(&mut w, set).unwrap();
        w.chart(&page, block).unwrap().unwrap().points
    };
    set(&blocks[0], &along);
    let begins = set(&blocks[1], &left)[0].label.clone();
    let next_year = begins[..4].parse::<u32>().unwrap() + 1;
    let until = ChartSetup {
        to: ChartEdge::Day(format!("{next_year}-12-31")),
        ..left
    };
    set(&blocks[1], &until);
    let [visits, left] = blocks.map(|block| block.to_string());
    let actor = scribe(&mut w, Template::CanView);
    let mut run = |command: &str, args: Value| {
        let answer = w.cli(actor.clone(), command, args);
        answer.map(|(answer, _)| answer)
    };
    let listed = run("page read", json!({"page": "Clinic"})).unwrap();
    let ids = listed["charts"].as_array().unwrap().iter();
    let mut ids: Vec<_> = ids.map(|chart| chart["id"].as_str().unwrap()).collect();
    ids.sort_unstable();
    let mut made = [visits.as_str(), left.as_str()];
    made.sort_unstable();
    assert_eq!(ids, made);

    let mut read = |chart: &str| run("chart read", json!({"page": "Clinic", "chart": chart}));
    let expected = json!({
        "id": visits, "title": "", "page": page.to_string(), "kind": "bar", "source": "Visits",
        "unit": "day", "from": "2026-01-05", "to": "2026-01-07", "undated": 1,
        "points": [
            {"label": "2026-01-05", "value": 1.0},
            {"label": "2026-01-06", "value": 0.0},
            {"label": "2026-01-07", "value": 2.0},
        ],
    });
    assert_eq!(read(&visits).unwrap(), expected);
    let left = read(&left).unwrap();
    assert_eq!(left["over_time"], json!(true));
    assert_eq!(left["points"][0], json!({"label": begins, "value": 4.0}));
    let even = left["even"].as_array().unwrap();
    let first = begins[5..7].parse::<u32>().unwrap();
    let months = 25 - first;
    let expected: Vec<Value> = (0..months)
        .map(|at| {
            let month = first - 1 + at;
            let year = next_year - 1 + month / 12;
            let label = format!("{year}-{:02}-01", month % 12 + 1);
            let pace = 4.0 * (1.0 - f64::from(at + 1) / f64::from(months));
            json!({"label": label, "value": pace})
        })
        .collect();
    assert_eq!(*even, expected);
    assert_eq!(read("Nope").unwrap_err().code, "not_found");
}

#[test]
fn liq_reads_no_chart_that_counts_a_row_in_a_table_its_role_may_not_read() {
    let (mut w, area, page) = private_page("Plan");
    let [epics, tickets, private] =
        ["Epics", "Tickets", "Private"].map(|name| table_in_area(&mut w, &area, name));
    let link = field(&mut w, &epics, "Ticket", FieldKind::Link);
    let target = Mutation::SetFieldLink {
        block: epics.clone(),
        field: link.clone(),
        table: Some(tickets.clone()),
    };
    apply(&mut w, target).unwrap();
    let [linked, loose] = [(); 2].map(|()| row(&mut w, &tickets));
    let epic = row(&mut w, &epics);
    let links = Cell::Links(vec![linked.clone()]);
    set_cell(&mut w, &epics, &epic, &link, links);
    let [now, over_time] = [false, true].map(|over_time| {
        let chart = chart_block(&mut w, &page);
        let set = Mutation::SetChart {
            page: page.clone(),
            block: chart.clone(),
            setup: ChartSetup {
                source: Some(ChartSource::Table(epics.clone())),
                filters: vec![Filter {
                    field: link.clone(),
                    matches: Match::NotEmpty,
                }],
                unit: GroupUnit::Month,
                over_time,
                ..Default::default()
            },
        };
        apply(&mut w, set).unwrap();
        chart.to_string()
    });
    let actor = scribe(&mut w, Template::CanView);
    let read = Allows {
        read: true,
        ..Allows::default()
    };
    let on = [
        Target::Page(page.clone()),
        Target::Table(epics.clone()),
        Target::Table(tickets.clone()),
    ];
    let grants = on.map(|target| Grant {
        target,
        allows: read,
    });
    let narrow = role(&mut w, grants.into(), Vec::new());
    allow_role(&mut w, narrow);
    let shown = |w: &mut Workspace, chart: &str| {
        let asked = json!({"page": page.to_string(), "chart": chart});
        let answer = w.cli(actor.clone(), "chart read", asked);
        let answer = answer.map(|(answer, _)| answer["points"][0]["value"].clone());
        answer.map_err(|failure| failure.code)
    };
    let leave = |w: &mut Workspace, row: &RowId| {
        let moving = Mutation::MoveRows {
            from: tickets.clone(),
            rows: vec![row.clone()],
            to: private.clone(),
            fields: Vec::new(),
            apart: false,
        };
        apply(w, moving).unwrap();
    };
    assert_eq!(shown(&mut w, &now), Ok(json!(1.0)));
    assert_eq!(shown(&mut w, &over_time), Ok(json!(1.0)));
    leave(&mut w, &loose);
    assert_eq!(shown(&mut w, &now), Ok(json!(1.0)));
    leave(&mut w, &linked);
    for chart in [&now, &over_time] {
        assert_eq!(shown(&mut w, chart), Err("denied".into()));
    }
    let known = scribe(&mut w, Template::CanView);
    set_agent_role(&mut w, Template::CanView.id());
    assert_eq!(known, actor);
    assert_eq!(shown(&mut w, &now), Ok(json!(1.0)));
}

#[test]
fn liq_says_what_became_of_the_data_of_a_chart() {
    let (mut w, area, page) = private_page("Trip");
    let other = common::page(&mut w, &area, "Sums");
    let folder = Folder::new("lost-data");
    let path = folder.0.join("ledger.csv");
    std::fs::write(&path, "Date,Amount\n2026-10-24,900\n").unwrap();
    let added = w.add_source(&owner(), &area, None, path.to_str().unwrap());
    let Some(Created::Source(source)) = added.unwrap().created else {
        panic!("a Source")
    };
    let table = table_in_area(&mut w, &area, "Costs");
    let sums = calculation(&mut w, &page).0;
    let away = calculation(&mut w, &other).0;
    let on = |page: &PageId, block: &BlockId| ChartSource::Calculation {
        page: page.clone(),
        block: block.clone(),
    };
    let sources = [
        ChartSource::Table(table.clone()),
        ChartSource::Source(source.clone()),
        on(&page, &sums),
        on(&other, &away),
    ];
    let charts = sources.map(|source| chart(&mut w, &page, source, ChartValue::Count));
    let never = chart_block(&mut w, &page);
    let actor = scribe(&mut w, Template::CanEdit);
    let asked = |w: &mut Workspace, who: &Actor, chart: &BlockId| {
        let asked = json!({"page": page.to_string(), "chart": chart.to_string()});
        w.cli(who.clone(), "chart read", asked).unwrap().0
    };
    let nowhere = role(
        &mut w,
        vec![Grant {
            target: Target::Page(page.clone()),
            allows: EDIT,
        }],
        Vec::new(),
    );
    let hides = |w: &mut Workspace| {
        allow_role(w, nowhere.clone());
        let unseen = [&charts[0], &charts[1], &charts[3]].map(|chart| asked(w, &actor, chart));
        allow_grant(w, "t", Template::CanEdit, None, None);
        set_agent_role(w, Template::CanEdit.id());
        unseen
    };
    for chart in charts.iter().chain([&never]) {
        assert_eq!(asked(&mut w, &actor, chart).get("problem"), None);
    }
    let unseen = hides(&mut w);

    let views = w.views(&page, 0, usize::MAX).unwrap();
    let view = views.into_iter().find(|view| view.block == sums).unwrap();
    let gone = [
        Mutation::DeleteTable {
            block: table.clone(),
        },
        Mutation::RemoveSource {
            source: source.clone(),
        },
        Mutation::RemoveView {
            page: page.clone(),
            view: view.id,
        },
        Mutation::DeletePage {
            page: other.clone(),
        },
    ];
    for mutation in gone {
        apply(&mut w, mutation).unwrap();
    }
    let said = [
        "The Table this Chart shows was deleted.",
        "The Source this Chart shows was deleted.",
        "The Calculation this Chart shows was deleted.",
        "The Page of this Calculation was deleted.",
    ];
    let whole = |said: &str| json!(format!("{said} Restore it, or choose other data."));
    for (chart, said) in charts.iter().zip(said) {
        for who in [&actor, &owner()] {
            let answer = asked(&mut w, who, chart);
            assert_eq!(answer["problem"], whole(said));
            assert_eq!(
                (&answer["source"], &answer["points"]),
                (&json!(null), &json!([]))
            );
        }
    }
    assert_eq!(hides(&mut w), unseen);
    let shown = [&charts[0], &charts[1], &charts[3]].map(|chart| asked(&mut w, &actor, chart));
    assert_eq!(shown, unseen);

    set_agent_role(&mut w, Template::CanView.id());
    for (chart, said) in charts.iter().zip(said) {
        assert_eq!(asked(&mut w, &actor, chart)["problem"], json!(said));
    }
    assert_eq!(asked(&mut w, &actor, &never).get("problem"), None);

    let purged = [
        Purge::Table(table),
        Purge::Source(source),
        Purge::Page(other),
    ];
    for target in &purged {
        w.purge(&owner(), target).unwrap();
    }
    for (chart, what) in [(0, "The Table"), (1, "The Source"), (3, "The Page")] {
        let answer = asked(&mut w, &owner(), &charts[chart]);
        let problem = answer["problem"].as_str().unwrap();
        assert!(problem.starts_with(what), "{problem}");
        assert!(
            problem.ends_with(" was deleted for good. Choose other data."),
            "{problem}"
        );
        assert_eq!(
            asked(&mut w, &actor, &charts[chart])["problem"],
            said[chart]
        );
    }
}

fn below(w: &mut Workspace, area: &AreaId, parent: &PageId, title: &str) -> PageId {
    let Created::Page(page) = created(
        w,
        Mutation::CreatePage {
            table: None,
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

#[test]
fn many_rows_change_in_one_action_that_undoes_as_one_or_not_at_all() {
    let (mut w, area, _) = private_page("Trip");
    let table = table_in_area(&mut w, &area, "Costs");
    let status = field(&mut w, &table, "Status", FieldKind::Select);
    for name in ["Open", "Done"] {
        option(&mut w, &table, &status, name);
    }
    field(&mut w, &table, "Cost", FieldKind::Number);
    field(&mut w, &table, "Receipt", FieldKind::File);
    let actor = scribe(&mut w, Template::CanManage);
    let actions = |w: &mut Workspace| w.history(None, 1_000).unwrap().len();
    let liq = |w: &mut Workspace, command: &str, args: Value| {
        w.cli(actor.clone(), command, args)
            .map(|(answer, _)| answer)
    };
    let done = |w: &mut Workspace| {
        let args = json!({"table": "Costs", "where": ["Status=Done"]});
        liq(w, "table rows", args).unwrap()["count"]
            .as_u64()
            .unwrap()
    };
    let file = |lines: Vec<Value>| {
        let lines: Vec<String> = lines.iter().map(Value::to_string).collect();
        json!({"table": "Costs", "text": lines.join("\n")})
    };

    let before = actions(&mut w);
    let lines = (0..100).map(|n| json!({"cells": {"Cost": n, "Status": "Open"}}));
    let added = liq(&mut w, "row add", file(lines.collect())).unwrap();
    let rows = added["rows"].as_array().unwrap().clone();
    assert_eq!((rows.len(), actions(&mut w)), (100, before + 1));
    let set = json!({"table": "Costs", "rows": rows, "set": ["Status=Done"]});
    let set = liq(&mut w, "row set", set).unwrap();
    assert_eq!((done(&mut w), actions(&mut w)), (100, before + 2));
    let titles: Vec<String> = entries(&mut w)
        .into_iter()
        .take(2)
        .map(|entry| entry.title)
        .collect();
    assert_eq!(
        titles,
        [
            "Set “Status” on 100 rows of “Costs”",
            "Added 100 rows to “Costs”"
        ]
    );

    let undone = ActionId::parse(set["action"].as_str().unwrap()).unwrap();
    w.revert(&owner(), &[undone]).unwrap();
    assert_eq!(done(&mut w), 0);

    let each = |n: usize, cells: Value| json!({"id": rows[n], "cells": cells});
    let own = file(vec![
        each(1, json!({"Cost": null, "Status": "Done"})),
        each(2, json!({"Cost": 7.5})),
    ]);
    liq(&mut w, "row set", own).unwrap();
    assert_eq!(done(&mut w), 1);
    let listed = liq(&mut w, "table rows", json!({"table": "Costs", "limit": 3})).unwrap();
    assert_eq!(listed["rows"][2]["cells"]["Cost"], 7.5);
    assert!(listed["rows"][1]["cells"]["Cost"].is_null());

    let before = actions(&mut w);
    let kept = w.rows(&table, &all()).unwrap().rows;
    let many = |count: usize| (0..count).map(|_| json!({"cells": {}})).collect();
    let refusals = [
        (
            "row set",
            file(vec![
                each(3, json!({"Cost": 1})),
                each(4, json!({"Cost": "much"})),
            ]),
            "bad_value",
            "Line 2",
        ),
        (
            "row set",
            file(vec![each(3, json!({"Receipt": null}))]),
            "unsupported",
            "Receipt",
        ),
        (
            "row set",
            file(vec![each(3, json!({"Cost": [1]}))]),
            "bad_value",
            "Cost",
        ),
        (
            "row set",
            json!({"table": "Costs", "rows": [rows[0], "00000000000000000000000000000000"], "set": ["Cost=1"]}),
            "not_found",
            "00000000000000000000000000000000",
        ),
        (
            "row set",
            file(vec![json!({"cells": {"Cost": 1}})]),
            "usage",
            "id",
        ),
        ("row add", file(many(201)), "limit", "200"),
    ];
    for (command, args, code, names) in refusals {
        let failure = liq(&mut w, command, args.clone()).unwrap_err();
        assert_eq!(failure.code, code, "{}", failure.error);
        assert!(failure.error.contains(names), "{}", failure.error);
        let now = w.rows(&table, &all()).unwrap().rows;
        assert!(now == kept, "{command} changed a row and then failed");
    }
    assert_eq!(actions(&mut w), before);

    let gone = json!({"table": "Costs", "rows": rows[..60]});
    liq(&mut w, "row rm", gone).unwrap();
    let held = w.proposals().unwrap();
    assert_eq!(held.len(), 1, "one proposal removes all sixty rows");
    let gone = w
        .approve(&owner(), &Permission::Owner, &held[0].id)
        .unwrap()
        .action;
    assert!(w.rows(&table, &all()).unwrap().rows == kept[60..]);
    w.revert(&owner(), &[gone]).unwrap();
    assert!(w.rows(&table, &all()).unwrap().rows == kept);
}

fn suggests_rows(w: &mut Workspace, table: &BlockId) -> Actor {
    let actor = scribe(w, Template::CanView);
    let rows = Grant {
        target: Target::Table(table.clone()),
        allows: SUGGEST,
    };
    let suggests = role(w, vec![rows], Vec::new());
    allow_role(w, suggests);
    actor
}

fn added_rows(w: &mut Workspace, table: &BlockId, count: usize) -> Vec<String> {
    let made = (0..count).map(|_| row(w, table).to_string());
    made.collect()
}

#[test]
fn a_command_is_limited_by_what_it_writes_into_all_its_rows() {
    let (mut w, area, _) = private_page("Trip");
    let table = table_in_area(&mut w, &area, "Costs");
    field(&mut w, &table, "Notes", FieldKind::Text);
    let rows = added_rows(&mut w, &table, 100);
    let kept = w.rows(&table, &all()).unwrap().rows;
    let set = |size: usize| {
        let notes = format!("Notes={}", "x".repeat(size));
        json!({"table": "Costs", "rows": rows, "set": [notes]})
    };
    for suggests in [false, true] {
        let actor = match suggests {
            true => suggests_rows(&mut w, &table),
            false => scribe(&mut w, Template::CanEdit),
        };
        let before = w.history(None, 1_000).unwrap().len();
        let refused = w.cli(actor.clone(), "row set", set(11_000)).unwrap_err();
        assert_eq!((&*refused.code, refused.limit), ("limit", Some(1 << 20)));
        assert_eq!(w.history(None, 1_000).unwrap().len(), before);
        assert!(w.proposals().unwrap().is_empty());
        assert!(w.rows(&table, &all()).unwrap().rows == kept);
    }
    set_agent_role(&mut w, Template::CanEdit.id());
    let actor = scribe(&mut w, Template::CanEdit);
    w.cli(actor, "row set", set(9_000)).unwrap();
    let action = w.history(None, 1).unwrap().remove(0);
    let stored = serde_json::to_string(&action.operation).unwrap();
    assert!(stored.len() < 2 * 9_000, "the value is stored once");
    let written = w.rows(&table, &all()).unwrap().rows;
    assert!(written.iter().all(|row| row.cells.len() == 1));
}

#[test]
fn an_import_that_waits_for_approval_is_limited_and_one_that_need_not_wait_is_not() {
    let (mut w, area, _) = private_page("Trip");
    let import = |size: usize| Mutation::ImportMarkdown {
        area: area.clone(),
        parent: None,
        files: ["One.md", "Two.md"]
            .map(|path| MarkdownFile {
                path: path.into(),
                text: "words ".repeat(size / 12),
            })
            .to_vec(),
        images: Vec::new(),
    };
    let actor = scribe(&mut w, Template::CanView);
    let grant = Grant {
        target: Target::Area(area.clone()),
        allows: SUGGEST,
    };
    let suggests = role(&mut w, vec![grant], Vec::new());
    allow_role(&mut w, suggests);
    let ask = |w: &mut Workspace, size| {
        let actor = actor.clone();
        w.apply(Request {
            actor,
            origin: Origin::Cli,
            mutation: import(size),
        })
    };
    let refused = ask(&mut w, 2 << 20).unwrap_err();
    assert!(matches!(refused, Error::Limit(limit) if limit.value == 1 << 20));
    assert!(w.proposals().unwrap().is_empty());
    ask(&mut w, 1 << 19).unwrap();
    assert_eq!(w.proposals().unwrap().len(), 1);
    apply(&mut w, import(2 << 20)).unwrap();
}

#[test]
fn every_line_is_checked_before_anything_is_written_or_proposed() {
    let (mut w, area, _) = private_page("Trip");
    let table = table_in_area(&mut w, &area, "Costs");
    field(&mut w, &table, "Due", FieldKind::Date);
    field(&mut w, &table, "Cost", FieldKind::Number);
    let rows = added_rows(&mut w, &table, 2);
    let good = json!({"id": rows[0], "cells": {"Due": "2026-12-24", "Cost": 1}});
    let second = |line: Value| json!({"table": "Costs", "text": format!("{good}\n\n{line}")});
    let given = |cells: Value| second(json!({"id": rows[1], "cells": cells}));
    let one = |set: &str| json!({"table": "Costs", "rows": [rows[1]], "set": [set]});
    let cases = [
        (
            given(json!({"Due": "2026-13-40"})),
            "bad_value",
            "Line 3: 2026-13-40 is no value for Due.",
        ),
        (
            given(json!({"Cost": "NaN"})),
            "bad_value",
            "Line 3: NaN is no value for Cost.",
        ),
        (
            given(json!({"Cost": "inf"})),
            "bad_value",
            "Line 3: inf is no value for Cost.",
        ),
        (
            given(json!({"Cost": {}})),
            "bad_value",
            "Line 3: {} is no value for Cost.",
        ),
        (given(json!([])), "usage", "Line 3: "),
        (second(json!({"id": 5, "cells": {}})), "usage", "Line 3: "),
        (
            second(json!({"id": null, "cells": {}})),
            "usage",
            "Line 3: ",
        ),
        (
            second(json!({"id": rows[1], "cells": {}, "cell": {}})),
            "usage",
            "Line 3: ",
        ),
        (
            second(json!({"id": "0".repeat(32), "cells": {}})),
            "not_found",
            "Line 3: ",
        ),
        (second(good.clone()), "usage", "Line 3: "),
        (
            one("Due=tomorrow"),
            "bad_value",
            "tomorrow is no value for Due.",
        ),
        (one("Cost=NaN"), "bad_value", "NaN is no value for Cost."),
        (json!({"table": "Costs", "text": 5}), "usage", "text"),
        (
            json!({"table": 5, "rows": rows, "set": ["Cost=1"]}),
            "usage",
            "table",
        ),
    ];
    let kept = w.rows(&table, &all()).unwrap().rows;
    for suggests in [false, true] {
        let actor = match suggests {
            true => suggests_rows(&mut w, &table),
            false => scribe(&mut w, Template::CanEdit),
        };
        let before = w.history(None, 1_000).unwrap().len();
        for (args, code, message) in &cases {
            let failure = w.cli(actor.clone(), "row set", args.clone()).unwrap_err();
            assert_eq!(failure.code, *code, "{args}: {}", failure.error);
            assert!(failure.error.contains(message), "{args}: {}", failure.error);
        }
        for (command, args) in [
            ("row add", json!({"table": "Costs", "text": 5})),
            (
                "row add",
                json!({"table": "Costs", "text": "{\"id\":null,\"cells\":{}}"}),
            ),
            ("table rows", json!({"table": "Costs", "limit": "3"})),
            ("table rows", json!({"table": "Costs", "cursor": 3})),
            ("table rows", json!({"table": "Costs", "search": 3})),
            ("pages", json!({"under": 3})),
            ("history", json!({"mine": "yes"})),
        ] {
            let failure = w.cli(actor.clone(), command, args.clone()).unwrap_err();
            assert_eq!(failure.code, "usage", "{command} {args}: {}", failure.error);
        }
        assert_eq!(w.history(None, 1_000).unwrap().len(), before);
        assert!(w.proposals().unwrap().is_empty());
        assert!(w.rows(&table, &all()).unwrap().rows == kept);
    }
}

#[test]
fn a_batch_over_the_row_limit_is_refused_before_its_rest_is_read() {
    let (mut w, area, _) = private_page("Trip");
    let table = table_in_area(&mut w, &area, "Costs");
    let rows = added_rows(&mut w, &table, 201);
    let actor = scribe(&mut w, Template::CanEdit);
    let mut ids: Vec<&str> = rows.iter().map(String::as_str).collect();
    ids.push("no-id");
    let lines: Vec<String> = ids
        .iter()
        .map(|id| json!({"id": id, "cells": {}}).to_string())
        .collect();
    for args in [
        json!({"table": "Costs", "rows": ids}),
        json!({"table": "Costs", "text": lines.join("\n")}),
    ] {
        let failure = w.cli(actor.clone(), "row set", args).unwrap_err();
        assert_eq!((&*failure.code, failure.limit), ("limit", Some(200)));
    }
}

#[test]
fn a_batch_of_new_names_and_removals_reaches_the_rows_that_link_to_them() {
    let (mut w, area, _) = private_page("Trip");
    let epics = table_in_area(&mut w, &area, "Epics");
    let title = w.database(&epics).unwrap().unwrap().fields[0].id.clone();
    let named: Vec<RowId> = ["Alpha", "Beta", "Gamma"]
        .map(|name| {
            let epic = row(&mut w, &epics);
            set_cell(&mut w, &epics, &epic, &title, Cell::Text(name.into()));
            epic
        })
        .into();
    let mut linking = Vec::new();
    for name in ["Tickets", "Bugs"] {
        let table = table_in_area(&mut w, &area, name);
        let link = field(&mut w, &table, "Epic", FieldKind::Link);
        let to = Mutation::SetFieldLink {
            block: table.clone(),
            field: link.clone(),
            table: Some(epics.clone()),
        };
        apply(&mut w, to).unwrap();
        let both = row(&mut w, &table);
        let two = Cell::Links(named[..2].to_vec());
        set_cell(&mut w, &table, &both, &link, two);
        let third = row(&mut w, &table);
        set_cell(
            &mut w,
            &table,
            &third,
            &link,
            Cell::Links(vec![named[2].clone()]),
        );
        linking.push([format!("{table}/{both}"), format!("{table}/{third}")]);
    }
    let found = |w: &mut Workspace, text: &str| {
        let hits = w.search(text, Found::Row, 99).unwrap().into_iter();
        let mut ids: Vec<String> = hits.map(|hit| hit.id).collect();
        ids.retain(|id| !id.starts_with(epics.as_str()));
        ids.sort();
        ids
    };
    let on = |at: usize| {
        let mut ids: Vec<String> = linking.iter().map(|ids| ids[at].clone()).collect();
        ids.sort();
        ids
    };
    assert_eq!(
        (found(&mut w, "alpha"), found(&mut w, "gamma")),
        (on(0), on(1))
    );

    let actor = scribe(&mut w, Template::CanManage);
    let name = w.database(&epics).unwrap().unwrap().fields[0].name.clone();
    let lines: Vec<String> = named
        .iter()
        .zip(["Delta", "Epsilon", "Zeta"])
        .map(|(id, new)| json!({"id": id.as_str(), "cells": {name.as_str(): new}}).to_string())
        .collect();
    let set = json!({"table": "Epics", "text": lines.join("\n")});
    w.cli(actor.clone(), "row set", set).unwrap();
    for (text, ids) in [
        ("alpha", vec![]),
        ("delta", on(0)),
        ("epsilon", on(0)),
        ("zeta", on(1)),
    ] {
        assert_eq!(found(&mut w, text), ids, "{text}");
    }
    let gone = json!({"table": "Epics", "rows": [named[0].as_str(), named[2].as_str()]});
    w.cli(actor, "row rm", gone).unwrap();
    let held = w.proposals().unwrap().remove(0).id;
    w.approve(&owner(), &Permission::Owner, &held).unwrap();
    for (text, ids) in [("delta", vec![]), ("epsilon", on(0)), ("zeta", vec![])] {
        assert_eq!(found(&mut w, text), ids, "{text}");
    }
}

#[test]
fn a_table_shows_only_the_fields_an_agent_asks_for_and_names_its_linked_rows() {
    let (mut w, area, _) = private_page("Trip");
    let epics = table_in_area(&mut w, &area, "Epics");
    let epic = row(&mut w, &epics);
    let title = w.database(&epics).unwrap().unwrap().fields[0].id.clone();
    set_cell(&mut w, &epics, &epic, &title, Cell::Text("Exports".into()));
    let table = table_in_area(&mut w, &area, "Tickets");
    let name = w.database(&table).unwrap().unwrap().fields[0].id.clone();
    let cost = field(&mut w, &table, "Cost", FieldKind::Number);
    field(&mut w, &table, "Notes", FieldKind::Text);
    let link = field(&mut w, &table, "Epic", FieldKind::Link);
    let to = Mutation::SetFieldLink {
        block: table.clone(),
        field: link.clone(),
        table: Some(epics),
    };
    apply(&mut w, to).unwrap();
    for (at, text) in ["CSV export", "PDF export", "Login"].iter().enumerate() {
        let row = row(&mut w, &table);
        set_cell(&mut w, &table, &row, &name, Cell::Text((*text).into()));
        set_cell(&mut w, &table, &row, &cost, Cell::Number(at as f64 + 1.0));
        set_cell(&mut w, &table, &row, &link, Cell::Links(vec![epic.clone()]));
    }
    let actor = scribe(&mut w, Template::CanView);
    let mut rows = |mut args: Value| {
        args["table"] = json!("Tickets");
        w.cli(actor.clone(), "table rows", args).map(|(v, _)| v)
    };

    let all = rows(json!({})).unwrap();
    let cells = all["rows"][0]["cells"].as_object().unwrap();
    assert!(!cells.contains_key("Notes"), "{cells:?}");
    assert_eq!(
        cells["Epic"],
        json!([{"id": epic.as_str(), "name": "Exports"}])
    );

    let chosen = json!({"field": ["Cost"], "search": "EXPORT", "total": ["Cost:sum", "Cost:max"], "limit": 1});
    let found = rows(chosen).unwrap();
    assert_eq!(found["rows"][0]["cells"], json!({"Cost": 1.0}));
    assert_eq!(
        (&found["count"], &found["cursor"]),
        (&json!(2), &json!("1"))
    );
    assert_eq!(found["totals"], json!({"Cost:sum": 3.0, "Cost:max": 2.0}));
    for (args, code) in [
        (json!({"field": ["Nope"]}), "not_found"),
        (json!({"total": ["Cost"]}), "usage"),
        (json!({"total": ["Nope:sum"]}), "not_found"),
    ] {
        assert_eq!(rows(args.clone()).unwrap_err().code, code, "{args}");
    }
}
