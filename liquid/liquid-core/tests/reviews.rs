#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    Actor, AgentProfileId, Allows, Cell, Changed, Created, EntryQuery, Error, FieldKind, Grant,
    Mutation, Operation, Origin, PersonId, Place, Purge, Request, ReviewState, RoleSetup, Target,
    Template,
};

fn trusted(workspace: &mut Workspace, profile: &str) -> Actor {
    apply(
        workspace,
        Mutation::AllowAgentGrant {
            thread: format!("thread-{profile}"),
            profile: AgentProfileId::new(profile),
            role: Template::CanManage.id(),
            area: None,
            expires: None,
        },
    )
    .unwrap();
    Actor::Agent {
        profile: AgentProfileId::new(profile),
        for_person: PersonId::new("benni"),
        thread: format!("thread-{profile}"),
    }
}

fn act(workspace: &mut Workspace, actor: &Actor, mutation: Mutation) -> liquid_core::Applied {
    workspace
        .apply(Request {
            actor: actor.clone(),
            origin: Origin::Cli,
            mutation,
        })
        .unwrap()
}

fn query() -> EntryQuery {
    EntryQuery {
        page: None,
        actor: None,
        origin: None,
        before: None,
        block: None,
        agents: false,
        to_review: false,
        limit: 50,
    }
}

#[test]
fn an_agents_changes_wait_for_review_on_their_page_until_the_person_keeps_them() {
    let (mut workspace, area, page) = private_page("Budget");
    let (costs, _) = table(&mut workspace, &page, "Costs");
    let actual = field(&mut workspace, &costs, "Actual", FieldKind::Number);
    let travel = row(&mut workspace, &costs);
    let scribe = trusted(&mut workspace, "scribe");

    let changed = act(
        &mut workspace,
        &scribe,
        Mutation::SetCell {
            block: costs.clone(),
            row: travel.clone(),
            field: actual.clone(),
            value: Cell::Number(2800.0),
        },
    );
    let added = act(
        &mut workspace,
        &scribe,
        Mutation::AddRow {
            block: costs.clone(),
            place: Place::Last,
            cells: Vec::new(),
        },
    );
    let Some(liquid_core::Created::Row(catering)) = added.created.clone() else {
        panic!("a row")
    };
    let own = row(&mut workspace, &costs);
    let elsewhere = common::page(&mut workspace, &area, "Notes");
    let created = act(
        &mut workspace,
        &scribe,
        Mutation::CreatePage {
            id: None,
            area: area.clone(),
            parent: None,
            title: "Vendor review".into(),
        },
    );

    let pending = workspace.to_review().unwrap();
    let ids: Vec<_> = pending.iter().map(|item| item.action.clone()).collect();
    assert_eq!(
        ids,
        vec![
            created.action.clone(),
            added.action.clone(),
            changed.action.clone()
        ],
        "only the agent's changes, newest first"
    );
    assert_eq!(pending[1].actor, scribe);
    assert_eq!(pending[1].pages, vec![page.clone()]);
    assert!(!pending[0].pages.contains(&elsewhere));

    let marks = workspace.review_marks(&page).unwrap();
    assert!(marks.created.is_none());
    assert_eq!(
        marks.rows,
        vec![(costs.clone(), catering.clone(), added.action.clone())]
    );
    assert_eq!(
        marks.cells,
        vec![(
            costs.clone(),
            travel.clone(),
            actual.clone(),
            changed.action.clone()
        )]
    );
    assert!(marks.rows.iter().all(|(_, row, _)| *row != own));
    let Some(liquid_core::Created::Page(vendor)) = created.created.clone() else {
        panic!("a Page")
    };
    assert_eq!(
        workspace.review_marks(&vendor).unwrap().created,
        Some(created.action.clone())
    );

    assert_eq!(
        workspace
            .keep(&scribe, std::slice::from_ref(&changed.action))
            .map(|_| ()),
        Err(Error::NotAllowed),
        "an agent cannot keep its own changes"
    );
    workspace
        .keep(&owner(), &[changed.action.clone(), added.action.clone()])
        .unwrap();
    let left: Vec<_> = workspace
        .to_review()
        .unwrap()
        .into_iter()
        .map(|item| item.action)
        .collect();
    assert_eq!(left, vec![created.action.clone()]);
    assert!(workspace.review_marks(&page).unwrap().cells.is_empty());
    assert_eq!(
        workspace
            .keep(&owner(), std::slice::from_ref(&changed.action))
            .map(|_| ()),
        Err(Error::NoChange),
        "a change is kept once"
    );

    let entries = workspace.entries(&query()).unwrap().entries;
    let kept = &entries[0];
    assert_eq!(kept.actor, owner());
    assert_eq!(kept.title, "Kept 2 changes");
    assert!(!kept.revertable);
    let state = |action: &liquid_core::ActionId| {
        entries
            .iter()
            .find(|entry| entry.actions.contains(action))
            .unwrap()
            .review
            .clone()
    };
    assert_eq!(state(&changed.action), Some(ReviewState::Kept(owner())));
    assert_eq!(state(&created.action), Some(ReviewState::ToReview));
    let own_entry = entries
        .iter()
        .find(|entry| entry.actor == owner() && entry.title != "Kept 2 changes")
        .unwrap();
    assert_eq!(
        own_entry.review, None,
        "a person's own changes need no review"
    );
}

