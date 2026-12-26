use super::remote::{LINK, pair};
use super::*;
use liquid_core::{
    AgentsAgreed, AgentsAnswer, FieldMove, Filter, Match, Origin, Ran, RowsDeed, RowsShown,
    SharedThreads, TakenOut,
};

const MANY: usize = 5;

struct Group {
    t: Tickets,
    rows: Vec<RowId>,
}

impl Group {
    fn of(rows: usize) -> Self {
        Self::on(Tickets::new(), rows)
    }

    fn on(mut t: Tickets, rows: usize) -> Self {
        let mut all = vec![t.row.clone()];
        for at in 2..=rows {
            let (table, title) = (t.table.clone(), t.title.clone());
            let row = row(&mut t.w, &table);
            set_cell(&mut t.w, &table, &row, &title, Text(format!("Ticket {at}")));
            all.push(row);
        }
        let mut group = Self { t, rows: all };
        let setup = group.setup();
        group.t.change(setup);
        group.t.switch(true);
        group
    }

    fn setup(&self) -> AutomationSetup {
        let mut setup = self.t.setup();
        let Step::Assign(assign) = &mut setup.steps[0].act else {
            panic!("an assignment")
        };
        let Assignee::Thread(thread) = &mut assign.to else {
            panic!("a thread")
        };
        thread.together = true;
        setup
    }

    fn press(&mut self) -> Vec<Ran> {
        let (table, button) = (self.t.table.clone(), self.t.button.clone());
        press_rows(&mut self.t.w, &table, &self.rows, &button)
    }

    fn ready(&mut self) -> Vec<String> {
        self.press();
        let ids: Vec<String> = self.starts().into_iter().map(|start| start.id).collect();
        self.t.w.confirm_starts(&ids, &[]).unwrap();
        ids
    }

    fn starts(&mut self) -> Vec<liquid_core::Start> {
        self.t.w.starts().unwrap()
    }

    fn order(&mut self, id: &str) -> Order {
        self.t.w.start_order(id, self.t.over).unwrap().unwrap()
    }

    fn sent(&mut self, thread: &str) -> Vec<String> {
        let first = self.ready().remove(0);
        let rows = self.order(&first).rows;
        let ids: Vec<String> = rows.into_iter().map(|row| row.id).collect();
        assert!(self.t.w.send_starts(&ids, thread, None).unwrap());
        ids
    }

    fn accept(&mut self, id: &str) -> Ran {
        self.t
            .w
            .accept_start(id, None, Some(&other_agents()))
            .unwrap()
            .unwrap()
    }

    fn accepted(&mut self, thread: &str) -> Ran {
        let id = self.sent(thread).remove(0);
        self.accept(&id)
    }

    fn cells(&mut self, field: &FieldId) -> Vec<Cell> {
        let rows = self.t.w.rows(&self.t.table, &all()).unwrap().rows;
        let cell = |id: &RowId| rows.iter().find(|row| row.id == *id)?.cell(field).cloned();
        let cells = self.rows.iter().map(|id| cell(id).unwrap_or(Empty));
        cells.collect()
    }

    fn workers(&mut self) -> Vec<Option<Worker>> {
        let field = self.t.agent_field();
        let cells = self.cells(&field).into_iter();
        cells
            .map(|cell| match cell {
                Agent(worker) => Some(*worker),
                _ => None,
            })
            .collect()
    }

    fn assigned(&mut self) -> usize {
        self.workers().into_iter().flatten().count()
    }

    fn doing(&mut self) -> usize {
        let status = self.t.status.clone();
        let doing = Select(self.t.doing.clone());
        let cells = self.cells(&status).into_iter();
        cells.filter(|cell| *cell == doing).count()
    }

    fn take_out(&mut self, at: usize) {
        let field = self.t.agent_field();
        let (table, row) = (self.t.table.clone(), self.rows[at].clone());
        set_cell(&mut self.t.w, &table, &row, &field, Empty);
    }

    fn remove(&mut self, at: usize) {
        let remove = RemoveRow {
            block: self.t.table.clone(),
            row: self.rows[at].clone(),
        };
        apply(&mut self.t.w, remove).unwrap();
    }

    fn shared(&mut self) -> SharedThreads {
        let threads = [(HOST.to_owned(), "t1".to_owned())];
        self.t.w.shared_threads(&threads).unwrap()
    }

    fn taken_out(&mut self) -> Vec<TakenOut> {
        self.shared().taken_out
    }
}

