use std::collections::BTreeMap;

use liquid_core::{Actor, AgentProfileId, Created, Mutation, Origin, PageId, Request};

use super::role::test_app_runtime;
use super::workspace::{lisbon, mutation, open, query};
use crate::api::history::{BridgeActor, BridgeActorKind, BridgeEntry, BridgeEntryQuery};
use crate::api::replica::LiquidWorkspace;
use crate::api::role::{
    BridgeAgentRole, BridgeAllows, BridgeGrant, BridgeRoleSetup, BridgeSensitive, BridgeTargetKind,
    BridgeTemplate,
};
use crate::api::workspace::{BridgeMutation, BridgeMutationKind, BridgeQuery, BridgeQueryKind};

const READ: BridgeAllows = BridgeAllows {
    read: true,
    propose: false,
    apply: false,
    approve: false,
    manage: false,
};

const APP: &str = r#"import { app } from "liquid:app";

export default app({
  tables: {},
  connections: {},
  queries: {},
  actions: {},
});
"#;

fn template(workspace: &LiquidWorkspace, wanted: BridgeTemplate) -> String {
    workspace
        .query(query(BridgeQueryKind::Roles))
        .unwrap()
        .roles
        .into_iter()
        .find(|role| role.template == Some(wanted))
        .unwrap()
        .id
}

fn owner(workspace: &LiquidWorkspace) -> String {
    workspace
        .with_core(|core| core.owner().as_str().to_string())
        .unwrap()
}

fn history(workspace: &LiquidWorkspace) -> Vec<BridgeEntry> {
    workspace
        .history(BridgeEntryQuery {
            page: None,
            automation: None,
            origin: None,
            before: None,
            block: None,
            agents: false,
            to_review: false,
            limit: 50,
        })
        .unwrap()
        .entries
}

#[test]
fn page_and_source_grants_protection_and_the_sensitive_set_cross_the_bridge() {
    let (folder, workspace) = open("grants-protection");
    let (area, page, ..) = lisbon(&workspace);
    let path = folder.0.join("bank-export.csv");
    std::fs::write(&path, "Date,Amount\n2026-10-24,3200\n").unwrap();
    let source = workspace
        .add_source(area.clone(), None, path.to_str().unwrap().into())
        .unwrap();
    let edit = BridgeAllows {
        apply: true,
        ..READ
    };
    let setup = BridgeRoleSetup {
        name: "Trip reader".into(),
        grants: vec![
            BridgeGrant {
                kind: BridgeTargetKind::Page,
                id: Some(page.clone()),
                allows: edit,
                actions: None,
            },
            BridgeGrant {
                kind: BridgeTargetKind::Source,
                id: Some(source.clone()),
                allows: READ,
                actions: None,
            },
        ],
        sensitive: vec![BridgeSensitive::Deletion],
    };
    let role = workspace
        .apply(BridgeMutation {
            role_setup: Some(setup.clone()),
            ..mutation(BridgeMutationKind::CreateRole)
        })
        .unwrap()
        .role
        .unwrap();
    let listed = workspace
        .query(query(BridgeQueryKind::Roles))
        .unwrap()
        .roles
        .into_iter()
        .find(|known| known.id == role)
        .unwrap();
    assert_eq!(listed.setup, setup);

    let writes_a_source = BridgeRoleSetup {
        grants: vec![BridgeGrant {
            kind: BridgeTargetKind::Source,
            id: Some(source.clone()),
            allows: edit,
            actions: None,
        }],
        ..setup.clone()
    };
    let refused = workspace
        .apply(BridgeMutation {
            role_setup: Some(writes_a_source),
            ..mutation(BridgeMutationKind::CreateRole)
        })
        .unwrap_err();
    assert_eq!(refused, "the value is not of its kind or not valid");

    let pages = || {
        workspace
            .query(BridgeQuery {
                area: Some(area.clone()),
                ..query(BridgeQueryKind::Pages)
            })
            .unwrap()
            .pages
    };
    workspace
        .apply(BridgeMutation {
            page: Some(page.clone()),
            roles: vec![role.clone()],
            ..mutation(BridgeMutationKind::ProtectPage)
        })
        .unwrap();
    assert!(pages()[0].protected);
    workspace
        .apply(BridgeMutation {
            page: Some(page.clone()),
            ..mutation(BridgeMutationKind::UnprotectPage)
        })
        .unwrap();
    assert!(!pages()[0].protected);

    workspace
        .apply(BridgeMutation {
            source: Some(source.clone()),
            roles: vec![role],
            ..mutation(BridgeMutationKind::ProtectSource)
        })
        .unwrap();
    assert!(workspace.sources(area.clone()).unwrap()[0].protected);
    workspace
        .apply(BridgeMutation {
            source: Some(source),
            ..mutation(BridgeMutationKind::UnprotectSource)
        })
        .unwrap();
    assert!(!workspace.sources(area).unwrap()[0].protected);
}

