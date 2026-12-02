#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    AgentProfileId, COMMANDS, Mutation, Origin, Request, TOPICS, Template, agent_reference,
    app_limits_table, topic_reference,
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
fn every_command_appears_under_one_help_topic() {
    let topics: Vec<String> = TOPICS
        .iter()
        .map(|topic| topic_reference(topic).unwrap())
        .collect();
    for (_, usage) in COMMANDS {
        assert!(topics.iter().any(|text| text.contains(usage)), "{usage}");
    }
}

#[test]
fn an_unknown_help_topic_has_no_reference() {
    assert!(topic_reference("everything").is_none());
}

#[test]
fn every_name_the_app_sdk_exports_is_declared_for_agents() {
    let runtime = include_str!("../../liquid-app-runtime/src/sdk.js");
    let declared = liquid_app_runtime::SDK_DECLARATIONS;
    let exported: Vec<&str> = runtime
        .lines()
        .filter_map(|line| {
            line.strip_prefix("export const ")
                .or_else(|| line.strip_prefix("export function "))
        })
        .filter_map(|rest| {
            rest.split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .next()
        })
        .filter(|name| !matches!(*name, "Fragment" | "h"))
        .collect();
    assert!(exported.contains(&"table") && exported.contains(&"connection"));
    for name in exported {
        assert!(
            declared.contains(&format!("function {name}("))
                || declared.contains(&format!("function {name}<")),
            "{name} is exported to Apps but not declared in help apps"
        );
    }
}

#[test]
fn the_architecture_document_carries_the_app_limits_table() {
    let document = include_str!("../../../docs/concept/liquid-client-architecture.md");
    assert!(document.contains(&app_limits_table()));
}
