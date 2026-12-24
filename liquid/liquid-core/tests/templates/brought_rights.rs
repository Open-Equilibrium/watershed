use super::brought_templates::{Reports, as_template, fills, on_new_row, page};
use super::*;
use liquid_core::{
    AgentProfileId, Allows, AutomationSetup, Grant, Origin, Request, Sensitive, Step, Target,
    Template as Access,
};

const EDIT: Allows = Allows {
    read: true,
    comment: true,
    propose: false,
    apply: true,
    approve: false,
    manage: false,
};

struct Offer {
    b: Board,
    away: AreaId,
    quote: PageId,
    offer: PageId,
}

impl Offer {
    fn new() -> Self {
        let mut b = Board::new();
        let here = b.area.clone();
        let away = area(&mut b.w, "Secret");
        let quote = page(&mut b.w, &away, None, "Quote");
        let quote = as_template(&mut b.w, &quote, copied(&[], true));
        let draft = page(&mut b.w, &here, None, "Offer");
        let (checks, _) = table(&mut b.w, &draft, "Checks");
        let step = Step::CreatePage {
            template: quote.clone(),
            area: here,
            parent: None,
            title: None,
            row: false,
        };
        on_new_row(&mut b, &checks, step);
        let offer = as_template(&mut b.w, &draft, copied(&[(&checks, true)], true));
        link_to(&mut b.w, &quote, &offer);
        Self {
            b,
            away,
            quote,
            offer,
        }
    }

    fn run(&mut self, areas: &[&AreaId]) -> Result<(), Error> {
        let grants = areas.iter().map(|area| Grant {
            target: Target::Area((*area).clone()),
            allows: EDIT,
        });
        let role = common::role(&mut self.b.w, grants.collect(), Sensitive::ALL.into());
        let step = Step::CreatePage {
            template: self.offer.clone(),
            area: self.b.area.clone(),
            parent: None,
            title: None,
            row: false,
        };
        let setup = Box::new(AutomationSetup {
            outside: false,
            name: "Offer".into(),
            trigger: Some(Trigger::RowAdded(self.b.epics.clone())),
            conditions: Vec::new(),
            steps: vec![step.into()],
        });
        let Created::Automation(automation) = created(&mut self.b.w, CreateAutomation { setup })
        else {
            panic!("an Automation")
        };
        let set = SetAutomationRole {
            automation: automation.clone(),
            role,
        };
        apply(&mut self.b.w, set).unwrap();
        self.b.w.test(&owner(), &automation).unwrap().outcome?;
        Ok(())
    }
}

#[test]
fn a_run_needs_to_read_every_template_its_page_brings() {
    let mut o = Offer::new();
    let here = o.b.area.clone();
    let before = o.b.w.pages(&here).unwrap();
    let refused = o.run(&[&here]).unwrap_err();
    assert!(
        matches!(&refused, Error::Denied { table, .. } if table == "Secret"),
        "{refused:?}"
    );
    assert_eq!(o.b.w.pages(&here).unwrap(), before);
    let away = o.away.clone();
    o.run(&[&here, &away]).unwrap();
    assert_eq!(o.b.w.pages(&here).unwrap().len(), before.len() + 2);
}

#[test]
fn a_run_needs_change_rights_on_what_a_brought_template_shows() {
    let mut o = Offer::new();
    let (here, away, quote) = (o.b.area.clone(), o.away.clone(), o.quote.clone());
    let vault = area(&mut o.b.w, "Vault");
    let salaries = table_in_area(&mut o.b.w, &vault, "Salaries");
    show(&mut o.b.w, &quote, &salaries);
    let refused = o.run(&[&here, &away]).unwrap_err();
    assert!(
        matches!(&refused, Error::Denied { table, .. } if table == "Salaries"),
        "{refused:?}"
    );
    o.run(&[&here, &away, &vault]).unwrap();
}

#[test]
fn a_template_below_another_starts_no_row_elsewhere() {
    let mut r = Reports::new();
    let outer = r.b.save(r.b.whole());
    let nested = r.used(&outer);
    let here = r.b.area.clone();
    let ideas = table_in_area(&mut r.b.w, &here, "Ideas");
    let idea = common::row(&mut r.b.w, &ideas);
    let idea = r.b.w.row_page(&ideas, &idea).unwrap();
    allow_grant(&mut r.b.w, "t", Access::CanEdit, Some(here), None);
    let profile = AgentProfileId::new("scribe");
    let agent =
        r.b.w
            .agent_actor("desk", "t", Some(&profile), &mut vec![])
            .unwrap();
    let state = |w: &mut Workspace| (w.every_table().unwrap().len(), w.automations().unwrap());
    let step = fills(&r.b, &nested);
    on_new_row(&mut r.b, &ideas, step);
    let before = state(&mut r.b.w);
    for actor in [agent, owner()] {
        let request = Request {
            actor,
            origin: Origin::Ui,
            mutation: InsertTemplate {
                page: idea.clone(),
                after: None,
                template: nested.clone(),
            },
        };
        assert_eq!(r.b.w.apply(request).unwrap_err(), Error::NotAllowed);
    }
    let fills = before.1.last().unwrap().id.clone();
    let ran = r.b.w.test(&owner(), &fills).unwrap();
    assert_eq!(ran.outcome, Err(Error::NotAllowed));
    assert_eq!(state(&mut r.b.w), before);
}
