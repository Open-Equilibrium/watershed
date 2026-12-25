#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    Allows, AreaId, AutomationId, AutomationSetup, AutomationStep, BlockId,
    Cell::{self, *},
    CellChange, CellInput, ChangeRows, Created, Error, FieldId, FieldKind as Kind, Filter, Grant,
    MAX_CHANGED_ROWS,
    Match::{self, Is, IsNot, ThisRow},
    Mutation::{self, *},
    OptionId, Origin, OutsideState, Ran, Request, RowId, Step, Target, Template, Trigger,
};

struct Plans {
    w: Workspace,
    area: AreaId,
    trips: BlockId,
    name: FieldId,
    next: FieldId,
    close: FieldId,
    tasks: BlockId,
    title: FieldId,
    trip: FieldId,
    status: FieldId,
    open: OptionId,
    done: OptionId,
    rome: RowId,
    oslo: RowId,
    automation: Option<AutomationId>,
}

fn first_field(w: &mut Workspace, table: &BlockId) -> FieldId {
    w.database(table).unwrap().unwrap().fields[0].id.clone()
}

fn links(rows: &[&RowId]) -> Cell {
    Links(rows.iter().map(|row| (*row).clone()).collect())
}

fn link(w: &mut Workspace, table: &BlockId, name: &str, to: &BlockId) -> FieldId {
    let made = field(w, table, name, Kind::Link);
    let target = SetFieldLink {
        block: table.clone(),
        field: made.clone(),
        table: Some(to.clone()),
    };
    apply(w, target).unwrap();
    made
}

fn refusal(ran: Ran) -> String {
    let Err(Error::Refused(text)) = ran.outcome else {
        panic!("a reason, not {:?}", ran.outcome)
    };
    text
}

impl Plans {
    fn new() -> Self {
        let mut w = workspace();
        let area = area(&mut w, "Travel");
        let trips = table_in_area(&mut w, &area, "Trips");
        let name = first_field(&mut w, &trips);
        let next = link(&mut w, &trips, "Next", &trips);
        let one = SetFieldSeveral {
            block: trips.clone(),
            field: next.clone(),
            several: false,
            rest: None,
        };
        apply(&mut w, one).ok();
        let close = field(&mut w, &trips, "Close", Kind::Button);
        let tasks = table_in_area(&mut w, &area, "Tasks");
        let title = first_field(&mut w, &tasks);
        let trip = link(&mut w, &tasks, "Trip", &trips);
        let status = field(&mut w, &tasks, "Status", Kind::Select);
        let open = option(&mut w, &tasks, &status, "Open");
        let done = option(&mut w, &tasks, &status, "Done");
        let rome = row(&mut w, &trips);
        let oslo = row(&mut w, &trips);
        set_cell(&mut w, &trips, &rome, &name, Text("Rome".into()));
        set_cell(&mut w, &trips, &oslo, &name, Text("Oslo".into()));
        set_cell(&mut w, &trips, &rome, &next, links(&[&oslo]));
        Self {
            w,
            area,
            trips,
            name,
            next,
            close,
            tasks,
            title,
            trip,
            status,
            open,
            done,
            rome,
            oslo,
            automation: None,
        }
    }

    fn task(&mut self, title: &str, trip: &RowId, status: &OptionId) -> RowId {
        let row = row(&mut self.w, &self.tasks);
        let cells = [
            (self.title.clone(), Text(title.into())),
            (self.trip.clone(), links(&[trip])),
            (self.status.clone(), Select(status.clone())),
        ];
        for (field, value) in cells {
            set_cell(&mut self.w, &self.tasks, &row, &field, value);
        }
        row
    }

    fn cell(&mut self, row: &RowId, field: &FieldId) -> Cell {
        let rows = self.w.rows(&self.tasks, &all()).unwrap().rows;
        let row = rows.into_iter().find(|known| known.id == *row).unwrap();
        row.cell(field).cloned().unwrap_or(Empty)
    }

    fn cells(&mut self, rows: &[&RowId], field: &FieldId) -> Vec<Cell> {
        rows.iter().map(|row| self.cell(row, field)).collect()
    }

    fn asks(&self, matches: Vec<(&FieldId, Match)>) -> Vec<Filter> {
        let filters = matches.into_iter().map(|(field, matches)| Filter {
            field: field.clone(),
            matches,
        });
        filters.collect()
    }

