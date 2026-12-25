#![allow(clippy::unwrap_used)]

mod common;

use Template::{CanComment, CanEdit, CanManage, CanSuggest, CanView};
use common::*;
use liquid_channel::{COMMANDS, Failure};
use liquid_core::{
    AgentProfileId, Allows, BlockId, Capability, Cell, Created, FieldKind, Grant, GrantState,
    Lister, Mutation, OTHER_AGENTS, Origin, Permission, ProposalId, Purge, RoleId, Sensitive,
    Target, Template, actor_label,
};
use serde_json::{Value, json};

fn call(w: &mut Workspace, command: &str, args: Value) -> Result<Value, Failure> {
    let actor = w.agent_actor(
        "desk",
        "t",
        Some(&AgentProfileId::new("scribe")),
        &mut vec![],
    )?;
    w.cli(actor, command, args).map(|(value, _)| value)
}

#[test]
fn unknown_threads_request_once_and_denial_persists() {
    let mut w = workspace();
    let other = AgentProfileId::new(OTHER_AGENTS);
    for _ in 0..2 {
        assert_eq!(
            w.agent_actor("desk", "t", None, &mut vec![])
                .unwrap_err()
                .code,
            "no_grant"
        );
    }
    let grants = w.agent_grants().unwrap();
    assert_eq!(grants.len(), 1);
    assert_eq!(grants[0].profile, other);
    assert_eq!(grants[0].state, GrantState::Requested);
    assert!(
        w.agent_roles()
            .unwrap()
            .contains(&(other.clone(), CanEdit.id()))
    );
    apply(
        &mut w,
        Mutation::SetAgentRole {
            agent: other.clone(),
            role: CanView.id(),
        },
    )
    .unwrap();
    assert!(w.agent_roles().unwrap().contains(&(other, CanView.id())));
    apply(
        &mut w,
        Mutation::DenyAgentGrant {
            host: "desk".into(),
            thread: "t".into(),
        },
    )
    .unwrap();
    assert_eq!(
        w.agent_actor("desk", "t", None, &mut vec![])
            .unwrap_err()
            .code,
        "denied"
    );
    let grants = w.agent_grants().unwrap();
    assert_eq!(grants.len(), 1);
    assert_eq!(grants[0].state, GrantState::Denied);
}

#[test]
fn only_live_grants_write_within_both_roles_and_the_granted_area() {
    let (mut w, private, budget) = private_page("Budget");
    let expenses = table(&mut w, &budget, "Expenses").0;
    let work = area(&mut w, "Work");
    let plan = page(&mut w, &work, "Plan");
    table(&mut w, &plan, "Office");
    let add = |w: &mut Workspace, name: &str| call(w, "row add", json!({"table":name}));
    allow_grant(&mut w, "t", CanEdit, None, Some(0));
    assert_eq!(add(&mut w, "Expenses").unwrap_err().code, "no_grant");
    for (profile, grant) in [(CanView, CanEdit), (CanEdit, CanView)] {
        set_agent_role(&mut w, profile.id());
        allow_grant(&mut w, "t", grant, None, None);
        assert_eq!(add(&mut w, "Expenses").unwrap_err().code, "denied");
        assert_eq!(
            call(&mut w, "table rows", json!({"table":"Expenses"})).unwrap()["rows"],
            json!([])
        );
    }
    allow_grant(
        &mut w,
        "t",
        CanEdit,
        Some(private.clone()),
        Some(4_102_444_800_000),
    );
    let before = w.agent_grants().unwrap();
    assert_eq!(before.len(), 1);
    assert_eq!(before[0].profile, AgentProfileId::new("scribe"));
    assert_eq!(before[0].state, GrantState::Allowed);
    assert_eq!(before[0].area.as_ref(), Some(&private));
    assert_eq!(before[0].role, Some(CanEdit.id()));
    assert_eq!(before[0].expires, Some(4_102_444_800_000));
    assert_eq!(
        w.agent_actor("desk", "t", None, &mut vec![])
            .unwrap_err()
            .code,
        "not_allowed"
    );
    assert_eq!(w.agent_grants().unwrap(), before);
    let pages = call(&mut w, "pages", json!({})).unwrap()["pages"].take();
    assert_eq!(pages.as_array().unwrap().len(), 1);
    assert_eq!(pages[0]["title"], "Budget");
    assert_eq!(add(&mut w, "Office").unwrap_err().code, "not_found");
    assert!(add(&mut w, "Expenses").unwrap()["row"].is_string());
    assert_eq!(w.rows(&expenses, &all()).unwrap().rows.len(), 1);
    let newest = w.history(None, 1).unwrap().remove(0);
    assert_eq!(actor_label(&newest.actor), "scribe for benni");
    assert_eq!(newest.origin, Origin::Cli);
    assert!(
        matches!(newest.permission,Permission::Agent{role,area:Some(area),..} if role == CanEdit.id() && area == private)
    );
}