#[test]
fn an_agent_change_waits_as_a_proposal_until_a_person_decides_and_history_names_both() {
    let (_folder, workspace) = open("proposals");
    let (area, page, ..) = lisbon(&workspace);
    let person = owner(&workspace);
    let scribe = Actor::Agent {
        profile: AgentProfileId::new("scribe"),
        for_person: liquid_core::PersonId::new(person.clone()),
        thread: "thread-scribe".into(),
    };
    workspace
        .with_core(|core| {
            core.apply(Request {
                actor: Actor::Person(liquid_core::PersonId::new(person.clone())),
                origin: Origin::Ui,
                mutation: Mutation::AllowAgentGrant {
                    thread: "thread-scribe".into(),
                    profile: AgentProfileId::new("scribe"),
                    role: liquid_core::Template::CanManage.id(),
                    area: None,
                    expires: None,
                },
            })
        })
        .unwrap()
        .unwrap();
    let can_view = template(&workspace, BridgeTemplate::CanView);
    let can_edit = template(&workspace, BridgeTemplate::CanEdit);
    workspace
        .apply(BridgeMutation {
            agent: Some("scribe".into()),
            role: Some(can_view.clone()),
            ..mutation(BridgeMutationKind::SetAgentRole)
        })
        .unwrap();
    assert_eq!(
        workspace
            .query(query(BridgeQueryKind::AgentRoles))
            .unwrap()
            .agent_roles,
        [
            BridgeAgentRole {
                agent: "scribe".into(),
                role: can_view,
            },
            BridgeAgentRole {
                agent: "liquid-ai".into(),
                role: template(&workspace, BridgeTemplate::CanEdit),
            },
            BridgeAgentRole {
                agent: "other-agents".into(),
                role: template(&workspace, BridgeTemplate::CanEdit),
            },
        ]
    );
    workspace
        .apply(BridgeMutation {
            agent: Some("scribe".into()),
            role: Some(can_edit),
            ..mutation(BridgeMutationKind::SetAgentRole)
        })
        .unwrap();

    let delete_page = |workspace: &LiquidWorkspace, page: &str| {
        workspace
            .with_core(|core| {
                core.apply(Request {
                    actor: scribe.clone(),
                    origin: Origin::Api,
                    mutation: Mutation::DeletePage {
                        page: PageId::parse(page).unwrap(),
                    },
                })
            })
            .unwrap()
    };
    let applied = delete_page(&workspace, &page).unwrap();
    assert!(matches!(applied.created, Some(Created::Proposal(_))));
    let listed = workspace
        .query(query(BridgeQueryKind::Proposals))
        .unwrap()
        .proposals;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].thread.as_deref(), Some("thread-scribe"));
    assert_eq!(listed[0].sensitive, Some(BridgeSensitive::Deletion));
    assert_eq!(
        listed[0].actor,
        BridgeActor {
            kind: BridgeActorKind::Agent,
            id: "scribe".into(),
            person: Some(person.clone()),
        }
    );
    assert_eq!(listed[0].description, "Deleted the Page “Lisbon”");
    let proposed = history(&workspace).remove(0);
    assert_eq!(proposed.title, "Proposed: Deleted the Page “Lisbon”");
    assert_eq!(proposed.actor, listed[0].actor);

    workspace.approve(listed[0].id.clone()).unwrap();
    let pages = workspace
        .query(BridgeQuery {
            area: Some(area.clone()),
            ..query(BridgeQueryKind::Pages)
        })
        .unwrap()
        .pages;
    assert!(pages.iter().all(|kept| kept.id != page));
    let approved = history(&workspace).remove(0);
    assert_eq!(approved.title, "Deleted the Page “Lisbon”");
    assert_eq!(approved.actor.id, "scribe");
    assert_eq!(
        approved.approver,
        Some(BridgeActor {
            kind: BridgeActorKind::Person,
            id: person.clone(),
            person: None,
        })
    );

    let second = workspace
        .apply(BridgeMutation {
            area: Some(area.clone()),
            text: Some("Porto".into()),
            ..mutation(BridgeMutationKind::CreatePage)
        })
        .unwrap()
        .page
        .unwrap();
    delete_page(&workspace, &second).unwrap();
    let proposal = workspace
        .query(query(BridgeQueryKind::Proposals))
        .unwrap()
        .proposals
        .remove(0);
    workspace.deny(proposal.id).unwrap();
    assert!(
        workspace
            .query(query(BridgeQueryKind::Proposals))
            .unwrap()
            .proposals
            .is_empty()
    );
    let denied = history(&workspace).remove(0);
    assert_eq!(denied.title, "Denied: Deleted the Page “Porto”");
    assert_eq!(denied.approver.unwrap().id, person);
}

#[test]
fn a_deleted_app_is_purged_for_good_through_the_bridge() {
    let (_folder, workspace) = open("app-purge");
    workspace
        .with_core(|core| core.set_app_runtime(test_app_runtime()))
        .unwrap();
    let (_, page, ..) = lisbon(&workspace);
    let created = workspace
        .with_core(|core| {
            core.apply(Request {
                actor: Actor::Person(core.owner().clone()),
                origin: Origin::Ui,
                mutation: Mutation::CreateApp {
                    page: PageId::parse(&page).unwrap(),
                    after: None,
                    name: String::new(),
                    entry: "app.ts".into(),
                    files: BTreeMap::from([("app.ts".to_owned(), APP.to_owned())]),
                },
            })
        })
        .unwrap()
        .unwrap();
    let Some(Created::Block { block, view }) = created.created else {
        panic!("an App Block")
    };
    workspace
        .apply(BridgeMutation {
            page: Some(page),
            view: Some(view.to_string()),
            ..mutation(BridgeMutationKind::RemoveView)
        })
        .unwrap();
    workspace
        .purge(None, None, None, Some(block.to_string()))
        .unwrap();
    assert_eq!(history(&workspace)[0].title, "Deleted an App for good");
}
