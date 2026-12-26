use super::brought_templates::{as_template, page};
use super::page_template::{Customers, all_agree, sets};
use super::page_template_rights::asks;
use super::*;
use liquid_core::{
    ActionId, Actor, AgentProfileId, Allows, Grant, Permission, Proposal, ProposalId, Sensitive,
    Target,
};
use serde_json::{Value, json};

const CALLS: (&str, &str) = ("Who calls them", "Ada calls them");

impl Customers {
    fn read(&mut self, agent: &Actor) -> String {
        let row = json!({"page": self.row.as_str()});
        let read = self.liq(agent, "page read", row).unwrap();
        read["version"].as_str().unwrap().to_owned()
    }

    fn edit(
        &mut self,
        agent: &Actor,
        version: &str,
        (old, new): (&str, &str),
    ) -> Result<Value, String> {
        let text = json!([{"old": old, "new": new}]).to_string();
        let asked = json!({"page": self.row.as_str(), "version": version, "text": text});
        self.liq(agent, "page edit", asked)
    }

    fn marked(&mut self) -> Vec<BlockId> {
        let page = self.page();
        let marks = self.w.review_marks(&page).unwrap();
        assert_eq!(marks.created, None);
        marks.blocks.into_iter().map(|(block, _)| block).collect()
    }

    fn waiting(&mut self, id: &ProposalId) -> Proposal {
        let mut waiting = self.w.proposals().unwrap().into_iter();
        waiting.find(|asked| asked.id == *id).unwrap()
    }

    fn untouched(&mut self) -> bool {
        !self.stored() && !self.written() && self.marked().is_empty()
    }
}

#[test]
fn a_person_takes_back_the_first_edit_an_agent_made_on_a_page_that_shows_a_template() {
    for undone in [false, true] {
        let mut c = Customers::new();
        let agent = c.agent(vec![(Target::Area(c.area.clone()), EDIT)]);
        let version = c.read(&agent);
        let done = c.edit(&agent, &version, CALLS).unwrap();
        assert_eq!(c.texts(), ["# Contact", "Ada calls them"]);
        assert!(c.stored() && c.written());
        let page = c.page();
        let block = c.w.views(&page, 0, 10).unwrap()[1].block.clone();
        assert_eq!(c.marked(), [block]);

        let next = done["version"].as_str().unwrap().to_owned();
        c.edit(&agent, &next, ("# Contact", "# Who to call"))
            .unwrap();
        assert_eq!(c.marked().len(), 2);

        let mut actions = c.w.history(None, 2).unwrap();
        actions.reverse();
        if undone {
            c.write("Called on Monday");
            c.w.undo(&owner()).unwrap().unwrap();
        }
        for action in actions.into_iter().rev() {
            c.w.revert(&owner(), &[action.id]).unwrap();
        }
        assert_eq!(c.texts(), ["# Contact", "Who calls them"]);
        assert_eq!(c.marked(), []);
        c.change_template("Who writes to them");
        assert_eq!(c.texts(), ["# Contact", "Who calls them"]);
    }
}

#[test]
fn taking_the_first_edit_back_names_no_block_of_the_template_as_work() {
    let mut c = Customers::new();
    let agent = c.agent(vec![(Target::Area(c.area.clone()), EDIT)]);
    let version = c.read(&agent);
    c.edit(&agent, &version, CALLS).unwrap();
    let page = c.page();
    let threads = c.w.changes_to_review(&page).unwrap();
    assert_eq!(threads.len(), 1);
    let made = c.w.history(None, 1).unwrap()[0].id.clone();
    let told = c.w.work_reverted_with(std::slice::from_ref(&made)).unwrap();
    assert_eq!(told, None);
    assert_eq!(c.texts(), ["# Contact", "Ada calls them"]);

    let block = c.w.views(&page, 0, 10).unwrap()[1].block.clone();
    apply(&mut c.w, splice(&page, &block, 15, 0, " on Friday")).unwrap();
    c.w.revert_all(&owner(), &[made]).unwrap();
    assert_eq!(c.texts(), ["# Contact", "Who calls them on Friday"]);
    assert!(c.w.changes_to_review(&page).unwrap().is_empty());
}

#[test]
fn an_agent_never_writes_over_a_template_that_changed_after_it_read_the_page() {
    let mut c = Customers::new();
    let agent = c.agent(vec![(Target::Area(c.area.clone()), EDIT)]);
    let version = c.read(&agent);
    c.change_template("Who calls them, and never on Fridays");
    let refused = c.edit(&agent, &version, CALLS);
    assert_eq!(refused.unwrap_err(), "conflict");
    assert!(c.untouched());
    let version = c.read(&agent);
    c.edit(&agent, &version, CALLS).unwrap();
    let texts = c.texts();
    assert_eq!(texts, ["# Contact", "Ada calls them, and never on Fridays"]);
}