#[test]
fn an_agent_does_what_the_lesser_of_its_role_and_the_grants_role_allows() {
    let (mut w, _, budget) = private_page("Budget");
    let expenses = table(&mut w, &budget, "Expenses").0;
    let ordered = [CanView, CanComment, CanSuggest, CanEdit, CanManage];
    for (own, profile) in ordered.into_iter().enumerate() {
        set_agent_role(&mut w, profile.id());
        for (given, grant) in ordered.into_iter().enumerate() {
            allow_grant(&mut w, "t", grant, None, None);
            let before = w.rows(&expenses, &all()).unwrap().rows.len();
            let added = call(&mut w, "row add", json!({"table": "Expenses"}));
            let grew = w.rows(&expenses, &all()).unwrap().rows.len() - before;
            let told = match added {
                Err(failure) => failure.code,
                Ok(added) if added["proposal"].is_string() => "proposal".into(),
                Ok(_) => "applied".into(),
            };
            let expected = match own.min(given) {
                0 | 1 => ("denied", 0),
                2 => ("proposal", 0),
                _ => ("applied", 1),
            };
            assert_eq!((told.as_str(), grew), expected, "{profile:?}, {grant:?}");
        }
    }
}

#[test]
fn every_built_in_role_is_listed_once_under_its_own_id() {
    let (mut w, _, _) = private_page("Budget");
    let listed: Vec<_> = w
        .roles()
        .unwrap()
        .into_iter()
        .map(|role| (role.id, role.template))
        .collect();
    let known = [CanManage, CanEdit, CanSuggest, CanComment, CanView];
    assert_eq!(
        listed,
        known.map(|template| (template.id(), Some(template)))
    );
    let ids: std::collections::HashSet<_> = listed.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(ids.len(), known.len());
}

