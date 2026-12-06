#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_channel::Failure;
use liquid_core::{
    Actor, AgentProfileId, Allows, AreaId, BlockId, Cell, Created, Error, FieldKind, Grant,
    GrantState, Layout, Mutation, OTHER_AGENTS, Origin, Permission, PersonId, Place, Request,
    RoleId, RoleSetup, Sensitive, Target, Template, actor_label,
};
use serde_json::{Value, json};

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

fn call(
    workspace: &mut Workspace,
    thread: &str,
    command: &str,
    args: Value,
) -> Result<Value, Failure> {
    let actor = workspace.agent_actor(thread, Some(&AgentProfileId::new("scribe")))?;
    workspace.cli(actor, command, args).map(|(value, _)| value)
}

fn person(mutation: Mutation) -> Request {
    Request {
        actor: owner(),
        origin: Origin::Ui,
        mutation,
    }
}

fn allow(
    workspace: &mut Workspace,
    thread: &str,
    role: RoleId,
    area: Option<AreaId>,
    expires: Option<i64>,
) {
    workspace
        .apply(person(Mutation::AllowAgentGrant {
            thread: thread.into(),
            profile: AgentProfileId::new("scribe"),
            role,
            area,
            expires,
        }))
        .unwrap();
}

fn table(workspace: &mut Workspace, area: &AreaId, name: &str) -> BlockId {
    let Created::Table(table) = created(
        workspace,
        Mutation::CreateTable {
            area: area.clone(),
            name: name.into(),
        },
    ) else {
        panic!("a Table")
    };
    table
}

fn rows(workspace: &mut Workspace, table: &BlockId) -> usize {
    workspace.rows(table, &all()).unwrap().rows.len()
}