#[test]
fn an_agent_reads_again_once_a_person_began_the_page_with_a_changed_template() {
    let mut c = Customers::new();
    let agent = c.agent(vec![(Target::Area(c.area.clone()), EDIT)]);
    let version = c.read(&agent);
    c.write("Called on Monday");
    c.edit(&agent, &version, ("# Contact", "# Call")).unwrap();

    let mut c = Customers::new();
    let agent = c.agent(vec![(Target::Area(c.area.clone()), EDIT)]);
    let version = c.read(&agent);
    c.change_template("Who calls them, and never on Fridays");
    c.write("Called on Monday");
    let refused = c.edit(&agent, &version, CALLS);
    assert_eq!(refused.unwrap_err(), "conflict");
    let version = c.read(&agent);
    c.edit(&agent, &version, CALLS).unwrap();
    c.change_template("Who writes to them");
    let version = c.read(&agent);
    c.edit(&agent, &version, ("Monday", "Tuesday")).unwrap();
}

#[test]
fn another_template_after_the_read_makes_the_agent_read_again() {
    let mut c = Customers::new();
    let agent = c.agent(vec![(Target::Area(c.area.clone()), EDIT)]);
    let area = c.area.clone();
    let draft = page(&mut c.w, &area, None, "Lead");
    section(&mut c.w, &draft, None, "Who calls them");
    let lead = as_template(&mut c.w, &draft, Copied::default());
    let version = c.read(&agent);
    apply(&mut c.w, sets(&c.table, Some(&lead))).unwrap();
    assert_eq!(c.edit(&agent, &version, CALLS).unwrap_err(), "conflict");
    assert!(c.untouched());
    let version = c.read(&agent);
    apply(&mut c.w, sets(&c.table, None)).unwrap();
    assert_eq!(c.edit(&agent, &version, CALLS).unwrap_err(), "not_found");
    assert!(c.untouched());
    c.edit(&agent, &version, ("", "Called on Monday")).unwrap();
    assert_eq!(c.texts(), ["Called on Monday"]);
}

#[test]
fn a_comment_on_a_page_that_shows_a_template_does_not_hold_its_version_back() {
    let mut c = Customers::new();
    let agent = c.agent(vec![(Target::Area(c.area.clone()), EDIT)]);
    let comments = Allows {
        comment: true,
        ..EDIT
    };
    let reader = c.agent(vec![(Target::Area(c.area.clone()), comments)]);
    let said = json!({"row": c.row.as_str(), "text": "Who calls them?"});
    c.liq(&reader, "comment add", said).unwrap();
    c.change_template("Who writes to them");
    let version = c.read(&agent);
    c.edit(&agent, &version, ("Who writes", "Ada writes"))
        .unwrap();
    assert_eq!(c.texts(), ["# Contact", "Ada writes to them"]);
}

#[test]
fn a_held_edit_of_a_page_that_shows_a_template_begins_it_only_once_approved() {
    let mut c = Customers::new();
    let agent = c.agent(vec![(Target::Area(c.area.clone()), SUGGEST)]);
    let version = c.read(&agent);
    let mut asked = || {
        let asked = c.edit(&agent, &version, CALLS).unwrap();
        ProposalId::parse(asked["proposal"].as_str().unwrap()).unwrap()
    };
    let (first, second) = (asked(), asked());
    assert!(c.untouched());
    assert_eq!(c.texts(), ["# Contact", "Who calls them"]);
    let waiting = c.waiting(&first);
    assert_eq!(c.w.proposed_loss(&waiting).unwrap(), None);

    c.w.approve(&owner(), &Permission::Owner, &first).unwrap();
    assert_eq!(c.texts(), ["# Contact", "Ada calls them"]);
    assert!(c.stored() && c.written());
    let again = c.w.approve(&owner(), &Permission::Owner, &second);
    assert!(again.is_err());

    let mut c = Customers::new();
    let agent = c.agent(vec![(Target::Area(c.area.clone()), SUGGEST)]);
    let version = c.read(&agent);
    let asked = c.edit(&agent, &version, CALLS).unwrap();
    let asked = ProposalId::parse(asked["proposal"].as_str().unwrap()).unwrap();
    c.change_template("Who calls them, and never on Fridays");
    assert!(c.w.approve(&owner(), &Permission::Owner, &asked).is_err());
    assert!(c.untouched());
}