    fn open_ones(&self) -> Vec<Filter> {
        let done = Select(self.done.clone());
        self.asks(vec![(&self.trip, ThisRow), (&self.status, IsNot(done))])
    }

    fn step(&self, filters: Vec<Filter>, cells: Vec<(&FieldId, CellChange)>) -> Step {
        let cells = cells.into_iter().map(|(field, how)| (field.clone(), how));
        Step::ChangeRows(Box::new(ChangeRows {
            table: self.tasks.clone(),
            filters,
            cells: cells.collect(),
        }))
    }

    fn carries_over(&self) -> Step {
        let next = CellChange::Add(CellInput::Trigger(self.next.clone()));
        self.step(self.open_ones(), vec![(&self.trip, next)])
    }

    fn finishes(&self, filters: Vec<Filter>) -> Step {
        let done = CellChange::Set(CellInput::Value(Select(self.done.clone())));
        self.step(filters, vec![(&self.status, done)])
    }

    fn setup(&self, steps: Vec<Step>) -> AutomationSetup {
        AutomationSetup {
            name: "Close a trip".into(),
            trigger: Some(Trigger::Clicked(self.trips.clone(), self.close.clone())),
            conditions: Vec::new(),
            steps: steps.into_iter().map(AutomationStep::from).collect(),
            outside: false,
        }
    }

    fn save(&mut self, steps: Vec<Step>) -> Result<(), Error> {
        let setup = Box::new(self.setup(steps));
        if let Some(automation) = self.automation.clone() {
            return apply(&mut self.w, SetAutomation { automation, setup }).map(drop);
        }
        let made = apply(&mut self.w, CreateAutomation { setup })?.created;
        let Some(Created::Automation(id)) = made else {
            panic!("an Automation")
        };
        self.automation = Some(id);
        Ok(())
    }

    fn press(&mut self) -> Ran {
        let rome = self.rome.clone();
        let ran = self.w.press(&owner(), &self.trips, &rome, &self.close);
        ran.unwrap().remove(0)
    }

    fn switch_on(&mut self) -> Result<(), Error> {
        let automation = self.automation.clone().unwrap();
        let on = SetAutomationOn {
            automation,
            on: true,
        };
        apply(&mut self.w, on).map(drop)
    }

    fn runs_as(&mut self, grants: Vec<Grant>) {
        let role = role(&mut self.w, grants, vec![]);
        let automation = self.automation.clone().unwrap();
        apply(&mut self.w, SetAutomationRole { automation, role }).unwrap();
    }

    fn revert_last(&mut self) {
        let last = entries(&mut self.w).remove(0).actions;
        self.w.revert(&owner(), &last).unwrap();
    }
}

#[test]
fn every_row_that_matches_changes_in_one_action_that_one_undo_takes_back() {
    let mut p = Plans::new();
    let (rome, oslo) = (p.rome.clone(), p.oslo.clone());
    let (open, done) = (p.open.clone(), p.done.clone());
    let visa = p.task("Visa", &rome, &open);
    let hotel = p.task("Hotel", &rome, &open);
    let flight = p.task("Flight", &rome, &done);
    let skis = p.task("Skis", &oslo, &open);
    let tasks = [&visa, &hotel, &flight, &skis];
    let trip = p.trip.clone();
    let ours = p.setup(vec![Step::Notify {
        message: "never".into(),
    }]);
    let follow = AutomationSetup {
        name: "Follow".into(),
        trigger: Some(Trigger::FieldChanged(p.tasks.clone(), trip.clone())),
        ..ours
    };
    let follow = Box::new(follow);
    apply(&mut p.w, CreateAutomation { setup: follow }).unwrap();
    p.save(vec![p.carries_over()]).unwrap();

    let before = entries(&mut p.w).remove(0);
    let ran = p.press();
    assert!(ran.outcome.is_ok() && ran.notices.is_empty(), "{ran:?}");
    let both = links(&[&rome, &oslo]);
    let carried = [both.clone(), both, links(&[&rome]), links(&[&oslo])];
    assert_eq!(p.cells(&tasks, &trip), carried);
    let history = entries(&mut p.w);
    assert_eq!(history[1], before);
    assert_eq!(history[0].actions.len(), 1);
    let kept = p.w.automations().unwrap();
    let last = kept.iter().find_map(|known| known.last.clone()).unwrap();
    assert_eq!((last.changed, last.set, last.added), (2, 0, 0));
    assert_eq!(kept.iter().filter(|known| known.last.is_some()).count(), 1);

    p.revert_last();
    let rows = [&rome, &rome, &rome, &oslo].map(|row| links(&[row]));
    assert_eq!(p.cells(&tasks, &trip), rows);
}