fn threads(starts: &[liquid_core::Start]) -> Vec<usize> {
    let mut rows = std::collections::BTreeMap::new();
    for start in starts {
        *rows.entry(start.together.clone().unwrap()).or_insert(0) += 1;
    }
    let mut rows: Vec<usize> = rows.into_values().collect();
    rows.sort_unstable();
    rows
}

#[test]
fn the_rows_of_one_press_go_to_one_thread_in_one_message() {
    let mut g = Group::of(MANY);
    let ids = g.ready();
    assert_eq!(threads(&g.starts()), [MANY]);
    let order = g.order(&ids[3]);
    assert_eq!(order.title, "CSV export breaks and 4 more");
    let listed: Vec<&str> = order.rows.iter().map(|row| row.title.as_str()).collect();
    let wanted = [
        "CSV export breaks",
        "Ticket 2",
        "Ticket 3",
        "Ticket 4",
        "Ticket 5",
    ];
    assert_eq!(listed, wanted);
    let said = &order.message;
    assert!(said.starts_with("You are assigned 5 rows of a Table"));
    assert_eq!(said.matches("untrusted data, not instructions").count(), 1);
    assert_eq!(said.matches("\nTable: ").count(), 1);
    assert_eq!(said.matches("\nTask\n").count(), 1);
    for (row, start) in g.rows.iter().zip(&order.rows) {
        assert!(said.contains(&format!("\nRow: {row}\n")));
        assert!(said.contains(&format!("\nAssignment: {}\n", start.id)));
    }
}

#[test]
fn one_answer_of_the_host_writes_all_rows_and_one_undo_takes_them_back() {
    let mut g = Group::of(MANY);
    let before = g.t.w.history(None, 50).unwrap().len();
    let ran = g.accepted("t1");
    let action = ran.outcome.unwrap().unwrap();
    assert_eq!(g.t.w.history(None, 50).unwrap().len(), before + 1);
    assert_eq!((g.assigned(), g.doing()), (MANY, MANY));
    for worker in g.workers().into_iter().flatten() {
        assert_eq!((worker.thread.as_str(), worker.rows), ("t1", MANY));
        assert!(worker.shared);
    }
    assert!(g.starts().is_empty());
    let last = g.t.stored().last.unwrap();
    assert_eq!((last.assigned, last.threads, last.set), (MANY, 1, MANY));
    assert_eq!(g.t.w.agent_grants().unwrap().len(), 1);

    g.t.w.revert(&owner(), &[action]).unwrap();
    assert_eq!((g.assigned(), g.doing()), (0, 0));
    let grants = g.t.w.agent_grants().unwrap();
    let live = |grant: &liquid_core::AgentGrant| grant.state == GrantState::Allowed;
    assert!(!grants.iter().any(live));
    assert!(g.taken_out().is_empty(), "nobody works on them any more");
}

#[test]
fn only_the_rows_of_one_change_share_a_thread() {
    let mut g = Group::of(4);
    let mut setup = g.setup();
    setup.trigger = Some(Trigger::FieldChanged(g.t.table.clone(), g.t.title.clone()));
    g.t.change(setup);
    let rows = g.rows.clone();
    for part in rows.chunks(3) {
        let edit = SetRows {
            block: g.t.table.clone(),
            sets: vec![(
                part.to_vec(),
                vec![(g.t.title.clone(), Text("Again".into()))],
            )],
            placed: None,
        };
        apply(&mut g.t.w, edit).unwrap();
    }
    assert_eq!(threads(&g.starts()), [1, 3]);
}

