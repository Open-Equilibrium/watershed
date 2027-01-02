use crate::common;

use common::*;
use liquid_core::{
    Actor, Applied, AreaId, Changed, Document, Error, Mutation, Origin, Place, Purge, SourceFilter,
    SourceId, SourceKind, SourceLink, SourceList, SourceRepository, SourceTab, SourceTabId,
    SourceTabSetup, Store, Target, Template, github_view, source_link, source_reference,
};

use SourceList::{Branches, Issues, PullRequests};

const HOST: &str = "https://github.com/Open-Equilibrium/watershed";
const WATERSHED: (&str, &str) = ("Open-Equilibrium", "watershed");
const BRAND: (&str, &str) = ("studio-north", "brand");
const PULLS: [&str; 4] = ["Open", "Reviewing", "Authored", "Closed"];

fn repository((owner, name): (&str, &str)) -> SourceRepository {
    SourceRepository {
        owner: owner.into(),
        name: name.into(),
    }
}

fn add(w: &mut Workspace, area: &AreaId, names: &[(&str, &str)]) -> Result<Vec<SourceId>, Error> {
    let add = Mutation::AddRepositories {
        area: area.clone(),
        parent: None,
        repositories: names.iter().copied().map(repository).collect(),
    };
    Ok(id_of!(Sources, apply(w, add)?.created.unwrap()))
}

fn with_watershed() -> (Workspace, AreaId, SourceId) {
    let (mut w, area, _) = private_page("Projects");
    let source = add(&mut w, &area, &[WATERSHED]).unwrap().remove(0);
    (w, area, source)
}

fn change(source: &SourceId, to: (&str, &str)) -> Mutation {
    Mutation::ChangeRepository {
        source: source.clone(),
        repository: repository(to),
    }
}

fn remove(source: &SourceId) -> Mutation {
    Mutation::RemoveSource {
        source: source.clone(),
    }
}

fn repositories(w: &mut Workspace, area: &AreaId) -> Vec<String> {
    let sources = w.sources(area).unwrap().into_iter();
    let shown = sources.map(|source| match source.kind {
        SourceKind::Repository { owner, name } => format!("{owner}/{name}"),
        kind => format!("{kind:?}"),
    });
    shown.collect()
}

fn tabs(w: &mut Workspace, source: &SourceId, list: SourceList) -> Vec<SourceTab> {
    let mut tabs = w.source_tabs(source).unwrap();
    tabs.retain(|tab| tab.list == list);
    tabs
}

fn tab_names(w: &mut Workspace, source: &SourceId, list: SourceList) -> Vec<String> {
    tabs(w, source, list)
        .into_iter()
        .map(|tab| tab.name)
        .collect()
}

fn tab_id(w: &mut Workspace, source: &SourceId, list: SourceList, name: &str) -> SourceTabId {
    let mut tabs = tabs(w, source, list).into_iter();
    tabs.find(|tab| tab.name == name).unwrap().id
}

fn filters(pairs: &[(&str, &str)]) -> SourceTabSetup {
    let filters = pairs.iter().map(|(field, value)| SourceFilter {
        field: (*field).into(),
        value: (*value).into(),
    });
    SourceTabSetup {
        filters: filters.collect(),
        ..SourceTabSetup::default()
    }
}

fn update_tab(source: &SourceId, tab: &SourceTabId, name: &str, setup: SourceTabSetup) -> Mutation {
    Mutation::UpdateSourceTab {
        source: source.clone(),
        tab: tab.clone(),
        name: name.into(),
        setup,
    }
}

fn revert(w: &mut Workspace, applied: &Applied) -> Result<Applied, Error> {
    w.revert(&owner(), std::slice::from_ref(&applied.action))
}

fn already_added() -> Error {
    Error::Refused("Already added".into())
}

#[test]
fn repositories_added_at_once_are_one_history_entry_with_their_view_tabs() {
    let (mut w, area, _) = private_page("Projects");
    let sources = add(&mut w, &area, &[WATERSHED, BRAND, ("studio-north", "site")]).unwrap();
    let names = [
        "Open-Equilibrium/watershed",
        "studio-north/brand",
        "studio-north/site",
    ];
    assert_eq!(repositories(&mut w, &area), names);
    let issues = ["Open", "Assigned to me", "Opened by me", "Closed"];
    let lists: [(_, &[&str], &[&str]); 3] = [
        (PullRequests, &PULLS, &["branch", "labels", "created"]),
        (Issues, &issues, &["created", "closed"]),
        (Branches, &["All", "With pull request", "Without"], &[]),
    ];
    for (list, names, hidden) in lists {
        assert_eq!(tab_names(&mut w, &sources[0], list), names);
        let tabs = tabs(&mut w, &sources[0], list);
        assert!(tabs.iter().all(|tab| tab.setup.hidden == hidden));
        let first = if list == Branches {
            filters(&[])
        } else {
            filters(&[("state", "open")])
        };
        assert_eq!(tabs[0].setup.filters, first.filters);
    }

    let added = entries(&mut w)[0].actions.clone();
    w.revert(&owner(), &added).unwrap();
    assert!(w.sources(&area).unwrap().is_empty());
}

