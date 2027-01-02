use crate::common;

use common::*;
use jiff::{SignedDuration, Timestamp, tz::TimeZone};
use liquid_core::{
    Actor, AutomationId, BlockId, Cell, CellInput, FieldId, FieldKind, KeptKind, MemoryStore,
    Mutation, PageId, Repeat, RowId, Step, Store, Target, Template, Trigger, Write,
};

const HOUR: i64 = 60;

fn at(minutes: i64) -> Cell {
    let at = Timestamp::now() + SignedDuration::from_mins(minutes);
    let at = TimeZone::UTC.to_datetime(at);
    Cell::Date(format!("{}[UTC]", at.strftime("%Y-%m-%dT%H:%M")))
}

struct Due {
    w: Workspace,
    page: PageId,
    table: BlockId,
    log: BlockId,
    due: FieldId,
    automation: AutomationId,
}

fn remind(w: &mut Workspace, log: &BlockId, trigger: Trigger) -> AutomationId {
    let title = w.database(log).unwrap().unwrap().fields[0].id.clone();
    let steps = vec![Step::AddRow {
        table: log.clone(),
        cells: vec![(title, CellInput::Value(Cell::Text("ran".into())))],
    }];
    let automation = automate(w, rule("Remind", trigger, steps));
    switch(w, &automation, true);
    automation
}

fn switch(w: &mut Workspace, automation: &AutomationId, on: bool) {
    let automation = automation.clone();
    apply(w, Mutation::SetAutomationOn { automation, on }).unwrap();
}

impl Due {
    fn new(trigger: impl Fn(&BlockId, &FieldId) -> Trigger) -> Self {
        let (mut w, area, page) = private_page("Office");
        let table = table_in_area(&mut w, &area, "Invoices");
        let log = table_in_area(&mut w, &area, "Log");
        let due = field(&mut w, &table, "Due", FieldKind::Date);
        let automation = remind(&mut w, &log, trigger(&table, &due));
        Self {
            w,
            page,
            table,
            log,
            due,
            automation,
        }
    }

    fn dated() -> Self {
        Self::new(|table, due| Trigger::DateComes(table.clone(), due.clone(), 540))
    }

    fn switch(&mut self, on: bool) {
        switch(&mut self.w, &self.automation, on);
    }

    fn add(&mut self, value: Cell) -> RowId {
        let row = row(&mut self.w, &self.table);
        set_cell(&mut self.w, &self.table, &row, &self.due, value);
        row
    }

    fn runs(&mut self, minutes: i64) -> usize {
        self.w.due_after(minutes).unwrap();
        self.w.rows(&self.log, &all()).unwrap().rows.len()
    }
}

#[test]
fn a_reverted_run_stays_listed_and_undo_restores_its_result() {
    let mut it = Due::dated();
    it.add(at(HOUR));
    assert_eq!(it.runs(HOUR + 1), 1);
    let actions = entries(&mut it.w).remove(0).actions;
    let reverted = it.w.revert(&owner(), &actions).unwrap();
    assert!(
        reverted
            .changed
            .contains(&liquid_core::Changed::Automations)
    );
    let listed = it.w.automations().unwrap();
    let last = listed[0].last.as_ref().unwrap();
    assert_eq!(last.added, 1);
    let undone = it.w.reverted_runs(&listed).unwrap();
    assert!(undone.contains(last.run.as_ref().unwrap()));
    let undo = it.w.undo(&owner()).unwrap().unwrap();
    assert!(undo.changed.contains(&liquid_core::Changed::Automations));
    assert!(it.w.reverted_runs(&listed).unwrap().is_empty());
}

#[test]
fn switching_names_the_automation_in_history() {
    let mut it = Due::dated();
    assert!(entries(&mut it.w)[0].title.contains("Remind"));
    it.switch(false);
    assert!(entries(&mut it.w)[0].title.contains("Remind"));
}

