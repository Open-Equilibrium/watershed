use super::{Flaky, apply, created, new_page};
use crate::{
    Assign, Assignee, AutomationId, AutomationSetup, BlockId, Created, Document, Error, FieldKind,
    ModelPick, Mutation, NewThread, PersonId, Place, RowId, StartState, Step, ThreadPermissions,
    Trigger, Workspace,
};

struct Shop {
    w: Workspace<Flaky>,
    table: BlockId,
    row: RowId,
    automation: AutomationId,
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
            area,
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
        };
        let setup = Box::new(setup);
        let Created::Automation(automation) = created(&mut w, Mutation::CreateAutomation { setup })
        else {
            panic!("an Automation")
        };
        let mut shop = Self {
            w,
            table,
            row,
            automation,
            start: String::new(),
        };
        shop.w.store.failing = true;
        assert!(matches!(shop.switch_on(), Err(Error::Storage(_))));
        assert!(!shop.on(), "neither saved nor armed");
        shop.w.store.failing = false;
        shop.switch_on().unwrap();
        assert!(shop.on());
        let owner = crate::Actor::Person(PersonId::new("benni"));
        let ran = shop.w.press(&owner, &shop.table, &shop.row, &button);
        assert_eq!(ran.unwrap()[0].outcome, Ok(None));
        shop.start = shop.w.starts().unwrap().remove(0).id;
        shop.w.confirm_starts(&[shop.start.clone()]).unwrap();
        assert!(shop.w.send_start(&shop.start, "t1").unwrap());
        shop
    }

    fn switch_on(&mut self) -> Result<crate::Applied, Error> {
        let automation = self.automation.clone();
        let on = true;
        apply(&mut self.w, Mutation::SetAutomationOn { automation, on })
    }

    fn on(&mut self) -> bool {
        self.w.automations().unwrap()[0].on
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
    let mut shop = Shop::sending();
    shop.w.store.failing = true;
    let start = shop.start.clone();
    let failed = shop.w.accept_start(&start, None);
    assert!(matches!(failed, Err(Error::Storage(_))));
    shop.w.store.failing = false;
    assert!(shop.waits());
    assert_eq!(shop.rows(), 1);
    assert!(shop.w.row_of_thread("desk", "t1").unwrap().is_none());

    let ran = shop.w.accept_start(&start, None).unwrap().unwrap();
    assert!(ran.outcome.unwrap().is_some());
    assert_eq!(shop.rows(), 2, "its steps ran once");
    assert!(shop.w.starts().unwrap().is_empty());
    assert!(shop.w.row_of_thread("desk", "t1").unwrap().is_some());
    assert_eq!(shop.w.accept_start(&start, None).unwrap(), None);
    assert_eq!(shop.rows(), 2);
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
        let order = shop.w.start_order(&start);
        assert!(matches!(order, Err(Error::Storage(_))), "{order:?}");
        let accepted = shop.w.accept_start(&start, None);
        assert!(matches!(accepted, Err(Error::Storage(_))), "{accepted:?}");
        fail(&mut shop, false);
        assert!(shop.waits());
        assert_eq!(shop.w.start_order(&start).unwrap().unwrap().stale, None);
    }
}
