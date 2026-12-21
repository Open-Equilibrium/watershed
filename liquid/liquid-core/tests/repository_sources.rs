#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    Actor, AgentProfileId, Allows, Applied, AreaId, Created, Document, EntryQuery, Error, Found,
    Grant, Mutation, Origin, PersonId, Place, Purge, Repository, Request, RoleSetup, SourceFilter,
    SourceId, SourceKind, SourceList, SourceTabId, SourceTabSetup, Store, Target,
};

fn repository(owner: &str, name: &str) -> Repository {
    Repository {
        owner: owner.into(),
        name: name.into(),
    }
}

fn add_repositories(
    workspace: &mut Workspace,
    area: &AreaId,
    repositories: &[(&str, &str)],
) -> Result<Applied, Error> {
    apply(
        workspace,
        Mutation::AddRepositories {
            area: area.clone(),
            parent: None,
            repositories: repositories
                .iter()
                .map(|(owner, name)| repository(owner, name))
                .collect(),
        },
    )
}

fn add_one(workspace: &mut Workspace, area: &AreaId, owner: &str, name: &str) -> SourceId {
    let Some(Created::Sources(added)) = add_repositories(workspace, area, &[(owner, name)])
        .unwrap()
        .created
    else {
        panic!("Sources")
    };
    added[0].clone()
}

fn tab_names(workspace: &mut Workspace, source: &SourceId, list: SourceList) -> Vec<String> {
    workspace
        .source_tabs(source)
        .unwrap()
        .into_iter()
        .filter(|tab| tab.list == list)
        .map(|tab| tab.name)
        .collect()
}

fn tab_id(
    workspace: &mut Workspace,
    source: &SourceId,
    list: SourceList,
    name: &str,
) -> SourceTabId {
    workspace
        .source_tabs(source)
        .unwrap()
        .into_iter()
        .find(|tab| tab.list == list && tab.name == name)
        .unwrap()
        .id
}

fn filters(pairs: &[(&str, &str)]) -> SourceTabSetup {
    SourceTabSetup {
        filters: pairs
            .iter()
            .map(|(field, value)| SourceFilter {
                field: (*field).into(),
                value: (*value).into(),
            })
            .collect(),
        ..SourceTabSetup::default()
    }
}

fn heads(store: &mut impl Store, document: &Document) -> Vec<automerge::ChangeHash> {
    automerge::AutoCommit::load(&store.chunks(document).unwrap().concat())
        .unwrap()
        .get_heads()
}

fn entries(workspace: &mut Workspace) -> Vec<liquid_core::Entry> {
    workspace
        .entries(&EntryQuery {
            page: None,
            actor: None,
            origin: None,
            before: None,
            block: None,
            agents: false,
            to_review: false,
            limit: 10,
        })
        .unwrap()
        .entries
}

#[test]
fn three_repositories_added_at_once_are_one_history_entry_that_revert_removes() {
    let (mut workspace, area, _) = private_page("Projects");
    let applied = add_repositories(
        &mut workspace,
        &area,
        &[
            ("Open-Equilibrium", "watershed"),
            ("studio-north", "brand"),
            ("studio-north", "site"),
        ],
    )
    .unwrap();

    let Some(Created::Sources(added)) = applied.created.clone() else {
        panic!("Sources")
    };
    assert_eq!(added.len(), 3);
    let kinds: Vec<SourceKind> = workspace
        .sources(&area)
        .unwrap()
        .into_iter()
        .map(|source| source.kind)
        .collect();
    assert_eq!(
        kinds,
        [
            SourceKind::Repository {
                owner: "Open-Equilibrium".into(),
                name: "watershed".into(),
            },
            SourceKind::Repository {
                owner: "studio-north".into(),
                name: "brand".into(),
            },
            SourceKind::Repository {
                owner: "studio-north".into(),
                name: "site".into(),
            },
        ]
    );
    assert_eq!(workspace.history(None, 1).unwrap()[0].id, applied.action);

    workspace
        .revert(&owner(), std::slice::from_ref(&applied.action))
        .unwrap();
    assert!(workspace.sources(&area).unwrap().is_empty());
}