#[test]
fn one_history_entry_per_scheduled_run_keeps_row_authors_and_reverts_together() {
    let mut it = Due::dated();
    let by = field(&mut it.w, &it.log, "By", FieldKind::CreatedBy);
    it.add(at(HOUR));
    it.add(at(HOUR));
    it.add(at(2 * HOUR));
    assert_eq!(it.runs(HOUR + 1), 2);
    it.w = Workspace::open(it.w.into_store()).unwrap();
    let added = |w: &mut Workspace| w.automations().unwrap().remove(0).last.unwrap().added;
    assert_eq!(added(&mut it.w), 2);
    assert_eq!(it.runs(2 * HOUR + 1), 3);
    assert_eq!(added(&mut it.w), 1);
    it.w = Workspace::open(it.w.into_store()).unwrap();
    let history = entries(&mut it.w);
    assert_eq!(history[0].actions.len(), 1);
    assert_eq!(history[1].actions.len(), 2);
    assert_eq!(history[1].actor, Actor::Automation(it.automation.clone()));
    assert_eq!(history[2].actor, owner());
    let rows = it.w.rows(&it.log, &all()).unwrap().rows;
    assert!(
        rows.iter()
            .all(|r| r.cell(&by) == Some(&Cell::Text("Remind".into())))
    );
    it.w.undo(&owner()).unwrap().unwrap();
    assert!(entries(&mut it.w)[3].undone);
    it.w.revert(&owner(), &history[1].actions).unwrap();
    assert_eq!(it.runs(3 * HOUR), 1);
    it.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(it.runs(3 * HOUR), 3);
}

#[test]
fn grouping_scheduled_rows_does_not_confirm_their_questions() {
    let mut it = Due::dated();
    it.switch(false);
    let flag = field(&mut it.w, &it.table, "Flag", FieldKind::Checkbox);
    let fill = Step::Fill(Box::new(liquid_core::Fill {
        read: vec![it.due.clone()],
        fill: vec![flag],
        instruction: "Flag overdue invoices".into(),
        like: 0,
        unsure: Default::default(),
    }));
    let trigger = Trigger::DateComes(it.table.clone(), it.due.clone(), 540);
    let id = automate(&mut it.w, rule("Flag", trigger, vec![fill]));
    switch(&mut it.w, &id, true);
    it.add(at(HOUR));
    it.add(at(HOUR));
    it.w.due_after(HOUR + 1).unwrap();
    let asks = it.w.asks().unwrap();
    assert_eq!(asks.len(), 2);
    assert!(
        asks.iter()
            .all(|ask| ask.state == liquid_core::AskState::Unconfirmed)
    );
    assert_eq!(entries(&mut it.w)[0].actions.len(), 2);
}

