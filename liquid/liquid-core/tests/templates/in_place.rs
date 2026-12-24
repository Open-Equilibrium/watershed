use super::brought_templates::{as_template, fills, on_new_row, page};
use super::*;
use automerge::AutoCommit;
use liquid_core::{
    Actor, AgentProfileId, Automation, Document, MemoryStore, Origin, Permission, Request, Step,
    Store, Template as Access, Write,
};

fn board() -> (Board, PageId, BlockId) {
    let mut b = Board::new();
    let (area, tickets) = (b.area.clone(), b.tickets.clone());
    let draft = page(&mut b.w, &area, None, "Report");
    show(&mut b.w, &draft, &b.epics);
    let report = as_template(&mut b.w, &draft, copied(&[], true));
    let step = fills(&b, &report);
    on_new_row(&mut b, &tickets, step);
    let template = b.save(copied(&[(&tickets, true)], true));
    let own = b.shown(&template, BlockKind::Database);
    (b, template, own)
}

fn joins(b: &Board, template: &PageId) -> Mutation {
    SetTemplateTables {
        page: template.clone(),
        with: copied(&[(&b.epics, true)], false),
    }
}

pub(super) fn state(b: &mut Board, template: &PageId) -> Vec<String> {
    let w = &mut b.w;
    let templates = w.templates().unwrap();
    let mut state = vec![format!("{:?} {templates:?}", w.automations().unwrap())];
    let views = w.views(template, 0, usize::MAX).unwrap();
    for view in &views {
        state.push(format!("{view:?}"));
        state.push(match view.kind {
            BlockKind::Section => format!("{:?}", w.section(template, &view.block).unwrap()),
            BlockKind::Chart => format!("{:?}", w.chart(template, &view.block).unwrap()),
            BlockKind::Calculation => {
                format!("{:?}", w.calculation(template, &view.block).unwrap())
            }
            _ => String::new(),
        });
    }
    for table in w.every_table().unwrap() {
        state.push(format!("{table:?}"));
        state.push(format!("{:?}", w.database(&table.id).unwrap()));
        state.push(format!("{:?}", w.rows(&table.id, &all()).unwrap().rows));
    }
    state
}

pub(super) fn merged(one: Workspace, other: Workspace, documents: &[Document]) -> Workspace {
    let [mut store, mut others] = [one.into_store(), other.into_store()];
    let read = |store: &mut MemoryStore, document: &Document| {
        AutoCommit::load(&store.chunks(document).unwrap().concat()).unwrap()
    };
    for document in documents {
        let mut doc = read(&mut store, document);
        doc.merge(&mut read(&mut others, document)).unwrap();
        let replace = Write::Replace {
            document: document.clone(),
            snapshot: doc.save(),
        };
        store.migrate(&[replace]).unwrap();
    }
    Workspace::open(store).unwrap()
}

pub(super) fn own_automation(b: &mut Board, template: &PageId) -> Automation {
    let mut own = b.w.automations().unwrap();
    own.retain(|automation| automation.template.as_ref() == Some(template));
    assert_eq!(own.len(), 1);
    own.remove(0)
}

fn first_row(b: &mut Board, table: &BlockId) -> RowId {
    b.w.rows(table, &all()).unwrap().rows[0].id.clone()
}

#[test]
fn the_parts_a_template_has_stay_themselves_when_a_table_joins_it() {
    let (mut b, template, own) = board();
    let parts = |b: &mut Board| {
        let views = b.w.views(&template, 0, usize::MAX).unwrap();
        let blocks: Vec<_> = views.into_iter().map(|v| (v.id, v.block)).collect();
        let kept = own_automation(b, &template);
        (blocks, first_row(b, &own), kept.id, kept.on, kept.role)
    };
    let before = parts(&mut b);
    let change = joins(&b, &template);
    apply(&mut b.w, change).unwrap();
    assert_eq!(parts(&mut b), before);

    let epics = b.linked(&own).unwrap();
    assert_ne!(epics, b.epics);
    let steps = own_automation(&mut b, &template).setup.steps;
    let Step::CreatePage { template, .. } = &steps[0].act else {
        panic!("a step that makes a Page");
    };
    assert_eq!(b.shown(template, BlockKind::Database), epics);
}

#[test]
fn what_another_device_changes_meanwhile_survives_a_table_that_joins() {
    let (mut b, template, own) = board();
    let ticket = first_row(&mut b, &own);
    let (title, epic, change) = (b.title.clone(), b.epic.clone(), joins(&b, &template));
    let store = b.w.into_store();
    let [mut desk, mut laptop] =
        [store.clone(), store].map(|store| Workspace::open(store).unwrap());
    apply(&mut desk, change).unwrap();
    let renamed = Cell::Text("Renamed on the laptop".into());
    set_cell(&mut laptop, &own, &ticket, &title, renamed.clone());
    let added = common::row(&mut laptop, &own);
    let (note, _) = section(&mut laptop, &template, None, "Written on the laptop");
    let documents = [
        Document::Workspace,
        Document::Page(template.clone()),
        Document::Table(own.clone()),
    ];
    b.w = merged(desk, laptop, &documents);

    assert_eq!(b.shown(&template, BlockKind::Database), own);
    let rows = b.w.rows(&own, &all()).unwrap().rows;
    assert!(rows.iter().any(|row| row.id == added));
    let kept = rows.iter().find(|row| row.id == ticket).unwrap();
    assert_eq!(kept.cell(&title), Some(&renamed));
    let epics = b.linked(&own).unwrap();
    assert_ne!(epics, b.epics);
    let first = first_row(&mut b, &epics);
    assert_eq!(kept.cell(&epic), Some(&Cell::Links(vec![first])));
    let text = b.w.section(&template, &note).unwrap().unwrap();
    assert!(format!("{text:?}").contains("Written on the laptop"));
}

