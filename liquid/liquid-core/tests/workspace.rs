#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    Action, Actor, Applied, AreaId, BlockId, Changed, Created, Error, Mutation, Operation, Origin,
    PageId, Permission, PersonId, Request, ViewId,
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

fn text_block(
    workspace: &mut Workspace,
    page: &PageId,
    after: Option<&ViewId>,
    text: &str,
) -> (BlockId, ViewId) {
    let mutation = Mutation::AddSection {
        page: page.clone(),
        after: after.cloned(),
        text: text.into(),
    };
    match apply(workspace, mutation).created {
        Some(Created::Block { block, view }) => (block, view),
        other => panic!("expected a Block, got {other:?}"),
    }
}

fn titles(workspace: &mut Workspace, area: &AreaId) -> Vec<(String, Option<String>)> {
    let pages = workspace.pages(area).unwrap();
    let title_of = |id: &PageId| {
        pages
            .iter()
            .find(|entry| &entry.id == id)
            .map(|entry| entry.title.clone())
    };
    pages
        .iter()
        .map(|entry| {
            (
                entry.title.clone(),
                entry.parent.as_ref().and_then(title_of),
            )
        })
        .collect()
}

fn texts(workspace: &mut Workspace, page: &PageId) -> Vec<String> {
    let views = workspace.views(page, 0, usize::MAX).unwrap();
    views
        .iter()
        .map(
            |view| match common::paragraphs(workspace, page, &view.block) {
                Some(text) => text.join("\n"),
                None => {
                    workspace
                        .code(page, &view.block)
                        .unwrap()
                        .expect("a live Block")
                        .text
                }
            },
        )
        .collect()
}

#[test]
fn the_explorer_lists_areas_and_nested_pages_in_creation_order() {
    let mut workspace = workspace();
    let trips = area(&mut workspace, "Trips");
    let home = area(&mut workspace, "Home");
    let lisbon = page(&mut workspace, &trips, None, "Lisbon");
    page(&mut workspace, &trips, None, "Porto");
    page(&mut workspace, &trips, Some(&lisbon), "Day trips");
    page(&mut workspace, &home, None, "Budget");

    let names: Vec<_> = workspace
        .areas()
        .unwrap()
        .into_iter()
        .map(|area| area.name)
        .collect();
    assert_eq!(names, ["Trips", "Home"]);
    assert_eq!(
        titles(&mut workspace, &trips),
        [
            ("Lisbon".into(), None),
            ("Day trips".into(), Some("Lisbon".into())),
            ("Porto".into(), None),
        ]
    );

    apply(
        &mut workspace,
        Mutation::RenamePage {
            page: lisbon.clone(),
            title: "Lisbon in May".into(),
        },
    );
    assert_eq!(titles(&mut workspace, &trips)[0].0, "Lisbon in May");

    let recorded = history(&mut workspace).len();
    let unchanged = common::apply(
        &mut workspace,
        Mutation::RenamePage {
            page: lisbon,
            title: "Lisbon in May".into(),
        },
    );
    assert_eq!(unchanged.unwrap_err(), Error::NoChange);
    assert_eq!(history(&mut workspace).len(), recorded);
}

#[test]
fn sections_keep_their_order() {
    let mut workspace = workspace();
    let lisbon = lisbon_page(&mut workspace);
    let (_, plan_view) = text_block(&mut workspace, &lisbon, None, "Five days");
    let (_, notes_view) = text_block(&mut workspace, &lisbon, Some(&plan_view), "Tram 28");
    text_block(&mut workspace, &lisbon, Some(&plan_view), "Sintra 🌄");
    text_block(&mut workspace, &lisbon, Some(&notes_view), "Pastéis");
    assert_eq!(
        texts(&mut workspace, &lisbon),
        ["Five days", "Sintra 🌄", "Tram 28", "Pastéis"]
    );
}

