use super::{Flaky, apply, created, new_page};
use crate::workspace::Written;
use crate::workspace_commit::Turn;
use crate::{
    AgentsAnswer, Allows, AskState, Assign, Assignee, AutomationId, AutomationSetup, BlockId,
    Created, Document, EntryQuery, Error, FieldKind, Fill, Grant, ModelPick, Mutation, NewThread,
    Origin, OutsideState, Permission, PersonId, Place, RoleId, RoleSetup, RowId, RowsDeed,
    RowsShown, StartState, Step, Store, Target, ThreadPermissions, Trigger, Unsure, Workspace,
    database, model,
};

struct Shop {
    w: Workspace<Flaky>,
    table: BlockId,
    row: RowId,
    automation: AutomationId,
    role: RoleId,
    start: String,
}

fn assign() -> Assign {
    Assign {
        host: "desk".into(),
        host_name: "This Mac".into(),
        to: Assignee::Thread(Box::new(NewThread {
            root: "/code".into(),
            project: "code".into(),
            model: ModelPick {
                instance: "claude".into(),
                model: "opus".into(),
                options: Vec::new(),
                toggles: Vec::new(),
            },
            permissions: ThreadPermissions::Supervised,
            access: None,
            ask_access: false,
            together: false,
        })),
        task: "Fix it.".into(),
        field: None,
    }
}

impl Shop {
    fn sending() -> Self {
        let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
        let (area, _) = new_page(&mut w);
        let table = Mutation::CreateTable {
            area: area.clone(),
            name: "Tickets".into(),
            id: None,
        };
        let Created::Table(table) = created(&mut w, table) else {
            panic!("a Table")
        };
        let field = Mutation::AddField {
            block: table.clone(),
            place: Place::Last,
            name: "Assign".into(),
            kind: FieldKind::Button,
        };
        let Created::Field(button) = created(&mut w, field) else {
            panic!("a field")
        };
        let row = Mutation::AddRow {
            block: table.clone(),
            place: Place::Last,
            cells: Vec::new(),
        };
        let Created::Row(row) = created(&mut w, row) else {
            panic!("a row")
        };
        let setup = AutomationSetup {
            name: "Assign".into(),
            trigger: Some(Trigger::Clicked(table.clone(), button.clone())),
            conditions: Vec::new(),
            steps: vec![
                Step::Assign(Box::new(assign())).into(),
                Step::AddRow {
                    table: table.clone(),
                    cells: Vec::new(),
                }
                .into(),
            ],
            outside: false,
        };
        let setup = Box::new(setup);
        let Created::Automation(automation) = created(&mut w, Mutation::CreateAutomation { setup })
        else {
            panic!("an Automation")
        };
        let setup = RoleSetup {
            name: "Narrow".into(),
            grants: vec![Grant {
                target: Target::Area(area),
                allows: Allows {
                    read: true,
                    apply: true,
                    ..Allows::default()
                },
            }],
            sensitive: Vec::new(),
        };
        let Created::Role(role) = created(&mut w, Mutation::CreateRole { setup }) else {
            panic!("a Role")
        };
        let set = Mutation::SetAutomationRole {
            automation: automation.clone(),
            role: role.clone(),
        };
        apply(&mut w, set).unwrap();
        let mut shop = Self {
            w,
            table,
            row,
            automation,
            role,
            start: String::new(),
        };
        shop.switch(true).unwrap();
        assert!(shop.on() && shop.armed());
        let owner = crate::Actor::Person(PersonId::new("benni"));
        let ran = shop.w.press(&owner, &shop.table, &shop.row, &button);
        assert_eq!(ran.unwrap()[0].outcome, Ok(None));
        shop.start = shop.w.starts().unwrap().remove(0).id;
        shop.w.confirm_starts(&[shop.start.clone()], &[]).unwrap();
        assert!(shop.w.send_start(&shop.start, "t1", None).unwrap());
        shop
    }

    fn switch(&mut self, on: bool) -> Result<crate::Applied, Error> {
        let automation = self.automation.clone();
        apply(&mut self.w, Mutation::SetAutomationOn { automation, on })
    }

    fn on(&mut self) -> bool {
        self.w.automations().unwrap()[0].on
    }

    fn armed(&mut self) -> bool {
        let armed = self
            .w
            .store
            .inner
            .kept_under(crate::KeptKind::Armed, "")
            .unwrap();
        armed.len() == 1
    }