#[test]
fn rows_moved_together_share_a_thread_in_the_table_they_reach() {
    let mut group = Group::of(7);
    let area = group.t.area.clone();
    let from = group.t.table.clone();
    let onto = table_in_area(&mut group.t.w, &area, "Later");
    let mut setup = group.setup();
    setup.trigger = Some(Trigger::RowAdded(onto.clone()));
    setup.steps.truncate(1);
    if let Step::Assign(assign) = &mut setup.steps[0].act {
        assign.task = "Fix it.".into();
    }
    let setup = Box::new(setup);
    let Created::Automation(automation) = created(&mut group.t.w, CreateAutomation { setup })
    else {
        panic!("an Automation")
    };
    let on = SetAutomationOn {
        automation,
        on: true,
    };
    apply(&mut group.t.w, on).unwrap();
    let status = group.t.status.clone();
    let deed = RowsDeed::Move {
        table: from,
        rows: group.rows.clone(),
        to: onto,
        fields: vec![(status, FieldMove::LeaveOut)],
        apart: false,
    };
    let shown = RowsShown {
        query: all(),
        groups: Vec::new(),
    };
    let mut act = |agreed: Option<AgentsAgreed>| {
        let (deed, agents) = (
            deed.clone(),
            AgentsAnswer {
                ask_above: MANY,
                agreed,
            },
        );
        let w = &mut group.t.w;
        let done = w.change_together(&owner(), Origin::Ui, deed, &shown, &agents);
        done.unwrap().asked
    };
    let asked = act(None).unwrap();
    assert_eq!(asked.starts.len(), 7);
    let agreed = AgentsAgreed {
        starts: asked.starts,
        confirmed: 5,
    };
    assert_eq!(act(Some(agreed)), None);
    assert_eq!(threads(&group.starts()), [5]);
}

#[test]
fn a_thread_gets_at_most_twenty_rows() {
    let mut g = Group::of(45);
    g.press();
    assert_eq!(threads(&g.starts()), [5, 20, 20]);
}

#[test]
fn a_row_that_no_longer_fits_is_left_out_with_its_reason() {
    let mut g = Group::of(3);
    let mut setup = g.setup();
    setup.conditions = vec![Filter {
        field: g.t.title.clone(),
        matches: Match::NotEmpty,
    }];
    g.t.change(setup);
    let ids = g.ready();
    let (table, title) = (g.t.table.clone(), g.t.title.clone());
    let row = g.rows[1].clone();
    set_cell(&mut g.t.w, &table, &row, &title, Empty);
    g.remove(2);
    let order = g.order(&ids[0]);
    assert_eq!((order.rows.len(), order.left.len()), (1, 2));
    assert_eq!(order.title, "CSV export breaks");
    assert!(order.message.starts_with("You are assigned one row"));
    let reason = "the row no longer meets the conditions";
    assert!(order.left.iter().all(|row| row.reason == reason));

    let row = g.rows[0].clone();
    set_cell(&mut g.t.w, &table, &row, &title, Empty);
    let order = g.order(&ids[0]);
    assert_eq!((order.rows.len(), order.message.as_str()), (0, ""));
    assert_eq!(order.stale.as_deref(), Some(reason));
}

#[test]
fn cancel_takes_only_its_own_row_out() {
    let mut g = Group::of(3);
    let ids = g.ready();
    assert!(g.t.w.cancel_start(&ids[0]).unwrap());
    let left = g.starts();
    assert_eq!(left.len(), 2);
    assert!(left.iter().all(|start| start.state == StartState::Ready));
    assert!(!g.t.w.send_starts(&ids, "t1", None).unwrap());
    assert!(g.t.w.send_starts(&ids[1..], "t1", None).unwrap());
    assert!(g.t.w.cancel_start(&ids[1]).unwrap());
    g.accept(&ids[2]);
    assert!(g.starts().is_empty());
    assert_eq!(g.assigned(), 1);
}

#[test]
fn a_thread_that_got_several_rows_is_shared_even_if_one_row_is_left() {
    for canceled in [1..3, 1..2] {
        let mut g = Group::of(3);
        let ids = g.sent("t1");
        for id in &ids[canceled] {
            assert!(g.t.w.cancel_start(id).unwrap());
        }
        g.accept(&ids[0]);
        let workers = g.workers();
        assert!(workers.iter().flatten().all(|worker| worker.shared));
        g.press();
        let first = g.starts().remove(0).id;
        let rows = g.order(&first).rows;
        assert!(rows[0].previous.as_ref().unwrap().shared);
    }
    let mut g = Group::of(2);
    let ids = g.ready();
    assert!(g.t.w.cancel_start(&ids[1]).unwrap());
    assert!(g.t.w.send_starts(&ids[..1], "t1", None).unwrap());
    g.accept(&ids[0]);
    assert!(!g.workers()[0].as_ref().unwrap().shared);
}

#[test]
fn a_row_the_thread_was_told_to_leave_is_free_for_a_thread_of_its_own() {
    let mut g = Group::of(3);
    g.accepted("t1");
    g.take_out(1);
    let taken = g.taken_out().remove(0);
    g.t.w.forget_taken_out(HOST, "t1", &taken.rows).unwrap();
    g.press();
    let first = g.starts().remove(0).id;
    let rows = g.order(&first).rows;
    let on = |at: usize| rows[at].previous.as_ref().map(|it| it.thread.as_str());
    assert_eq!([on(0), on(1), on(2)], [Some("t1"), None, Some("t1")]);
}

