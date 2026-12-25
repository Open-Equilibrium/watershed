#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    Allows, Applied, AreaId, Attention, AutomationId, AutomationSetup, AutomationStep, BlockId,
    Cell::{self, *},
    CellChange, CellInput, ChangeRows, Created, Error, FieldChange, FieldId, FieldKind as Kind,
    Filter, Grant, MAX_CHANGED_ROWS,
    Match::{self, Is, IsNot, ThisRow},
    MovedCell,
    Mutation::{self, *},
    OptionId, Origin, OutsideState, PlannedStep, Ran, Request, RowId, Step, TableChange, Target,
    Template, Trigger,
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

impl Plans {
    fn changed(&mut self) -> usize {
        self.press().outcome.unwrap();
        let kept = self.w.automations().unwrap().remove(0);
        kept.last.unwrap().changed
    }

    fn moves(&mut self, from: &BlockId, row: &RowId, to: &BlockId) -> RowId {
        let moving = MoveRows {
            from: from.clone(),
            rows: vec![row.clone()],
            to: to.clone(),
            fields: Vec::new(),
            apart: true,
        };
        apply(&mut self.w, moving).unwrap();
        let rows = self.w.rows(to, &all()).unwrap().rows;
        rows.last().unwrap().id.clone()
    }

    fn sets(&mut self, table: &BlockId, row: &RowId, field: &FieldId, value: Cell) {
        let set = SetCell {
            block: table.clone(),
            row: row.clone(),
            field: field.clone(),
            value,
        };
        let set = apply(&mut self.w, set);
        assert!(matches!(set, Ok(_) | Err(Error::NoChange)), "{set:?}");
    }

    fn there_and_back(&mut self, row: &RowId, there: &BlockId) -> RowId {
        let trips = self.trips.clone();
        let away = self.moves(&trips, row, there);
        let back = self.moves(there, &away, &trips);
        assert_ne!(back, *row);
        back
    }

    fn elsewhere(&mut self) -> BlockId {
        let other = area(&mut self.w, "Archive");
        table_in_area(&mut self.w, &other, "Old trips")
    }
}

#[test]
fn a_row_that_came_back_under_another_id_is_still_this_row() {
    let mut p = Plans::new();
    let (was, oslo, open) = (p.rome.clone(), p.oslo.clone(), p.open.clone());
    let visa = p.task("Visa", &was, &open);
    let there = p.elsewhere();
    p.rome = p.there_and_back(&was, &there);
    let (rome, trip) = (p.rome.clone(), p.trip.clone());
    let trips = p.trips.clone();
    let next = p.next.clone();
    set_cell(&mut p.w, &trips, &rome, &next, links(&[&oslo]));
    let this = || CellInput::TriggerRow;
    let these = |p: &Plans| p.asks(vec![(&p.trip, ThisRow)]);
    for held in [
        CellChange::Add(this()),
        CellChange::Set(this()),
        CellChange::Add(CellInput::Value(links(&[&rome]))),
    ] {
        p.save(vec![p.step(these(&p), vec![(&trip, held)])])
            .unwrap();
        assert_eq!(p.changed(), 0);
        assert_eq!(p.cell(&visa, &trip), links(&[&was]));
    }
    let two = links(&[&was, &rome]);
    set_cell(&mut p.w, &p.tasks.clone(), &visa, &trip, two);
    let onto = CellChange::Add(CellInput::Trigger(next));
    let away = CellChange::Remove(this());
    let swap = p.step(these(&p), vec![(&trip, onto), (&trip, away)]);
    p.save(vec![swap]).unwrap();
    let automation = p.automation.clone().unwrap();
    let plan = p.w.test_plan(&automation).unwrap();
    let told = plan
        .steps
        .into_iter()
        .next()
        .unwrap()
        .rows
        .remove(0)
        .changes;
    assert_eq!(told[0].after, links(&[&oslo]));
    assert_eq!(p.changed(), 1);
    assert_eq!(p.cell(&visa, &trip), links(&[&oslo]));
}

