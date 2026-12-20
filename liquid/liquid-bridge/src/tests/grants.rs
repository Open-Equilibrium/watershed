use liquid_core::AgentProfileId;

use super::workspace::{lisbon, open, query};
use crate::api::replica::LiquidWorkspace;
use crate::api::role::BridgeTemplate;
use crate::api::workspace::{BridgeAgentGrant, BridgeGrantState, BridgeQueryKind};

fn grants(workspace: &LiquidWorkspace) -> Vec<BridgeAgentGrant> {
    workspace
        .query(query(BridgeQueryKind::AgentGrants))
        .unwrap()
        .agent_grants
}

fn requested(thread: &str, role: Option<String>) -> BridgeAgentGrant {
    BridgeAgentGrant {
        thread: thread.into(),
        profile: "scribe".into(),
        role,
        area: None,
        expires: None,
        state: BridgeGrantState::Requested,
    }
}

#[test]
fn an_agent_thread_asks_and_the_person_allows_denies_or_revokes_it_across_the_bridge() {
    let (_folder, workspace) = open("grant-bridge");
    let (area, ..) = lisbon(&workspace);
    let profile = AgentProfileId::new("scribe");
    for thread in ["thread-scribe", "thread-other"] {
        let asked = workspace
            .with_core(|core| core.agent_actor(thread, Some(&profile), &mut Vec::new()))
            .unwrap();
        assert_eq!(asked.unwrap_err().code, "no_grant");
    }
    assert_eq!(
        grants(&workspace),
        [
            requested("thread-other", None),
            requested("thread-scribe", None),
        ]
    );

    let can_edit = workspace
        .query(query(BridgeQueryKind::Roles))
        .unwrap()
        .roles
        .into_iter()
        .find(|role| role.template == Some(BridgeTemplate::CanEdit))
        .unwrap()
        .id;
    workspace
        .allow_agent_grant(
            "thread-scribe".into(),
            "scribe".into(),
            can_edit.clone(),
            Some(area.clone()),
            Some(9_000),
        )
        .unwrap();
    workspace.deny_agent_grant("thread-other".into()).unwrap();
    assert_eq!(
        grants(&workspace),
        [
            BridgeAgentGrant {
                thread: "thread-other".into(),
                state: BridgeGrantState::Denied,
                ..requested("thread-other", None)
            },
            BridgeAgentGrant {
                thread: "thread-scribe".into(),
                profile: "scribe".into(),
                role: Some(can_edit),
                area: Some(area),
                expires: Some(9_000),
                state: BridgeGrantState::Allowed,
            },
        ]
    );

    workspace
        .revoke_agent_grant("thread-scribe".into())
        .unwrap();
    assert_eq!(grants(&workspace)[1].state, BridgeGrantState::Revoked);
}
