use super::*;
use liquid_core::{
    Access, Actor, AgentProfileId, Assign, Assignee, Automation, AutomationId, AutomationSetup,
    AutomationStep, CellChange, CellInput, ChangeRows, Document, Fill, Filter, Match, Missing,
    ModelPick, NewThread, Origin, Permission, Request, RoleId, Sensitive, Step, Store, Template,
    ThreadPermissions, Unsure, Write,
};

struct Ready {
    b: Board,
    button: FieldId,
    role: RoleId,
}

impl Ready {
    fn new() -> Self {
        let mut b = Board::new();
        let tickets = b.tickets.clone();
        let button = field(&mut b.w, &tickets, "Assign", Kind::Button);
        let role = role(&mut b.w, Vec::new(), vec![Sensitive::Deletion]);
        let mut ready = Self { b, button, role };
        let assign = Assign {
            host: "desk".into(),
            host_name: "This Mac".into(),
            to: Assignee::Thread(Box::new(NewThread {
                root: "/code/acme".into(),
                project: "acme".into(),
                model: ModelPick {
                    instance: "claude".into(),
                    model: "opus".into(),
                    options: Vec::new(),
                    toggles: Vec::new(),
                },
                permissions: ThreadPermissions::FullAccess,
                access: Some(Access {
                    role: ready.role.clone(),
                    area: Some(ready.b.area.clone()),
                }),
                ask_access: false,
                together: false,
            })),
            task: format!("Work on {{{}}}.", ready.b.title),
            field: None,
        };
        let clicked = Trigger::Clicked(tickets.clone(), ready.button.clone());
        let id = ready.add(
            "Assign a ticket",
            clicked,
            vec![Step::Assign(Box::new(assign))],
        );
        ready.set_role(&id);
        let added = Trigger::RowAdded(tickets);
        let epic = Step::AddRow {
            table: ready.b.epics.clone(),
            cells: Vec::new(),
        };
        ready.add("Add an epic", added, vec![epic]);
        ready
    }

    fn add(
        &mut self,
        name: &str,
        trigger: Trigger,
        steps: Vec<impl Into<AutomationStep>>,
    ) -> AutomationId {
        let setup = AutomationSetup {
            name: name.into(),
            trigger: Some(trigger),
            conditions: Vec::new(),
            steps: steps.into_iter().map(Into::into).collect(),
            outside: false,
        };
        let create = CreateAutomation {
            setup: Box::new(setup),
        };
        match created(&mut self.b.w, create) {
            Created::Automation(id) => id,
            other => panic!("an Automation, not {other:?}"),
        }
    }

    fn set_role(&mut self, automation: &AutomationId) {
        let role = SetAutomationRole {
            automation: automation.clone(),
            role: self.role.clone(),
        };
        apply(&mut self.b.w, role).unwrap();
    }

    fn of(&mut self, page: &PageId) -> Vec<Automation> {
        let table = self.b.shown(page, BlockKind::Database);
        let mut found = self.b.w.automations().unwrap();
        found.retain(|automation| {
            automation.setup.trigger.as_ref().map(Trigger::table) == Some(&table)
        });
        found
    }

    fn act(&mut self, actor: &Actor, mutation: Mutation) -> Result<Applied, Error> {
        self.b.w.apply(Request {
            actor: actor.clone(),
            origin: Origin::Ui,
            mutation,
        })
    }

    fn switch(&mut self, automation: &Automation, on: bool) -> Result<Applied, Error> {
        let automation = automation.id.clone();
        apply(&mut self.b.w, SetAutomationOn { automation, on })
    }
}

fn thread(automation: &Automation) -> NewThread {
    match &automation.setup.assigns().unwrap().to {
        Assignee::Thread(thread) => (**thread).clone(),
        Assignee::Agent(agent) => panic!("a new thread, not {agent:?}"),
    }
}