#[test]
fn a_repository_source_starts_with_the_view_tabs_of_its_three_lists() {
    let (mut workspace, area, _) = private_page("Projects");
    let source = add_one(&mut workspace, &area, "Open-Equilibrium", "watershed");

    assert_eq!(
        tab_names(&mut workspace, &source, SourceList::PullRequests),
        ["Open", "Reviewing", "Authored", "Closed"]
    );
    assert_eq!(
        tab_names(&mut workspace, &source, SourceList::Issues),
        ["Open", "Assigned to me", "Opened by me", "Closed"]
    );
    assert_eq!(
        tab_names(&mut workspace, &source, SourceList::Branches),
        ["All", "With pull request", "Without"]
    );
    let open = tab_id(&mut workspace, &source, SourceList::PullRequests, "Open");
    for tab in workspace.source_tabs(&source).unwrap() {
        let hidden: &[&str] = match tab.list {
            SourceList::PullRequests => &["branch", "labels", "created"],
            SourceList::Issues => &["created", "closed"],
            SourceList::Branches => &[],
        };
        assert_eq!(tab.setup.hidden, hidden, "{}", tab.name);
        if tab.id == open {
            assert_eq!(tab.setup.filters, filters(&[("state", "open")]).filters);
        }
    }
}

#[test]
fn view_tabs_add_rename_reorder_and_delete_and_a_removal_reverts() {
    let (mut workspace, area, _) = private_page("Projects");
    let source = add_one(&mut workspace, &area, "Open-Equilibrium", "watershed");
    let open = tab_id(&mut workspace, &source, SourceList::PullRequests, "Open");
    let added = apply(
        &mut workspace,
        Mutation::AddSourceTab {
            source: source.clone(),
            after: Some(open),
            list: SourceList::PullRequests,
            name: "Mine".into(),
            setup: filters(&[("involvement", "authored")]),
        },
    )
    .unwrap();
    let Some(Created::SourceTab(mine)) = added.created else {
        panic!("a View tab")
    };
    assert_eq!(
        tab_names(&mut workspace, &source, SourceList::PullRequests),
        ["Open", "Mine", "Reviewing", "Authored", "Closed"]
    );

    apply(
        &mut workspace,
        Mutation::UpdateSourceTab {
            source: source.clone(),
            tab: mine.clone(),
            name: "Authored by me".into(),
            setup: filters(&[("involvement", "authored"), ("state", "open")]),
        },
    )
    .unwrap();
    apply(
        &mut workspace,
        Mutation::MoveSourceTab {
            source: source.clone(),
            tab: mine.clone(),
            place: Place::First,
        },
    )
    .unwrap();
    assert_eq!(
        tab_names(&mut workspace, &source, SourceList::PullRequests),
        ["Authored by me", "Open", "Reviewing", "Authored", "Closed"]
    );

    let removed = apply(
        &mut workspace,
        Mutation::RemoveSourceTab {
            source: source.clone(),
            tab: mine.clone(),
        },
    )
    .unwrap();
    assert_eq!(
        tab_names(&mut workspace, &source, SourceList::PullRequests),
        ["Open", "Reviewing", "Authored", "Closed"]
    );

    workspace
        .revert(&owner(), std::slice::from_ref(&removed.action))
        .unwrap();
    let restored = workspace
        .source_tabs(&source)
        .unwrap()
        .into_iter()
        .find(|tab| tab.id == mine)
        .unwrap();
    assert_eq!(restored.name, "Authored by me");
    assert_eq!(
        tab_names(&mut workspace, &source, SourceList::PullRequests),
        ["Authored by me", "Open", "Reviewing", "Authored", "Closed"]
    );
}