#[test]
fn a_thread_is_offered_only_roles_that_do_not_exceed_its_agents_own() {
    let (mut w, lisbon, budget) = private_page("Budget");
    let expenses = table(&mut w, &budget, "Expenses").0;
    let porto = area(&mut w, "Porto");
    let grant = |target: Target, capability: Capability| Grant {
        target,
        allows: Allows {
            read: true,
            propose: capability == Capability::Propose,
            apply: capability == Capability::Apply,
            ..Allows::default()
        },
    };
    let held = |w: &mut Workspace, grants| role(w, grants, Sensitive::ALL.into());
    let edits = held(
        &mut w,
        vec![grant(Target::Area(lisbon.clone()), Capability::Apply)],
    );
    let suggests = held(
        &mut w,
        vec![grant(Target::Area(lisbon.clone()), Capability::Propose)],
    );
    let one = held(
        &mut w,
        vec![grant(Target::Table(expenses.clone()), Capability::Apply)],
    );
    let elsewhere = held(&mut w, vec![grant(Target::Area(porto), Capability::Read)]);
    let free = role(
        &mut w,
        vec![grant(Target::Area(lisbon), Capability::Apply)],
        vec![],
    );
    let [manage, edit, suggest, comment, view] =
        [CanManage, CanEdit, CanSuggest, CanComment, CanView].map(|template| template.id());
    let narrow = [&edits, &suggests, &one, &elsewhere, &free];
    let mut offered = |own: &RoleId| {
        set_agent_role(&mut w, own.clone());
        w.roles_within(&AgentProfileId::new("scribe")).unwrap()
    };
    let every: Vec<_> = [&manage, &edit, &suggest, &comment, &view]
        .into_iter()
        .chain(narrow)
        .collect();
    assert_eq!(offered(&manage).iter().collect::<Vec<_>>(), every);
    assert_eq!(
        offered(&edit),
        [
            &edit, &suggest, &comment, &view, &edits, &suggests, &one, &elsewhere
        ]
        .map(Clone::clone)
    );
    assert_eq!(
        offered(&suggest),
        [&suggest, &comment, &view, &suggests, &elsewhere].map(Clone::clone)
    );
    assert_eq!(offered(&view), [&view, &elsewhere].map(Clone::clone));
    assert_eq!(offered(&edits), [&edits, &suggests, &one].map(Clone::clone));
    assert_eq!(offered(&suggests), std::slice::from_ref(&suggests));
    assert_eq!(offered(&one), std::slice::from_ref(&one));
    assert_eq!(offered(&elsewhere), std::slice::from_ref(&elsewhere));
    apply(
        &mut w,
        Mutation::ProtectTable {
            table: expenses,
            roles: vec![one.clone()],
        },
    )
    .unwrap();
    set_agent_role(&mut w, edits.clone());
    let offered = w.roles_within(&AgentProfileId::new("scribe")).unwrap();
    assert_eq!(offered, [edits, suggests]);
}

#[test]
fn an_agent_that_can_suggest_proposes_filled_rows_and_pages() {
    let (mut w, area, budget) = private_page("Budget");
    let expenses = table(&mut w, &budget, "Expenses").0;
    field(&mut w, &expenses, "Cost", FieldKind::Number);
    allow_grant(&mut w, "t", CanSuggest, None, None);
    let row = json!({"table": "Expenses", "set": ["Cost=5"]});
    let proposed = [
        ("row add", row, "5"),
        ("page new", json!({"title": "Trips"}), "Trips"),
    ]
    .map(|(command, args, after)| {
        let told = call(&mut w, command, args).unwrap();
        (told["proposal"].as_str().unwrap().to_owned(), after)
    });
    assert!(w.rows(&expenses, &all()).unwrap().rows.is_empty());
    assert_eq!(w.pages(&area).unwrap().len(), 1);
    for (id, after) in proposed {
        let id = ProposalId::parse(&id).unwrap();
        let changes = w.proposed_changes(&id).unwrap().changes;
        let shown: Vec<_> = changes
            .iter()
            .map(|change| (change.before.as_deref(), change.after.as_deref()))
            .collect();
        assert_eq!(shown, [(None, Some(after))]);
        w.approve(&owner(), &Permission::Owner, &id).unwrap();
    }
    let rows = w.rows(&expenses, &all()).unwrap().rows;
    assert_eq!(rows.len(), 1);
    assert!(
        rows[0]
            .cells
            .iter()
            .any(|(_, cell)| *cell == Cell::Number(5.0))
    );
    let mut titles: Vec<_> = w
        .pages(&area)
        .unwrap()
        .into_iter()
        .map(|page| page.title)
        .collect();
    titles.sort();
    assert_eq!(titles, ["Budget", "Trips"]);
}

#[test]
fn cli_dispatches_listed_commands_except_those_of_the_channel_and_excludes_history_changes() {
    let (mut w, _, _) = private_page("Budget");
    allow_grant(&mut w, "t", CanManage, None, None);
    let mut unknown =
        |name| call(&mut w, name, json!({})).is_err_and(|e| e.code == "unknown_command");
    for command in COMMANDS {
        if !["page import", "table import", "app render"].contains(&command.name) {
            assert!(!unknown(command.name), "{}", command.name);
        }
    }
    for name in [
        "undo",
        "redo",
        "revert",
        "restore",
        "purge",
        "page restore",
        "history undo",
        "app apply",
        "app restore",
        "app draft apply",
    ] {
        assert!(unknown(name), "{name}");
    }
}

