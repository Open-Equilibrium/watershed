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

struct Several {
    w: Workspace,
    template: PageId,
    view: ViewId,
    tasks: BlockId,
    bugs: BlockId,
    requests: BlockId,
    people: BlockId,
}

type Told = (Vec<(String, Vec<BlockId>)>, Vec<String>);

impl Several {
    fn new() -> Self {
        let (mut w, here, _) = private_page("Start");
        let draft = page(&mut w, &here, None, "Draft");
        let template = as_template(&mut w, &draft, copied(&[], true));
        let mut sheet = |name: &str, more: &[(&str, Kind)]| {
            let table = table_in_area(&mut w, &here, name);
            let title = w.database(&table).unwrap().unwrap().fields[0].id.clone();
            for (name, kind) in more {
                field(&mut w, &table, name, *kind);
            }
            for at in 1..3 {
                let row = common::row(&mut w, &table);
                let text = Cell::Text(format!("{name} {at}"));
                set_cell(&mut w, &table, &row, &title, text);
            }
            table
        };
        let tasks = sheet("Tasks", &[("Assignee", Kind::Text)]);
        let bugs = sheet(
            "Bugs",
            &[("Assignee", Kind::Text), ("Effort", Kind::Number)],
        );
        let requests = sheet("Requests", &[("Owner", Kind::Text)]);
        let people = sheet("People", &[]);
        let add = AddTableView {
            page: template.clone(),
            after: None,
            table: tasks.clone(),
            title: "Everything".into(),
            tabs: Vec::new(),
        };
        let (_, view) = block(&mut w, add);
        show(&mut w, &template, &people);
        let mut several = Self {
            w,
            template,
            view,
            tasks,
            bugs,
            requests,
            people,
        };
        several.choose(true);
        let owner = JoinField {
            page: several.template.clone(),
            view: several.view.clone(),
            table: several.requests.clone(),
            field: several.field(&several.requests.clone(), "Owner"),
            column: Some(several.column("Assignee")),
        };
        apply(&mut several.w, owner).unwrap();
        let request = several.w.rows(&several.requests, &all()).unwrap().rows[1].clone();
        let first = MoveViewRow {
            page: several.template.clone(),
            view: several.view.clone(),
            block: several.requests.clone(),
            row: request.id,
            place: Place::First,
            group: None,
            from: None,
            sub: None,
        };
        apply(&mut several.w, first).unwrap();
        several
    }

    fn field(&mut self, table: &BlockId, name: &str) -> FieldId {
        let fields = self.w.database(table).unwrap().unwrap().fields;
        fields
            .into_iter()
            .find(|field| field.name == name)
            .unwrap()
            .id
    }

    fn column(&mut self, name: &str) -> FieldId {
        let shown = self
            .w
            .joined_tables(&Permission::Owner, &self.template, &self.view);
        let mut columns = shown.unwrap().columns.into_iter();
        columns
            .find(|column| column.field.name == name)
            .unwrap()
            .field
            .id
    }

    fn choose(&mut self, requests: bool) {
        let mut tables = self.shown();
        tables.retain(|table| *table != self.requests);
        if tables.len() == 1 {
            tables.push(self.bugs.clone());
        }
        tables.extend(requests.then(|| self.requests.clone()));
        let choose = SetViewTables {
            page: self.template.clone(),
            view: self.view.clone(),
            tables,
        };
        apply(&mut self.w, choose).unwrap();
    }

    fn shown(&mut self) -> Vec<BlockId> {
        let view = self.w.view(&self.template, &self.view).unwrap().unwrap();
        view.tables().to_vec()
    }

    fn told(&mut self) -> Told {
        let shown = self
            .w
            .joined_tables(&Permission::Owner, &self.template, &self.view);
        let columns = shown.unwrap().columns.into_iter();
        let columns = columns.map(|column| {
            let members = column.members.into_iter().map(|member| member.table);
            (column.field.name, members.collect())
        });
        let columns = columns.collect();
        let rows = self
            .w
            .joined_rows(&Permission::Owner, &self.template, &self.view, &all());
        let mut names = Vec::new();
        for JoinedRow { table, row, .. } in rows.unwrap().rows {
            let title = self.w.database(&table).unwrap().unwrap().fields[0]
                .id
                .clone();
            match row.cell(&title) {
                Some(Cell::Text(text)) => names.push(text.clone()),
                other => panic!("a title, not {other:?}"),
            }
        }
        (columns, names)
    }
}

#[test]
fn a_view_that_shows_no_joining_table_is_left_as_it_is() {
    let mut several = Several::new();
    let whole = several.told();
    assert_eq!(whole.1[0], "Requests 2");
    several.choose(false);
    let kept = |several: &mut Several| {
        let view = several.w.view(&several.template, &several.view);
        view.unwrap().unwrap()
    };
    let before = kept(&mut several);
    let join = joins(&several.template, copied(&[(&several.people, true)], false));
    apply(&mut several.w, join).unwrap();
    assert_eq!(kept(&mut several), before);
    several.choose(true);
    assert_eq!(several.told(), whole);
}