fn titles(value: &Value) -> Vec<String> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["title"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn a_thread_neither_built_in_nor_persistent_asks_as_other_agents_with_its_own_role() {
    let (mut workspace, _, _) = private_page("Budget");
    let failure = workspace.agent_actor("ghost", None).unwrap_err();
    assert_eq!(failure.code, "no_grant");
    let grants = workspace.agent_grants().unwrap();
    assert_eq!(grants[0].profile, AgentProfileId::new(OTHER_AGENTS));
    let roles = workspace.agent_roles().unwrap();
    assert!(roles.contains(&(AgentProfileId::new(OTHER_AGENTS), Template::CanEdit.id())));
    workspace
        .apply(person(Mutation::SetAgentRole {
            agent: AgentProfileId::new(OTHER_AGENTS),
            role: Template::CanView.id(),
        }))
        .unwrap();
    assert!(
        workspace
            .agent_roles()
            .unwrap()
            .contains(&(AgentProfileId::new(OTHER_AGENTS), Template::CanView.id()))
    );
}

#[test]
fn a_call_without_a_grant_asks_once_and_says_so() {
    let (mut workspace, _, _) = private_page("Budget");
    for _ in 0..2 {
        let failure = call(&mut workspace, "t1", "status", json!({})).unwrap_err();
        assert_eq!(failure.code, "no_grant");
        assert_eq!(failure.error, "Allow this thread in Liquid's Chat first.");
    }
    let grants = workspace.agent_grants().unwrap();
    assert_eq!(grants.len(), 1);
    assert_eq!(grants[0].thread, "t1");
    assert_eq!(grants[0].state, GrantState::Requested);
}

#[test]
fn an_allowed_grant_lets_the_thread_add_a_row_that_history_names_as_the_agent_from_the_cli() {
    let (mut workspace, area, _) = private_page("Budget");
    let expenses = table(&mut workspace, &area, "Expenses");
    allow(&mut workspace, "t1", Template::CanEdit.id(), None, None);
    let answer = call(
        &mut workspace,
        "t1",
        "row add",
        json!({"table": "Expenses"}),
    )
    .unwrap();
    assert!(answer["row"].is_string());
    assert_eq!(rows(&mut workspace, &expenses), 1);
    let newest = workspace.history(None, 1).unwrap().remove(0);
    assert_eq!(actor_label(&newest.actor), "scribe for benni");
    assert_eq!(newest.origin, Origin::Cli);
    assert!(matches!(
        &newest.permission,
        Permission::Agent { role, area: None, .. } if *role == Template::CanEdit.id()
    ));
}

#[test]
fn revoking_or_expiring_a_grant_stops_the_thread_at_once() {
    let (mut workspace, _, _) = private_page("Budget");
    allow(&mut workspace, "t1", Template::CanEdit.id(), None, None);
    assert!(call(&mut workspace, "t1", "pages", json!({})).is_ok());

    workspace
        .apply(person(Mutation::RevokeAgentGrant {
            thread: "t1".into(),
        }))
        .unwrap();
    assert_eq!(
        call(&mut workspace, "t1", "pages", json!({}))
            .unwrap_err()
            .code,
        "no_grant"
    );

    allow(&mut workspace, "t1", Template::CanEdit.id(), None, Some(1));
    assert_eq!(
        call(&mut workspace, "t1", "pages", json!({}))
            .unwrap_err()
            .code,
        "no_grant"
    );

    allow(
        &mut workspace,
        "t1",
        Template::CanEdit.id(),
        None,
        Some(now_ms() + 3_600_000),
    );
    assert!(call(&mut workspace, "t1", "pages", json!({})).is_ok());
}

#[test]
fn a_grant_limited_to_an_area_reaches_only_that_area() {
    let mut workspace = workspace();
    let private = area(&mut workspace, "Private");
    let work = area(&mut workspace, "Work");
    page(&mut workspace, &private, "Budget");
    page(&mut workspace, &work, "Plan");
    table(&mut workspace, &work, "Office");
    allow(
        &mut workspace,
        "t1",
        Template::CanEdit.id(),
        Some(private),
        None,
    );
    let pages = call(&mut workspace, "t1", "pages", json!({})).unwrap();
    assert_eq!(titles(&pages), ["Budget"]);
    let refused = call(&mut workspace, "t1", "row add", json!({"table": "Office"})).unwrap_err();
    assert_eq!(refused.code, "not_found");
}

#[test]
fn the_profile_role_and_the_grant_role_both_have_to_allow_a_write() {
    let (mut workspace, area, _) = private_page("Budget");
    table(&mut workspace, &area, "Expenses");
    workspace
        .apply(person(Mutation::SetAgentRole {
            agent: AgentProfileId::new("scribe"),
            role: Template::CanView.id(),
        }))
        .unwrap();
    allow(&mut workspace, "t1", Template::CanEdit.id(), None, None);
    let refused = call(
        &mut workspace,
        "t1",
        "row add",
        json!({"table": "Expenses"}),
    )
    .unwrap_err();
    assert_eq!(refused.code, "denied");
    let listed = call(
        &mut workspace,
        "t1",
        "table rows",
        json!({"table": "Expenses"}),
    )
    .unwrap();
    assert_eq!(listed["rows"], json!([]));
    workspace
        .apply(person(Mutation::SetAgentRole {
            agent: AgentProfileId::new("scribe"),
            role: Template::CanEdit.id(),
        }))
        .unwrap();
    allow(&mut workspace, "t2", Template::CanView.id(), None, None);
    let refused = call(
        &mut workspace,
        "t2",
        "row add",
        json!({"table": "Expenses"}),
    )
    .unwrap_err();
    assert_eq!(refused.code, "denied");
    let listed = call(
        &mut workspace,
        "t2",
        "table rows",
        json!({"table": "Expenses"}),
    )
    .unwrap();
    assert_eq!(listed["rows"], json!([]));
}

#[test]
fn a_sensitive_change_from_a_thread_waits_as_a_proposal_only_that_thread_lists() {
    let (mut workspace, area, _) = private_page("Budget");
    let expenses = table(&mut workspace, &area, "Expenses");
    let Created::Row(row) = created(
        &mut workspace,
        Mutation::AddRow {
            block: expenses.clone(),
            place: Place::Last,
            cells: Vec::new(),
        },
    ) else {
        panic!("a Row")
    };
    allow(&mut workspace, "t1", Template::CanManage.id(), None, None);
    allow(&mut workspace, "t2", Template::CanManage.id(), None, None);
    let answer = call(
        &mut workspace,
        "t1",
        "row rm",
        json!({"table": "Expenses", "row": row.to_string()}),
    )
    .unwrap();
    assert_eq!(rows(&mut workspace, &expenses), 1);
    let listed = call(&mut workspace, "t1", "proposals", json!({})).unwrap();
    assert_eq!(listed[0]["id"], answer["proposal"]);
    assert!(
        call(&mut workspace, "t2", "proposals", json!({}))
            .unwrap()
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn an_agent_cannot_allow_its_own_grant() {
    let (mut workspace, _, _) = private_page("Budget");
    allow(&mut workspace, "t1", Template::CanManage.id(), None, None);
    let agent = Actor::Agent {
        profile: AgentProfileId::new("scribe"),
        for_person: PersonId::new("benni"),
        thread: "t1".into(),
    };
    let refused = workspace
        .apply(Request {
            actor: agent,
            origin: Origin::Cli,
            mutation: Mutation::AllowAgentGrant {
                thread: "t2".into(),
                profile: AgentProfileId::new("scribe"),
                role: Template::CanManage.id(),
                area: None,
                expires: None,
            },
        })
        .unwrap_err();
    assert_eq!(refused, Error::NotAllowed);
    assert_eq!(workspace.agent_grants().unwrap().len(), 1);
}

#[test]
fn a_role_that_only_proposes_rows_refuses_a_row_with_values_and_proposes_an_empty_one() {
    let (mut workspace, area, _) = private_page("Budget");
    let expenses = table(&mut workspace, &area, "Expenses");
    workspace
        .apply(person(Mutation::AddField {
            block: expenses.clone(),
            place: Place::Last,
            name: "Note".into(),
            kind: FieldKind::Text,
        }))
        .unwrap();
    let suggester = match workspace
        .apply(person(Mutation::CreateRole {
            setup: RoleSetup {
                name: "Suggester".into(),
                grants: vec![Grant {
                    target: Target::Table(expenses.clone()),
                    allows: Allows {
                        read: true,
                        propose: true,
                        ..Allows::default()
                    },
                }],
                sensitive: Vec::new(),
            },
        }))
        .unwrap()
        .created
    {
        Some(Created::Role(role)) => role,
        other => panic!("a Role, got {other:?}"),
    };
    workspace
        .apply(person(Mutation::SetAgentRole {
            agent: AgentProfileId::new("scribe"),
            role: suggester.clone(),
        }))
        .unwrap();
    allow(&mut workspace, "t1", suggester, None, None);
    let refused = call(
        &mut workspace,
        "t1",
        "row add",
        json!({"table": "Expenses", "set": ["Note=lunch"]}),
    )
    .unwrap_err();
    assert_eq!(refused.code, "refused");
    assert_eq!(rows(&mut workspace, &expenses), 0);
    let proposed = call(
        &mut workspace,
        "t1",
        "row add",
        json!({"table": "Expenses"}),
    )
    .unwrap();
    assert!(proposed["proposal"].is_string());
}

fn role_with(workspace: &mut Workspace, sensitive: Vec<Sensitive>) -> RoleId {
    let setup = RoleSetup {
        name: "Editor".into(),
        grants: vec![Grant {
            target: Target::Workspace,
            allows: Allows {
                read: true,
                apply: true,
                ..Allows::default()
            },
        }],
        sensitive,
    };
    let Created::Role(role) = created(workspace, Mutation::CreateRole { setup }) else {
        panic!("a Role")
    };
    role
}

#[test]
fn a_change_waits_when_the_profile_role_or_the_grant_role_marks_it_sensitive() {
    let (mut workspace, area, _) = private_page("Budget");
    let expenses = table(&mut workspace, &area, "Expenses");
    let plain = role_with(&mut workspace, Vec::new());
    let marked = role_with(&mut workspace, vec![Sensitive::Deletion]);
    let cases = [
        (plain.clone(), plain.clone(), false),
        (marked.clone(), plain.clone(), true),
        (plain.clone(), marked.clone(), true),
    ];
    for (index, (profile_role, grant_role, waits)) in cases.into_iter().enumerate() {
        workspace
            .apply(person(Mutation::SetAgentRole {
                agent: AgentProfileId::new("scribe"),
                role: profile_role,
            }))
            .unwrap();
        let thread = format!("t{index}");
        allow(&mut workspace, &thread, grant_role, None, None);
        let removed = row(&mut workspace, &expenses);
        let answer = call(
            &mut workspace,
            &thread,
            "row rm",
            json!({"table": "Expenses", "row": removed.to_string()}),
        )
        .unwrap();
        assert_eq!(answer.get("proposal").is_some(), waits, "case {index}");
    }
}

#[test]
fn a_denied_thread_gets_no_new_request_and_is_told_it_was_denied() {
    let (mut workspace, _, _) = private_page("Budget");
    assert_eq!(
        call(&mut workspace, "t1", "status", json!({}))
            .unwrap_err()
            .code,
        "no_grant"
    );
    workspace
        .apply(person(Mutation::DenyAgentGrant {
            thread: "t1".into(),
        }))
        .unwrap();
    let failure = call(&mut workspace, "t1", "status", json!({})).unwrap_err();
    assert_eq!(failure.code, "denied");
    assert_eq!(failure.error, "The person denied this thread.");
    let grants = workspace.agent_grants().unwrap();
    assert_eq!(grants.len(), 1);
    assert_eq!(grants[0].state, GrantState::Denied);
}

#[test]
fn row_add_and_row_set_with_several_fields_make_one_action_each() {
    let (mut workspace, area, _) = private_page("Budget");
    let expenses = table(&mut workspace, &area, "Expenses");
    field(&mut workspace, &expenses, "Amount", FieldKind::Number);
    field(&mut workspace, &expenses, "Note", FieldKind::Text);
    allow(&mut workspace, "t1", Template::CanEdit.id(), None, None);
    let before = workspace.history(None, 200).unwrap().len();
    let added = call(
        &mut workspace,
        "t1",
        "row add",
        json!({"table": "Expenses", "set": ["Amount=12", "Note=lunch"]}),
    )
    .unwrap();
    assert_eq!(workspace.history(None, 200).unwrap().len(), before + 1);
    let added_row = call(
        &mut workspace,
        "t1",
        "table rows",
        json!({"table": "Expenses"}),
    )
    .unwrap();
    assert_eq!(added_row["rows"][0]["cells"]["Amount"], 12.0);
    assert_eq!(added_row["rows"][0]["cells"]["Note"], "lunch");
    let before = workspace.history(None, 200).unwrap().len();
    call(
        &mut workspace,
        "t1",
        "row set",
        json!({"table": "Expenses", "row": added["row"], "set": ["Amount=13", "Note=dinner"]}),
    )
    .unwrap();
    assert_eq!(workspace.history(None, 200).unwrap().len(), before + 1);
    let listed = call(
        &mut workspace,
        "t1",
        "table rows",
        json!({"table": "Expenses"}),
    )
    .unwrap();
    assert_eq!(listed["rows"][0]["cells"]["Amount"], 13.0);
    assert_eq!(listed["rows"][0]["cells"]["Note"], "dinner");
}

#[test]
fn table_read_names_each_field_with_its_kind_options_formula_and_the_views_that_show_it() {
    let (mut workspace, _, page) = private_page("Workouts");
    let (workouts, _) = block(
        &mut workspace,
        Mutation::AddDatabaseBlock {
            page: page.clone(),
            after: None,
            name: "Workouts".into(),
            layout: Layout::Table,
        },
    );
    field(&mut workspace, &workouts, "minutes", FieldKind::Number);
    let kind = field(&mut workspace, &workouts, "kind", FieldKind::Select);
    option(&mut workspace, &workouts, &kind, "Run");
    option(&mut workspace, &workouts, &kind, "Lift");
    let doubled = field(&mut workspace, &workouts, "doubled", FieldKind::Formula);
    workspace
        .apply(person(Mutation::SetFieldFormula {
            block: workouts.clone(),
            field: doubled,
            formula: "minutes * 2".into(),
        }))
        .unwrap();
    allow(&mut workspace, "t1", Template::CanView.id(), None, None);
    let read = call(
        &mut workspace,
        "t1",
        "table read",
        json!({"table": "Workouts"}),
    )
    .unwrap();
    assert_eq!(read["name"], "Workouts");
    let fields = read["fields"].as_array().unwrap();
    assert_eq!(
        fields
            .iter()
            .map(|field| field["name"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["Name", "minutes", "kind", "doubled"]
    );
    assert_eq!(fields[1]["kind"], "number");
    assert!(fields[1].get("formula").is_none() && fields[1].get("options").is_none());
    assert_eq!(fields[2]["kind"], "select");
    assert_eq!(fields[2]["options"], json!(["Run", "Lift"]));
    assert_eq!(fields[3]["kind"], "formula");
    assert_eq!(fields[3]["formula"], "minutes * 2");
    let views = read["views"].as_array().unwrap();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0]["page"], page.to_string());
    assert_eq!(views[0]["tabs"][0]["layout"], "table");
}

#[test]
fn a_first_page_without_under_makes_the_private_area_as_the_ui_does() {
    let mut workspace = workspace();
    allow(&mut workspace, "t1", Template::CanManage.id(), None, None);
    let answer = call(&mut workspace, "t1", "page new", json!({"title": "Notes"})).unwrap();
    let areas = workspace.areas().unwrap();
    assert_eq!(areas.len(), 1);
    assert_eq!(areas[0].name, "Private");
    let pages = call(&mut workspace, "t1", "pages", json!({})).unwrap();
    assert_eq!(titles(&pages), ["Notes"]);
    assert_eq!(pages[0]["id"], answer["page"]);
}

#[test]
fn a_grant_with_the_default_expiry_ends_when_its_thread_is_archived_or_gone() {
    let (mut workspace, _, _) = private_page("Budget");
    let before = now_ms();
    for thread in ["kept", "gone", "archived"] {
        allow(&mut workspace, thread, Template::CanEdit.id(), None, None);
    }
    allow(
        &mut workspace,
        "timed",
        Template::CanEdit.id(),
        None,
        Some(now_ms() + 3_600_000),
    );
    assert!(
        workspace
            .end_ended_agent_grants(before, &["kept".to_owned()])
            .unwrap()
            .is_empty()
    );
    let listed = now_ms() + 1_000;
    let live = ["kept".to_owned()];
    let mut ended = workspace.end_ended_agent_grants(listed, &live).unwrap();
    ended.sort();
    assert_eq!(ended, ["archived", "gone"]);
    assert!(call(&mut workspace, "kept", "pages", json!({})).is_ok());
    assert!(call(&mut workspace, "timed", "pages", json!({})).is_ok());
    assert_eq!(
        call(&mut workspace, "gone", "pages", json!({}))
            .unwrap_err()
            .code,
        "no_grant"
    );
}

#[test]
fn page_read_leaves_out_a_table_the_thread_cannot_read_even_when_its_page_is_readable() {
    let mut workspace = workspace();
    let private = area(&mut workspace, "Private");
    let work = area(&mut workspace, "Work");
    let budget = page(&mut workspace, &private, "Budget");
    let office = table(&mut workspace, &work, "Office");
    let note = field(&mut workspace, &office, "Note", FieldKind::Text);
    let office_row = row(&mut workspace, &office);
    set_cell(
        &mut workspace,
        &office,
        &office_row,
        &note,
        Cell::Text("Secret lunch".into()),
    );
    workspace
        .apply(person(Mutation::AddTableView {
            page: budget,
            after: None,
            table: office,
            title: "Office".into(),
            tabs: Vec::new(),
        }))
        .unwrap();
    allow(
        &mut workspace,
        "t1",
        Template::CanView.id(),
        Some(private),
        None,
    );
    let read = call(&mut workspace, "t1", "page read", json!({"page": "Budget"})).unwrap();
    let markdown = read["markdown"].as_str().unwrap();
    assert!(markdown.contains("Budget"));
    assert!(!markdown.contains("Secret lunch"));
    assert_eq!(
        read["left_out"],
        json!([{"kind": "database", "name": "Office"}])
    );
}

#[test]
fn a_formula_error_reads_as_its_error_text_through_the_cli_channel() {
    let (mut workspace, area, _) = private_page("Budget");
    let expenses = table(&mut workspace, &area, "Expenses");
    let total = field(&mut workspace, &expenses, "Total", FieldKind::Formula);
    workspace
        .apply(person(Mutation::SetFieldFormula {
            block: expenses.clone(),
            field: total,
            formula: "1 / 0".into(),
        }))
        .unwrap();
    row(&mut workspace, &expenses);
    allow(&mut workspace, "t1", Template::CanView.id(), None, None);
    let listed = call(
        &mut workspace,
        "t1",
        "table rows",
        json!({"table": "Expenses"}),
    )
    .unwrap();
    assert_eq!(listed["rows"][0]["cells"]["Total"], "#DIV/0!");
}

#[test]
fn a_formula_that_reads_a_table_the_thread_cannot_read_is_hidden_in_rows_and_pages() {
    let mut workspace = workspace();
    let private = area(&mut workspace, "Private");
    let work = area(&mut workspace, "Work");
    let budget = page(&mut workspace, &private, "Budget");
    let expenses = table(&mut workspace, &private, "Expenses");
    let secret = table(&mut workspace, &work, "Secret");
    let amount = field(&mut workspace, &secret, "Amount", FieldKind::Number);
    let secret_row = row(&mut workspace, &secret);
    set_cell(
        &mut workspace,
        &secret,
        &secret_row,
        &amount,
        Cell::Number(42.0),
    );
    let total = field(&mut workspace, &expenses, "Total", FieldKind::Formula);
    workspace
        .apply(person(Mutation::SetFieldFormula {
            block: expenses.clone(),
            field: total,
            formula: format!("SUM({{{}.{}}})", secret, amount),
        }))
        .unwrap();
    row(&mut workspace, &expenses);
    let owners = workspace.rows(&expenses, &all()).unwrap();
    assert!(matches!(
        owners.rows[0].computed[0].1,
        liquid_core::Value::Number(number) if number == 42.0
    ));
    workspace
        .apply(person(Mutation::AddTableView {
            page: budget,
            after: None,
            table: expenses.clone(),
            title: "Expenses".into(),
            tabs: Vec::new(),
        }))
        .unwrap();
    allow(
        &mut workspace,
        "t1",
        Template::CanView.id(),
        Some(private),
        None,
    );
    let listed = call(
        &mut workspace,
        "t1",
        "table rows",
        json!({"table": "Expenses"}),
    )
    .unwrap();
    assert!(listed["rows"][0]["cells"]["Total"].is_null());
    assert_eq!(listed["rows"][0]["hidden"], json!(["Total"]));
    let read = call(&mut workspace, "t1", "page read", json!({"page": "Budget"})).unwrap();
    let markdown = read["markdown"].as_str().unwrap();
    assert!(!markdown.contains("42"), "{markdown}");
}

#[test]
fn a_new_request_at_the_grant_cap_replaces_the_oldest_ended_grant() {
    let (mut workspace, _, _) = private_page("Budget");
    let scribe = AgentProfileId::new("scribe");
    for index in 0..liquid_core::MAX_AGENT_GRANTS {
        let thread = format!("old-{index}");
        allow(&mut workspace, &thread, Template::CanView.id(), None, None);
        workspace
            .apply(person(Mutation::RevokeAgentGrant { thread }))
            .unwrap();
    }
    workspace
        .apply(person(Mutation::RequestAgentGrant {
            thread: "new".into(),
            profile: scribe,
        }))
        .unwrap();
    let grants = workspace.agent_grants().unwrap();
    assert_eq!(grants.len(), liquid_core::MAX_AGENT_GRANTS);
    assert!(grants.iter().all(|grant| grant.thread != "old-0"));
    assert!(
        grants
            .iter()
            .any(|grant| grant.thread == "new" && grant.state == GrantState::Requested)
    );
}

#[test]
fn a_denial_survives_the_grant_cap_and_a_revoked_or_expired_grant_goes_first() {
    let (mut workspace, _, _) = private_page("Budget");
    let scribe = AgentProfileId::new("scribe");
    workspace
        .apply(person(Mutation::RequestAgentGrant {
            thread: "denied".into(),
            profile: scribe.clone(),
        }))
        .unwrap();
    workspace
        .apply(person(Mutation::DenyAgentGrant {
            thread: "denied".into(),
        }))
        .unwrap();
    allow(
        &mut workspace,
        "expired",
        Template::CanView.id(),
        None,
        Some(1),
    );
    for index in 0..liquid_core::MAX_AGENT_GRANTS - 2 {
        let thread = format!("revoked-{index}");
        allow(&mut workspace, &thread, Template::CanView.id(), None, None);
        workspace
            .apply(person(Mutation::RevokeAgentGrant { thread }))
            .unwrap();
    }
    workspace
        .apply(person(Mutation::RequestAgentGrant {
            thread: "new".into(),
            profile: scribe,
        }))
        .unwrap();
    let grants = workspace.agent_grants().unwrap();
    assert_eq!(grants.len(), liquid_core::MAX_AGENT_GRANTS);
    assert!(
        grants
            .iter()
            .any(|grant| grant.thread == "denied" && grant.state == GrantState::Denied)
    );
    assert!(grants.iter().all(|grant| grant.thread != "expired"));
    assert!(grants.iter().any(|grant| grant.thread == "revoked-0"));
}

#[test]
fn a_cap_of_denials_refuses_a_new_request_and_keeps_every_denial() {
    let (mut workspace, _, _) = private_page("Budget");
    let scribe = AgentProfileId::new("scribe");
    for index in 0..liquid_core::MAX_AGENT_GRANTS {
        let thread = format!("denied-{index}");
        workspace
            .apply(person(Mutation::RequestAgentGrant {
                thread: thread.clone(),
                profile: scribe.clone(),
            }))
            .unwrap();
        workspace
            .apply(person(Mutation::DenyAgentGrant { thread }))
            .unwrap();
    }
    let refused = workspace
        .apply(person(Mutation::RequestAgentGrant {
            thread: "new".into(),
            profile: scribe,
        }))
        .unwrap_err();
    assert_eq!(refused, Error::TooMany);
    let grants = workspace.agent_grants().unwrap();
    assert_eq!(grants.len(), liquid_core::MAX_AGENT_GRANTS);
    assert!(grants.iter().all(|grant| grant.state == GrantState::Denied));
}

#[test]
fn liq_has_no_command_that_undoes_restores_purges_or_applies_a_version() {
    let (mut workspace, _, _) = private_page("Budget");
    allow(&mut workspace, "t1", Template::CanManage.id(), None, None);
    let actor = workspace
        .agent_actor("t1", Some(&AgentProfileId::new("scribe")))
        .unwrap();
    for command in [
        "undo",
        "redo",
        "revert",
        "restore",
        "purge",
        "page restore",
        "history undo",
        "app apply",
        "app restore",
        "app draft apply",
    ] {
        let failure = workspace
            .cli(actor.clone(), command, json!({}))
            .unwrap_err();
        assert_eq!(failure.code, "unknown_command", "{command}");
    }
}
