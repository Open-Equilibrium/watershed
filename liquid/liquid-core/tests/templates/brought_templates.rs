use super::*;
use liquid_core::{
    AgentProfileId, Automation, AutomationSetup, Origin, Place, Request, Step, Template as Role,
};

struct Reports {
    b: Board,
    report: PageId,
}

fn fills(b: &Board, template: &PageId) -> Step {
    Step::CreatePage {
        template: template.clone(),
        area: b.area.clone(),
        parent: None,
        title: None,
        row: true,
    }
}

fn on_new_row(b: &mut Board, table: &BlockId, step: Step) {
    let setup = AutomationSetup {
        name: "Begin the report".into(),
        trigger: Some(Trigger::RowAdded(table.clone())),
        conditions: Vec::new(),
        steps: vec![step.into()],
    };
    let setup = Box::new(setup);
    apply(&mut b.w, CreateAutomation { setup }).unwrap();
}

fn page(w: &mut Workspace, area: &AreaId, parent: Option<&PageId>, title: &str) -> PageId {
    let create = CreatePage {
        table: None,
        id: None,
        area: area.clone(),
        parent: parent.cloned(),
        title: title.into(),
    };
    page_of(created(w, create))
}

fn as_template(w: &mut Workspace, page: &PageId, with: Copied) -> PageId {
    let save = DuplicatePage {
        id: None,
        page: page.clone(),
        template: true,
        with,
    };
    page_of(created(w, save))
}

impl Reports {
    fn new() -> Self {
        let mut b = Board::new();
        let area = b.area.clone();
        let draft = page(&mut b.w, &area, None, "Report");
        show(&mut b.w, &draft, &b.tickets);
        let report = as_template(&mut b.w, &draft, copied(&[], true));
        apply(&mut b.w, DeletePage { page: draft }).unwrap();
        let (tickets, step) = (b.tickets.clone(), fills(&b, &report));
        on_new_row(&mut b, &tickets, step);
        Self { b, report }
    }

    fn automation(&mut self, page: &PageId) -> Automation {
        let table = self.b.shown(page, BlockKind::Database);
        let mut found = self.b.w.automations().unwrap();
        found.retain(|known| known.setup.trigger.as_ref().map(Trigger::table) == Some(&table));
        assert_eq!(found.len(), 1);
        found.remove(0)
    }

    fn used(&mut self, page: &PageId) -> PageId {
        match &self.automation(page).setup.steps[0].act {
            Step::CreatePage { template, .. } => template.clone(),
            other => panic!("a Page step, not {other:?}"),
        }
    }
}

#[test]
fn the_page_of_a_new_row_shows_the_tables_of_its_own_board() {
    let mut r = Reports::new();
    let template = r.b.save(r.b.whole());
    let page = r.b.from(&template);
    let automation = r.automation(&page).id;
    apply(
        &mut r.b.w,
        SetAutomationOn {
            automation,
            on: true,
        },
    )
    .unwrap();
    let tickets = r.b.shown(&page, BlockKind::Database);
    let row = common::row(&mut r.b.w, &tickets);
    let report = r.b.w.row_page(&tickets, &row).unwrap();
    assert_eq!(r.b.shown(&report, BlockKind::Database), tickets);
}

fn listed(w: &mut Workspace) -> Vec<String> {
    let own = w.templates().unwrap().into_iter();
    own.filter(|entry| entry.area.is_some())
        .map(|entry| entry.title)
        .collect()
}

#[test]
fn a_template_keeps_the_ones_it_brings_to_itself() {
    let mut r = Reports::new();
    let template = r.b.save(r.b.whole());
    let own = r.used(&template);
    assert_ne!(own, r.report);
    assert_eq!(listed(&mut r.b.w), ["Report", "Ticket board"]);
    assert!(
        r.b.children(&template)
            .contains(&(own.clone(), "Report".into()))
    );
    let tickets = r.b.shown(&template, BlockKind::Database);
    assert_eq!(r.b.shown(&own, BlockKind::Database), tickets);

    let out = MovePage {
        page: own.clone(),
        parent: None,
        place: Place::Last,
    };
    assert_eq!(apply(&mut r.b.w, out).unwrap_err(), Error::NotAllowed);
    let elsewhere = CreatePageFrom {
        title: None,
        id: None,
        area: r.b.area.clone(),
        parent: None,
        template: own.clone(),
    };
    assert_eq!(apply(&mut r.b.w, elsewhere).unwrap_err(), Error::NotAllowed);

    let before = r.b.w.pages(&r.b.area).unwrap();
    let deleted = apply(&mut r.b.w, DeletePage { page: template }).unwrap();
    let left = r.b.w.pages(&r.b.area).unwrap();
    assert!(left.iter().all(|entry| entry.id != own));
    r.b.w.revert(&owner(), &[deleted.action]).unwrap();
    assert_eq!(r.b.w.pages(&r.b.area).unwrap(), before);
}