#[test]
fn automations_come_along_switched_off_and_run_on_the_own_tables_once_switched_on() {
    let mut r = Ready::new();
    let template = r.b.save(r.b.whole());
    let page = r.b.from(&template);
    let own = r.of(&page);
    assert_eq!(own.len(), 2);
    assert!(own.iter().all(|known| !known.on));
    assert!(
        own.iter()
            .all(|known| known.came_with.as_ref() == Some(&page))
    );

    let adds = own[1].clone();
    r.switch(&adds, true).unwrap();
    let tickets = r.b.shown(&page, BlockKind::Database);
    let epics = r.b.linked(&tickets).unwrap();
    let (old, before) = (r.b.epics.clone(), |b: &mut Board, table: &BlockId| {
        b.w.rows(table, &all()).unwrap().count
    });
    let counts = (before(&mut r.b, &epics), before(&mut r.b, &old));
    common::row(&mut r.b.w, &tickets);
    assert_eq!(
        (before(&mut r.b, &epics), before(&mut r.b, &old)),
        (counts.0 + 1, counts.1)
    );
    assert_eq!(r.of(&page)[1].came_with, None);
    assert_eq!(r.of(&page)[0].came_with, Some(page));
}

#[test]
fn an_automation_that_uses_a_table_that_stays_stays_too() {
    let mut r = Ready::new();
    let template = r.b.save(copied(&[(&r.b.tickets, false)], false));
    let page = r.b.from(&template);
    let names: Vec<_> = r
        .of(&page)
        .into_iter()
        .map(|known| known.setup.name)
        .collect();
    assert_eq!(names, ["Assign a ticket"]);

    let row = Cell::Links(vec![r.b.first_epic.clone()]);
    let link = Step::Set {
        field: r.b.epic.clone(),
        value: row.clone(),
    };
    let added = Trigger::RowAdded(r.b.tickets.clone());
    r.add("Link the first epic", added.clone(), vec![link]);
    let only_first = AutomationStep {
        act: Step::Notify {
            message: "Part of the first epic".into(),
        },
        only_if: vec![Filter {
            field: r.b.epic.clone(),
            matches: Match::AnyOf(row),
        }],
    };
    r.add("Tell about the first epic", added, vec![only_first.clone()]);
    let without = copied(&[(&r.b.tickets, false), (&r.b.epics, false)], false);
    let template = r.b.save(without);
    assert_eq!(
        r.of(&template).len(),
        2,
        "it names a row that is not copied"
    );
    let with = copied(&[(&r.b.tickets, false), (&r.b.epics, true)], false);
    let template = r.b.save(with);
    let brought = r.of(&template);
    assert_eq!(brought.len(), 4);
    assert_eq!(brought[3].setup.steps, [only_first]);
}

#[test]
fn a_step_that_changes_rows_comes_along_and_changes_the_own_rows() {
    let mut r = Ready::new();
    let (tickets, epics) = (r.b.tickets.clone(), r.b.epics.clone());
    let (status, epic) = (r.b.status.clone(), r.b.epic.clone());
    let close = field(&mut r.b.w, &epics, "Close", Kind::Button);
    let clear = CellChange::Set(CellInput::Value(Cell::Empty));
    let change = Step::ChangeRows(Box::new(ChangeRows {
        table: tickets.clone(),
        filters: vec![Filter {
            field: epic,
            matches: Match::ThisRow,
        }],
        cells: vec![(status.clone(), clear)],
    }));
    let clicked = Trigger::Clicked(epics, close.clone());
    r.add("Close an epic", clicked, vec![change]);
    let template = r.b.save(r.b.whole());
    let page = r.b.from(&template);
    let own_tickets = r.b.shown(&page, BlockKind::Database);
    let own_epics = r.b.linked(&own_tickets).unwrap();
    let mut listed = r.b.w.automations().unwrap().into_iter();
    let on_own = Some(Trigger::Clicked(own_epics.clone(), close.clone()));
    let own = listed.find(|known| known.setup.trigger == on_own).unwrap();
    r.switch(&own, true).unwrap();

    let row = r.b.w.rows(&own_epics, &all()).unwrap().rows.remove(0).id;
    let ran = r.b.w.press(&owner(), &own_epics, &row, &close).unwrap();
    ran[0].outcome.clone().unwrap();
    assert_eq!(r.b.cells(&own_tickets, &status), [Cell::Empty]);
    let kept = r.b.cells(&tickets, &status);
    assert!(matches!(kept[..], [Cell::Select(_)]), "{kept:?}");
}