#[test]
fn a_later_step_and_a_second_click_see_what_was_changed() {
    let mut p = Plans::new();
    let (rome, open) = (p.rome.clone(), p.open.clone());
    let visa = p.task("Visa", &rome, &open);
    p.save(vec![p.finishes(p.open_ones()), p.carries_over()])
        .unwrap();
    p.press().outcome.unwrap();
    let (trip, status) = (p.trip.clone(), p.status.clone());
    assert_eq!(p.cell(&visa, &status), Select(p.done.clone()));
    assert_eq!(p.cell(&visa, &trip), links(&[&rome]));
    p.press().outcome.unwrap();
    let last = p.w.automations().unwrap().remove(0).last.unwrap();
    assert_eq!(last.changed, 0);
}

#[test]
fn the_row_a_field_and_a_value_can_be_given_added_and_taken_out() {
    let mut p = Plans::new();
    let (rome, oslo, open) = (p.rome.clone(), p.oslo.clone(), p.open.clone());
    let visa = p.task("Visa", &rome, &open);
    let (trip, title, name) = (p.trip.clone(), p.title.clone(), p.name.clone());
    let row = || CellInput::TriggerRow;
    let next = || CellInput::Trigger(p.next.clone());
    let named = CellChange::Set(CellInput::Trigger(name));
    let swap = vec![
        (&trip, CellChange::Remove(row())),
        (&trip, CellChange::Add(next())),
        (&title, named),
    ];
    let swap = p.step(p.open_ones(), swap);
    p.save(vec![swap]).unwrap();
    p.press().outcome.unwrap();
    assert_eq!(p.cell(&visa, &trip), links(&[&oslo]));
    assert_eq!(p.cell(&visa, &title), Text("Rome".into()));

    let back = vec![(&trip, CellChange::Set(CellInput::TriggerRow))];
    let back = p.step(Vec::new(), back);
    p.save(vec![back]).unwrap();
    p.press().outcome.unwrap();
    assert_eq!(p.cell(&visa, &trip), links(&[&rome]));

    let trips = p.trips.clone();
    let gone = RemoveRow {
        block: trips,
        row: oslo,
    };
    apply(&mut p.w, gone).unwrap();
    p.save(vec![p.carries_over()]).unwrap();
    p.press().outcome.unwrap();
    assert_eq!(p.cell(&visa, &trip), links(&[&rome]));
}

#[test]
fn more_rows_than_allowed_change_nothing_and_the_run_says_so() {
    let mut p = Plans::new();
    let (tasks, status) = (p.tasks.clone(), p.status.clone());
    let rows = vec![Vec::new(); MAX_CHANGED_ROWS];
    apply(&mut p.w, AddRows { block: tasks, rows }).unwrap();
    let extra = row(&mut p.w, &p.tasks);
    p.save(vec![p.finishes(Vec::new())]).unwrap();
    let told = "it would change more than 1,000 rows at once";
    assert_eq!(refusal(p.press()), told);
    assert_eq!(p.cell(&extra, &status), Empty);
    let gone = RemoveRow {
        block: p.tasks.clone(),
        row: extra,
    };
    apply(&mut p.w, gone).unwrap();
    p.press().outcome.unwrap();
    let last = p.w.automations().unwrap().remove(0).last.unwrap();
    assert_eq!(last.changed, MAX_CHANGED_ROWS);
}