#[test]
fn a_read_only_role_cannot_change_a_view_tab() {
    let (mut workspace, area, _) = private_page("Projects");
    let source = add_one(&mut workspace, &area, "Open-Equilibrium", "watershed");
    let open = tab_id(&mut workspace, &source, SourceList::PullRequests, "Open");
    let setup = RoleSetup {
        name: "Reader".into(),
        grants: vec![Grant {
            target: Target::Workspace,
            allows: Allows {
                read: true,
                propose: false,
                apply: false,
                approve: false,
                manage: false,
            },
        }],
        sensitive: Vec::new(),
    };
    let Some(Created::Role(reader)) = apply(&mut workspace, Mutation::CreateRole { setup })
        .unwrap()
        .created
    else {
        panic!("a Role")
    };
    apply(
        &mut workspace,
        Mutation::SetAgentRole {
            agent: AgentProfileId::new("viewer"),
            role: reader.clone(),
        },
    )
    .unwrap();
    apply(
        &mut workspace,
        Mutation::AllowAgentGrant {
            thread: "thread-viewer".into(),
            profile: AgentProfileId::new("viewer"),
            role: reader,
            area: None,
            expires: None,
        },
    )
    .unwrap();
    let viewer = Actor::Agent {
        profile: AgentProfileId::new("viewer"),
        for_person: PersonId::new("benni"),
        thread: "thread-viewer".into(),
    };
    let before = workspace.source_tabs(&source).unwrap();
    let attempts = [
        Mutation::AddSourceTab {
            source: source.clone(),
            after: None,
            list: SourceList::Issues,
            name: "Mine".into(),
            setup: SourceTabSetup::default(),
        },
        Mutation::UpdateSourceTab {
            source: source.clone(),
            tab: open.clone(),
            name: "Changed".into(),
            setup: SourceTabSetup::default(),
        },
        Mutation::MoveSourceTab {
            source: source.clone(),
            tab: open.clone(),
            place: Place::Last,
        },
        Mutation::RemoveSourceTab {
            source: source.clone(),
            tab: open.clone(),
        },
    ];
    for mutation in attempts {
        let refused = workspace.apply(Request {
            actor: viewer.clone(),
            origin: Origin::Api,
            mutation,
        });
        assert!(matches!(refused, Err(Error::Denied { .. })), "{refused:?}");
    }
    assert_eq!(workspace.source_tabs(&source).unwrap(), before);
}

#[test]
fn the_read_through_host_stays_on_this_device_and_out_of_the_workspace() {
    let (mut workspace, area, _) = private_page("Projects");
    let source = add_one(&mut workspace, &area, "Open-Equilibrium", "watershed");
    let mut store = liquid_core::Workspace::open(workspace.into_store())
        .unwrap()
        .into_store();
    let shared: Vec<(Document, Vec<automerge::ChangeHash>)> = [
        Document::Workspace,
        Document::Area(area.clone()),
        Document::Source(source.clone()),
    ]
    .into_iter()
    .map(|document| {
        let heads = heads(&mut store, &document);
        (document, heads)
    })
    .collect();
    let mut workspace = liquid_core::Workspace::open(store).unwrap();
    workspace
        .set_read_through(&owner(), &source, Some("build-box"))
        .unwrap();
    assert_eq!(
        workspace.read_through(&source).unwrap().as_deref(),
        Some("build-box")
    );
    let history = serde_json::to_string(&workspace.history(None, 100).unwrap()).unwrap();
    assert!(!history.contains("build-box"));

    let mut store = workspace.into_store();
    for (document, before) in shared {
        assert_eq!(heads(&mut store, &document), before, "{document:?}");
    }
    let mut reopened = liquid_core::Workspace::open(store).unwrap();
    assert_eq!(
        reopened.read_through(&source).unwrap().as_deref(),
        Some("build-box")
    );
}

#[test]
fn removing_a_repository_for_good_clears_its_read_through_host() {
    let (mut workspace, area, _) = private_page("Projects");
    let source = add_one(&mut workspace, &area, "Open-Equilibrium", "watershed");
    workspace
        .set_read_through(&owner(), &source, Some("build-box"))
        .unwrap();
    apply(
        &mut workspace,
        Mutation::RemoveSource {
            source: source.clone(),
        },
    )
    .unwrap();
    workspace
        .purge(&owner(), &Purge::Source(source.clone()))
        .unwrap();
    assert_eq!(workspace.read_through(&source).unwrap(), None);
}