#[test]
fn past_dates_and_equal_minutes_do_not_run_retroactively() {
    let mut it = Due::dated();
    for minute in [HOUR, HOUR, -1, -1] {
        it.add(at(minute));
    }
    assert_eq!(it.runs(HOUR + 1), 2);
    for _ in 0..4 {
        it.add(at(HOUR));
    }
    assert_eq!(it.runs(HOUR + 2), 2);
}
#[test]
fn a_person_must_write_the_winning_date_even_after_sync_or_restart() {
    let mut it = Due::dated();
    it.switch(false);
    let agent = scribe(&mut it.w, Template::CanEdit);
    let copy = it.w.replace_store(MemoryStore::default());
    let mut other = Workspace::open(copy.clone()).unwrap();
    it.w.replace_store(copy);
    for (i, expected) in [false, true, true, false, false, true]
        .into_iter()
        .enumerate()
    {
        let row = row(&mut other, &it.table);
        let write = |clock| cell_change(&it.table, &row, &it.due, at(clock));
        let minute = 10 + i as i64 * 5;
        if i == 2 || i == 5 {
            apply(&mut other, write(minute)).unwrap();
            if i == 5 {
                apply(&mut other, write(minute + 50)).unwrap();
                other.undo(&owner()).unwrap().unwrap();
            }
        } else {
            apply_as(&mut other, &agent, write(minute)).unwrap();
            assert!(entries(&mut other)[0].quiet);
            if i == 1 {
                apply(&mut other, write(minute)).unwrap();
            }
            if i == 3 {
                apply(&mut other, write(minute + 50)).unwrap();
                other.undo(&owner()).unwrap();
            }
            if i == 4 {
                other.undo(&owner()).unwrap();
                other.redo(&owner()).unwrap();
            }
        }
        receive(
            &mut it.w,
            &mut other,
            &liquid_core::Document::Table(it.table.clone()),
        );
        if i == 0 {
            it.switch(true);
        }
        assert_eq!(
            it.w.due_after(minute + 1).unwrap().len(),
            usize::from(expected),
            "case {i}"
        );
    }
}
#[test]
fn moving_rows_preserves_the_date_writer_without_history_fields() {
    let mut it = Due::dated();
    let area = it.w.areas().unwrap()[0].id.clone();
    let source = table_in_area(&mut it.w, &area, "Old");
    let field = field(&mut it.w, &source, "Date", FieldKind::Date);
    let agent = scribe(&mut it.w, Template::CanEdit);
    let rows = vec![row(&mut it.w, &source), row(&mut it.w, &source)];
    for (row, actor) in rows.iter().zip([owner(), agent]) {
        apply_as(
            &mut it.w,
            &actor,
            cell_change(&source, row, &field, at(HOUR)),
        )
        .unwrap();
    }
    let into = liquid_core::FieldMove::Into {
        field: it.due.clone(),
        options: vec![],
    };
    apply(
        &mut it.w,
        Mutation::MoveRows {
            from: source,
            to: it.table.clone(),
            rows,
            fields: vec![(field, into)],
            apart: false,
        },
    )
    .unwrap();
    let copy = it.w.into_store();
    it.w = Workspace::open(copy.clone()).unwrap();
    let mut redone = Workspace::open(copy).unwrap();
    assert_eq!(it.runs(HOUR + 1), 1);
    redone.undo(&owner()).unwrap().unwrap();
    redone.redo(&owner()).unwrap().unwrap();
    assert!(redone.due_after(HOUR + 1).unwrap().is_empty());
}
#[test]
fn a_row_kept_in_a_merge_still_reminds_of_the_date_the_person_gave_it() {
    let mut it = Due::dated();
    let kept = it.add(at(HOUR));
    let other = row(&mut it.w, &it.table);
    let agent = scribe(&mut it.w, Template::CanManage);
    let rows = serde_json::json!({"keep": kept.to_string(), "other": other.to_string()});
    let asked = it.w.cli(agent, "row merge", rows).unwrap().0;
    let proposal = liquid_core::ProposalId::parse(asked["proposal"].as_str().unwrap()).unwrap();
    it.w.approve(&owner(), &liquid_core::Permission::Owner, &proposal)
        .unwrap();
    assert_eq!(it.runs(HOUR + 1), 1);
}

#[test]
fn test_a_daily_rule_before_the_first_invoice() {
    for populated in [true, false] {
        let mut it = Due::new(|table, _| Trigger::TimeComes(table.clone(), 540, Repeat::Daily));
        if populated {
            it.add(at(HOUR));
        }
        assert!(it.w.test_plan(&it.automation).unwrap().failure.is_none());
        it.w.test(&owner(), &it.automation)
            .unwrap()
            .outcome
            .unwrap();
        assert_eq!(it.w.rows(&it.log, &all()).unwrap().count, 1);
    }
}

