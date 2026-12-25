#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    AgentsAgreed, Applied, Assign, Assignee, AutomationId, AutomationSetup, AutomationStep,
    BlockId,
    Cell::{self, *},
    CellRange, Created, Error, FieldId, FieldKind as Kind, Filter, HeldInField, Match, ModelPick,
    Mutation::*,
    NewThread, OptionId, Origin, Place, RangeRow, RangeTable, Regroup, RowId, RowsDeed, RowsEdit,
    StartState, Step, ThreadPermissions, Trigger,
};

struct Board {
    w: Workspace,
    table: BlockId,
    name: FieldId,
    status: FieldId,
    ready: OptionId,
    done: OptionId,
    tags: FieldId,
    web: OptionId,
    app: OptionId,
    rows: Vec<RowId>,
}

fn several(w: &mut Workspace, table: &BlockId, name: &str) -> FieldId {
    let made = field(w, table, name, Kind::Select);
    let on = SetFieldSeveral {
        block: table.clone(),
        field: made.clone(),
        several: true,
        rest: None,
    };
    apply(w, on).unwrap();
    made
}

impl Board {
    fn new(rows: usize) -> Self {
        let mut w = workspace();
        w.set_computer("Work Mac");
        let area = area(&mut w, "Product");
        let page = page(&mut w, &area, "Board");
        let table = table(&mut w, &page, "Tickets").0;
        let name = w.database(&table).unwrap().unwrap().fields[0].id.clone();
        let status = field(&mut w, &table, "Status", Kind::Select);
        let ready = option(&mut w, &table, &status, "Ready");
        let done = option(&mut w, &table, &status, "Done");
        let tags = several(&mut w, &table, "Tags");
        let web = option(&mut w, &table, &tags, "Web");
        let app = option(&mut w, &table, &tags, "App");
        let rows = (0..rows).map(|at| {
            let made = row(&mut w, &table);
            set_cell(&mut w, &table, &made, &name, Text(format!("Row {at}")));
            made
        });
        let rows = rows.collect();
        Self {
            w,
            table,
            name,
            status,
            ready,
            done,
            tags,
            web,
            app,
            rows,
        }
    }

    fn set(&mut self, row: usize, field: &FieldId, value: Cell) {
        let (table, row) = (self.table.clone(), self.rows[row].clone());
        set_cell(&mut self.w, &table, &row, field, value);
    }

    fn change(&self, rows: &[usize], change: Regroup) -> RowsEdit {
        RowsEdit {
            table: self.table.clone(),
            rows: vec![(self.of(rows), vec![change])],
            place: None,
            carried: false,
        }
    }

    fn of(&self, rows: &[usize]) -> Vec<RowId> {
        rows.iter().map(|at| self.rows[*at].clone()).collect()
    }

    fn edit(&mut self, edit: &RowsEdit) -> Result<Applied, Error> {
        self.w.edit_rows(owner(), Origin::Ui, edit, &[])
    }

    fn held(&mut self, field: &FieldId) -> Vec<Cell> {
        let shown = self.w.rows(&self.table, &all()).unwrap().rows;
        let held = self.rows.iter().map(|row| {
            let row = shown.iter().find(|shown| shown.id == *row).unwrap();
            row.cell(field).cloned().unwrap_or(Empty)
        });
        held.collect()
    }

    fn order(&mut self) -> Vec<usize> {
        let shown = self.w.rows(&self.table, &all()).unwrap().rows;
        let at = |id: &RowId| self.rows.iter().position(|row| row == id).unwrap();
        shown.iter().map(|row| at(&row.id)).collect()
    }

    fn automation(&mut self, trigger: Trigger, steps: Vec<Step>) -> AutomationId {
        let setup = AutomationSetup {
            name: "Triage".into(),
            trigger: Some(trigger),
            conditions: Vec::new(),
            steps: steps.into_iter().map(AutomationStep::from).collect(),
            outside: false,
        };
        let setup = Box::new(setup);
        let Created::Automation(automation) = created(&mut self.w, CreateAutomation { setup })
        else {
            panic!("an Automation")
        };
        let on = SetAutomationOn {
            automation: automation.clone(),
            on: true,
        };
        let known = self.w.automations().unwrap();
        if known
            .iter()
            .any(|known| known.id == automation && !known.on)
        {
            apply(&mut self.w, on).unwrap();
        }
        automation
    }