#[test]
fn ending_missing_threads_preserves_newer_live_and_time_limited_grants() {
    let mut w = workspace();
    for (thread, expires) in [("gone", None), ("live", None), ("timed", Some(i64::MAX))] {
        allow_grant(&mut w, thread, CanEdit, None, expires);
    }
    assert!(
        w.end_ended_agent_grants(0, Lister::Here("desk"), &[])
            .unwrap()
            .is_empty()
    );
    let live = ["live".into()];
    assert_eq!(
        w.end_ended_agent_grants(i64::MAX, Lister::Here("desk"), &live)
            .unwrap(),
        ["gone"]
    );
    assert!(
        w.end_ended_agent_grants(i64::MAX, Lister::Here("desk"), &live)
            .unwrap()
            .is_empty()
    );
    for grant in w.agent_grants().unwrap() {
        assert_eq!(
            grant.state,
            if grant.thread == "gone" {
                GrantState::Revoked
            } else {
                GrantState::Allowed
            }
        );
    }
}

#[test]
fn a_grant_counts_only_on_the_agent_host_it_was_given_on() {
    let mut w = workspace();
    let scribe = AgentProfileId::new("scribe");
    allow_grant(&mut w, "t", CanEdit, None, None);
    let mut ask = |host| w.agent_actor(host, "t", Some(&scribe), &mut vec![]);
    let asked = ask("desk").unwrap();
    assert!(matches!(&asked, liquid_core::Actor::Agent { host, .. } if host == "desk"));
    assert_eq!(ask("laptop").unwrap_err().code, "no_grant");

    let grants = w.agent_grants().unwrap();
    let known: Vec<_> = grants
        .iter()
        .map(|grant| (grant.host.as_str(), grant.thread.as_str(), grant.state))
        .collect();
    assert_eq!(
        known,
        [
            ("desk", "t", GrantState::Allowed),
            ("laptop", "t", GrantState::Requested),
        ]
    );
    assert!(
        w.end_ended_agent_grants(i64::MAX, Lister::Here("laptop"), &[])
            .unwrap()
            .is_empty(),
        "a listing of one host ends no grant of another"
    );
    apply(
        &mut w,
        Mutation::DenyAgentGrant {
            host: "laptop".into(),
            thread: "t".into(),
        },
    )
    .unwrap();
    let mut ask = |host| w.agent_actor(host, "t", Some(&scribe), &mut vec![]);
    assert_eq!(ask("laptop").unwrap_err().code, "denied");
    assert!(ask("desk").is_ok());
}

#[test]
fn grants_from_before_hosts_were_recorded_leave_on_open_and_are_asked_again() {
    let mut w = workspace();
    let scribe = AgentProfileId::new("scribe");
    allow_grant(&mut w, "known", CanEdit, None, None);
    for thread in ["allowed", "denied"] {
        apply(
            &mut w,
            Mutation::AllowAgentGrant {
                host: String::new(),
                thread: thread.into(),
                profile: scribe.clone(),
                role: CanEdit.id(),
                area: None,
                expires: None,
            },
        )
        .unwrap();
    }
    apply(
        &mut w,
        Mutation::DenyAgentGrant {
            host: String::new(),
            thread: "denied".into(),
        },
    )
    .unwrap();
    let refused = w.agent_actor("", "allowed", Some(&scribe), &mut vec![]);
    assert_eq!(refused.unwrap_err().code, "no_grant");
    let mut w = Workspace::open(w.into_store()).unwrap();
    let grants = w.agent_grants().unwrap();
    let kept: Vec<_> = grants.iter().map(|grant| grant.thread.as_str()).collect();
    assert_eq!(kept, ["known"]);
    for thread in ["allowed", "denied"] {
        let refused = w.agent_actor("desk", thread, Some(&scribe), &mut vec![]);
        assert_eq!(refused.unwrap_err().code, "no_grant", "{thread}");
    }
}

