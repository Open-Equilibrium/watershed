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
        .agent_actor(
            "thread-ref",
            Some(&AgentProfileId::new("scribe")),
            &mut Vec::new(),
        )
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
