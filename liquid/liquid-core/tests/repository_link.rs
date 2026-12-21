#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    Changed, Created, GithubView, Mutation, Qualifier, Repository, SourceFilter, SourceId,
    SourceLink, SourceList, SourceTabId, SourceTabSetup, github_view, qualifier, source_link,
    source_reference,
};

const HOST: &str = "https://github.com/Open-Equilibrium/watershed";

fn filter(field: &str, value: &str) -> SourceFilter {
    SourceFilter {
        field: field.into(),
        value: value.into(),
    }
}

fn repository() -> Repository {
    Repository {
        owner: "Open-Equilibrium".into(),
        name: "watershed".into(),
    }
}

fn search(text: &str) -> Qualifier {
    Qualifier::Search(text.into())
}

#[test]
fn every_filter_value_a_view_tab_offers_maps_to_a_github_qualifier_or_is_dropped() {
    let cases = [
        (SourceList::PullRequests, "state", "open", search("is:open")),
        (
            SourceList::PullRequests,
            "state",
            "closed",
            search("is:closed is:unmerged"),
        ),
        (
            SourceList::PullRequests,
            "state",
            "merged",
            search("is:merged"),
        ),
        (SourceList::PullRequests, "state", "all", Qualifier::Every),
        (
            SourceList::PullRequests,
            "state",
            "sideways",
            Qualifier::Dropped,
        ),
        (
            SourceList::PullRequests,
            "involvement",
            "reviewing",
            search("review-requested:@me"),
        ),
        (
            SourceList::PullRequests,
            "involvement",
            "authored",
            search("author:@me"),
        ),
        (
            SourceList::PullRequests,
            "involvement",
            "all",
            Qualifier::Every,
        ),
        (
            SourceList::PullRequests,
            "draft",
            "only",
            search("draft:true"),
        ),
        (
            SourceList::PullRequests,
            "draft",
            "hide",
            search("draft:false"),
        ),
        (SourceList::PullRequests, "draft", "all", Qualifier::Every),
        (
            SourceList::PullRequests,
            "review",
            "approved",
            search("review:approved"),
        ),
        (
            SourceList::PullRequests,
            "review",
            "changes-requested",
            search("review:changes_requested"),
        ),
        (
            SourceList::PullRequests,
            "review",
            "review-required",
            search("review:required"),
        ),
        (
            SourceList::PullRequests,
            "review",
            "none",
            search("review:none"),
        ),
        (SourceList::PullRequests, "review", "all", Qualifier::Every),
        (
            SourceList::PullRequests,
            "checks",
            "passing",
            search("status:success"),
        ),
        (
            SourceList::PullRequests,
            "checks",
            "failing",
            search("status:failure"),
        ),
        (SourceList::PullRequests, "checks", "all", Qualifier::Every),
        (SourceList::Issues, "state", "open", search("is:open")),
        (SourceList::Issues, "state", "closed", search("is:closed")),
        (SourceList::Issues, "state", "all", Qualifier::Every),
        (
            SourceList::Issues,
            "involvement",
            "assigned",
            search("assignee:@me"),
        ),
        (
            SourceList::Issues,
            "involvement",
            "authored",
            search("author:@me"),
        ),
        (
            SourceList::Issues,
            "involvement",
            "mentioned",
            search("mentions:@me"),
        ),
        (SourceList::Issues, "involvement", "all", Qualifier::Every),
        (
            SourceList::Issues,
            "labels",
            "needs triage",
            search("label:\"needs triage\""),
        ),
        (
            SourceList::Issues,
            "labels",
            "bad\"name",
            Qualifier::Dropped,
        ),
        (SourceList::Issues, "assignee", "me", search("assignee:@me")),
        (
            SourceList::Issues,
            "assignee",
            "akim",
            search("assignee:akim"),
        ),
        (
            SourceList::Issues,
            "assignee",
            "mona_corp",
            search("assignee:mona_corp"),
        ),
        (
            SourceList::Issues,
            "assignee",
            "two words",
            Qualifier::Dropped,
        ),
        (
            SourceList::Branches,
            "pull_request",
            "with",
            Qualifier::Dropped,
        ),
        (
            SourceList::Branches,
            "pull_request",
            "without",
            Qualifier::Dropped,
        ),
    ];
    for (list, field, value, expected) in cases {
        assert_eq!(
            qualifier(list, &filter(field, value)),
            expected,
            "{list:?} {field}={value}"
        );
    }
}