#[test]
fn two_devices_run_a_time_once() {
    let mut a = Due::new(|table, _| Trigger::TimeComes(table.clone(), 540, Repeat::Daily));
    let mut store = a.w.replace_store(MemoryStore::default());
    let mut other = store.clone();
    a.w.replace_store(std::mem::take(&mut store));
    for kind in [KeptKind::Armed, KeptKind::Clock] {
        let id = a.automation.to_string();
        let write = Write::Keep {
            kind,
            id,
            value: None,
        };
        other.migrate(&[write]).unwrap();
    }
    let mut b = Workspace::open(other).unwrap();
    assert!(!b.automations().unwrap()[0].on, "off on the second device");
    let automation = a.automation.clone();
    apply(
        &mut b,
        Mutation::SetAutomationOn {
            automation,
            on: true,
        },
    )
    .unwrap();
    receive(&mut a.w, &mut b, &liquid_core::Document::Workspace);
    let on = [&mut a.w, &mut b].map(|w| w.automations().unwrap()[0].on);

    let ran = [
        a.w.due_after(25 * HOUR).unwrap().len(),
        b.due_after(25 * HOUR).unwrap().len(),
    ];
    assert_eq!(ran.iter().sum::<usize>(), 1, "ran {ran:?}, on {on:?}");
}

#[test]
fn a_run_that_cannot_happen_does_not_repeat_each_minute_or_hold_others() {
    let mut it = Due::dated();
    let set = Mutation::SetAutomationRole {
        automation: it.automation.clone(),
        role: Template::CanView.id(),
    };
    apply(&mut it.w, set).unwrap();
    it.add(at(HOUR));
    it.add(at(HOUR + 1));
    let results = it.w.due_after(HOUR + 2).unwrap();
    assert_eq!(results.len(), 2);
    assert!(results.iter().all(|r| r.outcome.is_err()));
    assert!(it.w.due_after(HOUR + 3).unwrap().is_empty());
}
#[test]
fn clock_correction_and_westward_travel_do_not_lose_or_repeat_a_day() {
    let mut it = Due::new(|table, _| Trigger::TimeComes(table.clone(), 540, Repeat::Daily));
    assert_eq!(it.runs(365 * 24 * HOUR), 1);
    assert_eq!(it.runs(3 * 24 * HOUR), 1);
    assert_eq!(it.runs(4 * 24 * HOUR + 1), 2);
    assert_eq!(it.runs(2 * 24 * HOUR), 2);
    assert_eq!(it.runs(4 * 24 * HOUR + 2), 2);
    let vienna = TimeZone::get("Europe/Vienna").unwrap();
    let day = vienna
        .to_datetime(Timestamp::now())
        .date()
        .tomorrow()
        .unwrap();
    for daily in [false, true] {
        let mut it = if daily {
            Due::new(|t, _| Trigger::TimeComes(t.clone(), 540, Repeat::Daily))
        } else {
            Due::dated()
        };
        it.add(Cell::Date(day.to_string()));
        for zone in ["Europe/Vienna", "America/New_York"] {
            it.w.stand_in(zone);
            let when = day
                .at(9, 1, 0, 0)
                .to_zoned_datetime(TimeZone::get(zone).unwrap())
                .unwrap()
                .timestamp();
            assert_eq!(
                it.runs((when.as_second() - Timestamp::now().as_second()) / 60 + 1),
                1
            );
        }
    }
}

#[test]
fn correcting_the_clock_preserves_runs_and_allows_new_dates() {
    let mut it = Due::dated();
    for minute in [HOUR, 2 * HOUR] {
        it.add(at(minute));
    }
    assert_eq!(it.runs(5 * HOUR), 2);
    assert_eq!(it.runs(1), 2);
    it.add(at(3 * HOUR));
    assert_eq!(it.runs(3 * HOUR + 1), 3);
    it.w = Workspace::open(it.w.into_store()).unwrap();
    assert_eq!(it.runs(5 * HOUR + 1), 3);
}