    fn cut_short(&mut self, writes: usize, change: impl FnOnce(&mut Self) -> bool) -> bool {
        self.w.store.writes_left = Some(writes);
        let saved = change(self);
        let unused = self.w.store.writes_left.take() != Some(0);
        assert!(saved || !unused, "it failed with writes left");
        saved && unused
    }

    fn rows(&mut self) -> usize {
        self.w.database_index(&self.table).unwrap().1.rows.len()
    }

    fn waits(&mut self) -> bool {
        let starts = self.w.starts().unwrap();
        starts.len() == 1 && starts[0].state == StartState::Sending
    }
}

#[test]
fn an_acceptance_is_saved_whole_or_not_at_all() {
    let mut whole = false;
    for writes in 0..9 {
        let mut shop = Shop::sending();
        let start = shop.start.clone();
        let mut saved = false;
        whole = shop.cut_short(writes, |shop| {
            saved = shop.w.accept_start(&start, None, None).is_ok();
            saved
        });
        assert_eq!(shop.waits(), !saved, "after {writes} writes");
        assert_eq!(shop.rows(), if saved { 2 } else { 1 });
        let known = shop.w.row_of_thread("desk", "t1").unwrap();
        assert_eq!(known.is_some(), saved);
        if whole {
            break;
        }
    }
    assert!(whole);

    let mut shop = Shop::sending();
    let start = shop.start.clone();
    let ran = shop.w.accept_start(&start, None, None).unwrap().unwrap();
    assert!(ran.outcome.unwrap().is_some());
    assert_eq!(shop.rows(), 2, "its steps ran once");
    assert!(shop.w.starts().unwrap().is_empty());
    assert!(shop.w.row_of_thread("desk", "t1").unwrap().is_some());
    assert_eq!(shop.w.accept_start(&start, None, None).unwrap(), None);
    assert_eq!(shop.rows(), 2);
}

#[test]
fn steps_that_could_not_be_read_once_run_with_the_next_try() {
    let mut shop = Shop::sending();
    let start = shop.start.clone();
    shop.w.docs.clear();
    shop.w.store.unreadable_once = Some(Document::Table(shop.table.clone()));
    let failed = shop.w.accept_start(&start, None, None);
    assert!(matches!(failed, Err(Error::Storage(_))), "{failed:?}");
    assert!(shop.waits());
    let ran = shop.w.accept_start(&start, None, None).unwrap().unwrap();
    assert!(ran.outcome.unwrap().is_some());
    assert_eq!(shop.rows(), 2);
}

#[test]
fn switching_on_is_saved_and_armed_whole_or_not_at_all() {
    let mut shop = Shop::sending();
    for on in [false, true] {
        let whole = (0..9).any(|writes| {
            if shop.on() == on {
                shop.switch(!on).unwrap();
            }
            assert_eq!((shop.on(), shop.armed()), (!on, !on));
            let mut saved = false;
            let whole = shop.cut_short(writes, |shop| {
                saved = shop.switch(on).is_ok();
                saved
            });
            let now = (shop.on(), shop.armed());
            assert_eq!(now, (saved == on, saved == on), "after {writes} writes");
            whole
        });
        assert!(whole, "switched to {on}");
    }
}

#[test]
fn an_unreadable_store_never_reads_as_a_deleted_or_changed_automation() {
    let mut shop = Shop::sending();
    let start = shop.start.clone();
    let failures: [fn(&mut Shop, bool); 3] = [
        |shop, failing| shop.w.store.device_failing = failing,
        |shop, failing| {
            shop.w.docs.clear();
            shop.w.store.unreadable = failing.then_some(Document::Workspace);
        },
        |shop, failing| {
            shop.w.docs.clear();
            let table = Document::Table(shop.table.clone());
            shop.w.store.unreadable = failing.then_some(table);
        },
    ];
    for fail in failures {
        fail(&mut shop, true);
        let order = shop.w.start_order(&start, None);
        assert!(matches!(order, Err(Error::Storage(_))), "{order:?}");
        let accepted = shop.w.accept_start(&start, None, None);
        assert!(matches!(accepted, Err(Error::Storage(_))), "{accepted:?}");
        fail(&mut shop, false);
        assert!(shop.waits());
        assert_eq!(
            shop.w.start_order(&start, None).unwrap().unwrap().stale,
            None
        );
    }
}