#[test]
fn a_filter_that_lost_its_field_or_option_never_means_every_row() {
    for option in [false, true] {
        let mut p = Plans::new();
        let (rome, open) = (p.rome.clone(), p.open.clone());
        let visa = p.task("Visa", &rome, &open);
        let title = p.title.clone();
        let filters = p.asks(vec![(&p.status, Is(Select(open.clone())))]);
        let clear = CellChange::Set(CellInput::Value(Empty));
        p.save(vec![p.step(filters, vec![(&title, clear)])])
            .unwrap();
        let (block, field) = (p.tasks.clone(), p.status.clone());
        let gone = match option {
            true => RemoveOption {
                block,
                field,
                option: open,
            },
            false => RemoveField { block, field },
        };
        let gone = apply(&mut p.w, gone).unwrap();
        let kept = p.w.automations().unwrap().remove(0);
        assert!(!kept.on && kept.attention.is_some());
        let Step::ChangeRows(change) = &kept.setup.steps[0].act else {
            panic!("the step stays")
        };
        assert_eq!(change.filters.len(), 1);
        assert_eq!(p.switch_on(), Err(Error::NotAllowed));
        let automation = kept.id;
        let tested = p.w.test(&owner(), &automation).unwrap();
        assert!(refusal(tested).contains("deleted"));
        assert_eq!(p.cell(&visa, &title), Text("Visa".into()));

        p.w.revert(&owner(), &[gone.action]).unwrap();
        p.press().outcome.unwrap();
        assert_eq!(p.cell(&visa, &title), Empty);
    }
}

#[test]
fn filters_that_lost_their_fields_are_mended_one_after_the_other() {
    let mut p = Plans::new();
    let (tasks, status, title) = (p.tasks.clone(), p.status.clone(), p.title.clone());
    let note = field(&mut p.w, &tasks, "Note", Kind::Text);
    let filters = p.asks(vec![
        (&p.trip, ThisRow),
        (&note, Is(Text("Late".into()))),
        (&status, Is(Select(p.open.clone()))),
    ]);
    let clear = CellChange::Set(CellInput::Value(Empty));
    p.save(vec![p.step(filters.clone(), vec![(&title, clear.clone())])])
        .unwrap();
    for field in [note, status] {
        let block = tasks.clone();
        apply(&mut p.w, RemoveField { block, field }).unwrap();
    }
    let mut now = p.w.automations().unwrap().remove(0);
    now.setup.name = "Renamed".into();
    let (automation, setup) = (now.id, Box::new(now.setup));
    apply(&mut p.w, SetAutomation { automation, setup }).unwrap();

    let two = vec![filters[0].clone(), filters[2].clone()];
    p.save(vec![p.step(two, vec![(&title, clear.clone())])])
        .unwrap();
    let kept = p.w.automations().unwrap().remove(0);
    assert!(!kept.on && kept.attention.is_some());
    assert_eq!(p.switch_on(), Err(Error::NotAllowed));

    let other = p.asks(vec![(&title, Is(Text("Late".into())))]);
    let moved = Step::ChangeRows(Box::new(ChangeRows {
        table: p.trips.clone(),
        filters: vec![filters[2].clone()],
        cells: Vec::new(),
    }));
    assert_eq!(p.save(vec![moved]), Err(Error::NotFound));
    p.save(vec![p.step(other, vec![(&title, clear)])]).unwrap();
    assert_eq!(p.w.automations().unwrap()[0].attention, None);
    p.switch_on().unwrap();
}

#[test]
fn a_step_without_a_change_can_be_saved_and_changes_nothing() {
    let mut p = Plans::new();
    let (rome, open) = (p.rome.clone(), p.open.clone());
    let visa = p.task("Visa", &rome, &open);
    p.save(vec![p.step(Vec::new(), Vec::new())]).unwrap();
    p.press().outcome.unwrap();
    assert_eq!(p.cell(&visa, &p.status.clone()), Select(open));
    let last = p.w.automations().unwrap().remove(0).last.unwrap();
    assert_eq!(last.changed, 0);
}

#[test]
fn the_step_goes_with_its_table_and_a_change_with_its_field() {
    let mut p = Plans::new();
    let (trip, status) = (p.trip.clone(), p.status.clone());
    let row = CellChange::Remove(CellInput::TriggerRow);
    let done = CellChange::Set(CellInput::Value(Select(p.done.clone())));
    let step = p.step(Vec::new(), vec![(&trip, row), (&status, done)]);
    p.save(vec![step]).unwrap();
    let gone = RemoveField {
        block: p.tasks.clone(),
        field: status,
    };
    apply(&mut p.w, gone).unwrap();
    let left = |p: &mut Plans| {
        let kept = p.w.automations().unwrap().remove(0);
        assert!(!kept.on && kept.attention.is_some());
        let steps = kept.setup.steps.into_iter().map(|step| match step.act {
            Step::ChangeRows(change) => change.cells.len(),
            other => panic!("{other:?}"),
        });
        steps.collect::<Vec<_>>()
    };
    assert_eq!(left(&mut p), [1]);
    let block = p.tasks.clone();
    apply(&mut p.w, DeleteTable { block }).unwrap();
    assert_eq!(left(&mut p), [0; 0]);
}

