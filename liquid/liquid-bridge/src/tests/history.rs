use super::workspace::{lisbon, open, typed as splice};
use crate::api::history::{BridgeActorKind, BridgeEntryQuery, BridgeReviewMarkKind};

fn all() -> BridgeEntryQuery {
    BridgeEntryQuery {
        page: None,
        automation: None,
        origin: None,
        before: None,
        block: None,
        agents: false,
        to_review: false,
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
fn an_agents_change_waits_for_review_marked_on_its_page_until_kept() {
    let (_folder, workspace) = open("review");
    let (_, page, ..) = lisbon(&workspace);
    let person = workspace.with_core(|core| core.owner().clone()).unwrap();
    let scribe = liquid_core::Actor::Agent {
        profile: liquid_core::AgentProfileId::new("scribe"),
        for_person: person.clone(),
        thread: "thread-scribe".into(),
    };
    let added = workspace
        .with_core(|core| {
            core.apply(liquid_core::Request {
                actor: liquid_core::Actor::Person(person.clone()),
                origin: liquid_core::Origin::Ui,
                mutation: liquid_core::Mutation::AllowAgentGrant {
                    thread: "thread-scribe".into(),
                    profile: liquid_core::AgentProfileId::new("scribe"),
                    role: liquid_core::Template::CanManage.id(),
                    area: None,
                    expires: None,
                },
            })
            .unwrap();
            core.apply(liquid_core::Request {
                actor: scribe.clone(),
                origin: liquid_core::Origin::Cli,
                mutation: liquid_core::Mutation::AddSection {
                    id: None,
                    page: liquid_core::PageId::parse(&page).unwrap(),
                    after: None,
                    text: "Tram 28".into(),
                },
            })
            .unwrap()
        })
        .unwrap();
    let Some(liquid_core::Created::Block { block, .. }) = added.created else {
        panic!("a Block")
    };
    let action = added.action.to_string();

    let pending = workspace.to_review().unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].action, action);
    assert_eq!(pending[0].actor.kind, BridgeActorKind::Agent);
    assert_eq!(pending[0].pages, vec![page.clone()]);
    let marks = workspace.review_marks(page.clone()).unwrap();
    assert_eq!(marks.created, None);
    assert_eq!(marks.marks.len(), 1);
    assert_eq!(marks.marks[0].kind, BridgeReviewMarkKind::Block);
    assert_eq!(marks.marks[0].block, block.to_string());
    assert_eq!(marks.marks[0].action, action);

    let waiting = workspace
        .history(BridgeEntryQuery {
            to_review: true,
            ..all()
        })
        .unwrap()
        .entries;
    assert_eq!(waiting.len(), 1);
    assert!(waiting[0].to_review);

    let (sender, notified) = std::sync::mpsc::channel();
    workspace
        .watch(
            900,
            crate::api::workspace::BridgeResource {
                kind: crate::api::workspace::BridgeResourceKind::Reviews,
                area: None,
                page: None,
                block: None,
            },
            move |change| sender.send(change.resource.kind).is_ok(),
        )
        .unwrap();
    workspace.keep(vec![action.clone()]).unwrap();
    assert_eq!(
        notified.try_recv().ok(),
        Some(crate::api::workspace::BridgeResourceKind::Reviews)
    );
    assert!(workspace.to_review().unwrap().is_empty());
    let entries = workspace
        .history(BridgeEntryQuery {
            agents: true,
            ..all()
        })
        .unwrap()
        .entries;
    assert!(!entries[0].to_review);
    assert_eq!(
        entries[0].kept_by.as_ref().map(|actor| actor.kind),
        Some(BridgeActorKind::Person)
    );
}