#[test]
fn a_late_synced_date_catches_up_once_beside_an_earlier_run() {
    let mut it = Due::dated();
    let copy = it.w.replace_store(MemoryStore::default());
    let mut other = Workspace::open(copy.clone()).unwrap();
    it.w.replace_store(copy);
    let late = row(&mut other, &it.table);
    set_cell(&mut other, &it.table, &late, &it.due, at(HOUR));
    it.add(at(HOUR + 1));
    assert_eq!(it.runs(HOUR + 2), 1);
    receive(
        &mut it.w,
        &mut other,
        &liquid_core::Document::Table(it.table.clone()),
    );
    let ran = it.w.due_after(HOUR + 5).unwrap();
    assert_eq!(ran.len(), 1);
    assert!(!ran[0].notices.is_empty());
    it.w = Workspace::open(it.w.into_store()).unwrap();
    assert_eq!(it.runs(HOUR + 6), 2);
}

#[test]
fn an_unreadable_clock_fails_only_its_own_run() {
    let mut it = Due::dated();
    it.add(at(HOUR));
    it.add(at(26 * HOUR));
    let other = remind(
        &mut it.w,
        &it.log,
        Trigger::TimeComes(it.table, 540, Repeat::Daily),
    );
    let mut store = it.w.into_store();
    store
        .migrate(&[Write::Keep {
            kind: KeptKind::Clock,
            id: it.automation.to_string(),
            value: Some("broken".into()),
        }])
        .unwrap();
    let mut w = Workspace::open(store).unwrap();
    let ran = w.due_after(25 * HOUR).unwrap();
    assert!(
        ran.iter()
            .any(|r| r.automation == it.automation && r.outcome.is_err())
    );
    assert!(
        ran.iter()
            .any(|r| r.automation == other && r.outcome.is_ok())
    );
    let mut w = Workspace::open(w.into_store()).unwrap();
    let mine = |r: &liquid_core::Ran| r.automation == it.automation;
    assert!(!w.due_after(25 * HOUR + 1).unwrap().iter().any(mine));
    assert!(
        w.due_after(26 * HOUR + 1)
            .unwrap()
            .iter()
            .any(|r| mine(r) && r.outcome.is_ok())
    );
}

#[test]
fn copying_dates_preserves_the_writer_and_an_identical_agent_write_is_quiet() {
    let mut it = Due::dated();
    it.switch(false);
    let agent = scribe(&mut it.w, Template::CanEdit);
    let value = at(HOUR);
    let one = it.add(value.clone());
    let two = row(&mut it.w, &it.table);
    let write = |r| cell_change(&it.table, r, &it.due, value.clone());
    assert!(matches!(
        apply_as(&mut it.w, &agent, write(&one)),
        Err(liquid_core::Error::NoChange)
    ));
    apply_as(&mut it.w, &agent, write(&two)).unwrap();
    created(
        &mut it.w,
        Mutation::DuplicateTable {
            page: it.page.clone(),
            after: None,
            table: it.table.clone(),
            name: "Copy".into(),
            tabs: vec![],
            id: None,
        },
    );
    let copy = table_id(&mut it.w, "Copy");
    let due = it.w.database(&copy).unwrap().unwrap().fields[1].id.clone();
    remind(&mut it.w, &it.log, Trigger::DateComes(copy, due, 540));
    assert_eq!(it.runs(HOUR + 1), 1);
}

#[test]
fn restoring_an_agents_date_does_not_schedule_it() {
    let mut it = Due::dated();
    let agent = scribe(&mut it.w, Template::CanEdit);
    let one = row(&mut it.w, &it.table);
    let date = at(HOUR);
    let write = cell_change(&it.table, &one, &it.due, date.clone());
    let then = apply_as(&mut it.w, &agent, write).unwrap().action;
    let page = it.w.row_page(&it.table, &one).unwrap();
    set_cell(&mut it.w, &it.table, &one, &it.due, at(2 * HOUR));
    it.w.restore_fields(&owner(), &page, &then).unwrap();
    assert_eq!(
        it.w.rows(&it.table, &all()).unwrap().rows[0].cell(&it.due),
        Some(&date)
    );
    assert_eq!(it.runs(2 * HOUR + 1), 0);
}