#[test]
fn a_view_tab_becomes_its_github_search_address_and_branches_their_page() {
    let repo = repository();
    let view = |list, filters: &[SourceFilter]| github_view(&repo, list, filters);
    let shown = |url: &str, partly: bool| GithubView {
        url: url.into(),
        partly,
    };

    assert_eq!(
        view(SourceList::PullRequests, &[]),
        shown(&format!("{HOST}/pulls?q=is%3Apr+is%3Aopen"), false),
        "no state filter reads as open, as the list does"
    );
    assert_eq!(
        view(
            SourceList::PullRequests,
            &[filter("involvement", "reviewing")]
        ),
        shown(
            &format!("{HOST}/pulls?q=is%3Apr+is%3Aopen+review-requested%3A%40me"),
            false
        ),
    );
    assert_eq!(
        view(SourceList::PullRequests, &[filter("state", "closed")]),
        shown(
            &format!("{HOST}/pulls?q=is%3Apr+is%3Aclosed+is%3Aunmerged"),
            false
        ),
    );
    assert_eq!(
        view(
            SourceList::PullRequests,
            &[filter("state", "all"), filter("draft", "hide")]
        ),
        shown(&format!("{HOST}/pulls?q=is%3Apr+draft%3Afalse"), false),
    );
    assert_eq!(
        view(
            SourceList::Issues,
            &[
                filter("involvement", "assigned"),
                filter("labels", "needs triage"),
            ]
        ),
        shown(
            &format!(
                "{HOST}/issues?q=is%3Aissue+is%3Aopen+assignee%3A%40me+label%3A%22needs+triage%22"
            ),
            false
        ),
    );
    assert_eq!(
        view(SourceList::Branches, &[filter("pull_request", "without")]),
        shown(&format!("{HOST}/branches"), true),
    );
    assert_eq!(
        view(SourceList::Branches, &[]),
        shown(&format!("{HOST}/branches"), false),
    );
}

#[test]
fn a_source_link_names_its_source_list_and_view_tab_and_reads_back() {
    let (_, source, tab) = repository_with_tab(SourceList::Issues, "Open");
    let link = source_link(&source, SourceList::Issues, &tab);

    assert_eq!(link, format!("liquid://source/{source}/issues/{tab}"));
    assert_eq!(
        source_reference(&link),
        Some(SourceLink {
            source: source.clone(),
            list: SourceList::Issues,
            tab: tab.clone(),
        })
    );
    for other in [
        format!("liquid://page/{source}/{tab}"),
        format!("liquid://source/{source}/nope/{tab}"),
        format!("liquid://source/{source}/issues"),
        format!("liquid://source/{source}/issues/{tab}/extra"),
        format!("liquid://source/not-an-id/issues/{tab}"),
    ] {
        assert_eq!(source_reference(&other), None, "{other}");
    }
}

