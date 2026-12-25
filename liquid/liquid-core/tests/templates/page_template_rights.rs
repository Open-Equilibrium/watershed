use super::brought_templates::{as_template, page};
use super::page_template::{Customers, sets};
use super::*;
use liquid_core::{
    Actor, AgentProfileId, Allows, CommentId, EntryQuery, Grant, Origin, Permission, ProposalId,
    Purge, Request, Target,
};
use serde_json::{Value, json};

pub(super) fn asks(w: &mut Workspace, agent: &Actor, mutation: Mutation) -> Result<Applied, Error> {
    w.apply(Request {
        actor: agent.clone(),
        origin: Origin::Cli,
        mutation,
    })
}

impl Customers {
    pub(super) fn agent(&mut self, targets: Vec<(Target, Allows)>) -> Actor {
        let grants = targets.into_iter();
        let grants = grants.map(|(target, allows)| Grant { target, allows });
        let role = role(&mut self.w, grants.collect(), Vec::new());
        allow_role(&mut self.w, role);
        let profile = AgentProfileId::new("scribe");
        let agent = self.w.agent_actor("desk", "t", Some(&profile), &mut vec![]);
        agent.unwrap()
    }

    pub(super) fn liq(
        &mut self,
        agent: &Actor,
        command: &str,
        args: Value,
    ) -> Result<Value, String> {
        let answer = self.w.cli(agent.clone(), command, args);
        let answer = answer.map(|(answer, _)| answer);
        answer.map_err(|failure| failure.code)
    }

    pub(super) fn hides_its_template(&mut self) -> PageId {
        let secret = area(&mut self.w, "Secret");
        let draft = page(&mut self.w, &secret, None, "Hidden plan");
        let (block, _) = section(&mut self.w, &draft, None, "Raise the price ");
        let edits = vec![SectionEdit::Value {
            at: 17,
            formula: "1 + 1".into(),
        }];
        let value = EditSection {
            page: draft.clone(),
            block,
            edits,
        };
        apply(&mut self.w, value).unwrap();
        chart_block(&mut self.w, &draft);
        as_template(&mut self.w, &draft, Copied::default())
    }

    pub(super) fn with_hidden_template() -> Self {
        let mut c = Self::new();
        c.template = c.hides_its_template();
        apply(&mut c.w, sets(&c.table, Some(&c.template))).unwrap();
        c
    }
}

#[test]
fn the_first_write_of_an_agent_is_its_own_words_only() {
    let mut c = Customers::new();
    let agent = c.agent(vec![(Target::Area(c.area.clone()), EDIT)]);
    let add = c.adds("Called on Monday");
    let done = asks(&mut c.w, &agent, add).unwrap();
    let Some(Created::Block { block, .. }) = done.created else {
        panic!("a Block, not {done:?}");
    };
    let page = c.page();
    let marks = c.w.review_marks(&page).unwrap();
    assert_eq!(marks.blocks, [(block, done.action.clone())]);
    assert_eq!(marks.created, None);
    assert_eq!(c.w.to_review().unwrap().len(), 1);
    let told = |c: &mut Customers, action| {
        let query = EntryQuery {
            page: Some(c.page()),
            actor: None,
            origin: None,
            before: None,
            block: None,
            agents: false,
            to_review: false,
            limit: 10,
        };
        let entries = c.w.entries(&query).unwrap().entries.into_iter();
        let titles: Vec<_> = entries.map(|entry| entry.title).collect();
        (titles, c.w.changes(&[action]).unwrap().len())
    };
    let on_template = told(&mut c, done.action);
    let table = c.table.clone();
    apply(&mut c.w, sets(&table, None)).unwrap();
    c.row = common::row(&mut c.w, &table);
    let add = c.adds("Called on Monday");
    let done = asks(&mut c.w, &agent, add).unwrap();
    assert_eq!(on_template, told(&mut c, done.action));
}

#[test]
fn a_proposal_for_a_page_nobody_has_written_on_stores_nothing_until_approved() {
    let mut c = Customers::new();
    let agent = c.agent(vec![(Target::Area(c.area.clone()), SUGGEST)]);
    let add = c.adds("Called on Monday");
    let asked = asks(&mut c.w, &agent, add).unwrap();
    let Some(Created::Proposal(proposal)) = asked.created else {
        panic!("a Proposal, not {asked:?}");
    };
    assert_eq!(c.texts(), ["# Contact", "Who calls them"]);
    assert!(!c.stored() && !c.written());
    c.change_template("Who writes to them");
    c.w.approve(&owner(), &Permission::Owner, &proposal)
        .unwrap();
    let all = ["# Contact", "Who writes to them", "Called on Monday"];
    assert_eq!(c.texts(), all);
    assert!(c.stored() && c.written());
}

