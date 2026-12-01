#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    AgentProfileId, COMMANDS, Mutation, Origin, Request, Template, agent_reference,
    app_limits_table,
};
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
    for (name, _) in COMMANDS.iter().filter(|(name, _)| *name != "page import") {
        let unknown = workspace
            .cli(actor.clone(), name, json!({}))
            .err()
            .is_some_and(|failure| failure.code == "unknown_command");
        assert!(!unknown, "{name} is listed but not dispatched");
    }
}

#[test]
fn the_reference_names_every_command_the_app_sdk_and_every_limit() {
    let reference = agent_reference();
    for (_, usage) in COMMANDS {
        assert!(reference.contains(usage), "{usage}");
    }
    assert!(reference.contains("export declare function Stack"));
    assert!(reference.contains(&app_limits_table()));
}

#[test]
fn the_architecture_document_carries_the_app_limits_table() {
    let document = include_str!("../../../docs/concept/liquid-client-architecture.md");
    assert!(document.contains(&app_limits_table()));
}