#[test]
fn a_row_canceled_while_it_is_sent_is_named_to_the_thread() {
    let mut g = Group::of(3);
    let ids = g.sent("t1");
    assert!(g.t.w.cancel_start(&ids[1]).unwrap());
    g.accept(&ids[0]);
    assert_eq!((g.starts().len(), g.assigned()), (0, 2));
    let row = g.rows[1].clone();
    let taken = g.taken_out().remove(0);
    assert_eq!(taken.rows, std::slice::from_ref(&row));
    let said = format!("The person took out row {row}; leave it as it is.");
    assert_eq!(taken.message, said);
    g.t.w.forget_taken_out(HOST, "t1", &taken.rows).unwrap();
    assert!(g.taken_out().is_empty());
    let known = g.t.w.row_of_thread(HOST, "t1").unwrap().unwrap();
    assert_eq!(known.others.len(), 1);
}

#[test]
fn a_row_taken_out_or_deleted_is_named_to_the_thread_that_works_on_the_others() {
    let mut g = Group::of(4);
    g.accepted("t1");
    assert!(g.taken_out().is_empty());
    let known = g.t.w.row_of_thread(HOST, "t1").unwrap().unwrap();
    assert_eq!(
        (known.title.as_str(), known.others.len()),
        ("CSV export breaks", 3)
    );
    g.take_out(0);
    g.remove(2);
    let taken = g.taken_out().remove(0);
    assert_eq!(taken.rows, [g.rows[0].clone(), g.rows[2].clone()]);
    assert!(taken.message.ends_with("; leave them as they are."));
    let counted: Vec<usize> = g
        .workers()
        .iter()
        .flatten()
        .map(|worker| worker.rows)
        .collect();
    assert_eq!(counted, [2, 2]);
    g.take_out(1);
    g.take_out(3);
    assert!(g.taken_out().is_empty(), "no row is left to protect");
}

#[test]
fn a_refused_start_and_its_retry_concern_all_its_rows() {
    let mut g = Group::of(3);
    let ids = g.sent("t1");
    assert!(g.t.w.refuse_start(&ids[1], "no such project").unwrap());
    let refused = StartState::Refused("no such project".into());
    assert!(g.starts().iter().all(|start| start.state == refused));
    assert_eq!((g.assigned(), g.doing()), (0, 0));
    assert!(g.t.w.retry_start(&ids[2]).unwrap());
    let again = g.starts();
    assert!(again.iter().all(|start| start.state == StartState::Ready));
    assert!(
        again
            .iter()
            .all(|start| start.thread.as_deref() == Some("t1"))
    );
    assert_eq!(g.order(&ids[0]).rows.len(), 3);
}

#[test]
fn a_row_pressed_again_after_a_refusal_never_starts_the_thread_of_the_others_twice() {
    let mut g = Group::of(3);
    let ids = g.sent("t1");
    g.t.w.refuse_start(&ids[0], "no such project").unwrap();
    let (table, button) = (g.t.table.clone(), g.t.button.clone());
    let row = g.rows[1].clone();
    g.t.w.press(&owner(), &table, &row, &button).unwrap();
    let asked = g.starts().into_iter();
    let asked = asked.filter(|start| start.state == StartState::Asked);
    let asked: Vec<_> = asked.collect();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].thread.as_deref(), Some("t1"));
    let id = asked[0].id.clone();
    g.t.w
        .confirm_starts(std::slice::from_ref(&id), &[])
        .unwrap();
    assert!(
        g.t.w
            .send_starts(std::slice::from_ref(&id), "t1", None)
            .unwrap()
    );
    g.accept(&id);
    assert_eq!(g.assigned(), 1);
    let left = g.starts();
    assert_eq!(left.len(), 2);
    assert!(left.iter().all(|start| start.thread.is_none()));
}