#[test]
fn a_change_that_another_one_takes_back_is_no_change() {
    let mut p = Plans::new();
    let (rome, open) = (p.rome.clone(), p.open.clone());
    let visa = p.task("Visa", &rome, &open);
    let (trips, next, trip) = (p.trips.clone(), p.next.clone(), p.trip.clone());
    set_cell(&mut p.w, &trips, &rome, &next, links(&[&rome]));
    let away = CellChange::Remove(CellInput::TriggerRow);
    let onto = CellChange::Add(CellInput::Trigger(next));
    let swap = p.step(p.open_ones(), vec![(&trip, away), (&trip, onto)]);
    p.save(vec![swap]).unwrap();
    let automation = p.automation.clone().unwrap();
    let plan = p.w.test_plan(&automation).unwrap();
    assert_eq!(plan.steps[0].what, "change 0 rows in “Tasks”");
    let before = entries(&mut p.w).len();
    assert_eq!(p.changed(), 0);
    assert_eq!(entries(&mut p.w).len(), before);
    assert_eq!(p.cell(&visa, &trip), links(&[&rome]));
}

#[test]
fn steps_over_links_end_as_plain_sets_of_rows_would() {
    let seeds = std::env::var("CHANGE_ROWS_SEEDS").ok();
    let seeds = seeds.map_or(12, |seeds| seeds.parse().unwrap());
    for seed in 1..=seeds {
        links_as_sets(seed);
    }
}