#[test]
fn a_page_whose_template_a_role_may_not_read_is_empty_for_it() {
    let mut c = Customers::with_hidden_template();
    let agent = c.agent(vec![(Target::Area(c.area.clone()), EDIT)]);
    let row = c.row.clone();
    let read = c.liq(&agent, "page read", json!({"page": row.as_str()}));
    let read = read.unwrap();
    let told = read.to_string();
    assert!(!told.contains("price") && !told.contains("plan"), "{told}");
    assert_eq!(read["charts"], json!([]));
    assert_eq!(
        read["note"],
        "This Page shows the Page template of \u{201c}Customers\u{201d}, which this Role may not read."
    );
    let named = json!({"page": row.as_str(), "chart": "x"});
    let code = c.liq(&agent, "chart read", named).unwrap_err();
    assert_eq!(code, "not_found");

    let add = c.adds("Called on Monday");
    let refused = asks(&mut c.w, &agent, add).unwrap_err();
    assert_eq!(
        refused,
        Error::Refused(
            "This Page shows the Page template of \u{201c}Customers\u{201d}, which this Role may not read. Somebody who may read it can write on the Page first, or let this Role read the template."
                .into()
        )
    );
    let source = c.page();
    let view = c.w.views(&source, 0, 1).unwrap()[0].id.clone();
    let area = c.area.clone();
    let own = page(&mut c.w, &area, None, "Own");
    let copy = CopyBlock {
        source,
        view,
        page: own,
        after: None,
    };
    assert!(asks(&mut c.w, &agent, copy).is_err());
    assert!(!c.stored() && !c.written());

    c.write("Called on Tuesday");
    let read = c.liq(&agent, "page read", json!({"page": row.as_str()}));
    let told = read.unwrap().to_string();
    assert!(told.contains("Called on Tuesday"), "{told}");
}

#[test]
fn comments_on_a_page_with_a_hidden_template_still_work() {
    let mut c = Customers::with_hidden_template();
    let agent = c.agent(vec![(
        Target::Area(c.area.clone()),
        Allows {
            comment: true,
            ..EDIT
        },
    )]);
    let row = c.row.clone();
    let said = json!({"row": row.as_str(), "text": "Who calls them?"});
    let said = c.liq(&agent, "comment add", said).unwrap();
    let comment = CommentId::parse(said["comment"].as_str().unwrap()).unwrap();
    let listed = c.liq(&agent, "comment list", json!({"row": row.as_str()}));
    assert!(listed.unwrap().to_string().contains(comment.as_str()));
    assert!(!c.stored() && !c.written());
    let read = json!({"search": "price"});
    let found = c.liq(&agent, "pages", read).unwrap().to_string();
    assert!(!found.contains("price"), "{found}");
}

#[test]
fn a_move_that_would_copy_a_hidden_template_is_refused_before_it_is_proposed() {
    let mut c = Customers::with_hidden_template();
    let agent = c.agent(vec![(Target::Area(c.area.clone()), EDIT)]);
    let (area, customers) = (c.area.clone(), c.table.clone());
    let leads = table_in_area(&mut c.w, &area, "Leads");
    let phone = field(&mut c.w, &leads, "Phone", Kind::Text);
    let (called, plain) = (common::row(&mut c.w, &leads), common::row(&mut c.w, &leads));
    set_cell(&mut c.w, &leads, &called, &phone, Cell::Text("555".into()));
    let moving = |row: &RowId| MoveRows {
        from: leads.clone(),
        rows: vec![row.clone()],
        to: customers.clone(),
        fields: Vec::new(),
        apart: false,
    };
    let refused = asks(&mut c.w, &agent, moving(&called)).unwrap_err();
    assert!(format!("{refused:?}").contains("which this Role may not read"));
    assert_eq!(c.w.rows(&leads, &all()).unwrap().rows.len(), 2);
    let asked = asks(&mut c.w, &agent, moving(&plain)).unwrap();
    assert!(matches!(asked.created, Some(Created::Proposal(_))));
}

#[test]
fn approving_an_agents_write_copies_no_template_it_may_not_read() {
    let mut c = Customers::new();
    let agent = c.agent(vec![(Target::Area(c.area.clone()), SUGGEST)]);
    let mut add = c.adds("Called on Monday");
    if let AddSection { after, .. } = &mut add {
        *after = None;
    }
    let asked = asks(&mut c.w, &agent, add).unwrap();
    let Some(Created::Proposal(proposal)) = asked.created else {
        panic!("a Proposal, not {asked:?}");
    };
    let hidden = c.hides_its_template();
    apply(&mut c.w, sets(&c.table, Some(&hidden))).unwrap();
    let refused = c.w.approve(&owner(), &Permission::Owner, &proposal);
    let refused = format!("{:?}", refused.unwrap_err());
    assert!(
        refused.contains("which this Role may not read"),
        "{refused}"
    );
    assert!(!c.stored() && !c.written());
}