#[test]
fn view_tabs_add_rename_reorder_and_delete_and_only_a_role_that_applies_may() {
    let (mut w, _, source) = with_watershed();
    let reader = grant(Target::Workspace, READ);
    let reader = role(&mut w, vec![reader], Vec::new());
    set_agent_role(&mut w, reader);
    let viewer = scribe(&mut w, Template::CanEdit);
    let open = tab_id(&mut w, &source, PullRequests, "Open");
    let mine = Mutation::AddSourceTab {
        source: source.clone(),
        after: Some(open),
        list: PullRequests,
        name: "Mine".into(),
        setup: filters(&[("involvement", "authored")]),
    };
    let tab = id_of!(SourceTab, step(&mut w, &viewer, mine).created.unwrap());
    let names = |w: &mut Workspace| tab_names(w, &source, PullRequests);
    assert_eq!(
        names(&mut w),
        ["Open", "Mine", "Reviewing", "Authored", "Closed"]
    );

    let setup = filters(&[("involvement", "authored"), ("state", "open")]);
    step(&mut w, &viewer, update_tab(&source, &tab, "By me", setup));
    let first = Mutation::MoveSourceTab {
        source: source.clone(),
        tab: tab.clone(),
        place: Place::First,
    };
    step(&mut w, &viewer, first);
    let moved = ["By me", "Open", "Reviewing", "Authored", "Closed"];
    assert_eq!(names(&mut w), moved);
    let delete = Mutation::RemoveSourceTab {
        source: source.clone(),
        tab,
    };
    let removed = step(&mut w, &viewer, delete);
    assert_eq!(names(&mut w), PULLS);
    revert(&mut w, &removed).unwrap();
    assert_eq!(names(&mut w), moved);
    let assigned = Mutation::AddSourceTab {
        source: source.clone(),
        after: None,
        list: PullRequests,
        name: "Assigned".into(),
        setup: filters(&[("assignee", "benni")]),
    };
    assert_eq!(apply(&mut w, assigned), Err(Error::WrongKind));
    let quoted = filters(&[("labels", "bad\"name")]).filters;
    assert!(github_view(&repository(WATERSHED), Issues, &quoted).partly);
}

fn step(w: &mut Workspace, viewer: &Actor, mutation: Mutation) -> Applied {
    let refused = w.apply(request_by(viewer, Origin::Api, mutation.clone()));
    assert!(matches!(refused, Err(Error::Denied { .. })), "{refused:?}");
    apply(w, mutation).unwrap()
}

#[test]
fn the_read_through_host_stays_on_this_device_and_goes_with_its_source() {
    let (w, area, source) = with_watershed();
    let documents = [
        Document::Workspace,
        Document::Area(area),
        Document::Source(source.clone()),
    ];
    let heads = |store: &mut liquid_core::MemoryStore| {
        documents.each_ref().map(|document| {
            let bytes = store.chunks(document).unwrap().concat();
            automerge::AutoCommit::load(&bytes).unwrap().get_heads()
        })
    };
    let mut store = Workspace::open(w.into_store()).unwrap().into_store();
    let before = heads(&mut store);
    let mut w = Workspace::open(store).unwrap();
    w.set_read_through(&owner(), &source, Some("build-box"))
        .unwrap();
    let history = serde_json::to_string(&w.history(None, 100).unwrap()).unwrap();
    assert!(!history.contains("build-box"));
    let mut store = w.into_store();
    assert_eq!(heads(&mut store), before);

    let mut w = Workspace::open(store).unwrap();
    assert_eq!(
        w.read_through(&source).unwrap().as_deref(),
        Some("build-box")
    );
    apply(&mut w, remove(&source)).unwrap();
    w.purge(&owner(), &Purge::Source(source.clone())).unwrap();
    assert_eq!(w.read_through(&source).unwrap(), None);
}