#[test]
fn converting_agent_text_does_not_schedule_a_date() {
    let mut it = Due::dated();
    let agent = scribe(&mut it.w, Template::CanEdit);
    let when = field(&mut it.w, &it.table, "When", FieldKind::Text);
    let day = TimeZone::UTC.to_datetime(Timestamp::now() + SignedDuration::from_hours(48));
    for format in ["%Y-%m-%d", "%m/%d/%Y"] {
        let one = row(&mut it.w, &it.table);
        let text = Cell::Text(day.strftime(format).to_string());
        apply_as(&mut it.w, &agent, cell_change(&it.table, &one, &when, text)).unwrap();
    }
    it.w.convert_field(
        owner(),
        liquid_core::Origin::Ui,
        &it.table,
        &when,
        ((FieldKind::Date, false), None),
        &region(),
    )
    .unwrap();
    assert!(
        it.w.rows(&it.table, &all())
            .unwrap()
            .rows
            .iter()
            .all(|r| matches!(r.cell(&when), Some(Cell::Date(_))))
    );
    remind(
        &mut it.w,
        &it.log,
        Trigger::DateComes(it.table.clone(), when, 540),
    );
    assert_eq!(it.runs(5 * 24 * HOUR), 0);
}

#[test]
fn a_name_out_of_reach_is_not_told_by_last_edited_by() {
    let (mut w, office, page) = private_page("Office");
    let hr = area(&mut w, "HR");
    let secret = table_in_area(&mut w, &hr, "Exits");
    let tasks = table_in_area(&mut w, &office, "Tasks");
    let title = w.database(&tasks).unwrap().unwrap().fields[0].id.clone();
    let steps = vec![Step::AddRow {
        table: tasks.clone(),
        cells: vec![(title, CellInput::Value(Cell::Text("Laptop".into())))],
    }];
    automate(
        &mut w,
        rule("Dismiss Anna", Trigger::RowAdded(secret.clone()), steps),
    );
    let by = field(&mut w, &tasks, "Last edited by", FieldKind::EditedBy);
    row(&mut w, &secret);
    w = Workspace::open(w.into_store()).unwrap();
    let (block, _) = section(&mut w, &page, None, "By ");
    let formula = format!("INDEX({{{tasks}.{by}}},1)");
    apply(
        &mut w,
        Mutation::EditSection {
            page: page.clone(),
            block,
            edits: vec![liquid_core::SectionEdit::Value { at: 3, formula }],
        },
    )
    .unwrap();
    let narrow = role(
        &mut w,
        vec![
            grant(Target::Table(tasks.clone()), READ),
            grant(Target::Area(office), READ),
        ],
        Vec::new(),
    );
    allow_role(&mut w, narrow);
    let profile = liquid_core::AgentProfileId::new("scribe");
    let agent: Actor = w
        .agent_actor("desk", "t", Some(&profile), &mut Vec::new())
        .unwrap();
    let read_as_owner = |w: &mut Workspace| {
        w.rows(&tasks, &all()).unwrap().rows[0]
            .cells
            .iter()
            .any(|(_, v)| v == &Cell::Text("Dismiss Anna".into()))
    };
    assert!(read_as_owner(&mut w));
    for (command, args) in [
        ("table rows", serde_json::json!({"table":tasks.to_string()})),
        ("page read", serde_json::json!({"page":page.to_string()})),
    ] {
        let read = w.cli(agent.clone(), command, args).unwrap().0.to_string();
        assert!(
            read.contains("an Automation") && !read.contains("Dismiss Anna"),
            "{read}"
        );
        assert!(read_as_owner(&mut w));
    }
}

#[test]
fn an_edit_in_a_reopened_table_with_history_fields_is_durable() {
    let mut it = Due::dated();
    for _ in 0..65 {
        row(&mut it.w, &it.table);
    }
    field(&mut it.w, &it.table, "By", FieldKind::EditedBy);
    it.w = Workspace::open(it.w.into_store()).unwrap();
    let date = at(HOUR);
    let id = it.add(date.clone());
    let mut w = Workspace::open(it.w.into_store()).unwrap();
    let rows = w.rows(&it.table, &all()).unwrap().rows;
    assert_eq!(
        rows.iter().find(|r| r.id == id).unwrap().cell(&it.due),
        Some(&date)
    );
}

