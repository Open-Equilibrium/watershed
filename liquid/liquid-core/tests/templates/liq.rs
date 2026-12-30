use super::*;
use liquid_core::{Actor, AgentProfileId, Permission, Template};
use serde_json::{Value, json};

impl Board {
    fn liq(&mut self, actor: &Actor, command: &str, args: Value) -> Result<Value, String> {
        let answer = self.w.cli(actor.clone(), command, args);
        answer
            .map(|(answer, _)| answer)
            .map_err(|failure| failure.code)
    }

    fn titles(&mut self) -> Vec<String> {
        let pages = self.w.pages(&self.area).unwrap().into_iter();
        pages.map(|page| page.title).collect()
    }
}

fn listed<'a>(templates: &'a Value, key: &str, is: &str) -> Option<&'a Value> {
    let mut templates = templates.as_array().unwrap().iter();
    templates.find(|template| template[key] == is)
}

#[test]
fn liq_lists_the_templates_and_makes_a_titled_page_from_one() {
    let mut b = Board::new();
    let scribe = scribe(&mut b.w, Template::CanEdit);
    let (page, epics) = (b.page.clone(), b.epics.clone());
    show(&mut b.w, &page, &epics);
    b.share(&[&epics]);
    let own = b.save();
    let templates = b.liq(&scribe, "templates", json!({})).unwrap();
    let crm = listed(&templates, "title", "CRM").unwrap();
    assert_eq!((&crm["area"], &crm["shares"]), (&json!(null), &json!([])));
    assert!(
        crm["about"]
            .as_str()
            .unwrap()
            .starts_with("Follow each deal")
    );
    let (tables, automations) = (&crm["tables"], &crm["automations"]);
    assert_eq!(
        tables,
        &json!(["Deals", "Companies", "People", "Handovers"])
    );
    assert_eq!(
        automations,
        &json!(["Start a deal", "Hand over a won deal"])
    );
    let mine = listed(&templates, "id", own.as_str()).unwrap();
    assert_eq!(mine["area"], b.area.as_str());
    assert_eq!(
        (&mine["tables"], &mine["shares"]),
        (&json!(["Tickets"]), &json!(["Epics"]))
    );

    let before = b.w.history(None, 100).unwrap().len();
    let new = |title: &str, template: &str| json!({"title": title, "template": template});
    let made = b.liq(&scribe, "page new", new("Epics of May", own.as_str()));
    let made = made.unwrap();
    assert!(made["action"].is_string());
    let pages = b.w.pages(&b.area).unwrap();
    let page = pages.iter().find(|page| page.title == "Epics of May");
    assert_eq!(made["page"], page.unwrap().id.as_str());
    let history = b.w.history(None, 100).unwrap();
    assert_eq!(history.len(), before + 1);

    let made = b
        .liq(&scribe, "page new", new("Sales 2027", "CRM"))
        .unwrap();
    assert!(made["proposal"].is_string(), "{made}");
    assert!(!b.titles().contains(&"Sales 2027".into()));
    let proposal = b.w.proposals().unwrap().remove(0);
    let from = proposal.template().unwrap();
    assert_eq!((from.title, from.parent), (Some("Sales 2027"), None));
    assert!(
        proposal
            .description
            .starts_with("Created the Page “Sales 2027” from “CRM”; Tables: “Deals”"),
        "{}",
        proposal.description
    );
    b.w.approve(&owner(), &Permission::Owner, &proposal.id)
        .unwrap();
    assert!(b.titles().contains(&"Sales 2027".into()));
    let on = b.w.automations().unwrap();
    assert!(on.iter().all(|automation| !automation.on));

    let unknown = b.liq(&scribe, "page new", new("Plans", "Roadmap"));
    assert_eq!(unknown.unwrap_err(), "not_found");
    let untitled = b.liq(&scribe, "page new", json!({"template": "CRM"}));
    assert_eq!(untitled.unwrap_err(), "usage");
    let crm = crm["id"].as_str().unwrap();
    let remove = SetTemplateRemoved {
        template: PageId::parse(crm).unwrap(),
        removed: true,
    };
    apply(&mut b.w, remove).unwrap();
    let templates = b.liq(&scribe, "templates", json!({})).unwrap();
    assert!(listed(&templates, "title", "CRM").is_none());
    let removed = b.liq(&scribe, "page new", new("Sales", crm));
    assert_eq!(removed.unwrap_err(), "not_found");
}