#[test]
fn a_repository_is_in_the_workspace_once_in_any_case_and_area() {
    let (mut w, area, source) = with_watershed();
    let client = common::area(&mut w, "Client work");
    for twice in [&[("open-equilibrium", "WATERSHED")][..], &[BRAND, BRAND]] {
        assert_eq!(add(&mut w, &client, twice), Err(already_added()));
    }
    assert!(w.sources(&client).unwrap().is_empty());
    let follow = |to| Mutation::FollowRepositoryRename {
        source: source.clone(),
        from: repository(WATERSHED),
        repository: repository(to),
    };
    add(&mut w, &area, &[BRAND]).unwrap();
    for duplicate in [change(&source, BRAND), follow(BRAND)] {
        assert_eq!(apply(&mut w, duplicate), Err(already_added()));
    }

    let liquid = ("Open-Equilibrium", "liquid");
    let edits = [
        (follow(liquid), "Followed GitHub's rename"),
        (change(&source, WATERSHED), "Changed a Source's repository"),
    ];
    for (edit, title) in edits {
        apply(&mut w, edit).unwrap();
        assert_eq!(entries(&mut w)[0].title, title);
    }
    for edit in [change(&source, liquid), remove(&source)] {
        let edited = apply(&mut w, edit).unwrap();
        let again = add(&mut w, &area, &[("open-equilibrium", "WATERSHED")]).unwrap();
        let held = repositories(&mut w, &area);
        assert_eq!(revert(&mut w, &edited), Err(already_added()));
        assert_eq!(repositories(&mut w, &area), held);
        apply(&mut w, remove(&again[0])).unwrap();
        revert(&mut w, &edited).unwrap();
        let both = ["Open-Equilibrium/watershed", "studio-north/brand"];
        assert_eq!(repositories(&mut w, &area), both);
    }
}

#[test]
fn a_view_tab_link_is_sent_as_its_github_address_and_again_when_its_source_changes() {
    let (mut w, area, source) = with_watershed();
    let other = add(&mut w, &area, &[BRAND]).unwrap().remove(0);
    let open = tab_id(&mut w, &source, PullRequests, "Open");
    let without = tab_id(&mut w, &source, Branches, "Without");
    let gone = SourceTabId::parse(&"0".repeat(32)).unwrap();
    let link = source_link(&source, PullRequests, &open);
    assert_eq!(link, format!("liquid://source/{source}/pulls/{open}"));
    let read = SourceLink {
        source: source.clone(),
        list: PullRequests,
        tab: open.clone(),
    };
    assert_eq!(source_reference(&link), Some(read));
    for other in [
        format!("liquid://page/{source}/{open}"),
        format!("liquid://source/{source}/nope/{open}"),
        format!("liquid://source/{source}/pulls"),
        format!("{link}/extra"),
        format!("liquid://source/not-an-id/pulls/{open}"),
    ] {
        assert_eq!(source_reference(&other), None, "{other}");
    }

    let text = format!(
        "Read [Open]({link}) and [Without]({}) and [Gone]({}).\n",
        source_link(&source, Branches, &without),
        source_link(&source, PullRequests, &gone),
    );
    apply(&mut w, Mutation::CreateCapabilities { id: None }).unwrap();
    let write = Mutation::TakeOver {
        host: "This Mac".into(),
        instructions: [("Triage".to_owned(), Some(text))].into(),
        skills: Default::default(),
        mcp_servers: Default::default(),
        sets: Default::default(),
    };
    apply(&mut w, write).unwrap();
    assert_eq!(
        w.export_capabilities().unwrap().instructions["Triage"],
        format!(
            "Read [Open]({HOST}/pulls?q=is%3Apr+is%3Aopen) and [Without (filters partly shown on GitHub)]({HOST}/branches) and [Gone](liquid://source/{source}/pulls/{gone}).\n"
        ),
    );

    let closed = || filters(&[("state", "closed")]);
    let other_open = tab_id(&mut w, &other, PullRequests, "Open");
    let edits = [
        (update_tab(&other, &other_open, "Open", closed()), false),
        (update_tab(&source, &open, "Open", closed()), true),
        (change(&source, ("Open-Equilibrium", "liquid")), true),
        (remove(&source), true),
    ];
    let resends = |applied: &Applied| applied.changed.contains(&Changed::Capabilities);
    for (edit, expected) in edits {
        let shown = format!("{edit:?}");
        let applied = apply(&mut w, edit).unwrap();
        assert_eq!(resends(&applied), expected, "{shown}");
        if expected {
            assert!(resends(&revert(&mut w, &applied).unwrap()), "{shown}");
        }
    }
}

#[test]
fn waiting_removals_keep_a_changed_source_or_tab() {
    for (whole, change_source) in [(true, true), (false, true), (false, false)] {
        let (mut w, _, source) = with_watershed();
        let agent = scribe(&mut w, Template::CanSuggest);
        let tab = tab_id(&mut w, &source, PullRequests, "Open");
        let deletion = if whole {
            remove(&source)
        } else {
            Mutation::RemoveSourceTab {
                source: source.clone(),
                tab: tab.clone(),
            }
        };
        let edit = if change_source {
            change(&source, ("fork", WATERSHED.1))
        } else {
            update_tab(&source, &tab, "Mine", SourceTabSetup::default())
        };
        let proposed = apply_as(&mut w, &agent, deletion).unwrap();
        let id = id_of!(Proposal, proposed.created.unwrap());
        apply(&mut w, edit).unwrap();
        assert!(matches!(
            w.approve(&owner(), &liquid_core::Permission::Owner, &id),
            Err(Error::Refused(_))
        ));
    }
}