#[test]
fn hosts_and_threads_that_read_alike_when_joined_have_their_own_grants() {
    let mut w = workspace();
    let scribe = AgentProfileId::new("scribe");
    let pairs = [("team", "desk/t"), ("team/desk", "t")];
    let change = |(host, thread): (&str, &str), allow| {
        let (host, thread) = (host.to_owned(), thread.to_owned());
        if allow {
            Mutation::AllowAgentGrant {
                host,
                thread,
                profile: AgentProfileId::new("scribe"),
                role: CanEdit.id(),
                area: None,
                expires: None,
            }
        } else {
            Mutation::RevokeAgentGrant { host, thread }
        }
    };
    let ask = |w: &mut Workspace, (host, thread): (&str, &str)| {
        w.agent_actor(host, thread, Some(&scribe), &mut vec![])
            .map(|_| ())
            .map_err(|refused| refused.code)
    };
    apply(&mut w, change(pairs[0], true)).unwrap();
    assert_eq!(ask(&mut w, pairs[1]), Err("no_grant".into()));
    apply(&mut w, change(pairs[1], true)).unwrap();
    apply(&mut w, change(pairs[0], false)).unwrap();
    assert_eq!(ask(&mut w, pairs[0]), Err("no_grant".into()));
    assert_eq!(ask(&mut w, pairs[1]), Ok(()));
}

#[test]
fn a_listing_of_one_host_ends_only_its_own_grant_of_a_shared_thread_id() {
    let mut w = workspace();
    for host in ["desk", "laptop"] {
        let allow = Mutation::AllowAgentGrant {
            host: host.into(),
            thread: "t".into(),
            profile: AgentProfileId::new("scribe"),
            role: CanEdit.id(),
            area: None,
            expires: None,
        };
        apply(&mut w, allow).unwrap();
    }
    let ended = w
        .end_ended_agent_grants(i64::MAX, Lister::Here("laptop"), &[])
        .unwrap();
    assert_eq!(ended, ["t"]);
    let grants = w.agent_grants().unwrap();
    let states: Vec<_> = grants
        .iter()
        .map(|grant| (grant.host.as_str(), grant.state))
        .collect();
    let expected = [
        ("desk", GrantState::Allowed),
        ("laptop", GrantState::Revoked),
    ];
    assert_eq!(states, expected);
}

#[test]
fn a_thread_is_offered_a_role_that_allows_less_of_the_same_app() {
    let (mut w, _, _) = private_page("Budget");
    let app = BlockId::new().unwrap();
    let elsewhere = BlockId::new().unwrap();
    let held_in = |w: &mut Workspace, app: &BlockId, apply, actions: Option<&[&str]>| {
        let names = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
        let grant = Grant {
            target: Target::App {
                app: app.clone(),
                actions: actions.map(names),
            },
            allows: Allows {
                read: true,
                apply,
                ..Allows::default()
            },
        };
        role(w, vec![grant], Sensitive::ALL.into())
    };
    let held = |w: &mut Workspace, apply, actions| held_in(w, &app, apply, actions);
    let every = held(&mut w, true, None);
    let two = held(&mut w, true, Some(&["add", "rename"]));
    let one = held(&mut w, true, Some(&["add"]));
    let other = held(&mut w, true, Some(&["clear"]));
    let reads = held(&mut w, false, None);
    let same_elsewhere = held_in(&mut w, &elsewhere, true, Some(&["add"]));
    let reads_elsewhere = held_in(&mut w, &elsewhere, false, None);
    for (own, within) in [
        (&every, vec![&every, &two, &one, &other, &reads]),
        (&two, vec![&two, &one, &reads]),
        (&one, vec![&one, &reads]),
        (&other, vec![&other, &reads]),
        (&reads, vec![&reads]),
        (&same_elsewhere, vec![&same_elsewhere, &reads_elsewhere]),
    ] {
        set_agent_role(&mut w, own.clone());
        let offered = w.roles_within(&AgentProfileId::new("scribe")).unwrap();
        assert_eq!(offered.iter().collect::<Vec<_>>(), within);
    }
}

