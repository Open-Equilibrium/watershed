#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    Action, Actor, Applied, AreaId, Created, Error, Mutation, Operation, Origin, PageId,
    Permission, PersonId, Request,
};

fn history(workspace: &mut Workspace) -> Vec<Action> {
    let mut actions = workspace.history(None, usize::MAX).unwrap();
    actions.reverse();
    actions
}

fn apply(workspace: &mut Workspace, mutation: Mutation) -> Applied {
    common::apply(workspace, mutation).expect("the owner may apply it")
}

fn area(workspace: &mut Workspace, name: &str) -> AreaId {
    match apply(workspace, Mutation::CreateArea { name: name.into() }).created {
        Some(Created::Area(id)) => id,
        other => panic!("expected an area, got {other:?}"),
    }
}

fn page(workspace: &mut Workspace, area: &AreaId, parent: Option<&PageId>, title: &str) -> PageId {
    let mutation = Mutation::CreatePage {
        area: area.clone(),
        parent: parent.cloned(),
        title: title.into(),
    };
    match apply(workspace, mutation).created {
        Some(Created::Page(id)) => id,
        other => panic!("expected a Page, got {other:?}"),
    }
}

fn lisbon_page(workspace: &mut Workspace) -> PageId {
    let trips = area(workspace, "Trips");
    page(workspace, &trips, None, "Lisbon")
}

#[test]
fn a_refused_request_changes_nothing_and_records_no_action() {
    let mut workspace = workspace();
    let trips = area(&mut workspace, "Trips");
    let home = area(&mut workspace, "Home");
    let budget = page(&mut workspace, &home, None, "Budget");
    let before = history(&mut workspace).len();

    let stranger = workspace.apply(Request {
        actor: Actor::Person(PersonId::new("mallory")),
        origin: Origin::Ui,
        mutation: Mutation::CreatePage {
            area: trips.clone(),
            parent: None,
            title: "Mine".into(),
        },
    });
    assert_eq!(stranger.unwrap_err(), Error::NotAllowed);

    let other_area_parent = common::apply(
        &mut workspace,
        Mutation::CreatePage {
            area: trips.clone(),
            parent: Some(budget),
            title: "Misplaced".into(),
        },
    );
    assert_eq!(other_area_parent.unwrap_err(), Error::NotFound);

    assert!(workspace.pages(&trips).unwrap().is_empty());
    assert_eq!(history(&mut workspace).len(), before);
}

#[test]
fn every_action_names_its_actor_origin_and_permission() {
    let mut workspace = workspace();
    let lisbon = lisbon_page(&mut workspace);
    let applied = workspace
        .apply(Request {
            actor: owner(),
            origin: Origin::Api,
            mutation: Mutation::AddSection {
                page: lisbon.clone(),
                after: None,
                text: "Five days".into(),
            },
        })
        .unwrap();

    let history = history(&mut workspace);
    assert_eq!(history.len(), 4);
    assert_eq!(history[0].operation, Operation::CreateWorkspace);
    assert!(matches!(
        history[1].operation,
        Operation::Mutation(Mutation::CreateArea { .. })
    ));
    let last = history.last().unwrap();
    assert_eq!(last.id, applied.action);
    assert_eq!(last.actor, owner());
    assert_eq!(last.origin, Origin::Api);
    assert_eq!(last.permission, Permission::Owner);
    assert!(history.iter().all(|action| action.actor == owner()));
}