#[test]
fn a_repository_already_in_the_workspace_is_refused_in_any_case_and_area() {
    let (mut workspace, area, _) = private_page("Projects");
    let client = common::area(&mut workspace, "Client work");
    add_one(&mut workspace, &area, "Open-Equilibrium", "watershed");

    assert_eq!(
        add_repositories(
            &mut workspace,
            &client,
            &[("open-equilibrium", "WATERSHED")]
        )
        .unwrap_err(),
        Error::Refused("Already added".into())
    );
    assert_eq!(
        add_repositories(
            &mut workspace,
            &client,
            &[("studio-north", "brand"), ("studio-north", "brand")]
        )
        .unwrap_err(),
        Error::Refused("Already added".into())
    );
    assert!(workspace.sources(&client).unwrap().is_empty());
}

#[test]
fn reverting_a_removal_refuses_a_repository_added_again_in_the_meantime() {
    let (mut workspace, area, _) = private_page("Projects");
    let source = add_one(&mut workspace, &area, "Open-Equilibrium", "watershed");
    let removed = apply(
        &mut workspace,
        Mutation::RemoveSource {
            source: source.clone(),
        },
    )
    .unwrap();
    let newer = add_one(&mut workspace, &area, "open-equilibrium", "WATERSHED");

    assert_eq!(
        workspace
            .revert(&owner(), std::slice::from_ref(&removed.action))
            .unwrap_err(),
        Error::Refused("Already added".into())
    );
    let kept: Vec<_> = workspace
        .sources(&area)
        .unwrap()
        .into_iter()
        .map(|entry| entry.id)
        .collect();
    assert_eq!(kept, [newer]);
}

#[test]
fn reverting_a_repository_change_refuses_the_old_repository_added_again_in_the_meantime() {
    let (mut workspace, area, _) = private_page("Projects");
    let source = add_one(&mut workspace, &area, "Open-Equilibrium", "watershed");
    let changed = apply(
        &mut workspace,
        Mutation::ChangeRepository {
            source: source.clone(),
            repository: repository("Open-Equilibrium", "liquid"),
        },
    )
    .unwrap();
    add_one(&mut workspace, &area, "Open-Equilibrium", "watershed");

    assert_eq!(
        workspace
            .revert(&owner(), std::slice::from_ref(&changed.action))
            .unwrap_err(),
        Error::Refused("Already added".into())
    );
    assert_eq!(
        workspace
            .sources(&area)
            .unwrap()
            .into_iter()
            .map(|source| source.kind)
            .collect::<Vec<_>>(),
        [
            SourceKind::Repository {
                owner: "Open-Equilibrium".into(),
                name: "liquid".into(),
            },
            SourceKind::Repository {
                owner: "Open-Equilibrium".into(),
                name: "watershed".into(),
            },
        ]
    );
}

#[test]
fn following_a_rename_and_changing_a_repository_are_recorded_and_refuse_a_duplicate() {
    let (mut workspace, area, _) = private_page("Projects");
    let source = add_one(&mut workspace, &area, "Open-Equilibrium", "watershed");
    add_one(&mut workspace, &area, "studio-north", "brand");

    apply(
        &mut workspace,
        Mutation::FollowRepositoryRename {
            source: source.clone(),
            repository: repository("Open-Equilibrium", "liquid"),
        },
    )
    .unwrap();
    assert_eq!(
        workspace.sources(&area).unwrap()[0].kind,
        SourceKind::Repository {
            owner: "Open-Equilibrium".into(),
            name: "liquid".into(),
        }
    );
    assert_eq!(entries(&mut workspace)[0].title, "Followed GitHub's rename");

    for duplicate in [
        Mutation::ChangeRepository {
            source: source.clone(),
            repository: repository("studio-north", "brand"),
        },
        Mutation::FollowRepositoryRename {
            source: source.clone(),
            repository: repository("studio-north", "brand"),
        },
    ] {
        assert_eq!(
            apply(&mut workspace, duplicate).unwrap_err(),
            Error::Refused("Already added".into())
        );
    }
    apply(
        &mut workspace,
        Mutation::ChangeRepository {
            source: source.clone(),
            repository: repository("Open-Equilibrium", "watershed-next"),
        },
    )
    .unwrap();
    assert_eq!(
        entries(&mut workspace)[0].title,
        "Changed a Source's repository"
    );
}