impl Customers {
    fn asks_to_start_again(&mut self) -> (Actor, ProposalId) {
        self.write("Called on Monday");
        let reads = (Target::Page(self.template.clone()), READ);
        let agent = self.agent(vec![(Target::Table(self.table.clone()), SUGGEST), reads]);
        let again = self.again(vec![self.row.clone()]);
        let asked = asks(&mut self.w, &agent, again).unwrap();
        let Some(Created::Proposal(proposal)) = asked.created else {
            panic!("a Proposal, not {asked:?}");
        };
        (agent, proposal)
    }

    fn refuses(&mut self, proposal: &ProposalId, told: &str) {
        let refused = self.w.approve(&owner(), &Permission::Owner, proposal);
        assert_eq!(refused.unwrap_err(), Error::Refused(told.into()));
        assert_eq!(
            self.texts(),
            ["# Contact", "Who calls them", "Called on Monday"]
        );
    }
}

#[test]
fn a_page_starts_again_only_from_the_template_it_was_proposed_for() {
    let mut c = Customers::new();
    let (agent, proposal) = c.asks_to_start_again();
    let told = c.w.proposals().unwrap()[0].description.clone();
    assert!(
        told.ends_with("from the Page template \u{201c}Customer\u{201d}"),
        "{told}"
    );
    assert_eq!(common::told_in_proposals(&mut c.w, &agent), told);
    let table = c.table.clone();
    let hidden = c.hides_its_template();
    apply(&mut c.w, sets(&table, Some(&hidden))).unwrap();
    c.refuses(
&proposal, "The Table shows another Page template than when this was proposed. Deny it and start the Pages again yourself.");
    apply(&mut c.w, sets(&table, Some(&c.template.clone()))).unwrap();
    c.change_template("Who pays them");
    c.w.approve(&owner(), &Permission::Owner, &proposal)
        .unwrap();
    assert_eq!(c.texts(), ["# Contact", "Who pays them"]);
}

#[test]
fn a_page_does_not_start_again_for_an_agent_that_lost_read_on_the_template() {
    let mut c = Customers::new();
    let (_, proposal) = c.asks_to_start_again();
    c.agent(vec![(Target::Table(c.table.clone()), SUGGEST)]);
    c.refuses(&proposal, "This would write a Page template that its agent may not read. Deny it and start the Pages again yourself.");
}

#[test]
fn an_agent_is_told_that_a_page_comes_from_its_template() {
    let mut c = Customers::new();
    let agent = c.agent(vec![(Target::Area(c.area.clone()), EDIT)]);
    let row = json!({"page": c.row.as_str()});
    let read = c.liq(&agent, "page read", row.clone()).unwrap();
    assert!(
        read["markdown"]
            .as_str()
            .unwrap()
            .contains("Who calls them")
    );
    assert_eq!(
        read["note"],
        "From the Page template \u{201c}Customer\u{201d}, not written yet."
    );
    c.write("Called on Monday");
    let read = c.liq(&agent, "page read", row).unwrap();
    assert_eq!(read.get("note"), None);
}

#[test]
fn liq_says_that_a_template_was_deleted_only_to_those_who_could_read_it() {
    let mut c = Customers::with_hidden_template();
    let (table, template) = (c.table.clone(), c.template.clone());
    let secret = c.w.areas().unwrap().pop().unwrap();
    assert_eq!(secret.name, "Secret");
    let read = |c: &mut Customers, by: &Actor| {
        let read = c.liq(by, "table read", json!({"table": table.as_str()}));
        read.unwrap()["page_template"].clone()
    };
    let here = (Target::Table(table.clone()), READ);
    let there = (Target::Area(secret.id.clone()), READ);
    let whole = vec![here.clone(), there];
    let shown = read(&mut c, &owner());
    let agent = c.agent(whole.clone());
    assert_eq!(read(&mut c, &agent), shown);
    let hidden = json!({"unavailable": true});
    let agent = c.agent(vec![here.clone()]);
    assert_eq!(read(&mut c, &agent), hidden);
    let page = template.clone();
    apply(&mut c.w, DeletePage { page }).unwrap();
    for purged in [false, true] {
        if purged {
            let page = Purge::Page(template.clone());
            c.w.purge(&owner(), &page).unwrap();
        }
        let agent = c.agent(vec![here.clone()]);
        assert_eq!(read(&mut c, &agent), hidden, "purged {purged}");
        let agent = c.agent(whole.clone());
        let gone = json!({"deleted": true});
        assert_eq!(read(&mut c, &agent), gone, "purged {purged}");
        assert_eq!(read(&mut c, &owner()), gone, "purged {purged}");
    }
}