#[test]
fn looking_whether_a_thread_is_known_asks_the_person_nothing() {
    let mut w = workspace();
    let scribe = AgentProfileId::new("scribe");
    let known = |w: &mut Workspace| w.known_agent("desk", "t", Some(&scribe));
    assert_eq!(known(&mut w).unwrap_err().code, "no_grant");
    assert!(w.agent_grants().unwrap().is_empty());
    allow_grant(&mut w, "t", CanView, None, None);
    assert!(known(&mut w).is_ok());
}

#[test]
fn a_thread_learns_what_became_of_its_own_proposal_and_of_no_other() {
    let (mut w, private, _) = private_page("Budget");
    let scribe = AgentProfileId::new("scribe");
    for thread in ["t", "u"] {
        allow_grant(&mut w, thread, CanManage, None, None);
    }
    let ask = |w: &mut Workspace, thread: &str, command: &str, args: Value| {
        let actor = w.agent_actor("desk", thread, Some(&scribe), &mut vec![])?;
        w.cli(actor, command, args).map(|(value, _)| value)
    };
    let mut proposed = |thread: &str, title: &str| {
        let page = page(&mut w, &private, title);
        let delete = Mutation::DeletePage { page: page.clone() };
        let actor = w.agent_actor("desk", thread, Some(&scribe), &mut vec![]);
        let request = liquid_core::Request {
            actor: actor.unwrap(),
            origin: Origin::Cli,
            mutation: delete,
        };
        let Some(Created::Proposal(proposal)) = w.apply(request).unwrap().created else {
            panic!("a Proposal")
        };
        (proposal, page)
    };
    let (allowed, _) = proposed("t", "Porto");
    let (denied, _) = proposed("t", "Faro");
    let (withdrawn, gone) = proposed("t", "Lagos");
    let (open, _) = proposed("t", "Evora");
    let (another, _) = proposed("u", "Braga");
    let state = |w: &mut Workspace, thread: &str, id: &ProposalId| {
        let told = ask(w, thread, "proposals", json!({"wait": id.to_string()}))?;
        assert_eq!(told["proposal"], id.to_string());
        assert_eq!(told.as_object().unwrap().len(), 2, "{told}");
        Ok::<_, Failure>(told["state"].as_str().unwrap().to_owned())
    };
    let own = [&allowed, &denied, &withdrawn, &open];
    for id in own {
        assert_eq!(state(&mut w, "t", id).unwrap(), "waiting");
    }
    w.approve(&owner(), &Permission::Owner, &another).unwrap();
    for id in own {
        assert_eq!(state(&mut w, "t", id).unwrap(), "waiting");
    }
    w.approve(&owner(), &Permission::Owner, &allowed).unwrap();
    w.deny(&owner(), &Permission::Owner, &denied).unwrap();
    apply(&mut w, Mutation::DeletePage { page: gone.clone() }).unwrap();
    assert_eq!(state(&mut w, "t", &withdrawn).unwrap(), "waiting");
    w.purge(&owner(), &Purge::Page(gone)).unwrap();

    let mut w = Workspace::open(w.into_store()).unwrap();
    let ends = ["allowed", "denied", "withdrawn", "waiting"];
    for (id, end) in own.into_iter().zip(ends) {
        assert_eq!(state(&mut w, "t", id).unwrap(), end);
    }
    assert_eq!(state(&mut w, "u", &another).unwrap(), "allowed");
    let unknown = ask(&mut w, "u", "proposals", json!({"wait": "nothing"})).unwrap_err();
    assert_eq!(unknown.code, "not_found");
    for id in own {
        assert_eq!(state(&mut w, "u", id).unwrap_err(), unknown);
    }
    let listed = ask(&mut w, "t", "proposals", json!({"wait": null})).unwrap();
    assert_eq!(listed.as_array().unwrap().len(), 1);
    w.undo(&owner()).unwrap();
    assert_eq!(state(&mut w, "t", &allowed).unwrap(), "waiting");
    w.deny(&owner(), &Permission::Owner, &allowed).unwrap();
    assert_eq!(state(&mut w, "t", &allowed).unwrap(), "denied");
}