#[test]
fn a_table_another_device_puts_back_finds_its_columns_and_rows_where_they_were() {
    let mut several = Several::new();
    let whole = several.told();
    let effort = several.column("Effort");
    several.choose(false);
    let tab = several.w.view(&several.template, &several.view);
    let tab = tab.unwrap().unwrap().tabs[0].id.clone();
    let shown = ShowColumn {
        page: several.template.clone(),
        view: several.view.clone(),
        column: effort.clone(),
        shown: true,
    };
    apply(&mut several.w, shown).unwrap();
    let group = SetTabGroup {
        page: several.template.clone(),
        view: several.view.clone(),
        tab,
        group: Some(effort.clone()),
    };
    apply(&mut several.w, group).unwrap();
    let store = several.w.into_store();
    let [desk, laptop] = [store.clone(), store].map(|store| Workspace::open(store).unwrap());
    several.w = laptop;
    several.choose(true);
    let laptop = std::mem::replace(&mut several.w, desk);
    let join = joins(&several.template, copied(&[(&several.bugs, true)], false));
    apply(&mut several.w, join).unwrap();
    assert_eq!(several.column("Effort"), effort);
    let own = several.shown()[1].clone();
    assert_ne!(own, several.bugs);
    let documents = [
        Document::Workspace,
        Document::Page(several.template.clone()),
        Document::Table(several.requests.clone()),
    ];
    let desk = std::mem::replace(&mut several.w, workspace());
    several.w = merged(desk, laptop, &documents);
    let shown = [several.tasks.clone(), own.clone(), several.requests.clone()];
    assert_eq!(several.shown(), shown);
    let mut expected = whole;
    for (_, members) in &mut expected.0 {
        for table in members {
            if *table == several.bugs {
                table.clone_from(&own);
            }
        }
    }
    assert_eq!(several.told(), expected);
    assert_eq!(several.column("Effort"), effort);
}

#[test]
fn a_page_step_loses_a_parent_whose_row_stays_out() {
    let mut b = Board::new();
    let tickets = b.tickets.clone();
    let away = area(&mut b.w, "Plans");
    let plans = table_in_area(&mut b.w, &away, "Plans");
    let plan = common::row(&mut b.w, &plans);
    let plan = b.w.row_page(&plans, &plan).unwrap();
    let guide = page(&mut b.w, &away, None, "Guide");
    let notes = as_template(&mut b.w, &guide, copied(&[], true));
    let template = b.save(copied(&[(&tickets, true)], true));
    let own = b.shown(&template, BlockKind::Database);
    show(&mut b.w, &template, &plans);
    makes_below(&mut b, &own, notes, &away, &plan);
    let before = state(&mut b, &template);
    let join = joins(&template, copied(&[(&plans, false)], false));
    let changed = apply(&mut b.w, join).unwrap();
    let steps = own_automation(&mut b, &template).setup.steps;
    let Step::CreatePage { area, parent, .. } = &steps[0].act else {
        panic!("a step that makes a Page");
    };
    assert_eq!((area, parent), (&away, &None));
    b.w.revert(&owner(), &[changed.action]).unwrap();
    assert_eq!(state(&mut b, &template), before);
}

#[test]
fn an_agent_changes_no_automation_that_uses_a_template_it_may_not_read() {
    let mut b = Board::new();
    let (here, tickets) = (b.area.clone(), b.tickets.clone());
    let plans = table_in_area(&mut b.w, &here, "Plans");
    let plan = common::row(&mut b.w, &plans);
    let plan = b.w.row_page(&plans, &plan).unwrap();
    let away = area(&mut b.w, "Secret");
    let hidden = page(&mut b.w, &away, None, "Hidden");
    let hidden = as_template(&mut b.w, &hidden, copied(&[], true));
    let template = b.save(copied(&[(&tickets, true)], true));
    let own = b.shown(&template, BlockKind::Database);
    show(&mut b.w, &template, &plans);
    makes_below(&mut b, &own, hidden, &here, &plan);
    allow_grant(&mut b.w, "t", Access::CanEdit, Some(here), None);
    let profile = AgentProfileId::new("scribe");
    let agent = b.w.agent_actor("desk", "t", Some(&profile), &mut vec![]);
    let agent = agent.unwrap();
    let before = state(&mut b, &template);
    let join = joins(&template, copied(&[(&plans, true)], false));
    let refused = asks(&mut b, &agent, join).unwrap_err();
    let nameless = Error::Denied {
        capability: Capability::Read,
        table: String::new(),
    };
    assert_eq!(refused, nameless);
    assert!(b.w.proposals().unwrap().is_empty());
    assert_eq!(state(&mut b, &template), before);
}