#[test]
fn a_step_that_fills_in_fields_comes_along_without_the_permission_for_outside_rows() {
    let mut r = Ready::new();
    let own = r.b.w.automations().unwrap().remove(0);
    let mut setup = own.setup.clone();
    let fill = Fill {
        read: vec![r.b.title.clone()],
        fill: vec![r.b.status.clone()],
        instruction: "Ready when nothing is missing".into(),
        like: 10,
        unsure: Unsure::default(),
    };
    let steps = &mut setup.steps;
    steps.insert(0, Step::Fill(Box::new(fill.clone())).into());
    setup.outside = true;
    let change = SetAutomation {
        automation: own.id.clone(),
        setup: Box::new(setup),
    };
    apply(&mut r.b.w, change).unwrap();
    assert!(r.b.w.automations().unwrap().remove(0).setup.outside);

    let template = r.b.save(r.b.whole());
    let page = r.b.from(&template);
    for page in [&template, &page] {
        let copy = r.of(page).remove(0);
        assert!(!copy.on && !copy.setup.outside);
        let Step::Fill(copied) = &copy.setup.steps[0].act else {
            panic!("the step that fills in fields")
        };
        let table = r.b.shown(page, BlockKind::Database);
        let fields = r.b.w.database(&table).unwrap().unwrap().fields;
        for used in copied.read.iter().chain(&copied.fill) {
            assert!(fields.iter().any(|field| field.id == *used));
        }
        assert_eq!(copied.instruction, fill.instruction);
    }
}

#[test]
fn an_automation_of_a_template_never_runs() {
    let mut r = Ready::new();
    let template = r.b.save(r.b.whole());
    let own = r.of(&template);
    assert_eq!(own.len(), 2);
    assert!(
        own.iter()
            .all(|known| known.template.as_ref() == Some(&template))
    );
    assert!(own.iter().all(|known| known.came_with.is_none()));
    let refused = r.switch(&own[1], true).unwrap_err();
    assert!(matches!(refused, Error::Refused(_)), "{refused:?}");
    let epics = r.b.shown(&template, BlockKind::Database);
    let epics = r.b.linked(&epics).unwrap();
    let rows = r.b.w.rows(&epics, &all()).unwrap().count;
    for known in &own {
        let w = &mut r.b.w;
        let tried = [
            w.test(&owner(), &known.id).map(drop),
            w.test_without_agent(&owner(), &known.id).map(drop),
            w.test_message(&known.id).map(drop),
        ];
        assert_eq!(tried, [(); 3].map(|()| Err(refused.clone())));
    }
    assert_eq!(r.b.w.rows(&epics, &all()).unwrap().count, rows);

    let mixed = AutomationSetup {
        steps: vec![
            Step::AddRow {
                table: r.b.epics.clone(),
                cells: Vec::new(),
            }
            .into(),
        ],
        ..own[1].setup.clone()
    };
    let mixed = SetAutomation {
        automation: own[1].id.clone(),
        setup: Box::new(mixed),
    };
    let refused = apply(&mut r.b.w, mixed).unwrap_err();
    assert!(matches!(refused, Error::Refused(_)), "{refused:?}");

    let before = r.b.w.automations().unwrap();
    let deleted = apply(&mut r.b.w, DeletePage { page: template }).unwrap();
    assert_eq!(r.b.w.automations().unwrap().len(), 2);
    r.b.w.revert(&owner(), &[deleted.action]).unwrap();
    assert_eq!(r.b.w.automations().unwrap(), before);
}

