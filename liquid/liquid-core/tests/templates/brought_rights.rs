use super::brought_templates::{Reports, fills, on_new_row, page};
use super::*;
use liquid_core::{AgentProfileId, Allows, Origin, Request, Sensitive, Target, Template as Access};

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
        let quote = as_template(&mut b.w, &quote);
        let draft = page(&mut b.w, &here, None, "Offer");
        let (checks, _) = table(&mut b.w, &draft, "Checks");
        let step = page_step(&quote, &here, false);
        on_new_row(&mut b, &checks, step);
        let offer = as_template(&mut b.w, &draft);
        link_to(&mut b.w, &quote, &offer);
        Self {
            b,
            away,
            quote,
            offer,
        }
    }

    fn run(&mut self, areas: &[&AreaId]) -> Result<(), Error> {
        let areas = areas.iter().map(|area| Target::Area((*area).clone()));
        let grants = areas.map(|area| grant(area, EDIT));
        let role = common::role(&mut self.b.w, grants.collect(), Sensitive::ALL.into());
        let step = page_step(&self.offer, &self.b.area, false);
        let added = Trigger::RowAdded(self.b.epics.clone());
        let automation = automate(&mut self.b.w, rule("Offer", added, vec![step]));
        apply(&mut self.b.w, role_change(&automation, role)).unwrap();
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
    let outer = r.b.save();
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
    let state = |w: &mut Workspace| {
        (
            w.every_table().unwrap().len(),
            w.automations().unwrap().len(),
        )
    };
    let step = fills(&r.b, &nested);
    on_new_row(&mut r.b, &ideas, step);
    let fills = r.b.w.automations().unwrap().last().unwrap().id.clone();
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
    let ran = r.b.w.test(&owner(), &fills).unwrap();
    assert_eq!(ran.outcome, Err(Error::NotAllowed));
    assert_eq!(state(&mut r.b.w), before);
}