#[test]
fn a_run_needs_read_and_change_rights_on_the_other_table() {
    let mut p = Plans::new();
    let (rome, open) = (p.rome.clone(), p.open.clone());
    let visa = p.task("Visa", &rome, &open);
    let status = p.status.clone();
    p.save(vec![p.finishes(p.open_ones())]).unwrap();
    let on = |table: &BlockId, allows| Grant {
        target: Target::Table(table.clone()),
        allows,
    };
    let (trips, tasks) = (p.trips.clone(), p.tasks.clone());
    for grants in [
        vec![on(&trips, EDIT)],
        vec![on(&trips, EDIT), on(&tasks, READ)],
    ] {
        p.runs_as(grants);
        let outcome = p.press().outcome;
        assert!(matches!(outcome, Err(Error::Denied { .. })), "{outcome:?}");
        assert_eq!(p.cell(&visa, &status), Select(open.clone()));
    }
    p.runs_as(vec![on(&trips, EDIT), on(&tasks, EDIT)]);
    p.press().outcome.unwrap();
    assert_eq!(p.cell(&visa, &status), Select(p.done.clone()));
}

#[test]
fn a_filter_on_a_field_the_role_may_not_read_stops_the_run() {
    let mut p = Plans::new();
    let (rome, open) = (p.rome.clone(), p.open.clone());
    let visa = p.task("Visa", &rome, &open);
    let private = area(&mut p.w, "Private");
    let clients = table_in_area(&mut p.w, &private, "Clients");
    let client = link(&mut p.w, &p.tasks.clone(), "Client", &clients);
    let filters = p.asks(vec![(&client, Match::Empty)]);
    p.save(vec![p.finishes(filters)]).unwrap();
    let here = Grant {
        target: Target::Area(p.area.clone()),
        allows: EDIT,
    };
    p.runs_as(vec![here]);
    let told = "step 1 uses “Client”, which its Role may not read";
    assert_eq!(refusal(p.press()), told);
    let status = p.status.clone();
    assert_eq!(p.cell(&visa, &status), Select(open));
}

#[test]
fn an_agent_cannot_save_a_step_over_what_it_may_not_read_nor_start_one() {
    let mut p = Plans::new();
    let (rome, open) = (p.rome.clone(), p.open.clone());
    let visa = p.task("Visa", &rome, &open);
    let private = area(&mut p.w, "Private");
    let clients = table_in_area(&mut p.w, &private, "Clients");
    let client = link(&mut p.w, &p.tasks.clone(), "Client", &clients);
    let started = AutomationSetup {
        trigger: Some(Trigger::FieldChanged(p.trips.clone(), p.name.clone())),
        ..p.setup(vec![p.finishes(p.open_ones())])
    };
    let peek = AutomationSetup {
        ..p.setup(vec![p.finishes(p.asks(vec![(&client, Match::NotEmpty)]))])
    };
    let mut hidden = p.setup(vec![p.finishes(Vec::new())]);
    let Step::ChangeRows(change) = &mut hidden.steps[0].act else {
        panic!("a step")
    };
    change.table = clients.clone();
    change.cells = vec![(
        first_field(&mut p.w, &clients),
        CellChange::Set(CellInput::Value(Empty)),
    )];
    let scribe = scribe(&mut p.w, Template::CanManage);
    let whole = Grant {
        target: Target::Workspace,
        allows: Allows {
            apply: true,
            ..Allows::default()
        },
    };
    let here = Grant {
        target: Target::Area(p.area.clone()),
        allows: EDIT,
    };
    let narrow = role(&mut p.w, vec![whole, here], vec![]);
    set_agent_role(&mut p.w, narrow);
    let mut by_agent = |mutation: Mutation| {
        p.w.apply(Request {
            actor: scribe.clone(),
            origin: Origin::Cli,
            mutation,
        })
    };
    let create = |setup: AutomationSetup| CreateAutomation {
        setup: Box::new(setup),
    };
    for setup in [peek, hidden] {
        assert!(matches!(by_agent(create(setup)), Err(Error::Denied { .. })));
    }
    by_agent(create(started.clone())).unwrap();
    let rename = SetCell {
        block: p.trips.clone(),
        row: rome.clone(),
        field: p.name.clone(),
        value: Text("Roma".into()),
    };
    by_agent(rename).unwrap();
    let status = p.status.clone();
    assert_eq!(p.cell(&visa, &status), Select(open));
}