    fn assigns_when_done(&mut self) -> AutomationId {
        let trigger = Trigger::FieldChanged(self.table.clone(), self.status.clone());
        let automation = self.automation(trigger, vec![assign()]);
        let mut setup = self.w.automations().unwrap().remove(0).setup;
        setup.conditions = vec![Filter {
            field: self.status.clone(),
            matches: Match::Is(Select(self.done.clone())),
        }];
        let change = SetAutomation {
            automation: automation.clone(),
            setup: Box::new(setup),
        };
        apply(&mut self.w, change).unwrap();
        automation
    }
}

fn assign() -> Step {
    Step::Assign(Box::new(Assign {
        host: "desk".into(),
        host_name: "Work Mac".into(),
        to: Assignee::Thread(Box::new(NewThread {
            root: "/code/acme-api".into(),
            project: "acme-api".into(),
            model: ModelPick {
                instance: "claude".into(),
                model: "opus".into(),
                options: Vec::new(),
                toggles: Vec::new(),
            },
            permissions: ThreadPermissions::Supervised,
            access: None,
            ask_access: false,
        })),
        task: "Fix it".into(),
        field: None,
    }))
}

fn to(field: &FieldId, value: Cell) -> Regroup {
    Regroup {
        field: field.clone(),
        value,
        from: None,
    }
}

fn swap(field: &FieldId, add: Cell, remove: Cell) -> Regroup {
    Regroup {
        field: field.clone(),
        value: add,
        from: Some(remove),
    }
}

#[test]
fn many_rows_change_in_one_action_and_one_undo_keeps_what_changed_since() {
    let mut b = Board::new(4);
    let (status, ready, done) = (b.status.clone(), b.ready.clone(), b.done.clone());
    b.set(1, &status, Select(ready.clone()));
    let before = entries(&mut b.w)[0].actions.clone();
    let edit = b.change(&[0, 1, 3], to(&status, Select(done.clone())));
    b.edit(&edit).unwrap();
    let done = Select(done);
    let all = [done.clone(), done.clone(), Empty, done.clone()];
    assert_eq!(b.held(&status), all);
    let listed = entries(&mut b.w);
    assert_eq!(listed[1].actions, before, "one entry");
    assert_eq!(listed[0].title, "Set “Status” on 3 rows of “Tickets”");
    b.set(3, &status, Select(ready.clone()));
    let left = b.w.revert(&owner(), &listed[0].actions).unwrap().left;
    assert_eq!(left.cells, 1, "it says what stays");
    let ready = Select(ready);
    assert_eq!(b.held(&status), [Empty, ready.clone(), Empty, ready]);
}

#[test]
fn values_are_added_and_removed_beside_what_each_row_holds() {
    let mut b = Board::new(3);
    let (tags, web, app) = (b.tags.clone(), b.web.clone(), b.app.clone());
    b.set(0, &tags, Options(vec![web.clone()]));
    b.set(1, &tags, Options(vec![app.clone()]));
    let add = b.change(&[0, 1, 2], swap(&tags, Options(vec![app.clone()]), Empty));
    b.edit(&add).unwrap();
    let only = Options(vec![app.clone()]);
    let both = Options(vec![web.clone(), app.clone()]);
    assert_eq!(b.held(&tags), [both, only.clone(), only]);
    let remove = b.change(&[0, 1], swap(&tags, Empty, Options(vec![app.clone()])));
    b.edit(&remove).unwrap();
    let left = [Options(vec![web]), Empty, Options(vec![app])];
    assert_eq!(b.held(&tags), left);
    assert_eq!(b.edit(&remove).unwrap_err(), Error::NoChange);
}

#[test]
fn a_row_that_already_holds_the_value_starts_no_automation() {
    let mut b = Board::new(3);
    let (status, done, table) = (b.status.clone(), b.done.clone(), b.table.clone());
    let said = Step::Notify {
        message: "Moved".into(),
    };
    b.automation(Trigger::FieldChanged(table, status.clone()), vec![said]);
    b.set(1, &status, Select(done.clone()));
    let edit = b.change(&[0, 1, 2], to(&status, Select(done)));
    assert_eq!(b.edit(&edit).unwrap().ran.len(), 2);
}