#[test]
fn a_role_another_device_deleted_sends_nothing() {
    let mut shop = Shop::sending();
    let order = shop.w.start_order(&shop.start, None).unwrap().unwrap();
    assert!(order.message.contains("Fix it."));
    let doc = shop.w.doc(&Document::Workspace).unwrap();
    let roles = model::top(doc, "roles").unwrap();
    let role = model::live_in(doc, &roles, shop.role.as_str()).unwrap();
    model::mark_deleted(doc, &role).unwrap();
    let order = shop.w.start_order(&shop.start, None).unwrap().unwrap();
    assert_eq!((order.title.as_str(), order.message.as_str()), ("", ""));
    assert!(order.stale.unwrap().contains("deleted"));
}

#[test]
fn a_start_kept_before_comments_could_start_agents_is_still_read() {
    let mut shop = Shop::sending();
    let known = shop.w.starts().unwrap();
    let id = |digit: &str| digit.repeat(32);
    let kept = serde_json::json!({
        "id": id("7"),
        "automation": shop.automation,
        "role": shop.role,
        "name": "Assign",
        "setup": "as it was",
        "test": false,
        "table": shop.table,
        "row": id("8"),
        "to": assign(),
        "thread": null,
        "cause": null,
        "state": "Ready",
    });
    let keep = crate::Write::Keep {
        kind: crate::KeptKind::Start,
        id: format!("{} {}", shop.table, id("8")),
        value: Some(kept.to_string()),
    };
    shop.w.store.migrate(&[keep]).unwrap();
    let starts = shop.w.starts().unwrap();
    assert_eq!(starts.len(), 2);
    assert!(starts.contains(&known[0]));
    let old = starts.iter().find(|start| start.id == id("7")).unwrap();
    assert_eq!((&old.to, &old.state), (&assign(), &StartState::Ready));
    let crate::StartFor::Row { name, table, .. } = &old.what else {
        panic!("a row, got {:?}", old.what)
    };
    assert_eq!((name.as_str(), table), ("Assign", &shop.table));
}

#[test]
fn a_row_moves_once_its_agent_has_started_and_takes_the_agent_along() {
    let mut shop = Shop::sending();
    let (_, page) = new_page(&mut shop.w);
    let area = shop.w.area_of(&page).unwrap();
    let done = Mutation::CreateTable {
        area,
        name: "Done".into(),
        id: None,
    };
    let Created::Table(done) = created(&mut shop.w, done) else {
        panic!("a Table")
    };
    let moving = Mutation::MoveRows {
        from: shop.table.clone(),
        rows: vec![shop.row.clone()],
        to: done.clone(),
        fields: Vec::new(),
        apart: false,
    };
    let refused = apply(&mut shop.w, moving.clone()).unwrap_err();
    let Error::Refused(reason) = refused else {
        panic!("{refused:?}")
    };
    assert!(reason.starts_with("An agent is being assigned to"));
    let start = shop.start.clone();
    shop.w.accept_start(&start, None, None).unwrap().unwrap();

    let Created::Rows(moved) = created(&mut shop.w, moving) else {
        panic!("rows")
    };
    let at = |shop: &mut Shop| {
        let row = shop.w.row_of_thread("desk", "t1").unwrap();
        row.map(|row| (row.table, row.row))
    };
    let here = Some((done.clone(), moved[0].clone()));
    let threads = |shop: &mut Shop| -> Vec<String> {
        let workers = shop.w.row_workers(&done, &moved).unwrap();
        workers
            .into_iter()
            .map(|(_, worker)| worker.thread)
            .collect()
    };
    assert_eq!(at(&mut shop), here);
    assert_eq!(threads(&mut shop), ["t1"]);
    let owner = crate::Actor::Person(PersonId::new("benni"));
    let block = shop.table.clone();
    apply(&mut shop.w, Mutation::DeleteTable { block }).unwrap();
    let source = crate::Purge::Table(shop.table.clone());
    shop.w.purge(&owner, &source).unwrap();
    assert_eq!(at(&mut shop), here);
    assert_eq!(threads(&mut shop), ["t1"]);
}