#[test]
fn a_view_tab_link_in_an_instruction_is_sent_as_its_github_address() {
    let mut workspace = workspace();
    let home = area(&mut workspace, "Private");
    let source = add_repository(&mut workspace, &home);
    let open = tab_id(&mut workspace, &source, SourceList::PullRequests, "Open");
    let without = tab_id(&mut workspace, &source, SourceList::Branches, "Without");
    let gone = SourceTabId::parse(&"0".repeat(32)).unwrap();
    let text = format!(
        "Read [Open]({}) and [Without]({}) and [Gone]({}).\n",
        source_link(&source, SourceList::PullRequests, &open),
        source_link(&source, SourceList::Branches, &without),
        source_link(&source, SourceList::PullRequests, &gone),
    );
    apply(&mut workspace, Mutation::CreateCapabilities { id: None }).unwrap();
    apply(
        &mut workspace,
        Mutation::TakeOver {
            host: "This Mac".into(),
            instructions: [("Triage".to_owned(), Some(text))].into(),
            skills: Default::default(),
            mcp_servers: Default::default(),
        },
    )
    .unwrap();

    let exported = workspace.export_capabilities().unwrap();

    assert_eq!(
        exported.instructions["Triage"],
        format!(
            "Read [Open]({HOST}/pulls?q=is%3Apr+is%3Aopen) and [Without (filters partly shown on GitHub)]({HOST}/branches) and [Gone](liquid://source/{source}/pulls/{gone}).\n"
        ),
    );
}

#[test]
fn changing_a_source_an_instruction_links_resends_the_capabilities_and_others_do_not() {
    let mut workspace = workspace();
    let home = area(&mut workspace, "Private");
    let source = add_repository(&mut workspace, &home);
    let Created::Sources(added) = created(
        &mut workspace,
        Mutation::AddRepositories {
            area: home.clone(),
            parent: None,
            repositories: vec![Repository {
                owner: "studio-north".into(),
                name: "brand".into(),
            }],
        },
    ) else {
        panic!("Sources")
    };
    let other = added[0].clone();
    let open = tab_id(&mut workspace, &source, SourceList::PullRequests, "Open");
    let text = format!(
        "Read [Open]({}).\n",
        source_link(&source, SourceList::PullRequests, &open)
    );
    apply(&mut workspace, Mutation::CreateCapabilities { id: None }).unwrap();
    apply(
        &mut workspace,
        Mutation::TakeOver {
            host: "This Mac".into(),
            instructions: [("Triage".to_owned(), Some(text))].into(),
            skills: Default::default(),
            mcp_servers: Default::default(),
        },
    )
    .unwrap();
    let resends = |workspace: &mut Workspace, mutation: Mutation| {
        apply(workspace, mutation)
            .unwrap()
            .changed
            .contains(&Changed::Capabilities)
    };
    let setup = SourceTabSetup {
        filters: vec![filter("state", "closed")],
        ..SourceTabSetup::default()
    };
    let other_open = tab_id(&mut workspace, &other, SourceList::PullRequests, "Open");

    assert!(!resends(
        &mut workspace,
        Mutation::UpdateSourceTab {
            source: other.clone(),
            tab: other_open,
            name: "Open".into(),
            setup: setup.clone(),
        },
    ));
    assert!(resends(
        &mut workspace,
        Mutation::UpdateSourceTab {
            source: source.clone(),
            tab: open,
            name: "Open".into(),
            setup,
        },
    ));
    assert!(resends(
        &mut workspace,
        Mutation::ChangeRepository {
            source: source.clone(),
            repository: Repository {
                owner: "Open-Equilibrium".into(),
                name: "liquid".into(),
            },
        },
    ));
    let removed = apply(
        &mut workspace,
        Mutation::RemoveSource {
            source: source.clone(),
        },
    )
    .unwrap();
    assert!(removed.changed.contains(&Changed::Capabilities));
    let restored = workspace
        .revert(&owner(), std::slice::from_ref(&removed.action))
        .unwrap();
    assert!(restored.changed.contains(&Changed::Capabilities));
}

fn repository_with_tab(list: SourceList, name: &str) -> (Workspace, SourceId, SourceTabId) {
    let mut workspace = workspace();
    let home = area(&mut workspace, "Private");
    let source = add_repository(&mut workspace, &home);
    let tab = tab_id(&mut workspace, &source, list, name);
    (workspace, source, tab)
}

fn add_repository(workspace: &mut Workspace, area: &liquid_core::AreaId) -> SourceId {
    let Created::Sources(added) = created(
        workspace,
        Mutation::AddRepositories {
            area: area.clone(),
            parent: None,
            repositories: vec![repository()],
        },
    ) else {
        panic!("Sources")
    };
    added[0].clone()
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