#[test]
fn dragged_cards_land_together_in_their_order() {
    let mut b = Board::new(5);
    let (tags, status) = (b.tags.clone(), b.status.clone());
    let (web, app, done) = (b.web.clone(), b.app.clone(), b.done.clone());
    b.set(4, &tags, Options(vec![web.clone()]));
    b.set(1, &tags, Options(vec![app.clone()]));
    let sets = |from: OptionId| {
        vec![
            swap(&tags, Options(vec![web.clone()]), Options(vec![from])),
            to(&status, Select(done.clone())),
        ]
    };
    let edit = RowsEdit {
        table: b.table.clone(),
        rows: vec![
            (b.of(&[4]), sets(web.clone())),
            (b.of(&[1]), sets(app.clone())),
        ],
        place: Some(Place::After(b.rows[2].clone())),
        carried: true,
    };
    b.edit(&edit).unwrap();
    assert_eq!(b.order(), [0, 2, 4, 1, 3]);
    let web = Options(vec![web]);
    assert_eq!(b.held(&tags), [Empty, web.clone(), Empty, Empty, web]);
    let done = Select(done);
    assert_eq!(b.held(&status), [Empty, done.clone(), Empty, Empty, done]);
    b.w.undo(&owner()).unwrap();
    assert_eq!(b.order(), [0, 1, 2, 3, 4]);
    let both = Options(vec![b.web.clone(), b.app.clone()]);
    b.set(1, &tags, both.clone());
    let none = RowsEdit {
        rows: vec![(
            b.of(&[1]),
            vec![swap(&tags, Empty, Options(vec![b.app.clone()]))],
        )],
        ..edit.clone()
    };
    let refused = Error::Refused("The row has other values.".into());
    assert_eq!(
        b.edit(&none).unwrap_err(),
        refused,
        "it would stay in a column"
    );
    assert_eq!(b.held(&tags)[1], both);
    let first = RowsEdit {
        rows: vec![(b.of(&[3, 1]), Vec::new())],
        place: Some(Place::First),
        ..edit
    };
    b.edit(&first).unwrap();
    assert_eq!(b.order(), [3, 1, 0, 2, 4]);
}

#[test]
fn a_carried_row_leaves_the_one_group_it_stands_in() {
    let mut b = Board::new(4);
    let (tags, web, app) = (b.tags.clone(), b.web.clone(), b.app.clone());
    let own = option(&mut b.w, &b.table.clone(), &tags, "Own");
    b.set(0, &tags, Options(vec![web.clone()]));
    b.set(1, &tags, Options(vec![own.clone()]));
    b.set(2, &tags, Options(vec![own.clone(), web.clone()]));
    let onto = swap(
        &tags,
        Options(vec![app.clone()]),
        Options(vec![web.clone()]),
    );
    let carried = RowsEdit {
        carried: true,
        ..b.change(&[0, 1, 2, 3], onto)
    };
    b.edit(&carried).unwrap();
    let only = Options(vec![app.clone()]);
    let beside = Options(vec![app, own]);
    assert_eq!(b.held(&tags), [only.clone(), only.clone(), beside, only]);
}

#[test]
fn many_rows_land_in_their_order_at_every_place() {
    let mut b = Board::new(40);
    let moved = |b: &mut Board, rows: &[usize], place: Place<RowId>| {
        let edit = RowsEdit {
            table: b.table.clone(),
            rows: vec![(b.of(rows), Vec::new())],
            place: Some(place),
            carried: false,
        };
        b.edit(&edit).map(drop)
    };
    let mut model: Vec<usize> = (0..40).collect();
    for (step, at) in [Some(7), None, Some(39), Some(0), Some(7), None]
        .iter()
        .enumerate()
    {
        let rows: Vec<usize> = (0..40).rev().filter(|row| row % 3 == step % 3).collect();
        let rows: Vec<usize> = rows
            .into_iter()
            .filter(|row| Some(row) != at.as_ref())
            .collect();
        let place = at.map_or(Place::First, |at| Place::After(b.rows[at].clone()));
        moved(&mut b, &rows, place).unwrap();
        model.retain(|row| !rows.contains(row));
        let to = at.map_or(0, |at| model.iter().position(|row| *row == at).unwrap() + 1);
        model.splice(to..to, rows);
        assert_eq!(b.order(), model);
    }
    let all: Vec<usize> = (0..40).collect();
    moved(&mut b, &all, Place::Last).unwrap();
    assert_eq!(b.order(), all);
    let among = Place::After(b.rows[1].clone());
    assert_eq!(moved(&mut b, &[1, 2], among), Err(Error::NotFound));
    assert_eq!(b.order(), all);
}