#[test]
fn a_repository_takes_its_name_from_github_and_is_no_file_source() {
    let (mut workspace, area, _) = private_page("Projects");
    let source = add_one(&mut workspace, &area, "Open-Equilibrium", "watershed");
    assert_eq!(
        apply(
            &mut workspace,
            Mutation::RenameSource {
                source,
                name: "Watershed".into(),
            },
        )
        .unwrap_err(),
        Error::WrongKind
    );
    assert_eq!(
        apply(
            &mut workspace,
            Mutation::AddSource {
                area: area.clone(),
                parent: None,
                name: "watershed".into(),
                kind: SourceKind::Repository {
                    owner: "Open-Equilibrium".into(),
                    name: "watershed".into(),
                },
            },
        )
        .unwrap_err(),
        Error::WrongKind
    );
}

#[test]
fn removing_a_repository_removes_its_view_tabs_and_no_others() {
    let (mut workspace, area, _) = private_page("Projects");
    let removed = add_one(&mut workspace, &area, "Open-Equilibrium", "watershed");
    let kept = add_one(&mut workspace, &area, "studio-north", "brand");
    apply(
        &mut workspace,
        Mutation::RemoveSource {
            source: removed.clone(),
        },
    )
    .unwrap();

    assert_eq!(
        workspace.source_tabs(&removed).unwrap_err(),
        Error::NotFound
    );
    assert_eq!(workspace.source_tabs(&kept).unwrap().len(), 11);
    let listed: Vec<SourceId> = workspace
        .sources(&area)
        .unwrap()
        .into_iter()
        .map(|source| source.id)
        .collect();
    assert_eq!(listed, [kept]);
}

#[test]
fn a_repository_is_found_by_its_name_and_by_its_view_tab_names() {
    let (mut workspace, area, _) = private_page("Projects");
    let source = add_one(&mut workspace, &area, "Open-Equilibrium", "watershed");
    add_one(&mut workspace, &area, "studio-north", "brand");
    apply(
        &mut workspace,
        Mutation::AddSourceTab {
            source: source.clone(),
            after: None,
            list: SourceList::Issues,
            name: "Release train".into(),
            setup: SourceTabSetup::default(),
        },
    )
    .unwrap();
    let found = |workspace: &mut Workspace, query: &str| -> Vec<String> {
        workspace
            .search(query, Found::Source, 10)
            .unwrap()
            .into_iter()
            .map(|hit| hit.id)
            .collect()
    };
    assert_eq!(found(&mut workspace, "watershed"), [source.to_string()]);
    assert_eq!(found(&mut workspace, "release"), [source.to_string()]);

    apply(
        &mut workspace,
        Mutation::RemoveSource {
            source: source.clone(),
        },
    )
    .unwrap();
    assert!(found(&mut workspace, "release").is_empty());
}

#[test]
fn a_view_tab_filters_only_on_fields_its_list_has() {
    let (mut workspace, area, _) = private_page("Projects");
    let source = add_one(&mut workspace, &area, "Open-Equilibrium", "watershed");
    assert_eq!(
        apply(
            &mut workspace,
            Mutation::AddSourceTab {
                source: source.clone(),
                after: None,
                list: SourceList::PullRequests,
                name: "Assigned".into(),
                setup: filters(&[("assignee", "benni")]),
            },
        )
        .unwrap_err(),
        Error::WrongKind
    );
    apply(
        &mut workspace,
        Mutation::AddSourceTab {
            source,
            after: None,
            list: SourceList::Branches,
            name: "Pull request only".into(),
            setup: filters(&[("pull_request", "with")]),
        },
    )
    .unwrap();
}

#[test]
fn an_owner_may_hold_an_underscore_but_no_other_symbol() {
    let (mut workspace, area, _) = private_page("Projects");
    add_one(&mut workspace, &area, "acme_enterprise", "app");
    assert_eq!(
        add_repositories(&mut workspace, &area, &[("acme.corp", "app")]).unwrap_err(),
        Error::WrongKind
    );
}
