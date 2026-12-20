#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_channel::Failure;
use liquid_core::{
    AgentProfileId, AreaId, BlockId, Created, Error, GrantState, Mutation, OTHER_AGENTS, Origin,
    Permission, Request, RoleId, Template, actor_label,
};
use serde_json::{Value, json};

fn call(
    workspace: &mut Workspace,
    thread: &str,
    command: &str,
    args: Value,
) -> Result<Value, Failure> {
    let actor = workspace.agent_actor(
        thread,
        Some(&AgentProfileId::new("scribe")),
        &mut Vec::new(),
    )?;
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
            id: None,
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
    let failure = workspace
        .agent_actor("ghost", None, &mut Vec::new())
        .unwrap_err();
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
fn a_thread_allowed_for_one_profile_is_refused_for_another_and_keeps_its_grant() {
    let (mut workspace, area, _) = private_page("Budget");
    let expenses = table(&mut workspace, &area, "Expenses");
    let expires = 4_102_444_800_000;
    allow(
        &mut workspace,
        "t1",
        Template::CanEdit.id(),
        Some(area.clone()),
        Some(expires),
    );
    let refused = workspace
        .agent_actor("t1", None, &mut Vec::new())
        .unwrap_err();
    assert_eq!(refused.code, "not_allowed");
    let grants = workspace.agent_grants().unwrap();
    assert_eq!(grants.len(), 1);
    assert_eq!(grants[0].profile, AgentProfileId::new("scribe"));
    assert_eq!(grants[0].state, GrantState::Allowed);
    assert_eq!(grants[0].role, Some(Template::CanEdit.id()));
    assert_eq!(grants[0].area, Some(area));
    assert_eq!(grants[0].expires, Some(expires));
    call(
        &mut workspace,
        "t1",
        "row add",
        json!({"table": "Expenses"}),
    )
    .unwrap();
    assert_eq!(rows(&mut workspace, &expenses), 1);
}

#[test]
fn an_expired_grant_gives_its_own_profile_no_access() {
    let (mut workspace, area, _) = private_page("Budget");
    table(&mut workspace, &area, "Expenses");
    allow(
        &mut workspace,
        "t1",
        Template::CanEdit.id(),
        Some(area),
        Some(1),
    );
    let refused = call(
        &mut workspace,
        "t1",
        "row add",
        json!({"table": "Expenses"}),
    )
    .unwrap_err();
    assert_eq!(refused.code, "no_grant");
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
        .agent_actor("t1", Some(&AgentProfileId::new("scribe")), &mut Vec::new())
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