#[test]
fn a_test_names_the_rows_before_they_change() {
    let mut p = Plans::new();
    let (rome, oslo, open) = (p.rome.clone(), p.oslo.clone(), p.open.clone());
    p.task("Visa", &oslo, &open);
    p.task("Hotel", &oslo, &open);
    p.task("Pass", &rome, &open);
    let trip = p.trip.clone();
    let row = CellChange::Remove(CellInput::TriggerRow);
    let empty = p.step(p.open_ones(), vec![(&trip, row)]);
    p.save(vec![p.finishes(p.open_ones()), empty]).unwrap();
    let before = entries(&mut p.w);
    let automation = p.automation.clone().unwrap();
    let plan = p.w.test_plan(&automation).unwrap();
    assert_eq!((plan.title.as_str(), plan.failure), ("Oslo", None));
    let steps: Vec<_> = plan
        .steps
        .iter()
        .map(|step| (step.what.as_str(), step.rows.clone()))
        .collect();
    let told = [
        (
            "change 2 rows in “Tasks”",
            vec!["Visa".to_owned(), "Hotel".into()],
        ),
        ("change 0 rows in “Tasks”", Vec::new()),
    ];
    assert_eq!(steps, told);
    assert_eq!(entries(&mut p.w), before);
}

#[test]
fn a_row_held_back_stays_as_it_is_and_text_from_outside_keeps_its_mark() {
    let mut p = Plans::new();
    let (tasks, trips, title) = (p.tasks.clone(), p.trips.clone(), p.title.clone());
    let sent = [(title.clone(), Text("Sent".into()))];
    let (held, _) = p.w.receive_row(&tasks, &sent).unwrap();
    let ours = row(&mut p.w, &tasks);
    let from = [(p.name.clone(), Text("Stranger".into()))];
    let (stranger, _) = p.w.receive_row(&trips, &from).unwrap();
    let through = SetOutsideRow {
        block: trips,
        row: stranger.clone(),
        state: OutsideState::LetThrough,
        left_out: Vec::new(),
    };
    apply(&mut p.w, through).unwrap();
    let named = CellChange::Set(CellInput::Trigger(p.name.clone()));
    let step = p.step(Vec::new(), vec![(&title, named)]);
    p.save(vec![step]).unwrap();
    p.press().outcome.unwrap();
    let states = |p: &mut Plans| {
        let rows = p.w.rows(&tasks, &all()).unwrap().rows.into_iter();
        let find = |row: &RowId, rows: &[liquid_core::Row]| {
            rows.iter().find(|known| known.id == *row).unwrap().outside
        };
        let rows: Vec<_> = rows.collect();
        (find(&held, &rows), find(&ours, &rows))
    };
    assert_eq!(states(&mut p), (Some(OutsideState::Unchecked), None));
    p.rome = stranger;
    p.press().outcome.unwrap();
    assert_eq!(
        states(&mut p),
        (
            Some(OutsideState::Unchecked),
            Some(OutsideState::LetThrough)
        )
    );
    assert_eq!(p.cell(&ours, &title), Text("Stranger".into()));
    assert_eq!(p.cell(&held, &title), Empty);
}

#[test]
fn a_step_that_cannot_work_is_refused_when_it_is_saved() {
    let mut p = Plans::new();
    let (trip, status, title, next) = (
        p.trip.clone(),
        p.status.clone(),
        p.title.clone(),
        p.next.clone(),
    );
    let done = || CellInput::Value(Select(p.done.clone()));
    let row = || CellInput::TriggerRow;
    let wrong = [
        p.step(Vec::new(), vec![(&status, CellChange::Add(done()))]),
        p.step(Vec::new(), vec![(&title, CellChange::Set(row()))]),
        p.step(
            Vec::new(),
            vec![(&title, CellChange::Set(CellInput::Trigger(next.clone())))],
        ),
        p.step(
            Vec::new(),
            vec![
                (&trip, CellChange::Set(row())),
                (&trip, CellChange::Add(CellInput::Trigger(next))),
            ],
        ),
        p.step(
            p.asks(vec![(&status, ThisRow)]),
            vec![(&status, CellChange::Set(done()))],
        ),
    ];
    for step in wrong {
        assert!(p.save(vec![step.clone()]).is_err(), "{step:?}");
    }
}