fn mixes_no_templates(w: &mut Workspace) -> usize {
    let tables = w.every_table().unwrap();
    let automations = w.automations().unwrap();
    for known in &automations {
        let mut used = vec![known.setup.trigger.as_ref().unwrap().table()];
        used.extend(known.setup.steps.iter().filter_map(|step| match &step.act {
            Step::AddRow { table, .. } => Some(table),
            _ => None,
        }));
        let of = |id: &&BlockId| tables.iter().find(|table| table.id == **id);
        let mut owners: Vec<_> = used.iter().filter_map(of).collect();
        owners.dedup_by_key(|table| table.template.clone());
        assert!(owners.len() < 2, "{known:?}");
    }
    automations.len()
}

#[test]
fn an_automation_never_uses_the_tables_of_two_templates() {
    let mut r = Ready::new();
    let (tickets, epics) = (r.b.tickets.clone(), r.b.epics.clone());
    let template = r.b.save(copied(&[(&tickets, true)], true));
    let own = r.b.shown(&template, BlockKind::Database);
    assert_eq!(r.of(&template).len(), 1);
    let adds = |from: &BlockId, to: &[&BlockId]| AutomationSetup {
        outside: false,
        name: "Add".into(),
        trigger: Some(Trigger::RowAdded(from.clone())),
        conditions: Vec::new(),
        steps: to
            .iter()
            .map(|table| Step::AddRow {
                table: (*table).clone(),
                cells: Vec::new(),
            })
            .map(Into::into)
            .collect(),
    };
    let ordinary = r.b.w.automations().unwrap()[1].id.clone();
    for setup in [adds(&own, &[&epics]), adds(&tickets, &[&epics, &own])] {
        let setup = Box::new(setup);
        let create = CreateAutomation {
            setup: setup.clone(),
        };
        let set = SetAutomation {
            automation: ordinary.clone(),
            setup,
        };
        for refused in [create, set] {
            let refused = apply(&mut r.b.w, refused).unwrap_err();
            assert!(matches!(refused, Error::Refused(_)), "{refused:?}");
        }
    }

    let store = r.b.w.into_store();
    let [mut desk, mut laptop] =
        [store.clone(), store].map(|store| Workspace::open(store).unwrap());
    let with = copied(&[(&epics, true)], false);
    let page = template.clone();
    apply(&mut desk, SetTemplateTables { page, with }).unwrap();
    assert_eq!(mixes_no_templates(&mut desk), 4);
    let set = SetAutomation {
        automation: ordinary,
        setup: Box::new(adds(&epics, &[&tickets])),
    };
    apply(&mut laptop, set).unwrap();
    let setup = Box::new(adds(&own, &[&own]));
    apply(&mut laptop, CreateAutomation { setup }).unwrap();
    let document = Document::Workspace;
    let mut theirs = laptop.into_store();
    let mut mine = desk.into_store();
    let known = mine.chunks(&document).unwrap();
    let sent = theirs.chunks(&document).unwrap().into_iter();
    let sent = sent.filter(|chunk| !known.contains(chunk));
    let writes: Vec<Write> = sent
        .map(|chunk| Write::Append {
            document: document.clone(),
            chunk,
        })
        .collect();
    mine.migrate(&writes).unwrap();
    let mut both = Workspace::open(mine).unwrap();
    assert_eq!(mixes_no_templates(&mut both), 5);
}

#[test]
fn an_agent_step_forgets_where_and_as_whom_it_ran_and_asks_again() {
    let mut r = Ready::new();
    let template = r.b.save(r.b.whole());
    let page = r.b.from(&template);
    let assigns = r.of(&page).remove(0);
    assert_eq!(assigns.role, Template::CanView.id());
    let made = thread(&assigns);
    assert_eq!(made.permissions, ThreadPermissions::Supervised);
    assert_eq!((made.access, made.ask_access), (None, true));
    assert_eq!(made.model, ModelPick::default());
    let step = assigns.setup.assigns().unwrap();
    assert_eq!(step.task, format!("Work on {{{}}}.", r.b.title));
    assert_eq!(step.missing(), [Missing::Project, Missing::Access]);
    let refused = r.switch(&assigns, true).unwrap_err();
    assert!(matches!(refused, Error::Refused(_)), "{refused:?}");
    let refused = r.b.w.test(&owner(), &assigns.id).unwrap_err();
    assert!(matches!(refused, Error::Refused(_)), "{refused:?}");

    let mut setup = assigns.setup.clone();
    let Step::Assign(step) = &mut setup.steps[0].act else {
        panic!("an agent step")
    };
    step.host = "desk".into();
    step.to = Assignee::Thread(Box::new(NewThread {
        root: "/code/api".into(),
        ask_access: false,
        together: false,
        ..thread(&assigns)
    }));
    let change = SetAutomation {
        automation: assigns.id.clone(),
        setup: Box::new(setup),
    };
    apply(&mut r.b.w, change).unwrap();
    r.switch(&assigns, true).unwrap();
    assert!(r.of(&page)[0].on);
}

