#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_channel::Failure;
use liquid_core::{
    Actor, AgentProfileId, Allows, AreaId, BlockId, Created, Error, FieldKind, Grant, GrantState,
    Mutation, Origin, PersonId, Place, Request, RoleId, RoleSetup, Target, Template, actor_label,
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
fn a_thread_the_app_never_started_is_refused_and_gets_no_request() {
    let (mut workspace, _, _) = private_page("Budget");
    let failure = workspace.agent_actor("ghost", None).unwrap_err();
    assert_eq!(failure.code, "unknown_thread");
    assert!(workspace.agent_grants().unwrap().is_empty());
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
