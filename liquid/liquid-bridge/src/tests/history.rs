use liquid_core::{Actor, AgentProfileId, Mutation, Origin, PageId, Request, Template};

use super::workspace::{lisbon, open, typed as splice};
use crate::api::history::{BridgeActorKind, BridgeEntryQuery};

fn all() -> BridgeEntryQuery {
    BridgeEntryQuery {
        page: None,
        automation: None,
        origin: None,
        before: None,
        block: None,
        limit: 50,
    }
}

#[test]
fn history_revert_undo_restore_and_purge_cross_the_bridge() {
    let (_folder, workspace) = open("history");
    let (_, page, block, _) = lisbon(&workspace);
    let typed = workspace
        .apply(splice(&page, &block, 1, "Ours: "))
        .unwrap()
        .action;

    let entries = workspace.history(all()).unwrap().entries;
    assert_eq!(entries[0].actions, std::slice::from_ref(&typed));
    assert_eq!(entries[0].actor.kind, BridgeActorKind::Person);
    assert_eq!(entries[0].allowed_by, "Can manage");
    assert!(entries[0].revertable);

    assert!(workspace.undo().unwrap());
    assert!(workspace.redo().unwrap());
    let reverted = workspace.revert(vec![typed.clone()]).unwrap();
    assert!(!reverted.conflict && !reverted.purged);

    let versions = workspace.versions(page.clone()).unwrap();
    let preview = workspace
        .preview(page.clone(), versions[0].after.clone())
        .unwrap();
    assert!(preview.apply(splice(&page, &block, 1, "x")).is_err());
    workspace.restore(page.clone(), typed.clone()).unwrap();

    workspace
        .purge(Some(page.clone()), None, None, None)
        .unwrap();
    let after = workspace.revert(vec![typed]).unwrap();
    assert!(after.purged);
    let newest = workspace.history(all()).unwrap().entries.remove(0);
    assert!(newest.title.starts_with("Deleted the earlier versions of"));
}

#[test]
fn history_names_the_built_in_agent_by_the_id_the_bridge_reports() {
    let (_folder, workspace) = open("history-built-in");
    let (_, page, _, _) = lisbon(&workspace);
    let person = workspace.with_core(|core| core.owner().clone()).unwrap();
    let built_in = AgentProfileId::new(workspace.built_in_agent());
    workspace
        .with_core(|core| {
            core.apply(Request {
                actor: Actor::Person(person.clone()),
                origin: Origin::Ui,
                mutation: Mutation::AllowAgentGrant {
                    thread: "thread-built-in".into(),
                    profile: built_in.clone(),
                    role: Template::CanManage.id(),
                    area: None,
                    expires: None,
                },
            })
        })
        .unwrap()
        .unwrap();
    let actor = Actor::Agent {
        profile: built_in,
        for_person: person,
        thread: "thread-built-in".into(),
    };
    workspace
        .with_core(|core| {
            core.apply(Request {
                actor,
                origin: Origin::Cli,
                mutation: Mutation::RenamePage {
                    page: PageId::parse(&page).unwrap(),
                    title: "Named by Liquid AI".into(),
                },
            })
        })
        .unwrap()
        .unwrap();
    let newest = workspace.history(all()).unwrap().entries.remove(0);
    assert_eq!(newest.actor.kind, BridgeActorKind::Agent);
    assert_eq!(newest.actor.id, workspace.built_in_agent());
}