#[test]
fn a_change_that_fails_before_it_is_written_leaves_nothing_staged() {
    for failing in [false, true] {
        let mut shop = Shop::sending();
        let table = shop.table.clone();
        let (doc, index) = shop.w.table_index(&table).unwrap();
        let added = database::add_row(doc, index, &table, Place::Last).unwrap();
        let owner = crate::Actor::Person(PersonId::new("benni"));
        let document = Document::Table(table.clone());
        let mutation = if failing {
            Mutation::SetAutomationRole {
                automation: shop.automation.clone(),
                role: shop.role.clone(),
            }
        } else {
            Mutation::SetOutsideRow {
                block: table,
                row: added,
                state: OutsideState::LetThrough,
                left_out: Vec::new(),
            }
        };
        shop.w.store.device_failing = failing;
        let refused = shop.w.commit(Turn {
            actor: owner.clone(),
            origin: Origin::Ui,
            permission: Permission::Owner,
            approver: (!failing).then_some(owner),
            mutation,
            prelude: Written::default(),
        });
        match failing {
            true => assert!(matches!(refused, Err(Error::Storage(_))), "{refused:?}"),
            false => assert_eq!(refused, Err(Error::NotAllowed)),
        }
        assert!(!shop.w.written(&[document]));
        shop.w.store.device_failing = false;
        assert_eq!(shop.rows(), 1);
    }
}

#[test]
fn a_button_the_disk_stopped_halfway_changes_no_row() {
    let mut shop = Shop::sending();
    let table = shop.table.clone();
    let add = Mutation::AddField {
        block: table.clone(),
        place: Place::Last,
        name: "Follow up".into(),
        kind: FieldKind::Button,
    };
    let Created::Field(button) = created(&mut shop.w, add) else {
        panic!("a field")
    };
    let follow = Step::AddRow {
        table: table.clone(),
        cells: Vec::new(),
    };
    let setup = Box::new(AutomationSetup {
        name: "Follow up".into(),
        trigger: Some(Trigger::Clicked(table.clone(), button.clone())),
        conditions: Vec::new(),
        steps: vec![follow.into()],
        outside: false,
    });
    created(&mut shop.w, Mutation::CreateAutomation { setup });
    let mut rows = vec![shop.row.clone()];
    for _ in 0..2 {
        let add = Mutation::AddRow {
            block: table.clone(),
            place: Place::Last,
            cells: Vec::new(),
        };
        let Created::Row(row) = created(&mut shop.w, add) else {
            panic!("a row")
        };
        rows.push(row);
    }
    let press = RowsDeed::Press {
        table,
        rows,
        field: button,
    };
    let shown = RowsShown {
        query: super::row_query(),
        groups: Vec::new(),
    };
    let owner = crate::Actor::Person(PersonId::new("benni"));
    let mut whole = false;
    for writes in 0..9 {
        let mut done = None;
        whole = shop.cut_short(writes, |shop| {
            let (press, agents) = (press.clone(), AgentsAnswer::default());
            let pressed = shop
                .w
                .change_together(&owner, Origin::Ui, press, &shown, &agents);
            done = Some(pressed.is_ok());
            pressed.is_ok()
        });
        if whole {
            break;
        }
        assert_eq!((done, shop.rows()), (Some(false), 3));
        shop.w.docs.clear();
        assert_eq!(shop.rows(), 3);
    }
    assert!(whole);
    assert_eq!(shop.rows(), 6);
}

#[test]
fn an_approval_that_fails_leaves_the_proposal_open() {
    let mut shop = Shop::sending();
    let owner = crate::Actor::Person(PersonId::new("benni"));
    let setup = RoleSetup {
        name: "Wide".into(),
        grants: vec![Grant {
            target: Target::Workspace,
            allows: Allows::ALL,
        }],
        sensitive: Vec::new(),
    };
    let Created::Role(role) = created(&mut shop.w, Mutation::CreateRole { setup }) else {
        panic!("a Role")
    };
    let actor = super::commands::agent(&mut shop.w, role);
    let automation = shop.automation.clone();
    let mut setup = Box::new(shop.w.automations().unwrap().remove(0).setup);
    setup.name = "Renamed".into();
    let mutation = Mutation::SetAutomation { automation, setup };
    let request = crate::Request {
        actor,
        origin: Origin::Cli,
        mutation,
    };
    shop.w.apply(request).unwrap();
    let proposal = shop.w.proposals().unwrap().remove(0).id;
    shop.w.store.device_failing = true;
    let refused = shop.w.approve(&owner, &Permission::Owner, &proposal);
    assert!(matches!(refused, Err(Error::Storage(_))), "{refused:?}");
    shop.w.store.device_failing = false;
    let area = Mutation::CreateArea {
        id: None,
        name: "Later".into(),
    };
    created(&mut shop.w, area);
    let mut w = Workspace::open(shop.w.into_store()).unwrap();
    assert_eq!(w.proposals().unwrap().len(), 1);
    w.approve(&owner, &Permission::Owner, &proposal).unwrap();
    assert_eq!(w.automations().unwrap()[0].setup.name, "Renamed");
}