#[test]
fn history_filters_to_agents_and_to_what_is_left_to_review() {
    let (mut workspace, _, page) = private_page("Budget");
    let (costs, _) = table(&mut workspace, &page, "Costs");
    let scribe = trusted(&mut workspace, "scribe");
    let add = || Mutation::AddRow {
        block: costs.clone(),
        place: Place::Last,
        cells: Vec::new(),
    };
    let first = act(&mut workspace, &scribe, add());
    let second = act(&mut workspace, &scribe, add());
    row(&mut workspace, &costs);
    workspace
        .keep(&owner(), std::slice::from_ref(&first.action))
        .unwrap();

    let listed = |workspace: &mut Workspace, query: EntryQuery| -> Vec<_> {
        workspace
            .entries(&query)
            .unwrap()
            .entries
            .into_iter()
            .map(|entry| entry.actions[0].clone())
            .collect()
    };
    assert_eq!(
        listed(
            &mut workspace,
            EntryQuery {
                agents: true,
                ..query()
            }
        ),
        vec![second.action.clone(), first.action.clone()]
    );
    assert_eq!(
        listed(
            &mut workspace,
            EntryQuery {
                to_review: true,
                ..query()
            }
        ),
        vec![second.action.clone()]
    );
}

#[test]
fn a_reverted_change_and_an_allowed_proposal_need_no_review() {
    let (mut workspace, _, page) = private_page("Budget");
    let (costs, _) = table(&mut workspace, &page, "Costs");
    let scribe = trusted(&mut workspace, "scribe");
    let added = act(
        &mut workspace,
        &scribe,
        Mutation::AddRow {
            block: costs.clone(),
            place: Place::Last,
            cells: Vec::new(),
        },
    );
    workspace
        .revert(&owner(), std::slice::from_ref(&added.action))
        .unwrap();
    assert!(workspace.to_review().unwrap().is_empty());

    let catering = row(&mut workspace, &costs);
    let proposal = match act(
        &mut workspace,
        &scribe,
        Mutation::RemoveRow {
            block: costs.clone(),
            row: catering,
        },
    )
    .created
    {
        Some(liquid_core::Created::Proposal(proposal)) => proposal,
        other => panic!("a proposal, got {other:?}"),
    };
    workspace
        .approve(&owner(), &liquid_core::Permission::Owner, &proposal)
        .unwrap();
    assert!(
        workspace.to_review().unwrap().is_empty(),
        "an allowed Proposal was reviewed before it applied"
    );
    let history = workspace.history(None, 50).unwrap();
    assert!(
        history
            .iter()
            .all(|action| !matches!(action.operation, Operation::Keep { .. }))
    );
}

#[test]
fn a_row_an_agent_removes_waits_for_review_on_its_table() {
    let (mut workspace, _, page) = private_page("Budget");
    let (costs, _) = table(&mut workspace, &page, "Costs");
    let travel = row(&mut workspace, &costs);
    let setup = RoleSetup {
        name: "Clerk".into(),
        grants: vec![Grant {
            target: Target::Workspace,
            allows: Allows {
                read: true,
                propose: false,
                apply: true,
                approve: false,
                manage: false,
            },
        }],
        sensitive: Vec::new(),
    };
    let Some(Created::Role(clerk)) = apply(&mut workspace, Mutation::CreateRole { setup })
        .unwrap()
        .created
    else {
        panic!("a Role")
    };
    apply(
        &mut workspace,
        Mutation::SetAgentRole {
            agent: AgentProfileId::new("scribe"),
            role: clerk.clone(),
        },
    )
    .unwrap();
    apply(
        &mut workspace,
        Mutation::AllowAgentGrant {
            thread: "thread-scribe".into(),
            profile: AgentProfileId::new("scribe"),
            role: clerk,
            area: None,
            expires: None,
        },
    )
    .unwrap();
    let scribe = Actor::Agent {
        profile: AgentProfileId::new("scribe"),
        for_person: PersonId::new("benni"),
        thread: "thread-scribe".into(),
    };

    let removed = act(
        &mut workspace,
        &scribe,
        Mutation::RemoveRow {
            block: costs.clone(),
            row: travel,
        },
    );

    let marks = workspace.review_marks(&page).unwrap();
    assert_eq!(marks.removed, vec![(costs, removed.action)]);
    assert!(marks.rows.is_empty() && marks.cells.is_empty());
}