#[test]
fn a_page_made_from_a_template_puts_the_brought_one_beside_the_others() {
    let mut r = Reports::new();
    let template = r.b.save(r.b.whole());
    let made = r.b.make(&template);
    let page = page_of(made.created.unwrap());
    let own = r.used(&page);
    assert_eq!(listed(&mut r.b.w), ["Report", "Ticket board", "Report 2"]);
    let names: Vec<_> =
        r.b.children(&page)
            .into_iter()
            .map(|(_, name)| name)
            .collect();
    assert_eq!(names, ["How we triage"]);
    let again = page_of(created(
        &mut r.b.w,
        CreatePageFrom {
            title: None,
            id: None,
            area: r.b.area.clone(),
            parent: None,
            template: own,
        },
    ));
    let tickets = r.b.shown(&page, BlockKind::Database);
    assert_eq!(r.b.shown(&again, BlockKind::Database), tickets);
}

#[test]
fn undo_takes_a_page_and_the_template_it_brought_back() {
    let mut r = Reports::new();
    let template = r.b.save(r.b.whole());
    let before = r.b.w.pages(&r.b.area).unwrap();
    r.b.make(&template);
    r.b.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(r.b.w.pages(&r.b.area).unwrap(), before);
}

#[test]
fn a_template_that_shows_nothing_of_the_copy_stays_shared() {
    let mut b = Board::new();
    let area = b.area.clone();
    let draft = page(&mut b.w, &area, None, "Report");
    let report = as_template(&mut b.w, &draft, copied(&[], true));
    let (tickets, step) = (b.tickets.clone(), fills(&b, &report));
    on_new_row(&mut b, &tickets, step);
    let mut r = Reports { b, report };
    let template = r.b.save(r.b.whole());
    let page = r.b.from(&template);
    assert_eq!(r.used(&template), r.report);
    assert_eq!(r.used(&page), r.report);
}

#[test]
fn choosing_the_tables_later_brings_the_template_as_choosing_them_at_once_does() {
    let mut r = Reports::new();
    let template = r.b.save(copied(&[], true));
    assert_eq!(r.b.children(&template).len(), 1);
    let later = |with| SetTemplateTables {
        page: template.clone(),
        with,
    };
    apply(&mut r.b.w, later(copied(&[(&r.b.tickets, true)], false))).unwrap();
    let own = r.used(&template);
    let tickets = r.b.shown(&template, BlockKind::Database);
    assert_eq!(r.b.shown(&own, BlockKind::Database), tickets);
    assert_eq!(r.b.children(&template).len(), 2);

    apply(&mut r.b.w, later(copied(&[(&r.b.epics, true)], false))).unwrap();
    assert_eq!(r.used(&template), own);
    assert_eq!(r.b.children(&template).len(), 2);
    let tickets = r.b.shown(&template, BlockKind::Database);
    assert_eq!(r.b.shown(&own, BlockKind::Database), tickets);
}

#[test]
fn a_brought_template_keeps_its_own_tables_pages_and_automations() {
    let mut b = Board::new();
    let area = b.area.clone();
    let draft = page(&mut b.w, &area, None, "Report");
    let steps = page(&mut b.w, &area, Some(&draft), "Steps");
    show(&mut b.w, &steps, &b.tickets);
    let (checks, _) = table(&mut b.w, &draft, "Checks");
    let notify = Step::Notify {
        message: "Checked".into(),
    };
    on_new_row(&mut b, &checks, notify);
    let report = as_template(&mut b.w, &draft, copied(&[(&checks, true)], true));
    let (tickets, step) = (b.tickets.clone(), fills(&b, &report));
    on_new_row(&mut b, &tickets, step);
    let mut r = Reports { b, report };

    let template = r.b.save(r.b.whole());
    let page = r.b.from(&template);
    let copy = {
        let duplicate = DuplicatePage {
            id: None,
            page: template.clone(),
            template: true,
            with: Copied::default(),
        };
        page_of(created(&mut r.b.w, duplicate))
    };
    for root in [&template, &page, &copy] {
        let own = r.used(root);
        let tickets = r.b.shown(root, BlockKind::Database);
        let (steps, name) = r.b.children(&own).remove(0);
        assert_eq!(name, "Steps");
        assert_eq!(r.b.shown(&steps, BlockKind::Database), tickets);
        let checks = r.b.shown(&own, BlockKind::Database);
        let tables = r.b.w.every_table().unwrap();
        let of = |table: &BlockId| {
            let known = tables.iter().find(|known| known.id == *table);
            known.unwrap().template.clone()
        };
        assert_eq!(of(&checks), Some(own.clone()));
        assert_eq!(of(&tickets), (root != &page).then(|| root.clone()));
        let checked = r.automation(&own);
        assert_eq!((checked.template, checked.came_with), (Some(own), None));
    }
}

