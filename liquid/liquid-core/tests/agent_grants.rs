#![allow(clippy::unwrap_used)]

mod common;

use Template::{CanEdit, CanManage, CanView};
use common::*;
use liquid_channel::{COMMANDS, Failure};
use liquid_core::{
    AgentProfileId, AreaId, GrantState, Mutation, OTHER_AGENTS, Origin, Permission, Template,
    actor_label,
};
use serde_json::{Value, json};

fn call(w: &mut Workspace, command: &str, args: Value) -> Result<Value, Failure> {
    let actor = w.agent_actor("t", Some(&AgentProfileId::new("scribe")), &mut vec![])?;
    w.cli(actor, command, args).map(|(value, _)| value)
}

fn allow(w: &mut Workspace, role: Template, area: Option<AreaId>, expires: Option<i64>) {
    apply(
        w,
        Mutation::AllowAgentGrant {
            thread: "t".into(),
            profile: AgentProfileId::new("scribe"),
            role: role.id(),
            area,
            expires,
        },
    )
    .unwrap();
}

#[test]
fn unknown_threads_request_once_and_denial_persists() {
    let mut w = workspace();
    let other = AgentProfileId::new(OTHER_AGENTS);
    for _ in 0..2 {
        assert_eq!(
            w.agent_actor("t", None, &mut vec![]).unwrap_err().code,
            "no_grant"
        );
    }
    let grants = w.agent_grants().unwrap();
    assert_eq!(grants.len(), 1);
    assert_eq!(grants[0].profile, other);
    assert_eq!(grants[0].state, GrantState::Requested);
    assert!(
        w.agent_roles()
            .unwrap()
            .contains(&(other.clone(), CanEdit.id()))
    );
    apply(
        &mut w,
        Mutation::SetAgentRole {
            agent: other.clone(),
            role: CanView.id(),
        },
    )
    .unwrap();
    assert!(w.agent_roles().unwrap().contains(&(other, CanView.id())));
    apply(&mut w, Mutation::DenyAgentGrant { thread: "t".into() }).unwrap();
    assert_eq!(
        w.agent_actor("t", None, &mut vec![]).unwrap_err().code,
        "denied"
    );
    assert_eq!(w.agent_grants().unwrap()[0].state, GrantState::Denied);
}

#[test]
fn only_live_grants_write_within_both_roles_and_the_granted_area() {
    let (mut w, private, budget) = private_page("Budget");
    let expenses = table(&mut w, &budget, "Expenses").0;
    let work = area(&mut w, "Work");
    let plan = page(&mut w, &work, "Plan");
    table(&mut w, &plan, "Office");
    let add = |w: &mut Workspace, name: &str| call(w, "row add", json!({"table":name}));
    allow(&mut w, CanEdit, None, Some(0));
    assert_eq!(add(&mut w, "Expenses").unwrap_err().code, "no_grant");
    for (profile, grant) in [(CanView, CanEdit), (CanEdit, CanView)] {
        apply(
            &mut w,
            Mutation::SetAgentRole {
                agent: AgentProfileId::new("scribe"),
                role: profile.id(),
            },
        )
        .unwrap();
        allow(&mut w, grant, None, None);
        assert_eq!(add(&mut w, "Expenses").unwrap_err().code, "denied");
        assert_eq!(
            call(&mut w, "table rows", json!({"table":"Expenses"})).unwrap()["rows"],
            json!([])
        );
    }
    allow(
        &mut w,
        CanEdit,
        Some(private.clone()),
        Some(4_102_444_800_000),
    );
    let before = w.agent_grants().unwrap();
    assert_eq!(before.len(), 1);
    assert_eq!(before[0].profile, AgentProfileId::new("scribe"));
    assert_eq!(before[0].state, GrantState::Allowed);
    assert_eq!(before[0].area.as_ref(), Some(&private));
    assert_eq!(before[0].role, Some(CanEdit.id()));
    assert_eq!(before[0].expires, Some(4_102_444_800_000));
    assert_eq!(
        w.agent_actor("t", None, &mut vec![]).unwrap_err().code,
        "not_allowed"
    );
    assert_eq!(w.agent_grants().unwrap(), before);
    let pages = call(&mut w, "pages", json!({})).unwrap();
    assert_eq!(pages.as_array().unwrap().len(), 1);
    assert_eq!(pages[0]["title"], "Budget");
    assert_eq!(add(&mut w, "Office").unwrap_err().code, "not_found");
    assert!(add(&mut w, "Expenses").unwrap()["row"].is_string());
    assert_eq!(w.rows(&expenses, &all()).unwrap().rows.len(), 1);
    let newest = w.history(None, 1).unwrap().remove(0);
    assert_eq!(actor_label(&newest.actor), "scribe for benni");
    assert_eq!(newest.origin, Origin::Cli);
    assert!(
        matches!(newest.permission,Permission::Agent{role,area:Some(area),..} if role == CanEdit.id() && area == private)
    );
}

#[test]
fn cli_dispatches_listed_commands_except_channel_import_and_excludes_history_changes() {
    let (mut w, _, _) = private_page("Budget");
    allow(&mut w, CanManage, None, None);
    let mut unknown =
        |name| call(&mut w, name, json!({})).is_err_and(|e| e.code == "unknown_command");
    for command in COMMANDS {
        if command.name != "page import" {
            assert!(!unknown(command.name), "{}", command.name);
        }
    }
    for name in [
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
        assert!(unknown(name), "{name}");
    }
}

#[test]
fn ending_missing_threads_preserves_newer_live_and_time_limited_grants() {
    let mut w = workspace();
    for (thread, expires) in [("gone", None), ("live", None), ("timed", Some(i64::MAX))] {
        apply(
            &mut w,
            Mutation::AllowAgentGrant {
                thread: thread.into(),
                profile: AgentProfileId::new("scribe"),
                role: CanEdit.id(),
                area: None,
                expires,
            },
        )
        .unwrap();
    }
    assert!(w.end_ended_agent_grants(0, &[]).unwrap().is_empty());
    let live = ["live".into()];
    assert_eq!(w.end_ended_agent_grants(i64::MAX, &live).unwrap(), ["gone"]);
    assert!(
        w.end_ended_agent_grants(i64::MAX, &live)
            .unwrap()
            .is_empty()
    );
    for grant in w.agent_grants().unwrap() {
        assert_eq!(
            grant.state,
            if grant.thread == "gone" {
                GrantState::Revoked
            } else {
                GrantState::Allowed
            }
        );
    }
}
