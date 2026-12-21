#![allow(clippy::unwrap_used)]

mod common;

use Template::{CanEdit, CanManage, CanView};
use common::*;
use liquid_channel::{COMMANDS, Failure};
use liquid_core::{
    AgentProfileId, GrantState, Mutation, OTHER_AGENTS, Origin, Permission, Template, actor_label,
};
use serde_json::{Value, json};

fn call(w: &mut Workspace, command: &str, args: Value) -> Result<Value, Failure> {
    let actor = w.agent_actor(
        "desk",
        "t",
        Some(&AgentProfileId::new("scribe")),
        &mut vec![],
    )?;
    w.cli(actor, command, args).map(|(value, _)| value)
}

#[test]
fn unknown_threads_request_once_and_denial_persists() {
    let mut w = workspace();
    let other = AgentProfileId::new(OTHER_AGENTS);
    for _ in 0..2 {
        assert_eq!(
            w.agent_actor("desk", "t", None, &mut vec![])
                .unwrap_err()
                .code,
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
    apply(
        &mut w,
        Mutation::DenyAgentGrant {
            host: "desk".into(),
            thread: "t".into(),
        },
    )
    .unwrap();
    assert_eq!(
        w.agent_actor("desk", "t", None, &mut vec![])
            .unwrap_err()
            .code,
        "denied"
    );
    let grants = w.agent_grants().unwrap();
    assert_eq!(grants.len(), 1);
    assert_eq!(grants[0].state, GrantState::Denied);
}

#[test]
fn only_live_grants_write_within_both_roles_and_the_granted_area() {
    let (mut w, private, budget) = private_page("Budget");
    let expenses = table(&mut w, &budget, "Expenses").0;
    let work = area(&mut w, "Work");
    let plan = page(&mut w, &work, "Plan");
    table(&mut w, &plan, "Office");
    let add = |w: &mut Workspace, name: &str| call(w, "row add", json!({"table":name}));
    allow_grant(&mut w, "t", CanEdit, None, Some(0));
    assert_eq!(add(&mut w, "Expenses").unwrap_err().code, "no_grant");
    for (profile, grant) in [(CanView, CanEdit), (CanEdit, CanView)] {
        set_agent_role(&mut w, profile.id());
        allow_grant(&mut w, "t", grant, None, None);
        assert_eq!(add(&mut w, "Expenses").unwrap_err().code, "denied");
        assert_eq!(
            call(&mut w, "table rows", json!({"table":"Expenses"})).unwrap()["rows"],
            json!([])
        );
    }
    allow_grant(
        &mut w,
        "t",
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
        w.agent_actor("desk", "t", None, &mut vec![])
            .unwrap_err()
            .code,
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
    allow_grant(&mut w, "t", CanManage, None, None);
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
        allow_grant(&mut w, thread, CanEdit, None, expires);
    }
    assert!(w.end_ended_agent_grants(0, "desk", &[]).unwrap().is_empty());
    let live = ["live".into()];
    assert_eq!(
        w.end_ended_agent_grants(i64::MAX, "desk", &live).unwrap(),
        ["gone"]
    );
    assert!(
        w.end_ended_agent_grants(i64::MAX, "desk", &live)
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

#[test]
fn a_grant_counts_only_on_the_agent_host_it_was_given_on() {
    let mut w = workspace();
    let scribe = AgentProfileId::new("scribe");
    allow_grant(&mut w, "t", CanEdit, None, None);
    let mut ask = |host| w.agent_actor(host, "t", Some(&scribe), &mut vec![]);
    let asked = ask("desk").unwrap();
    assert!(matches!(&asked, liquid_core::Actor::Agent { host, .. } if host == "desk"));
    assert_eq!(ask("laptop").unwrap_err().code, "no_grant");

    let grants = w.agent_grants().unwrap();
    let known: Vec<_> = grants
        .iter()
        .map(|grant| (grant.host.as_str(), grant.thread.as_str(), grant.state))
        .collect();
    assert_eq!(
        known,
        [
            ("desk", "t", GrantState::Allowed),
            ("laptop", "t", GrantState::Requested),
        ]
    );
    assert!(
        w.end_ended_agent_grants(i64::MAX, "laptop", &[])
            .unwrap()
            .is_empty(),
        "a listing of one host ends no grant of another"
    );
    apply(
        &mut w,
        Mutation::DenyAgentGrant {
            host: "laptop".into(),
            thread: "t".into(),
        },
    )
    .unwrap();
    let mut ask = |host| w.agent_actor(host, "t", Some(&scribe), &mut vec![]);
    assert_eq!(ask("laptop").unwrap_err().code, "denied");
    assert!(ask("desk").is_ok());
}

#[test]
fn a_grant_from_before_hosts_were_recorded_is_asked_again_but_stays_denied() {
    let mut w = workspace();
    let scribe = AgentProfileId::new("scribe");
    for thread in ["allowed", "denied"] {
        apply(
            &mut w,
            Mutation::AllowAgentGrant {
                host: String::new(),
                thread: thread.into(),
                profile: scribe.clone(),
                role: CanEdit.id(),
                area: None,
                expires: None,
            },
        )
        .unwrap();
    }
    apply(
        &mut w,
        Mutation::DenyAgentGrant {
            host: String::new(),
            thread: "denied".into(),
        },
    )
    .unwrap();
    for (thread, code) in [("allowed", "no_grant"), ("denied", "denied")] {
        let refused = w.agent_actor("desk", thread, Some(&scribe), &mut vec![]);
        assert_eq!(refused.unwrap_err().code, code, "{thread}");
    }
    let asked: Vec<_> = w
        .agent_grants()
        .unwrap()
        .into_iter()
        .filter(|grant| grant.host == "desk")
        .map(|grant| (grant.thread, grant.state))
        .collect();
    assert_eq!(asked, [("allowed".to_owned(), GrantState::Requested)]);
}