#[test]
fn an_automation_comes_along_as_can_edit_at_most() {
    let mut r = Ready::new();
    let adds = r.b.w.automations().unwrap().pop().unwrap().id;
    let expected = [
        (Template::CanManage.id(), Template::CanEdit),
        (Template::CanEdit.id(), Template::CanEdit),
        (Template::CanSuggest.id(), Template::CanSuggest),
        (Template::CanComment.id(), Template::CanComment),
        (Template::CanView.id(), Template::CanView),
        (r.role.clone(), Template::CanView),
    ];
    for (given, brought) in expected {
        let role = SetAutomationRole {
            automation: adds.clone(),
            role: given,
        };
        let _ = apply(&mut r.b.w, role);
        let template = r.b.save(r.b.whole());
        let page = r.b.from(&template);
        for page in [template, page] {
            assert_eq!(r.of(&page).pop().unwrap().role, brought.id());
        }
    }
}

#[test]
fn a_page_step_needs_change_rights_on_every_table_its_pages_show() {
    let mut r = Ready::new();
    let elsewhere = area(&mut r.b.w, "Sales");
    let customers = table_in_area(&mut r.b.w, &elsewhere, "Customers");
    let guide = r.b.guide.clone();
    let shows = AddTableView {
        page: guide,
        after: None,
        table: customers.clone(),
        title: String::new(),
        tabs: Vec::new(),
    };
    apply(&mut r.b.w, shows).unwrap();
    let brief = r.b.save(copied(&[], true));
    let step = Step::CreatePage {
        template: brief,
        area: r.b.area.clone(),
        parent: None,
        title: None,
        row: false,
    };
    let added = Trigger::RowAdded(r.b.tickets.clone());
    let id = r.add("Write a brief", added, vec![step]);
    r.b.w.test(&owner(), &id).unwrap().outcome.unwrap();
    let protect = ProtectTable {
        table: customers,
        roles: Vec::new(),
    };
    apply(&mut r.b.w, protect).unwrap();
    let refused = r.b.w.test(&owner(), &id).unwrap().outcome.unwrap_err();
    assert!(
        matches!(&refused, Error::Denied { table, .. } if table == "Customers"),
        "{refused:?}"
    );
}

#[test]
fn leaving_automations_off_only_takes_the_reminder_away() {
    let mut r = Ready::new();
    let template = r.b.save(r.b.whole());
    let page = r.b.from(&template);
    let leave = LeaveAutomationsOff { page: page.clone() };
    apply(&mut r.b.w, leave.clone()).unwrap();
    let own = r.of(&page);
    assert_eq!(own.len(), 2);
    assert!(
        own.iter()
            .all(|known| !known.on && known.came_with.is_none())
    );
    assert_eq!(apply(&mut r.b.w, leave).unwrap_err(), Error::NoChange);
}

