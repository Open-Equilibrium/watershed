use super::{Flaky, Store, apply};
use crate::{
    Actor, AgentProfileId, Error, GrantState, HeldLink, KeptKind, Lister, Mutation, Origin,
    Permission, PersonId, Template, Workspace,
};

fn held() -> HeldLink {
    HeldLink {
        address: "wss://build".into(),
        link: "link".into(),
    }
}

#[test]
fn this_computer_is_known_whole_or_as_before() {
    let mut whole = false;
    for writes in 0..9 {
        let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
        w.local_host("before").unwrap();
        assert!(
            w.link_host("now", &held(), "Build server", Some("/bin/liq"))
                .unwrap()
        );
        let kept = |w: &mut Workspace<Flaky>| {
            let kept = w.store.inner.kept_under(KeptKind::Link, "");
            kept.unwrap()
        };
        let before = kept(&mut w);
        w.store.writes_left = Some(writes);
        whole = w.local_host("now").is_ok();
        w.store.writes_left = None;
        if whole {
            let [(host, _)] = &kept(&mut w)[..] else {
                panic!("one of them")
            };
            assert_eq!(host, "now");
            assert_eq!(w.this_computer().unwrap().as_deref(), Some("now"));
            let claims = w.link_host("now", &held(), "Build server", Some("/bin/liq"));
            assert!(!claims.unwrap());
            break;
        }
        assert_eq!(kept(&mut w), before, "after {writes} writes");
        w.local_host("now").unwrap();
        assert!(
            !w.link_host("now", &held(), "Build server", Some("/bin/liq"))
                .unwrap()
        );
    }
    assert!(whole);
}

fn two_grants_over_a_link() -> Workspace<Flaky> {
    let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let linked = w.link_host("now", &held(), "Build server", Some("/bin/liq"));
    assert!(linked.unwrap());
    let allow = |thread: &str| Mutation::AllowAgentGrant {
        host: "now".into(),
        thread: thread.into(),
        profile: AgentProfileId::new("other-agents"),
        role: Template::CanEdit.id(),
        area: None,
        expires: None,
    };
    for thread in ["t1", "t2"] {
        apply(&mut w, allow(thread)).unwrap();
        let over = [("link", "link")];
        w.write_agent_grant("now", thread, false, &over).unwrap();
    }
    apply(&mut w, allow("a local thread")).unwrap();
    w
}

#[test]
fn a_link_ends_with_all_its_grants_or_not_at_all() {
    type End = fn(&mut Workspace<Flaky>) -> Result<(), Error>;
    let ends: [End; 3] = [
        |w| w.unlink_host("link"),
        |w| w.local_host("now").map(drop),
        |w| {
            let known = w.link_host("moved", &held(), "Build server", Some("/bin/liq"));
            known.map(drop)
        },
    ];
    for end in ends {
        let mut whole = false;
        for writes in 0..9 {
            let mut w = two_grants_over_a_link();
            let known = |w: &mut Workspace<Flaky>| {
                let links = w.store.inner.kept_under(KeptKind::Link, "").unwrap();
                (links, w.agent_grants().unwrap())
            };
            let before = known(&mut w);
            w.store.writes_left = Some(writes);
            whole = end(&mut w).is_ok();
            w.store.writes_left = None;
            let store = std::mem::take(&mut w.store.inner);
            let mut w = Workspace::open(Flaky {
                inner: store,
                ..Flaky::default()
            })
            .unwrap();
            let (links, grants) = known(&mut w);
            if !whole {
                assert_eq!((links, grants), before, "after {writes} writes");
                continue;
            }
            assert_ne!(links, before.0);
            let states: Vec<_> = grants.iter().map(|grant| grant.state).collect();
            let [unlinked, allowed] = [GrantState::Unlinked, GrantState::Allowed];
            let local = grants.iter().position(|grant| grant.link.is_none());
            assert_eq!(states[local.unwrap()], allowed);
            let over = states.iter().filter(|state| **state == unlinked);
            assert_eq!(over.count(), 2);
            break;
        }
        assert!(whole);
    }
}

fn allowed_with(field: &str, stored: &str) -> Workspace<Flaky> {
    let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let allow = Mutation::AllowAgentGrant {
        host: "desk".into(),
        thread: "t".into(),
        profile: AgentProfileId::new("other-agents"),
        role: Template::CanEdit.id(),
        area: None,
        expires: None,
    };
    apply(&mut w, allow).unwrap();
    w.write_agent_grant("desk", "t", false, &[(field, stored)])
        .unwrap();
    w
}

#[test]
fn a_grant_whose_expiry_cannot_be_read_has_ended() {
    let ask = |w: &mut Workspace<Flaky>| {
        w.agent_actor("desk", "t", None, &mut vec![])
            .map(drop)
            .map_err(|refused| refused.code)
    };
    let mut w = allowed_with("expires", "4102444800000");
    assert_eq!(ask(&mut w), Ok(()));
    let mut w = allowed_with("expires", "2099-12-31");
    assert_eq!(ask(&mut w), Err("no_grant".into()));
}

#[test]
fn a_grant_ends_with_its_thread_though_its_date_cannot_be_read() {
    let mut w = allowed_with("allowed", "2026-12-25");
    let listed = |w: &mut Workspace<Flaky>, live: &[String]| {
        w.end_ended_agent_grants(1, Lister::Here("desk"), live)
            .unwrap()
    };
    assert!(listed(&mut w, &["t".into()]).is_empty());
    assert_eq!(listed(&mut w, &[]), ["t"]);
}

fn opened_on_a_full_disk() -> Workspace<Flaky> {
    let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let nowhere = Actor::Agent {
        profile: AgentProfileId::new("scribe"),
        for_person: PersonId::new("benni"),
        host: String::new(),
        host_name: String::new(),
        thread: "t".into(),
    };
    let rename = Mutation::RenameWorkspace {
        name: "Renamed".into(),
    };
    w.propose(nowhere, Origin::Cli, Permission::Owner, rename)
        .unwrap();
    let inner = std::mem::take(&mut w.store.inner);
    let mut w = Workspace::open(Flaky {
        inner,
        writes_left: Some(0),
        ..Flaky::default()
    })
    .unwrap();
    w.store.writes_left = None;
    w
}

#[test]
fn a_proposal_that_names_no_agent_host_is_never_approved() {
    let mut w = opened_on_a_full_disk();
    let left = w.proposals().unwrap().remove(0).id;
    let owner = Actor::Person(PersonId::new("benni"));
    let approved = w.approve(&owner, &Permission::Owner, &left);
    assert!(matches!(approved, Err(Error::Refused(_))));
    w.deny(&owner, &Permission::Owner, &left).unwrap();
    assert!(w.proposals().unwrap().is_empty());
}

#[test]
fn a_cleanup_on_open_that_failed_is_told_once() {
    let mut w = opened_on_a_full_disk();
    let told = w.tell_not_cleaned().map(|why| format!("{why:?}"));
    assert!(told.is_some_and(|why| why.contains("disk full")));
    assert_eq!(w.tell_not_cleaned(), None);
    let inner = std::mem::take(&mut w.store.inner);
    let mut w = Workspace::open(Flaky {
        inner,
        ..Flaky::default()
    })
    .unwrap();
    assert_eq!(w.tell_not_cleaned(), None);
    assert!(w.proposals().unwrap().is_empty());
}