#[test]
fn what_the_rows_hold_says_what_they_share() {
    let mut b = Board::new(4);
    let (status, tags, name) = (b.status.clone(), b.tags.clone(), b.name.clone());
    let (ready, web, app) = (b.ready.clone(), b.web.clone(), b.app.clone());
    b.set(0, &status, Select(ready.clone()));
    b.set(1, &status, Select(ready.clone()));
    b.set(0, &tags, Options(vec![web.clone(), app.clone()]));
    b.set(1, &tags, Options(vec![web.clone()]));
    let page = b.w.row_page(&b.table, &b.rows[1]).unwrap();
    let write = AddSection {
        page,
        after: None,
        text: "Mine".into(),
        id: None,
    };
    apply(&mut b.w, write).unwrap();
    let mut asked = b.of(&[0, 1]);
    asked.push(row(&mut b.w, &b.table.clone()));
    let gone = asked[2].clone();
    let remove = RemoveRow {
        block: b.table.clone(),
        row: gone,
    };
    apply(&mut b.w, remove).unwrap();
    let held = b.w.held_in_rows(&b.table, &asked).unwrap();
    assert_eq!(held.rows, b.of(&[0, 1]), "a deleted row is gone from it");
    assert_eq!((held.pages, held.withheld), (1, 0));
    let of = |field: &FieldId| -> HeldInField {
        let found = held.fields.iter().find(|held| held.field == *field);
        found.unwrap().clone()
    };
    assert_eq!(
        (of(&status).values, of(&status).same),
        (1, Some(Select(ready)))
    );
    assert_eq!((of(&name).values, of(&name).same), (2, None));
    assert_eq!(of(&tags).values, 2);
    let parts = of(&tags).parts.into_iter().map(|part| (part.id, part.rows));
    let parts: Vec<_> = parts.collect();
    assert_eq!(parts, [(web.to_string(), 2), (app.to_string(), 1)]);
    let held = b.w.held_in_rows(&b.table, &b.of(&[2, 3])).unwrap();
    let empty = held
        .fields
        .iter()
        .find(|held| held.field == status)
        .unwrap();
    assert_eq!((empty.values, empty.same.clone()), (1, Some(Empty)));
}

#[test]
fn a_link_to_a_deleted_row_counts_as_empty() {
    let mut b = Board::new(2);
    let table = b.table.clone();
    let blocks = field(&mut b.w, &table, "Blocks", Kind::Link);
    let to = SetFieldLink {
        block: table.clone(),
        field: blocks.clone(),
        table: Some(table.clone()),
    };
    apply(&mut b.w, to).unwrap();
    let (kept, gone) = (row(&mut b.w, &table), row(&mut b.w, &table));
    b.set(0, &blocks, Links(vec![gone.clone()]));
    let remove = RemoveRow {
        block: table.clone(),
        row: gone,
    };
    apply(&mut b.w, remove).unwrap();
    let held = |b: &mut Board| {
        let held = b.w.held_in_rows(&b.table, &b.rows).unwrap().fields;
        held.into_iter().find(|held| held.field == blocks).unwrap()
    };
    assert_eq!(held(&mut b).same, Some(Empty));
    b.set(1, &blocks, Links(vec![kept.clone()]));
    let held = held(&mut b);
    assert_eq!((held.values, held.parts.len()), (2, 1));
    assert_eq!(held.parts[0].linked.as_ref().unwrap().id, kept);
}