#[test]
fn one_undo_takes_a_table_that_joined_out_again() {
    let (mut b, template, _) = board();
    let before = state(&mut b, &template);
    let change = joins(&b, &template);
    let changed = apply(&mut b.w, change).unwrap();
    assert_ne!(state(&mut b, &template), before);
    b.w.revert(&owner(), &[changed.action]).unwrap();
    assert_eq!(state(&mut b, &template), before);
}

pub(super) fn asks(b: &mut Board, actor: &Actor, mutation: Mutation) -> Result<Applied, Error> {
    b.w.apply(Request {
        actor: actor.clone(),
        origin: Origin::Ui,
        mutation,
    })
}

#[test]
fn a_table_an_agent_lets_join_waits_as_one_proposal() {
    let (mut b, template, own) = board();
    let agent = scribe(&mut b.w, Access::CanEdit);
    let before = state(&mut b, &template);
    let change = joins(&b, &template);
    let asked = asks(&mut b, &agent, change).unwrap();
    let Some(Created::Proposal(proposal)) = asked.created else {
        panic!("a Proposal, not {asked:?}");
    };
    assert_eq!(b.w.proposals().unwrap().len(), 1);
    assert_eq!(state(&mut b, &template), before);

    let done = b.w.approve(&owner(), &Permission::Owner, &proposal);
    assert_ne!(b.linked(&own).unwrap(), b.epics);
    b.w.revert(&owner(), &[done.unwrap().action]).unwrap();
    assert_eq!(state(&mut b, &template), before);
}

#[test]
fn an_agent_lets_no_table_join_a_template_with_a_table_it_may_not_change() {
    let (mut b, template, own) = board();
    let agent = scribe(&mut b.w, Access::CanEdit);
    let protect = ProtectTable {
        table: own,
        roles: Vec::new(),
    };
    apply(&mut b.w, protect).unwrap();
    let before = state(&mut b, &template);
    let change = joins(&b, &template);
    let refused = asks(&mut b, &agent, change);
    assert!(matches!(refused, Err(Error::Denied { .. })), "{refused:?}");
    assert!(b.w.proposals().unwrap().is_empty());
    assert_eq!(state(&mut b, &template), before);
}

pub(super) fn below(b: &mut Board, table: &BlockId, area: &AreaId, parent: &PageId) {
    let draft = page(&mut b.w, area, None, "Notes");
    let notes = as_template(&mut b.w, &draft, copied(&[], true));
    makes_below(b, table, notes, area, parent);
}

pub(super) fn makes_below(
    b: &mut Board,
    table: &BlockId,
    template: PageId,
    area: &AreaId,
    parent: &PageId,
) {
    let step = Step::CreatePage {
        template,
        area: area.clone(),
        parent: Some(parent.clone()),
        title: None,
        row: false,
    };
    on_new_row(b, table, step);
}

#[test]
fn what_an_agent_may_not_read_hinders_no_table_from_joining_where_nothing_changes_it() {
    let mut b = Board::new();
    let (here, tickets) = (b.area.clone(), b.tickets.clone());
    let template = b.save(copied(&[(&tickets, true)], true));
    let own = b.shown(&template, BlockKind::Database);
    let away = area(&mut b.w, "Secret");
    let plan = page(&mut b.w, &away, None, "Plan");
    below(&mut b, &own, &away, &plan);
    allow_grant(&mut b.w, "t", Access::CanEdit, Some(here), None);
    let profile = AgentProfileId::new("scribe");
    let agent = b.w.agent_actor("desk", "t", Some(&profile), &mut vec![]);
    let agent = agent.unwrap();
    let before = b.w.automations().unwrap();
    let change = joins(&b, &template);
    asks(&mut b, &agent, change).unwrap();
    assert_eq!(b.w.automations().unwrap(), before);
    assert_ne!(b.linked(&own).unwrap(), b.epics);
}

#[test]
fn a_page_step_goes_to_the_area_of_the_row_that_joined() {
    let mut b = Board::new();
    let tickets = b.tickets.clone();
    let away = area(&mut b.w, "Plans");
    let plans = table_in_area(&mut b.w, &away, "Plans");
    let plan = common::row(&mut b.w, &plans);
    let plan = b.w.row_page(&plans, &plan).unwrap();
    let template = b.save(copied(&[(&tickets, true)], true));
    let own = b.shown(&template, BlockKind::Database);
    show(&mut b.w, &template, &plans);
    below(&mut b, &own, &away, &plan);
    let joins = SetTemplateTables {
        page: template.clone(),
        with: copied(&[(&plans, true)], false),
    };
    apply(&mut b.w, joins).unwrap();
    let steps = own_automation(&mut b, &template).setup.steps;
    let Step::CreatePage { area, parent, .. } = &steps[0].act else {
        panic!("a step that makes a Page");
    };
    assert_ne!(parent.as_ref(), Some(&plan));
    assert_eq!(*area, b.area);
}