#[test]
fn templates_that_use_each_other_come_along_once() {
    let mut b = Board::new();
    let area = b.area.clone();
    let mut made = Vec::new();
    for title in ["Report", "Review"] {
        let draft = page(&mut b.w, &area, None, title);
        show(&mut b.w, &draft, &b.tickets);
        let (own, _) = table(&mut b.w, &draft, title);
        made.push(as_template(&mut b.w, &draft, copied(&[(&own, true)], true)));
    }
    let own: Vec<BlockId> = made
        .iter()
        .map(|template| {
            let views = b.w.views(template, 0, usize::MAX).unwrap();
            let mut own = views.into_iter().map(|view| view.block);
            own.find(|table| *table != b.tickets).unwrap()
        })
        .collect();
    for (table, other) in [(&own[0], &made[1]), (&own[1], &made[0])] {
        let step = fills(&b, other);
        on_new_row(&mut b, table, step);
    }
    let (tickets, step) = (b.tickets.clone(), fills(&b, &made[0]));
    on_new_row(&mut b, &tickets, step);
    let template = b.save(b.whole());
    let brought = b.children(&template);
    let titles: Vec<_> = brought.iter().map(|(_, title)| title.as_str()).collect();
    assert_eq!(titles, ["How we triage", "Report"]);
    let nested = b.children(&brought[1].0);
    assert_eq!(nested.len(), 1);
    assert_eq!(nested[0].1, "Review");
    let page = b.from(&template);
    assert_eq!(b.children(&page).len(), 1);
}

#[test]
fn a_table_the_brought_template_shows_is_not_used_elsewhere() {
    let mut r = Reports::new();
    let choices = r.b.w.template_choices(&r.b.page.clone()).unwrap();
    let tickets = choices.parts.iter().find(|part| part.part == r.b.tickets);
    let tickets = tickets.unwrap();
    assert_eq!((tickets.own, tickets.elsewhere), (true, 0));
    let said = r.b.w.template_automations(&r.b.page, &r.b.whole()).unwrap();
    let said: Vec<_> = said.into_iter().map(|known| known.brings).collect();
    assert_eq!(said, [["Report"]]);
    let template = r.b.save(r.b.whole());
    let preview = r.b.w.template_preview(&template).unwrap();
    assert_eq!(preview.pages, ["How we triage"]);
    assert_eq!(preview.templates, ["Report"]);
    assert_eq!(preview.shared, Vec::<String>::new());
    let choices = r.b.w.template_choices(&template).unwrap();
    assert_eq!(choices.pages, ["How we triage"]);
}

#[test]
fn an_agent_needs_to_read_the_template_a_copy_brings() {
    let mut r = Reports::new();
    let here = r.b.area.clone();
    allow_grant(&mut r.b.w, "t", Role::CanEdit, Some(here), None);
    let profile = AgentProfileId::new("scribe");
    let actor =
        r.b.w
            .agent_actor("desk", "t", Some(&profile), &mut vec![])
            .unwrap();
    let request = Request {
        actor,
        origin: Origin::Ui,
        mutation: DuplicatePage {
            id: None,
            page: r.b.page.clone(),
            template: false,
            with: r.b.whole(),
        },
    };
    r.b.w.apply(request.clone()).unwrap();

    let secret = area(&mut r.b.w, "Secret");
    let draft = page(&mut r.b.w, &secret, None, "Private report");
    show(&mut r.b.w, &draft, &r.b.tickets);
    let hidden = as_template(&mut r.b.w, &draft, copied(&[], true));
    let (epics, step) = (r.b.epics.clone(), fills(&r.b, &hidden));
    on_new_row(&mut r.b, &epics, step);
    let refused = r.b.w.apply(request).unwrap_err();
    assert!(matches!(refused, Error::Denied { .. }), "{refused:?}");
}

#[test]
fn a_proposal_names_the_template_that_comes_along() {
    let mut r = Reports::new();
    let template = r.b.save(r.b.whole());
    let scribe = scribe(&mut r.b.w, Role::CanManage);
    let request = Request {
        actor: scribe,
        origin: Origin::Ui,
        mutation: CreatePageFrom {
            title: None,
            id: None,
            area: r.b.area.clone(),
            parent: None,
            template,
        },
    };
    r.b.w.apply(request).unwrap();
    let described = r.b.w.proposals().unwrap().remove(0).description;
    assert!(described.contains("; Templates: Report; "), "{described}");
}