#[test]
fn deleting_a_pages_earlier_versions_drops_what_was_left_to_review_there() {
    let (mut workspace, _, page) = private_page("Budget");
    let scribe = trusted(&mut workspace, "scribe");
    act(
        &mut workspace,
        &scribe,
        Mutation::RenamePage {
            page: page.clone(),
            title: "Severance for Ana".into(),
        },
    );
    apply(
        &mut workspace,
        Mutation::RenamePage {
            page: page.clone(),
            title: "Monthly costs".into(),
        },
    )
    .unwrap();
    assert_eq!(workspace.to_review().unwrap().len(), 1);

    let purged = workspace.purge(&owner(), &Purge::Page(page)).unwrap();

    assert!(workspace.to_review().unwrap().is_empty());
    assert!(purged.changed.contains(&Changed::Reviews));
}

#[test]
fn an_agents_typing_stays_to_review_while_any_of_it_is_left() {
    let (mut workspace, _, page) = private_page("Budget");
    let (text, _) = section(&mut workspace, &page, None, "");
    let scribe = trusted(&mut workspace, "scribe");
    let first = act(&mut workspace, &scribe, splice(&page, &text, 1, 0, "Rent"));
    let second = act(&mut workspace, &scribe, splice(&page, &text, 5, 0, " due"));
    workspace
        .keep(&owner(), std::slice::from_ref(&second.action))
        .unwrap();

    let entries = workspace.entries(&query()).unwrap().entries;
    let typing = entries
        .iter()
        .find(|entry| entry.actions.contains(&first.action))
        .unwrap();
    assert_eq!(typing.actions, vec![second.action, first.action.clone()]);
    assert_eq!(typing.review, Some(ReviewState::ToReview));
}

#[test]
fn undoing_a_revert_of_an_agents_change_puts_it_back_to_review() {
    let (mut workspace, _, page) = private_page("Budget");
    let (costs, _) = table(&mut workspace, &page, "Costs");
    let scribe = trusted(&mut workspace, "scribe");
    let add = || Mutation::AddRow {
        block: costs.clone(),
        place: Place::Last,
        cells: Vec::new(),
    };
    let added = act(&mut workspace, &scribe, add());
    let kept = act(&mut workspace, &scribe, add());
    workspace
        .keep(&owner(), std::slice::from_ref(&kept.action))
        .unwrap();
    let pending = |workspace: &mut Workspace| -> Vec<_> {
        workspace
            .to_review()
            .unwrap()
            .into_iter()
            .map(|item| item.action)
            .collect()
    };

    workspace
        .revert(&owner(), &[added.action.clone(), kept.action.clone()])
        .unwrap();
    assert!(pending(&mut workspace).is_empty());

    let undone = workspace.undo(&owner()).unwrap().unwrap();
    assert!(undone.changed.contains(&Changed::Reviews));
    assert_eq!(
        pending(&mut workspace),
        vec![added.action.clone()],
        "only what was not kept comes back to review"
    );

    workspace.redo(&owner()).unwrap().unwrap();
    assert!(pending(&mut workspace).is_empty());
    workspace.undo(&owner()).unwrap().unwrap();
    assert_eq!(pending(&mut workspace), vec![added.action]);
}

#[test]
fn keeping_an_agents_change_leaves_the_persons_redo_in_place() {
    let (mut workspace, _, page) = private_page("Budget");
    let (costs, _) = table(&mut workspace, &page, "Costs");
    let scribe = trusted(&mut workspace, "scribe");
    let added = act(
        &mut workspace,
        &scribe,
        Mutation::AddRow {
            block: costs.clone(),
            place: Place::Last,
            cells: Vec::new(),
        },
    );
    row(&mut workspace, &costs);
    workspace.undo(&owner()).unwrap().unwrap();
    workspace
        .keep(&owner(), std::slice::from_ref(&added.action))
        .unwrap();

    assert!(workspace.redo(&owner()).unwrap().is_some());
}