#[test]
fn a_held_loss_beside_a_page_that_shows_a_template_names_only_the_values() {
    let mut c = Customers::new();
    let phone = field(&mut c.w, &c.table, "Phone", Kind::Text);
    let (table, row) = (c.table.clone(), c.row.clone());
    set_cell(&mut c.w, &table, &row, &phone, Cell::Text("0660123".into()));
    let grant = Grant {
        target: Target::Area(c.area.clone()),
        allows: EDIT,
    };
    let role = role(&mut c.w, vec![grant], vec![Sensitive::Deletion]);
    allow_role(&mut c.w, role);
    let profile = AgentProfileId::new("scribe");
    let agent = c.w.agent_actor("desk", "t", Some(&profile), &mut vec![]);
    let agent = agent.unwrap();
    let turn = SetFieldKind {
        block: table,
        field: phone,
        kind: Kind::Number,
        several: false,
    };
    let asked = asks(&mut c.w, &agent, turn).unwrap();
    let Some(Created::Proposal(proposal)) = asked.created else {
        panic!("a Proposal, not {asked:?}");
    };
    let waiting = c.waiting(&proposal);
    let loss = c.w.proposed_loss(&waiting).unwrap().unwrap();
    let named = loss
        .fields
        .iter()
        .map(|lost| (lost.name.as_str(), lost.rows));
    assert_eq!(named.collect::<Vec<_>>(), [("Phone", 1)]);
    assert!(c.untouched());
}

#[test]
fn an_edit_tells_nothing_of_a_template_the_role_may_not_read() {
    let mut c = Customers::with_hidden_template();
    let agent = c.agent(vec![(Target::Area(c.area.clone()), EDIT)]);
    let version = c.read(&agent);
    let mut codes = Vec::new();
    for old in ["Raise the price", "Lower the price", ""] {
        codes.push(c.edit(&agent, &version, (old, "x")).unwrap_err());
    }
    assert_eq!(codes[0], codes[1]);
    assert_eq!(codes[0], codes[2]);
    assert!(c.untouched());
}

#[test]
fn a_calculated_value_of_the_template_stays_with_the_first_edit() {
    let mut c = Customers::new();
    c.change_template("Boxes: ");
    let value = EditSection {
        page: c.template.clone(),
        block: c.agenda.clone(),
        edits: vec![SectionEdit::Value {
            at: 8,
            formula: "2 + 3".into(),
        }],
    };
    apply(&mut c.w, value).unwrap();
    let agent = c.agent(vec![(Target::Area(c.area.clone()), EDIT)]);
    let row = json!({"page": c.row.as_str()});
    let read = c.liq(&agent, "page read", row.clone()).unwrap();
    let text = read["markdown"].as_str().unwrap();
    let line = text.lines().find(|line| line.starts_with("Boxes")).unwrap();
    assert!(line.contains("[5](liquid://value/"), "{line}");
    let version = read["version"].as_str().unwrap();
    let new = line.replace("Boxes", "Crates");
    let done = c.edit(&agent, version, (line, &new)).unwrap();
    assert_eq!(done.get("removed"), None);
    let read = c.liq(&agent, "page read", row).unwrap();
    assert!(read["markdown"].as_str().unwrap().contains(&new));
}

#[test]
fn a_page_begun_by_an_agent_and_a_person_at_once_marks_only_the_agents_words() {
    let mut c = Customers::new();
    let agent = c.agent(vec![(Target::Area(c.area.clone()), EDIT)]);
    let [mut desk, mut laptop, mut phone] = c.on_devices();
    let version = desk.read(&agent);
    let done = desk.edit(&agent, &version, CALLS).unwrap();
    let action = done["action"].as_str().unwrap().to_owned();
    let page = laptop.page();
    let block = laptop.w.views(&page, 0, 10).unwrap()[1].block.clone();
    laptop.write("Called on Monday");
    let texts = all_agree(&mut desk, &mut laptop, &mut phone);
    assert_eq!(texts, ["# Contact", "Ada calls them", "Called on Monday"]);
    assert_eq!(desk.marked(), [block]);
    let action = ActionId::parse(&action).unwrap();
    let told = desk.w.work_reverted_with(std::slice::from_ref(&action));
    assert_eq!(told.unwrap(), None);
    desk.w.revert_all(&owner(), &[action]).unwrap();
    let texts = all_agree(&mut desk, &mut laptop, &mut phone);
    assert_eq!(texts, ["# Contact", "Who calls them", "Called on Monday"]);
    assert_eq!(desk.marked(), []);
}