#[test]
fn a_page_step_makes_its_pages_where_the_new_page_is() {
    let mut r = Ready::new();
    let brief = r.b.save(Copied::default());
    let step = Step::CreatePage {
        template: brief.clone(),
        area: r.b.area.clone(),
        parent: Some(r.b.guide.clone()),
        title: Some(r.b.title.clone()),
        row: false,
    };
    let added = Trigger::RowAdded(r.b.tickets.clone());
    r.add("Write a brief", added, vec![step]);
    let template = r.b.save(r.b.whole());
    let sales = area(&mut r.b.w, "Sales");
    let from = CreatePageFrom {
        title: None,
        id: None,
        area: sales.clone(),
        parent: None,
        template,
    };
    let page = page_of(created(&mut r.b.w, from));
    let brought = r.of(&page).pop().unwrap();
    let there = r.b.w.pages(&sales).unwrap();
    let own = there.iter().find(|entry| entry.template).unwrap();
    let guide = there.iter().find(|entry| entry.parent.is_some());
    assert_eq!(
        brought.setup.steps,
        [Step::CreatePage {
            template: own.id.clone(),
            area: sales,
            parent: guide.map(|entry| entry.id.clone()),
            title: Some(r.b.title.clone()),
            row: false,
        }
        .into()]
    );
    assert_ne!(own.id, brief);
    let tickets = r.b.shown(&page, BlockKind::Database);
    assert_eq!(r.b.shown(&own.id, BlockKind::Database), tickets);
}

#[test]
fn an_agent_proposes_a_template_that_brings_automations() {
    let mut r = Ready::new();
    let scribe = scribe(&mut r.b.w, Template::CanManage);
    let with = r.b.save(r.b.whole());
    let plain = r.b.save(copied(&[(&r.b.epics, false)], false));
    let area = r.b.area.clone();
    let from = |template: &PageId| CreatePageFrom {
        title: None,
        id: None,
        area: area.clone(),
        parent: None,
        template: template.clone(),
    };
    let before = r.b.w.automations().unwrap();
    r.act(&scribe, from(&with)).unwrap();
    assert_eq!(r.b.w.automations().unwrap(), before);
    let proposal = r.b.w.proposals().unwrap().remove(0);
    let made = proposal.template().unwrap();
    assert_eq!((made.template, made.title, made.area), (&with, None, &area));
    let brought = "; Tables: “Tickets”, “Epics”; Automations, switched off: \
                   “Assign a ticket”, “Add an epic”";
    assert!(
        proposal.description.ends_with(brought),
        "{}",
        proposal.description
    );
    let narrow = role(&mut r.b.w, Vec::new(), Vec::new());
    allow_role(&mut r.b.w, narrow);
    let told = told_in_proposals(&mut r.b.w, &scribe);
    assert_eq!(told, "Created a Page from “Untitled”");
    allow_role(&mut r.b.w, Template::CanEdit.id());
    r.b.w
        .approve(&owner(), &Permission::Owner, &proposal.id)
        .unwrap();
    let after = r.b.w.automations().unwrap();
    assert_eq!(after.len(), before.len() + 2);
    assert!(after[before.len()..].iter().all(|known| !known.on));
    r.act(&scribe, from(&plain)).unwrap();
    assert!(r.b.w.proposals().unwrap().is_empty());
}

#[test]
fn an_agent_needs_to_read_every_table_a_template_shares() {
    let mut r = Ready::new();
    let elsewhere = area(&mut r.b.w, "Sales");
    let customers = table_in_area(&mut r.b.w, &elsewhere, "Customers");
    let shared = r.b.save(Copied::default());
    let shows = AddTableView {
        page: shared.clone(),
        after: None,
        table: customers,
        title: String::new(),
        tabs: Vec::new(),
    };
    let here = r.b.area.clone();
    allow_grant(&mut r.b.w, "t", Template::CanEdit, Some(here.clone()), None);
    let profile = AgentProfileId::new("scribe");
    let scribe =
        r.b.w
            .agent_actor("desk", "t", Some(&profile), &mut vec![])
            .unwrap();
    let from = CreatePageFrom {
        title: None,
        id: None,
        area: here,
        parent: None,
        template: shared,
    };
    r.act(&scribe, from.clone()).unwrap();
    apply(&mut r.b.w, shows).unwrap();
    let refused = r.act(&scribe, from).unwrap_err();
    assert!(matches!(refused, Error::Denied { .. }), "{refused:?}");
}