#[test]
fn removing_the_last_view_removes_its_block() {
    let mut workspace = workspace();
    let lisbon = lisbon_page(&mut workspace);
    let (plan, plan_view) = text_block(&mut workspace, &lisbon, None, "Five days");
    text_block(&mut workspace, &lisbon, Some(&plan_view), "Tram 28");

    let applied = apply(
        &mut workspace,
        Mutation::RemoveView {
            page: lisbon.clone(),
            view: plan_view.clone(),
        },
    );
    assert_eq!(applied.created, None);
    assert_eq!(texts(&mut workspace, &lisbon), ["Tram 28"]);
    assert_eq!(common::paragraphs(&mut workspace, &lisbon, &plan), None);

    for mutation in [
        Mutation::RemoveView {
            page: lisbon.clone(),
            view: plan_view.clone(),
        },
        Mutation::AddSection {
            page: lisbon.clone(),
            after: Some(plan_view.clone()),
            text: "After a removed View".into(),
        },
        common::splice(&lisbon, &plan, 1, 0, "Our "),
    ] {
        assert_eq!(
            common::apply(&mut workspace, mutation).unwrap_err(),
            Error::NotFound
        );
    }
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

#[test]
fn a_page_reads_its_views_in_windows() {
    let mut workspace = workspace();
    let lisbon = lisbon_page(&mut workspace);
    let mut after = None;
    for day in 1..=30 {
        let (_, view) = text_block(
            &mut workspace,
            &lisbon,
            after.as_ref(),
            &format!("Day {day}"),
        );
        after = Some(view);
    }
    let removed = workspace.views(&lisbon, 9, 1).unwrap().remove(0).id;
    apply(
        &mut workspace,
        Mutation::RemoveView {
            page: lisbon.clone(),
            view: removed,
        },
    );

    assert_eq!(workspace.view_count(&lisbon).unwrap(), 29);
    let window: Vec<String> = workspace
        .views(&lisbon, 8, 3)
        .unwrap()
        .iter()
        .map(|view| common::paragraphs(&mut workspace, &lisbon, &view.block).unwrap()[0].clone())
        .collect();
    assert_eq!(window, ["Day 9", "Day 11", "Day 12"]);
    assert!(workspace.views(&lisbon, 29, 10).unwrap().is_empty());
}

#[test]
fn identities_read_back_from_text_and_reject_anything_else() {
    let mut workspace = workspace();
    let trips = area(&mut workspace, "Trips");
    assert_eq!(AreaId::parse(trips.as_str()), Some(trips.clone()));
    for text in [
        "",
        "trips",
        "0123456789ABCDEF0123456789abcdef",
        &format!("{trips}0"),
    ] {
        assert_eq!(AreaId::parse(text), None, "{text}");
    }
}

#[test]
fn a_workspace_keeps_its_name_and_icon() {
    let mut workspace = workspace();
    assert_eq!(
        workspace.name_and_icon().unwrap(),
        (String::new(), String::new())
    );
    let named = apply(
        &mut workspace,
        Mutation::RenameWorkspace {
            name: "Home".into(),
        },
    );
    assert_eq!(named.changed, [Changed::Workspace]);
    apply(
        &mut workspace,
        Mutation::SetWorkspaceIcon {
            icon: "🏡".into()
        },
    );
    assert_eq!(
        workspace.name_and_icon().unwrap(),
        ("Home".to_string(), "🏡".to_string())
    );
    assert_eq!(
        common::apply(
            &mut workspace,
            Mutation::SetWorkspaceIcon {
                icon: "x".repeat(65),
            },
        ),
        Err(Error::TooLong)
    );
}

#[test]
fn a_page_s_icon_is_set_listed_reverted_and_bounded() {
    let mut workspace = workspace();
    let private = area(&mut workspace, "Private");
    let budget = page(&mut workspace, &private, None, "Household budget");
    let set = apply(
        &mut workspace,
        Mutation::SetPageIcon {
            page: budget.clone(),
            icon: "💰".into(),
        },
    );
    let icon = |workspace: &mut Workspace| workspace.pages(&private).unwrap()[0].icon.clone();
    assert_eq!(icon(&mut workspace), "💰");
    assert_eq!(
        common::apply(
            &mut workspace,
            Mutation::SetPageIcon {
                page: budget.clone(),
                icon: "x".repeat(65),
            },
        )
        .unwrap_err(),
        Error::TooLong
    );
    workspace.revert(&owner(), &[set.action]).unwrap();
    assert_eq!(icon(&mut workspace), "");
}

#[test]
fn renaming_an_area_keeps_its_pages_and_undo_brings_the_name_back() {
    let (mut workspace, home, trip) = private_page("Lisbon");
    apply(
        &mut workspace,
        Mutation::RenameArea {
            area: home.clone(),
            name: "Travel".into(),
        },
    );
    let areas = workspace.areas().unwrap();
    assert_eq!(areas[0].name, "Travel");
    assert_eq!(workspace.pages(&home).unwrap()[0].id, trip);
    assert_eq!(
        common::apply(
            &mut workspace,
            Mutation::RenameArea {
                area: liquid_core::AreaId::parse("0123456789abcdef0123456789abcdef").unwrap(),
                name: "Gone".into(),
            },
        )
        .unwrap_err(),
        liquid_core::Error::NotFound
    );
    workspace.undo(&owner()).unwrap().unwrap();
    assert_eq!(workspace.areas().unwrap()[0].name, "Private");
}