fn links_as_sets(seed: u64) {
    let mut random = Random::of(seed);
    let mut p = Plans::new();
    let (trips, tasks, trip) = (p.trips.clone(), p.tasks.clone(), p.trip.clone());
    let (next, open) = (p.next.clone(), p.open.clone());
    let there = p.elsewhere();
    let names = ["Rome", "Oslo", "Paris"];
    let paris = row(&mut p.w, &trips);
    set_cell(
        &mut p.w,
        &trips,
        &paris,
        &p.name.clone(),
        Text("Paris".into()),
    );
    let mut ids = vec![vec![p.rome.clone()], vec![p.oslo.clone()], vec![paris]];
    let block = trips.clone();
    let several = SetFieldSeveral {
        block,
        field: next.clone(),
        several: true,
        rest: None,
    };
    apply(&mut p.w, several).ok();
    let mut rows: Vec<RowId> = Vec::new();
    for at in 0..4 {
        rows.push(p.task(&format!("Task {at}"), &ids[at % 3][0].clone(), &open));
    }
    let some = |random: &mut Random, ids: &[Vec<RowId>]| {
        let trips = random.some(&[0, 1, 2], 3);
        let held: Vec<_> = trips.iter().map(|at| random.one(&ids[*at])).collect();
        links(&held)
    };
    for _ in 0..12 {
        match random.below(4) {
            0 => {
                let at = random.below(3);
                let now = ids[at].last().unwrap().clone();
                ids[at].push(p.there_and_back(&now, &there));
            }
            1 => {
                let held = some(&mut random, &ids);
                let task = random.one(&rows).clone();
                p.sets(&tasks, &task, &trip, held);
            }
            _ => {}
        }
        let clicked = random.below(3);
        p.rome = ids[clicked].last().unwrap().clone();
        let now: Vec<Vec<RowId>> = ids
            .iter()
            .map(|ids| ids[ids.len() - 1..].to_vec())
            .collect();
        let follows = some(&mut random, &now);
        p.sets(&trips, &p.rome.clone(), &next, follows);
        let known = |cell: &Cell| {
            let Links(held) = cell else { return Vec::new() };
            let at = |id: &RowId| ids.iter().position(|ids| ids.contains(id)).unwrap();
            let mut held: Vec<_> = held.iter().map(at).collect();
            held.sort_unstable();
            held.dedup();
            held
        };
        let mut cells = Vec::new();
        for part in random.some(&[0, 1], 2) {
            let input = match random.below(3) {
                0 => CellInput::TriggerRow,
                1 => CellInput::Trigger(next.clone()),
                _ => CellInput::Value(some(&mut random, &now)),
            };
            let alone = cells.is_empty() && random.below(3) == 0;
            cells.push(match part {
                _ if alone => CellChange::Set(input),
                0 => CellChange::Add(input),
                _ => CellChange::Remove(input),
            });
            if alone {
                break;
            }
        }
        let only_linked = random.below(2) == 0;
        let before: Vec<_> = rows
            .iter()
            .map(|task| known(&p.cell(task, &trip)))
            .collect();
        let then = |p: &mut Plans, at: usize| {
            let trips = p.w.rows(&trips, &all()).unwrap().rows;
            let row = trips.iter().find(|row| ids[at].contains(&row.id)).unwrap();
            let follows = known(row.cell(&next).unwrap_or(&Empty));
            let ends = before.iter().map(|before| {
                let mut held = before.clone();
                if only_linked && !held.contains(&at) {
                    return held;
                }
                for how in &cells {
                    let value = match how.input() {
                        CellInput::TriggerRow => vec![at],
                        CellInput::Trigger(_) => follows.clone(),
                        CellInput::Value(value) => known(value),
                    };
                    match how {
                        CellChange::Set(_) => held = value,
                        CellChange::Add(_) => held.extend(value),
                        CellChange::Remove(_) => held.retain(|at| !value.contains(at)),
                    }
                }
                held.sort_unstable();
                held.dedup();
                held
            });
            let ends: Vec<_> = ends.collect();
            let changed = before
                .iter()
                .zip(&ends)
                .filter(|(before, end)| before != end);
            (changed.count(), ends)
        };
        let filters = match only_linked {
            true => p.asks(vec![(&trip, ThisRow)]),
            false => Vec::new(),
        };
        let step = p.step(
            filters,
            cells.iter().map(|how| (&trip, how.clone())).collect(),
        );
        let saved = p.save(vec![step.clone()]);
        assert!(matches!(saved, Ok(()) | Err(Error::NoChange)), "{saved:?}");
        let automation = p.automation.clone().unwrap();
        let plan = p.w.test_plan(&automation).unwrap();
        let tested = names.iter().position(|name| *name == plan.title).unwrap();
        let (changed, _) = then(&mut p, tested);
        let noun = if changed == 1 { "row" } else { "rows" };
        let told = format!("change {changed} {noun} in “Tasks”");
        assert_eq!(plan.steps[0].what, told, "seed {seed}: {step:?}");
        let (changed, ends) = then(&mut p, clicked);
        assert_eq!(p.changed(), changed, "seed {seed}: {step:?}");
        let held: Vec<_> = rows
            .iter()
            .map(|task| known(&p.cell(task, &trip)))
            .collect();
        assert_eq!(held, ends, "seed {seed}: {step:?}");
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

impl Plans {
    fn kept(&mut self) -> liquid_core::Automation {
        self.w.automations().unwrap().remove(0)
    }

    fn retypes(&mut self, table: &BlockId, field: &FieldId) -> Applied {
        let kind = SetFieldKind {
            block: table.clone(),
            field: field.clone(),
            kind: Kind::Text,
            several: false,
        };
        apply(&mut self.w, kind).unwrap()
    }

    fn off_since(&mut self, table: &str, field: &str) {
        let kept = self.kept();
        let changed = Attention::FieldChanged {
            table: table.into(),
            field: field.into(),
        };
        assert_eq!((kept.on, kept.attention), (false, Some(changed)));
        assert_eq!(self.switch_on(), Err(Error::NotAllowed));
    }
}

#[test]
fn a_step_that_asks_about_a_retyped_field_and_sets_it_is_mended_part_by_part() {
    for asked_first in [true, false] {
        let mut p = Plans::new();
        let (rome, open) = (p.rome.clone(), p.open.clone());
        let visa = p.task("Visa", &rome, &open);
        p.save(vec![p.finishes(p.open_ones())]).unwrap();
        let (tasks, status) = (p.tasks.clone(), p.status.clone());
        let retyped = p.retypes(&tasks, &status);
        p.off_since("Tasks", "Status");
        p.w.revert(&owner(), &[retyped.action]).unwrap();
        assert!(p.kept().on && p.kept().attention.is_none());
        p.retypes(&tasks, &status);

        let mut now = p.kept();
        now.setup.name = "Renamed".into();
        let (automation, setup) = (now.id, Box::new(now.setup));
        apply(&mut p.w, SetAutomation { automation, setup }).unwrap();
        p.off_since("Tasks", "Status");

        let other = Text("Done".into());
        let asks = p.asks(vec![(&p.trip, ThisRow), (&status, IsNot(other.clone()))]);
        let sets = CellChange::Set(CellInput::Value(other.clone()));
        let was = CellChange::Set(CellInput::Value(Select(p.done.clone())));
        let half = match asked_first {
            true => p.step(asks.clone(), vec![(&status, was)]),
            false => p.step(p.open_ones(), vec![(&status, sets.clone())]),
        };
        p.save(vec![half]).unwrap();
        p.off_since("Tasks", "Status");
        p.save(vec![p.step(asks, vec![(&status, sets)])]).unwrap();
        assert_eq!(p.kept().attention, None);
        p.switch_on().unwrap();
        p.press().outcome.unwrap();
        assert_eq!(p.cell(&visa, &status), other);
    }
}

#[test]
fn a_link_that_goes_to_another_table_lets_each_part_be_taken_out() {
    let mut p = Plans::new();
    let gone = || CellChange::Remove(CellInput::TriggerRow);
    let (trip, title) = (p.trip.clone(), p.title.clone());
    let clear = || (&title, CellChange::Set(CellInput::Value(Empty)));
    let whole = |p: &Plans, filters| p.step(filters, vec![(&trip, gone()), clear()]);
    p.save(vec![whole(&p, p.asks(vec![(&trip, ThisRow)]))])
        .unwrap();
    let to_tasks = SetFieldLink {
        block: p.tasks.clone(),
        field: trip.clone(),
        table: Some(p.tasks.clone()),
    };
    apply(&mut p.w, to_tasks).unwrap();
    p.off_since("Tasks", "Trip");
    p.save(vec![whole(&p, Vec::new())]).unwrap();
    p.off_since("Tasks", "Trip");
    p.save(vec![p.step(Vec::new(), vec![clear()])]).unwrap();
    p.switch_on().unwrap();

    let new = p.step(Vec::new(), vec![(&trip, gone())]);
    assert_eq!(p.save(vec![new]), Err(Error::WrongKind));
}

#[test]
fn a_field_retyped_together_with_its_rows_turns_the_step_off_too() {
    let mut p = Plans::new();
    p.save(vec![p.finishes(p.open_ones())]).unwrap();
    let status = FieldChange {
        field: p.status.clone(),
        added: false,
        name: "Status".into(),
        kind: Kind::Text,
        several: false,
        format: Default::default(),
        link: None,
        formula: String::new(),
        found: false,
    };
    let change = TableChange {
        fields: vec![status],
        ..TableChange::of(p.tasks.clone())
    };
    let tables = vec![change];
    let retyped = apply(&mut p.w, ChangeTables { tables }).unwrap();
    p.off_since("Tasks", "Status");
    p.w.revert(&owner(), &[retyped.action]).unwrap();
    assert!(p.kept().on && p.kept().attention.is_none());
}

#[test]
fn a_retyped_field_of_the_trigger_row_turns_off_what_copies_it() {
    let mut p = Plans::new();
    let (trips, title) = (p.trips.clone(), p.title.clone());
    let stage = field(&mut p.w, &trips, "Stage", Kind::Number);
    let count = field(&mut p.w, &p.tasks.clone(), "Count", Kind::Number);
    let copied = CellChange::Set(CellInput::Trigger(stage.clone()));
    let clear = CellChange::Set(CellInput::Value(Empty));
    let both = p.step(Vec::new(), vec![(&count, copied), (&title, clear.clone())]);
    p.save(vec![both]).unwrap();
    p.retypes(&trips, &stage);
    p.off_since("Trips", "Stage");
    p.save(vec![p.step(Vec::new(), vec![(&title, clear)])])
        .unwrap();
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
    let automation = p.automation.clone().unwrap();
    let plan = p.w.test_plan(&automation).unwrap();
    assert_eq!(plan.failure, Some(Error::Refused(told.into())));
}

#[test]
fn a_test_names_a_row_by_the_option_its_first_field_holds() {
    let mut p = Plans::new();
    let (rome, open) = (p.rome.clone(), p.open.clone());
    p.task("Visa", &rome, &open);
    let (tasks, title, status) = (p.tasks.clone(), p.title.clone(), p.status.clone());
    let kind = SetFieldKind {
        block: tasks.clone(),
        field: title.clone(),
        kind: Kind::Select,
        several: false,
    };
    apply(&mut p.w, kind).unwrap();
    let paid = option(&mut p.w, &tasks, &title, "Paid");
    let named = CellChange::Set(CellInput::Value(Select(paid)));
    let done = CellChange::Set(CellInput::Value(Select(p.done.clone())));
    p.save(vec![
        p.step(Vec::new(), vec![(&title, named), (&status, done)]),
    ])
    .unwrap();
    let told = vec!["Visa, Name: Visa → Paid, Status: Open → Done".to_owned()];
    assert_eq!(plan(&mut p), [("change 1 row in “Tasks”".to_owned(), told)]);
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

fn plan(p: &mut Plans) -> Vec<(String, Vec<String>)> {
    let automation = p.automation.clone().unwrap();
    let plan = p.w.test_plan(&automation).unwrap();
    assert_eq!((plan.title.as_str(), plan.failure), ("Oslo", None));
    plan.steps.into_iter().map(planned).collect()
}

fn planned(step: PlannedStep) -> (String, Vec<String>) {
    let named = |field: &FieldId| step.fields.iter().find(|known| known.id == *field).unwrap();
    let text = |change: &MovedCell, cell: &Cell| match cell {
        Links(rows) => {
            let name = |row: &RowId| change.links.iter().find(|known| known.id == *row);
            let names = rows.iter().map(|row| name(row).unwrap().name.clone());
            names.collect::<Vec<_>>().join(", ")
        }
        Select(option) => {
            let options = &named(&change.field).options;
            let option = options.iter().find(|known| known.id == *option);
            option.unwrap().name.clone()
        }
        Text(text) => text.clone(),
        other => format!("{other:?}"),
    };
    let mut told: Vec<_> = (step.rows.iter())
        .map(|row| {
            let changes = row.changes.iter().map(|change| {
                let (was, is) = (text(change, &change.before), text(change, &change.after));
                format!("{}: {was} → {is}", named(&change.field).name)
            });
            let hidden = (row.hidden.iter()).map(|field| format!("{}: hidden", named(field).name));
            let changes: Vec<_> = changes.chain(hidden).collect();
            format!("{}, {}", row.title, changes.join(", "))
        })
        .collect();
    if step.more > 0 {
        told.push(format!("and {} more", step.more));
    }
    (step.what, told)
}

#[test]
fn a_test_tells_what_every_row_holds_now_and_then() {
    let mut p = Plans::new();
    let (rome, oslo, open) = (p.rome.clone(), p.oslo.clone(), p.open.clone());
    for title in ["Visa", "Hotel", "Pass", "Train", "Boat"] {
        p.task(title, &oslo, &open);
    }
    p.task("Bag", &rome, &open);
    let (trips, next) = (p.trips.clone(), p.next.clone());
    set_cell(&mut p.w, &trips, &oslo, &next, links(&[&rome]));
    let (trip, title, status) = (p.trip.clone(), p.title.clone(), p.status.clone());
    let onto = CellChange::Add(CellInput::Trigger(next));
    let gone = CellChange::Remove(CellInput::TriggerRow);
    let done = CellChange::Set(CellInput::Value(Select(p.done.clone())));
    let new = CellChange::Set(CellInput::Value(Text("Settled".into())));
    let all = vec![(&trip, onto), (&title, new), (&status, done)];
    let all = p.step(p.open_ones(), all);
    let settled = p.asks(vec![(&title, Is(Text("Settled".into())))]);
    let one = p.step(settled, vec![(&trip, gone.clone())]);
    let none = p.step(p.open_ones(), vec![(&trip, gone)]);
    let back = CellChange::Add(CellInput::TriggerRow);
    let away = CellChange::Remove(CellInput::Value(links(&[&rome])));
    let again = p.asks(vec![(&title, Is(Text("Settled".into())))]);
    let both = p.step(again, vec![(&trip, away), (&trip, back)]);
    p.save(vec![all, one, none, both]).unwrap();
    let before = entries(&mut p.w);
    let first = |name: &str| {
        format!("{name}, Trip: Oslo → Oslo, Rome, Name: {name} → Settled, Status: Open → Done")
    };
    let then = "Settled, Trip: Oslo, Rome → Rome".to_owned();
    let moved = "Settled, Trip: Rome → Oslo".to_owned();
    let told = [
        (
            "change 5 rows in “Tasks”".to_owned(),
            vec![
                first("Visa"),
                first("Hotel"),
                first("Pass"),
                "and 2 more".into(),
            ],
        ),
        (
            "change 5 rows in “Tasks”".into(),
            vec![then.clone(), then.clone(), then, "and 2 more".into()],
        ),
        ("change 0 rows in “Tasks”".into(), Vec::new()),
        (
            "change 5 rows in “Tasks”".into(),
            vec![moved.clone(), moved.clone(), moved, "and 2 more".into()],
        ),
    ];
    assert_eq!(plan(&mut p), told);
    assert_eq!(entries(&mut p.w), before);
}

#[test]
fn a_test_keeps_back_what_the_role_of_the_automation_may_not_read() {
    let mut p = Plans::new();
    let (oslo, open) = (p.oslo.clone(), p.open.clone());
    p.task("Visa", &oslo, &open);
    let private = area(&mut p.w, "Private");
    let clients = table_in_area(&mut p.w, &private, "Clients");
    let name = first_field(&mut p.w, &clients);
    let acme = row(&mut p.w, &clients);
    set_cell(&mut p.w, &clients, &acme, &name, Text("Acme".into()));
    let client = link(&mut p.w, &p.tasks.clone(), "Client", &clients);
    let given = CellChange::Set(CellInput::Value(links(&[&acme])));
    let status = p.status.clone();
    let done = CellChange::Set(CellInput::Value(Select(p.done.clone())));
    let step = p.step(p.open_ones(), vec![(&client, given), (&status, done)]);
    p.save(vec![step]).unwrap();
    let told = |change: &str| {
        let what = "change 1 row in “Tasks”".to_owned();
        vec![(what, vec![format!("Visa, {change}")])]
    };
    let open = "Client: Empty → Acme, Status: Open → Done";
    assert_eq!(plan(&mut p), told(open));
    let here = Grant {
        target: Target::Area(p.area.clone()),
        allows: EDIT,
    };
    p.runs_as(vec![here]);
    assert_eq!(plan(&mut p), told("Status: Open → Done, Client: hidden"));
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