#[test]
fn a_confirmation_that_fails_confirms_nothing() {
    let mut whole = false;
    for writes in 0..9 {
        let mut shop = Shop::sending();
        let button = Mutation::AddField {
            block: shop.table.clone(),
            place: Place::Last,
            name: "Urgent".into(),
            kind: FieldKind::Checkbox,
        };
        let Created::Field(urgent) = created(&mut shop.w, button) else {
            panic!("a field")
        };
        let name = shop.w.database(&shop.table).unwrap().unwrap().fields[0]
            .id
            .clone();
        for _ in 0..2 {
            let setup = Box::new(AutomationSetup {
                name: "Triage".into(),
                trigger: Some(Trigger::RowAdded(shop.table.clone())),
                conditions: Vec::new(),
                steps: vec![
                    Step::Fill(Box::new(Fill {
                        read: vec![name.clone()],
                        fill: vec![urgent.clone()],
                        instruction: String::new(),
                        like: 0,
                        unsure: Unsure::default(),
                    }))
                    .into(),
                ],
                outside: false,
            });
            let made = created(&mut shop.w, Mutation::CreateAutomation { setup });
            let Created::Automation(automation) = made else {
                panic!("an Automation")
            };
            let on = true;
            apply(&mut shop.w, Mutation::SetAutomationOn { automation, on }).unwrap();
        }
        let row = Mutation::AddRow {
            block: shop.table.clone(),
            place: Place::Last,
            cells: Vec::new(),
        };
        created(&mut shop.w, row);
        let asks = shop.w.asks().unwrap();
        let [confirmed, declined] = &asks[..] else {
            panic!("two runs wait, not {asks:?}")
        };
        assert_eq!(confirmed.state, AskState::Unconfirmed);
        let (confirmed, declined) = ([confirmed.id.clone()], [declined.id.clone()]);
        let mut saved = false;
        whole = shop.cut_short(writes, |shop| {
            saved = shop.w.confirm_asks(&confirmed, &declined).is_ok();
            saved
        });
        let asks = shop.w.asks().unwrap();
        let known = asks.iter().find(|ask| ask.id == confirmed[0]).unwrap();
        assert_eq!(known.state == AskState::Ready, saved, "{writes} writes");
        if whole {
            assert_eq!(asks.len(), 1);
            break;
        }
    }
    assert!(whole);
}

#[test]
fn a_page_of_history_looks_the_parts_of_its_runs_up_together() {
    let mut shop = Shop::sending();
    let log = shop.table.clone();
    let setup = Box::new(AutomationSetup {
        name: "Log".into(),
        trigger: Some(Trigger::RowAdded(log.clone())),
        conditions: Vec::new(),
        steps: vec![
            Step::AddRow {
                table: log.clone(),
                cells: Vec::new(),
            }
            .into(),
        ],
        outside: false,
    });
    created(&mut shop.w, Mutation::CreateAutomation { setup });
    for _ in 0..6 {
        let row = Mutation::AddRow {
            block: log.clone(),
            place: Place::Last,
            cells: Vec::new(),
        };
        assert_eq!(apply(&mut shop.w, row).unwrap().ran.len(), 1);
    }
    let mut query = EntryQuery {
        page: None,
        actor: None,
        origin: Some(Origin::Automation),
        before: None,
        block: None,
        agents: false,
        to_review: false,
        limit: 1,
    };
    query.before = Some(shop.w.entries(&query).unwrap().entries[0].cursor.clone());
    query.limit = 5;
    shop.w.store.targeted = 0;
    assert_eq!(shop.w.entries(&query).unwrap().entries.len(), 5);
    assert_eq!(shop.w.store.targeted, 2);
}

#[test]
fn a_row_held_after_manual_start_cannot_send_the_message() {
    let mut shop = Shop::sending();
    let (doc, index) = shop.w.table_index(&shop.table).unwrap();
    database::mark_copy(doc, index, &shop.table, &shop.row, &crate::Outside::shown()).unwrap();
    assert!(shop.w.unsend_start(&shop.start, "t1").unwrap());
    let owner = crate::Actor::Person(PersonId::new("benni"));
    assert!(shop.w.start_outside(&owner, &shop.start).unwrap());
    let order = shop.w.start_order(&shop.start, None).unwrap().unwrap();
    assert!(order.message.contains("Fix it."));
    let (doc, index) = shop.w.table_index(&shop.table).unwrap();
    database::hold(doc, index, &shop.table, &shop.row, &[]).unwrap();
    assert!(!shop.w.send_start(&shop.start, "t1", None).unwrap());
}