#[test]
fn it_says_how_many_agents_a_change_would_start_before_it_is_written() {
    let mut b = Board::new(8);
    let (status, done) = (b.status.clone(), b.done.clone());
    let automation = b.assigns_when_done();
    b.set(0, &status, Select(done.clone()));
    let rows: Vec<usize> = (0..8).collect();
    let edit = b.change(&rows, to(&status, Select(done.clone())));
    let before = (b.held(&status), entries(&mut b.w)[0].actions.clone());
    let asked = b.w.agents_started(&RowsDeed::Edit(edit.clone())).unwrap();
    assert_eq!(asked.len(), 1);
    assert_eq!(
        (&asked[0].automation, asked[0].rows.len()),
        (&automation, 7)
    );
    assert_eq!(asked[0].titles, ["Row 1", "Row 2", "Row 3"]);
    let after = (b.held(&status), entries(&mut b.w)[0].actions.clone());
    assert_eq!(after, before, "asking writes nothing");
    let agreed = AgentsAgreed {
        automation,
        rows: asked[0].rows.clone(),
        confirmed: 5,
    };
    b.w.edit_rows(owner(), Origin::Ui, &edit, &[agreed])
        .unwrap();
    let starts = b.w.starts().unwrap();
    let ready = |state: &StartState| *state == StartState::Ready;
    let ready = starts.iter().filter(|start| ready(&start.state)).count();
    assert_eq!(
        (ready, starts.len()),
        (5, 6),
        "the first five, and the one before"
    );
    let other = b.change(&rows, to(&status, Select(b.ready.clone())));
    let asked = b.w.agents_started(&RowsDeed::Edit(other)).unwrap();
    assert_eq!(asked, []);
}

#[test]
fn a_button_pressed_on_many_rows_is_one_entry_and_one_undo() {
    let mut b = Board::new(3);
    let (table, status, done) = (b.table.clone(), b.status.clone(), b.done.clone());
    let button = field(&mut b.w, &table, "Close", Kind::Button);
    let close = Step::Set {
        field: status.clone(),
        value: Select(done.clone()),
    };
    b.automation(Trigger::Clicked(table.clone(), button.clone()), vec![close]);
    let before = entries(&mut b.w)[0].actions.clone();
    let rows = b.of(&[0, 1, 2]);
    let ran =
        b.w.press_rows(&owner(), &table, &rows, &button, &[])
            .unwrap();
    assert!(ran.iter().all(|ran| ran.outcome.is_ok()));
    let done = Select(done);
    assert_eq!(b.held(&status), [done.clone(), done.clone(), done]);
    let listed = entries(&mut b.w);
    assert_eq!(listed[1].actions, before, "one entry");
    b.w.revert(&owner(), &listed[0].actions).unwrap();
    assert_eq!(b.held(&status), [Empty, Empty, Empty]);
}

#[test]
fn a_button_asks_before_it_starts_many_agents() {
    let mut b = Board::new(7);
    let table = b.table.clone();
    let button = field(&mut b.w, &table, "Assign", Kind::Button);
    let trigger = Trigger::Clicked(table.clone(), button.clone());
    let automation = b.automation(trigger, vec![assign()]);
    let rows = b.rows.clone();
    let deed = RowsDeed::Press {
        table: table.clone(),
        rows: rows.clone(),
        field: button.clone(),
    };
    let asked = b.w.agents_started(&deed).unwrap();
    assert_eq!(asked[0].rows, rows);
    let agreed = AgentsAgreed {
        automation,
        rows: rows.clone(),
        confirmed: 7,
    };
    let ran = b.w.press_rows(&owner(), &table, &rows, &button, &[agreed]);
    assert!(ran.unwrap().iter().all(|ran| ran.outcome.is_ok()));
    let starts = b.w.starts().unwrap();
    assert_eq!(starts.len(), 7);
    assert!(starts.iter().all(|start| start.state == StartState::Ready));
}

#[test]
fn no_more_than_1000_rows_at_once() {
    let mut b = Board::new(1);
    let many = vec![b.rows[0].clone(); 1_001];
    let edit = RowsEdit {
        table: b.table.clone(),
        rows: vec![(many.clone(), vec![to(&b.status, Select(b.done.clone()))])],
        place: None,
        carried: false,
    };
    assert_eq!(b.edit(&edit).unwrap_err(), Error::TooMany);
    assert_eq!(b.w.held_in_rows(&b.table, &many), Err(Error::TooMany));
}

#[test]
fn rows_are_deleted_together_without_naming_a_field() {
    let mut b = Board::new(3);
    let row = |at: usize| RangeRow {
        table: 0,
        row: b.rows[at].clone(),
    };
    let mut range = CellRange {
        tables: vec![RangeTable {
            table: b.table.clone(),
            fields: Vec::new(),
        }],
        rows: vec![row(0), row(2)],
    };
    assert_eq!(b.w.rows_dependents(&range), Ok(Vec::new()));
    b.w.remove_rows(owner(), Origin::Ui, &range).unwrap();
    assert_eq!(b.order(), [1]);
    range.rows[0].table = 1;
    assert_eq!(b.w.rows_dependents(&range), Err(Error::OutOfRange));
}
