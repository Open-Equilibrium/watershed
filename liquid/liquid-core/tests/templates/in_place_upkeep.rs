use super::apps::{HABITS, PLAIN, app_on, show_app, with};
use super::brought_templates::{as_template, page};
use super::in_place::{asks, makes_below, merged, own_automation, state};
use super::*;
use liquid_core::{
    AgentProfileId, Capability, Document, FieldId, JoinedRow, Origin, Permission, Place, Request,
    Step, Template as Access,
};
use serde_json::json;

fn joins(template: &PageId, with: Copied) -> Mutation {
    SetTemplateTables {
        page: template.clone(),
        with,
    }
}

fn registered(w: &mut Workspace) -> Vec<(BlockId, PageId)> {
    let apps = w.apps().unwrap().into_iter();
    apps.map(|app| (app.id, app.page)).collect()
}

fn sorted<T: Ord>(mut known: Vec<T>) -> Vec<T> {
    known.sort();
    known
}

#[test]
fn an_app_whose_copy_joins_is_listed_where_it_is_still_shown() {
    let (mut w, here, _) = app_workspace();
    let draft = page(&mut w, &here, None, "Draft");
    let template = as_template(&mut w, &draft, copied(&[], true));
    let (app, _) = create_app(&mut w, &template, PLAIN);
    let elsewhere = page(&mut w, &here, None, "Elsewhere");
    show_app(&mut w, &elsewhere, &app);
    assert_eq!(registered(&mut w), [(app.clone(), template.clone())]);
    let changed = apply(&mut w, joins(&template, with(&app, true))).unwrap();
    let copy = app_on(&mut w, &template);
    let expected = sorted(vec![(app.clone(), elsewhere), (copy, template.clone())]);
    assert_eq!(sorted(registered(&mut w)), expected);
    w.revert(&owner(), &[changed.action]).unwrap();
    assert_eq!(registered(&mut w), [(app, template)]);
}

#[test]
fn an_app_shown_only_where_its_copy_joins_goes_with_its_tables() {
    let (mut w, here, start) = app_workspace();
    let (app, _) = create_app(&mut w, &start, HABITS);
    let habits = table_id(&mut w, "Habits");
    common::row(&mut w, &habits);
    let template = as_template(&mut w, &start, copied(&[], true));
    apply(&mut w, DeletePage { page: start }).unwrap();
    assert_eq!(registered(&mut w), [(app.clone(), template.clone())]);
    let below = page(&mut w, &here, Some(&template), "Below");
    show_app(&mut w, &below, &app);
    let tables = |w: &mut Workspace| {
        let tables = w.every_table().unwrap().into_iter();
        let mut tables: Vec<_> = tables.map(|table| table.id).collect();
        tables.retain(|id| w.database(id).unwrap().is_some());
        tables
    };
    assert_eq!(tables(&mut w), std::slice::from_ref(&habits));
    let changed = apply(&mut w, joins(&template, with(&app, true))).unwrap();
    let copy = app_on(&mut w, &template);
    assert_ne!(copy, app);
    assert_eq!(app_on(&mut w, &below), copy);
    assert_eq!(registered(&mut w), [(copy, template.clone())]);
    let own = tables(&mut w);
    assert_eq!(own.len(), 1);
    assert_ne!(own[0], habits);
    w.revert(&owner(), &[changed.action]).unwrap();
    assert_eq!(registered(&mut w), [(app, template)]);
    assert_eq!(tables(&mut w), [habits]);
}

#[test]
fn an_app_that_would_go_for_an_agent_waits_for_approval() {
    let (mut w, here, start) = app_workspace();
    let (app, _) = create_app(&mut w, &start, HABITS);
    let template = as_template(&mut w, &start, copied(&[], true));
    let agent = scribe(&mut w, Access::CanEdit);
    let ask = |w: &mut Workspace| {
        let request = Request {
            actor: agent.clone(),
            origin: Origin::Ui,
            mutation: joins(&template, with(&app, true)),
        };
        w.apply(request).unwrap()
    };
    let done = ask(&mut w);
    assert_eq!(done.created, None);
    assert_ne!(app_on(&mut w, &template), app);
    w.revert(&owner(), &[done.action]).unwrap();
    apply(&mut w, DeletePage { page: start }).unwrap();
    let below = page(&mut w, &here, Some(&template), "Below");
    show_app(&mut w, &below, &app);
    let asked = ask(&mut w);
    let Some(Created::Proposal(proposal)) = asked.created else {
        panic!("a Proposal, not {asked:?}");
    };
    assert_eq!(registered(&mut w), [(app, template.clone())]);
    w.approve(&owner(), &Permission::Owner, &proposal).unwrap();
    let copy = app_on(&mut w, &template);
    assert_eq!(registered(&mut w), [(copy, template)]);
}

#[test]
fn an_app_two_devices_took_off_its_pages_hinders_no_list_of_apps() {
    let (mut w, here, first) = app_workspace();
    let (gone, _) = create_app(&mut w, &first, PLAIN);
    let second = page(&mut w, &here, None, "Second");
    show_app(&mut w, &second, &gone);
    let (kept, _) = create_app(&mut w, &second, PLAIN);
    let store = w.into_store();
    let [mut desk, mut laptop] =
        [store.clone(), store].map(|store| Workspace::open(store).unwrap());
    for (w, page) in [(&mut desk, &first), (&mut laptop, &second)] {
        let views = w.views(page, 0, usize::MAX).unwrap().into_iter();
        let mut views = views.filter(|view| view.block == gone);
        let view = views.next().unwrap().id;
        let page = page.clone();
        apply(w, RemoveView { page, view }).unwrap();
    }
    let documents = [
        Document::Workspace,
        Document::Page(first),
        Document::Page(second.clone()),
        Document::App(gone),
    ];
    let mut w = merged(desk, laptop, &documents);
    let agent = scribe(&mut w, Access::CanEdit);
    let (listed, _) = w.cli(agent, "apps", json!({})).unwrap();
    let ids: Vec<_> = listed.as_array().unwrap().iter().collect();
    assert_eq!(ids.len(), 1);
    assert_eq!(ids[0]["id"], kept.as_str());
}