#[test]
fn history_fields_survive_undo_of_a_deleted_row() {
    let (mut w, area, _) = private_page("Office");
    let table = table_in_area(&mut w, &area, "Tasks");
    let gone = row(&mut w, &table);
    let by = field(&mut w, &table, "Created by", FieldKind::CreatedBy);
    let of = |w: &mut Workspace| {
        let rows = w.rows(&table, &all()).unwrap().rows;
        rows.iter()
            .map(|row| row.cell(&by).cloned())
            .collect::<Vec<_>>()
    };
    let before = of(&mut w);
    apply(
        &mut w,
        Mutation::RemoveRows {
            block: table.clone(),
            rows: vec![gone],
        },
    )
    .unwrap();
    assert!(of(&mut w).is_empty());
    w.undo(&owner()).unwrap();
    assert_eq!(of(&mut w), before);
}

#[test]
fn renaming_a_daily_rule_preserves_the_run_due_before_the_next_poll() {
    let mut it = Due::new(|table, _| Trigger::TimeComes(table.clone(), 540, Repeat::Daily));
    it.w.stand_in("UTC");
    let mut setup = it.w.automations().unwrap().remove(0).setup;
    setup.name = "Renamed".into();
    liquid_core::passed::on_this_thread(86_400_000);
    let renamed = apply(
        &mut it.w,
        Mutation::SetAutomation {
            automation: it.automation.clone(),
            setup: Box::new(setup),
        },
    );
    let count = it.runs(0);
    liquid_core::passed::on_this_thread(0);
    renamed.unwrap();
    assert_eq!(count, 1);
}

#[test]
fn undo_of_switching_off_lets_a_date_start_its_automation_again() {
    let mut it = Due::dated();
    it.add(at(HOUR));
    it.switch(false);
    it.w.undo(&owner()).unwrap().unwrap();
    assert!(it.w.automations().unwrap()[0].on);
    assert_eq!(it.runs(HOUR + 1), 1);
}

#[test]
fn restored_schedule_starts_now_and_only_on_this_device() {
    let mut it = Due::dated();
    it.add(at(HOUR / 2));
    it.add(at(2 * HOUR));
    it.switch(false);
    let off = entries(&mut it.w)[0].actions.clone();
    let agent = scribe(&mut it.w, Template::CanEdit);
    assert_eq!(it.w.undo(&agent), Err(liquid_core::Error::NotAllowed));
    let store = it.w.replace_store(MemoryStore::default());
    let mut other = Workspace::open(store.clone()).unwrap();
    it.w.replace_store(store);
    liquid_core::passed::on_this_thread(3_600_000);
    it.w.revert(&owner(), &off).unwrap();
    receive(&mut other, &mut it.w, &liquid_core::Document::Workspace);
    assert!(!other.automations().unwrap()[0].on);
    it.w.undo(&owner()).unwrap().unwrap();
    assert!(!it.w.automations().unwrap()[0].on);
    it.w.redo(&owner()).unwrap().unwrap();
    it.w = Workspace::open(it.w.into_store()).unwrap();
    assert_eq!(it.runs(1), 0);
    assert_eq!(it.runs(HOUR + 1), 1);
    liquid_core::passed::on_this_thread(0);
    apply(
        &mut it.w,
        role_change(&it.automation, Template::CanView.id()),
    )
    .unwrap();
    it.w.undo(&owner()).unwrap().unwrap();
    assert!(it.w.automations().unwrap()[0].on);
}

