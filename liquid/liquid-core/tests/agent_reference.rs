#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_channel::COMMANDS;
use liquid_core::{AgentProfileId, Mutation, Origin, Request, Template};
use serde_json::json;

#[test]
fn every_listed_command_but_the_import_the_channel_serves_is_dispatched_by_the_core() {
    let (mut workspace, _, _) = private_page("Budget");
    workspace
        .apply(Request {
            actor: owner(),
            origin: Origin::Ui,
            mutation: Mutation::AllowAgentGrant {
                thread: "thread-ref".into(),
                profile: AgentProfileId::new("scribe"),
                role: Template::CanManage.id(),
                area: None,
                expires: None,
            },
        })
        .unwrap();
    let actor = workspace
        .agent_actor("thread-ref", Some(&AgentProfileId::new("scribe")))
        .unwrap();
    for name in COMMANDS
        .iter()
        .map(|command| command.name)
        .filter(|name| *name != "page import")
    {
        let unknown = workspace
            .cli(actor.clone(), name, json!({}))
            .err()
            .is_some_and(|failure| failure.code == "unknown_command");
        assert!(!unknown, "{name} is listed but not dispatched");
    }
}

#[test]
fn an_app_draft_write_over_the_app_limit_names_the_limit_its_value_and_the_command() {
    let (mut workspace, _, _) = app_workspace();
    workspace
        .apply(Request {
            actor: owner(),
            origin: Origin::Ui,
            mutation: Mutation::AllowAgentGrant {
                thread: "thread-ref".into(),
                profile: AgentProfileId::new("scribe"),
                role: Template::CanManage.id(),
                area: None,
                expires: None,
            },
        })
        .unwrap();
    let actor = workspace
        .agent_actor("thread-ref", Some(&AgentProfileId::new("scribe")))
        .unwrap();
    let (created, _) = workspace
        .cli(
            actor.clone(),
            "app new",
            json!({"page": "Habits", "name": "Tracker"}),
        )
        .unwrap();
    let app = created["app"].as_str().unwrap().to_owned();
    let chunk = "x".repeat(210 * 1024);
    for index in 1..=4 {
        workspace
            .cli(
                actor.clone(),
                "app draft write",
                json!({"app": app, "path": format!("part{index}.ts"), "text": chunk}),
            )
            .unwrap();
    }
    let failure = workspace
        .cli(
            actor,
            "app draft write",
            json!({"app": app, "path": "part5.ts", "text": chunk}),
        )
        .unwrap_err();
    assert_eq!(failure.code, "limit");
    assert_eq!(failure.limit, Some(1024 * 1024));
    assert_eq!(failure.command.as_deref(), Some("app draft write"));
    assert!(failure.error.contains("MAX_APP_BYTES"), "{}", failure.error);
}