#[test]
fn liq_names_no_template_that_shows_what_the_agent_may_not_read() {
    let mut b = Board::new();
    let elsewhere = area(&mut b.w, "Sales");
    let customers = table_in_area(&mut b.w, &elsewhere, "Customers");
    apply(
        &mut b.w,
        AddTableView {
            page: b.page.clone(),
            after: None,
            table: customers.clone(),
            title: String::new(),
            tabs: Vec::new(),
        },
    )
    .unwrap();
    b.share(&[&customers]);
    let shares = b.save();
    let here = b.area.clone();
    allow_grant(&mut b.w, "t", Template::CanEdit, Some(here), None);
    let profile = AgentProfileId::new("scribe");
    let scribe = b.w.agent_actor("desk", "t", Some(&profile), &mut vec![]);
    let scribe = scribe.unwrap();
    let templates = b.liq(&scribe, "templates", json!({})).unwrap();
    assert!(listed(&templates, "id", shares.as_str()).is_none());
    assert!(listed(&templates, "title", "Ticket board").is_some());
    let new = json!({"title": "Mine", "template": shares.as_str()});
    let refused = b.liq(&scribe, "page new", new).unwrap_err();
    assert_eq!(refused, "not_found");
}

#[test]
fn liq_sets_names_and_clears_the_page_template_of_a_table() {
    let mut b = Board::new();
    b.share_all();
    let shown = b.save();
    let scribe = scribe(&mut b.w, Template::CanEdit);
    let table = b.tickets.to_string();
    let read = |b: &mut Board, by: &Actor| {
        let read = b.liq(by, "table read", json!({"table": table})).unwrap();
        read["page_template"].clone()
    };
    let set = |args: Value| {
        let mut all = json!({"table": table});
        all.as_object_mut()
            .unwrap()
            .extend(args.as_object().unwrap().clone());
        all
    };
    assert_eq!(read(&mut b, &scribe), Value::Null);
    for wrong in [json!({}), json!({"template": shown.as_str(), "none": true})] {
        let refused = b.liq(&scribe, "table template", set(wrong));
        assert_eq!(refused.unwrap_err(), "usage");
    }
    let unknown = b.liq(&scribe, "table template", set(json!({"template": "Nope"})));
    assert_eq!(unknown.unwrap_err(), "not_found");

    let given = set(json!({"template": shown.as_str()}));
    let made = b.liq(&scribe, "table template", given.clone()).unwrap();
    if made["proposal"].is_string() {
        let proposal = b.w.proposals().unwrap().remove(0).id;
        b.w.approve(&owner(), &Permission::Owner, &proposal)
            .unwrap();
    }
    let named = json!({"id": shown.as_str(), "title": "Ticket board"});
    assert_eq!(read(&mut b, &scribe), named);
    let again = b.liq(&scribe, "table template", given);
    assert_eq!(again.unwrap_err(), "no_change");

    let cleared = b.liq(&owner(), "table template", set(json!({"none": true})));
    assert!(cleared.unwrap()["action"].is_string());
    assert_eq!(read(&mut b, &scribe), Value::Null);
}

#[test]
fn a_proposed_page_names_the_page_it_goes_under_and_the_template_it_joins() {
    let mut b = Board::new();
    let plans = common::page(&mut b.w, &b.area, "Plans");
    let own = b.save();
    let area = b.area.clone();
    let within = page_of(created(
        &mut b.w,
        CreatePage {
            table: None,
            id: None,
            area,
            parent: Some(own),
            title: "Ideas".into(),
        },
    ));
    let scribe = scribe(&mut b.w, Template::CanManage);
    for (parent, title, joins, told) in [
        (&plans, "Plans", None, ""),
        (
            &within,
            "Ideas",
            Some("Ticket board"),
            "; it becomes part of the template “Ticket board”",
        ),
    ] {
        let new = json!({"title": "Q1", "template": "CRM", "under": parent.as_str()});
        b.liq(&scribe, "page new", new).unwrap();
        let proposal = b.w.proposals().unwrap().pop().unwrap();
        let start = format!("Created the Page “Q1” from “CRM” under “{title}”{told}; Tables: ");
        assert!(
            proposal.description.starts_with(&start),
            "{}",
            proposal.description
        );
        let under = b.w.proposed_under(&proposal).unwrap().unwrap();
        assert_eq!(under.title, title);
        assert_eq!(under.template.as_deref(), joins);
    }
}