#[test]
fn undo_never_switches_on_a_schedule_that_was_not_on_here() {
    let mut it = Due::dated();
    for kind in [KeptKind::Armed, KeptKind::Clock] {
        let write = Write::Keep {
            kind,
            id: it.automation.to_string(),
            value: None,
        };
        let mut store = it.w.into_store();
        store.migrate(&[write]).unwrap();
        it.w = Workspace::open(store).unwrap();
    }
    it.add(at(HOUR));
    apply(
        &mut it.w,
        role_change(&it.automation, Template::CanView.id()),
    )
    .unwrap();
    let undone = it.w.undo(&owner()).unwrap().unwrap();
    assert!(!it.w.automations().unwrap()[0].on);
    assert!(undone.left.notices[0].contains("“Remind” stays off"));
    assert_eq!(it.runs(HOUR + 1), 0);
}

#[test]
fn restored_steps_that_need_consent_stay_off_with_a_notice() {
    let mut it = Due::dated();
    let flag = field(&mut it.w, &it.table, "Flag", FieldKind::Checkbox);
    let fill = Step::Fill(Box::new(liquid_core::Fill {
        read: vec![it.due.clone()],
        fill: vec![flag],
        instruction: "Flag overdue invoices".into(),
        like: 0,
        unsure: Default::default(),
    }));
    for step in [fill, assign("Desk", "Review")] {
        let trigger = Trigger::DateComes(it.table.clone(), it.due.clone(), 540);
        let id = automate(&mut it.w, rule("Review", trigger, vec![step]));
        switch(&mut it.w, &id, true);
        let deleted = Mutation::RemoveAutomation {
            automation: id.clone(),
        };
        apply(&mut it.w, deleted).unwrap();
        let restored = it.w.undo(&owner()).unwrap().unwrap();
        let rule =
            it.w.automations()
                .unwrap()
                .into_iter()
                .find(|a| a.id == id)
                .unwrap();
        assert!(!rule.on);
        assert!(restored.left.notices[0].contains("“Review” stays off"));
    }
}

#[test]
fn a_run_is_reverted_only_when_every_part_is_undone() {
    for partial in [true, false] {
        let mut it = Due::dated();
        it.add(at(HOUR));
        it.add(at(HOUR));
        assert_eq!(it.runs(HOUR + 1), 2);
        let actions = entries(&mut it.w).remove(0).actions;
        assert_eq!(actions.len(), 2);
        let listed = it.w.automations().unwrap();
        let first = listed[0].last.as_ref().unwrap().run.clone().unwrap();
        let chosen = if partial {
            std::slice::from_ref(&first)
        } else {
            &actions
        };
        it.w.revert(&owner(), chosen).unwrap();
        it.w = Workspace::open(it.w.into_store()).unwrap();
        assert_eq!(
            it.w.rows(&it.log, &all()).unwrap().count,
            usize::from(partial)
        );
        assert_eq!(entries(&mut it.w)[1].undone, !partial);
        let listed = it.w.automations().unwrap();
        assert_eq!(listed[0].last.as_ref().unwrap().run.as_ref(), Some(&first));
        assert_eq!(
            it.w.reverted_runs(&listed).unwrap().contains(&first),
            !partial
        );
    }
}

#[test]
fn undoing_a_persons_date_restores_the_agent_as_writer() {
    for identical in [true, false] {
        let mut it = Due::dated();
        let agent = scribe(&mut it.w, Template::CanEdit);
        let one = row(&mut it.w, &it.table);
        let date = at(HOUR);
        let write = |value| cell_change(&it.table, &one, &it.due, value);
        apply_as(&mut it.w, &agent, write(date.clone())).unwrap();
        let value = if identical {
            date.clone()
        } else {
            at(2 * HOUR)
        };
        let confirmed = apply(&mut it.w, write(value)).unwrap().action;
        it.w.undo(&owner()).unwrap().unwrap();
        assert_eq!(
            it.w.undone(std::slice::from_ref(&confirmed)).unwrap(),
            [confirmed]
        );
        it.w = Workspace::open(it.w.into_store()).unwrap();
        assert_eq!(
            it.w.rows(&it.table, &all()).unwrap().rows[0].cell(&it.due),
            Some(&date)
        );
        assert_eq!(it.runs(HOUR + 1), 0);
    }
}