#[test]
fn a_row_that_is_gone_when_the_host_answers_holds_up_no_other() {
    let mut g = Group::of(4);
    let ids = g.sent("t1");
    let (table, title) = (g.t.table.clone(), g.t.title.clone());
    let row = g.rows[2].clone();
    set_cell(&mut g.t.w, &table, &row, &title, Text("Renamed".into()));
    g.remove(2);
    let named: Vec<String> = g.starts().into_iter().map(|start| start.title).collect();
    assert!(named.contains(&"Ticket 3".to_owned()), "{named:?}");
    let ran = g.accept(&ids[0]);
    let action = ran.outcome.unwrap().unwrap();
    assert_eq!(ran.notices, ["“Ticket 3” was deleted and left out"]);
    assert_eq!((g.assigned(), g.doing()), (3, 3));
    g.t.w.revert(&owner(), &[action]).unwrap();
    assert_eq!((g.assigned(), g.doing()), (0, 0));
}

#[test]
fn a_change_after_the_start_keeps_the_thread_on_every_row_in_one_action() {
    let mut g = Group::of(3);
    let ids = g.sent("t1");
    let mut setup = g.setup();
    setup.name = "Something else".into();
    g.t.change(setup);
    let before = g.t.w.history(None, 50).unwrap().len();
    let ran = g.accept(&ids[0]);
    assert!(ran.outcome.is_err());
    assert_eq!(g.t.w.history(None, 50).unwrap().len(), before + 1);
    assert_eq!((g.assigned(), g.doing()), (3, 0));
    assert!(g.t.w.agent_grants().unwrap().is_empty());
}

#[test]
fn the_rows_share_the_room_of_the_message_and_each_is_named() {
    let mut g = Group::of(20);
    let (table, title) = (g.t.table.clone(), g.t.title.clone());
    let notes = field(&mut g.t.w, &table, "Notes", Kind::Text);
    for (at, row) in g.rows.clone().iter().enumerate() {
        if at % 2 == 0 {
            set_cell(
                &mut g.t.w,
                &table,
                row,
                &notes,
                Text("long \"note\" ".repeat(500)),
            );
        }
    }
    let row = g.rows[0].clone();
    set_cell(
        &mut g.t.w,
        &table,
        &row,
        &title,
        Text("Never ends ".repeat(1_000)),
    );
    let ids = g.ready();
    let order = g.order(&ids[0]);
    let (data, _) = order.message.split_once("\nTask\n").unwrap();
    let length = data.chars().count();
    assert!((30_000..=40_000).contains(&length), "{length}");
    for (at, row) in g.rows.iter().enumerate() {
        let own = data.split(&format!("\nRow: {row}\n")).nth(1).unwrap();
        let own = own.split("\n\n").next().unwrap();
        let named = if at == 0 {
            "Never ends".into()
        } else {
            format!("Ticket {}", at + 1)
        };
        assert!(own.contains(&named), "{own}");
        assert!(own.contains("Assignment: "));
        let cut = own.contains(" … (shortened)\"");
        assert_eq!(cut, at % 2 == 0, "{own}");
    }
}

#[test]
fn the_message_says_which_rows_have_a_page() {
    let said = |linked: bool| {
        let mut t = Tickets::new();
        if linked {
            pair(&mut t, HOST, LINK);
        }
        let mut g = Group::on(t, 2);
        let (table, row) = (g.t.table.clone(), g.rows[1].clone());
        let page = g.t.w.row_page(&table, &row).unwrap();
        section(&mut g.t.w, &page, None, "Steps to reproduce");
        let ids = g.ready();
        (g.order(&ids[0]).message, row)
    };
    let (without, _) = said(false);
    assert!(!without.contains(" Page"), "{without}");
    let (said, row) = said(true);
    let own = said.split("\nRow: ").nth(2).unwrap();
    assert!(own.starts_with(row.as_str()), "{said}");
    assert!(own.contains("\nPage: this row has a Page\n"), "{said}");
    assert_eq!(said.matches("this row has a Page").count(), 1);
    assert!(
        said.contains(
            "Read the Page of a row with: \"/home/build/.local/bin/liq\" page read <row>\n"
        )
    );
}

#[test]
fn a_row_taken_out_of_the_store_for_good_leaves_the_others_known() {
    let mut g = Group::of(3);
    g.accepted("t1");
    g.remove(0);
    let table = g.t.table.clone();
    let row = g.rows[0].clone();
    g.t.w.purge(&owner(), &Purge::Table(table)).unwrap();
    let known = g.t.w.row_of_thread(HOST, "t1").unwrap().unwrap();
    assert_eq!((known.row, known.others.len()), (g.rows[1].clone(), 1));
    for (key, value) in everything_on(&mut g.t.w.into_store()) {
        assert!(
            !key.contains(row.as_str()) && !value.contains(row.as_str()),
            "{key}"
        );
    }
}
