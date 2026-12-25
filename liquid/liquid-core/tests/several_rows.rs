#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    AgentsAgreed, AgentsAnswer, AgentsAsked, Applied, Assign, Assignee, AutomationId,
    AutomationSetup, AutomationStep, BlockId,
    Cell::{self, *},
    CellRange, Created, Error, FieldId, FieldKind as Kind, FieldMove, Filter, GroupsShown,
    HeldInField, Match, ModelPick,
    Mutation::*,
    NewThread, OptionId, Origin, Place, RangeRow, RangeTable, Regroup, RowId, RowsDeed, RowsDone,
    RowsEdit, RowsShown, StartState, Step, ThreadPermissions, Trigger,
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
        let done = self.act(RowsDeed::Edit(edit.clone()), None)?;
        assert_eq!((done.left_out, done.asked), (0, None));
        Ok(done.applied.unwrap())
    }

    fn act(&mut self, deed: RowsDeed, agreed: Option<AgentsAgreed>) -> Result<RowsDone, Error> {
        self.act_on(deed, &everything(), agreed)
    }

    fn act_on(
        &mut self,
        deed: RowsDeed,
        shown: &RowsShown,
        agreed: Option<AgentsAgreed>,
    ) -> Result<RowsDone, Error> {
        let answer = AgentsAnswer {
            ask_above: 5,
            agreed,
        };
        self.w
            .change_together(&owner(), Origin::Ui, deed, shown, &answer)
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

    fn only_if(&mut self, automation: &AutomationId, condition: Filter) {
        let mut known = self.w.automations().unwrap().into_iter();
        let mut setup = known.find(|known| known.id == *automation).unwrap().setup;
        setup.conditions = vec![condition];
        let change = SetAutomation {
            automation: automation.clone(),
            setup: Box::new(setup),
        };
        apply(&mut self.w, change).unwrap();
    }

    fn press(&mut self, field: &FieldId) -> RowsDeed {
        RowsDeed::Press {
            table: self.table.clone(),
            rows: self.rows.clone(),
            field: field.clone(),
        }
    }

    fn started(&mut self) -> Vec<(String, StartState)> {
        let starts = self.w.starts().unwrap().into_iter();
        let mut starts: Vec<_> = starts.map(|start| (start.title, start.state)).collect();
        starts.sort_by(|one, other| one.0.cmp(&other.0));
        starts
    }

    fn assigns_when_done(&mut self) -> AutomationId {
        let trigger = Trigger::FieldChanged(self.table.clone(), self.status.clone());
        let automation = self.automation(trigger, vec![assign()]);
        let done = Filter {
            field: self.status.clone(),
            matches: Match::Is(Select(self.done.clone())),
        };
        self.only_if(&automation, done);
        automation
    }
}

fn everything() -> RowsShown {
    RowsShown {
        query: all(),
        groups: Vec::new(),
    }
}

fn named(asked: &AgentsAsked) -> Vec<RowId> {
    asked.starts.iter().map(|start| start.row.clone()).collect()
}

fn answer(asked: &AgentsAsked, confirmed: usize) -> Option<AgentsAgreed> {
    Some(AgentsAgreed {
        starts: asked.starts.clone(),
        confirmed,
    })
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
            together: false,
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
    let nothing = b.act(RowsDeed::Edit(remove), None).unwrap();
    assert_eq!(nothing, RowsDone::default(), "nothing to take back");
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

fn linked(b: &mut Board) -> (FieldId, Vec<RowId>) {
    let table = b.table.clone();
    let blocks = field(&mut b.w, &table, "Blocks", Kind::Link);
    let to = SetFieldLink {
        block: table.clone(),
        field: blocks.clone(),
        table: Some(table.clone()),
    };
    apply(&mut b.w, to).unwrap();
    let on = SetFieldSeveral {
        block: table.clone(),
        field: blocks.clone(),
        several: true,
        rest: None,
    };
    match apply(&mut b.w, on) {
        Ok(_) | Err(Error::NoChange) => {}
        Err(error) => panic!("{error:?}"),
    }
    let to: Vec<RowId> = (0..3).map(|_| row(&mut b.w, &table)).collect();
    (blocks, to)
}

fn deleted(b: &mut Board, row: &RowId) {
    let remove = RemoveRow {
        block: b.table.clone(),
        row: row.clone(),
    };
    apply(&mut b.w, remove).unwrap();
}

#[test]
fn a_link_to_a_deleted_row_does_not_stop_the_change() {
    let mut b = Board::new(3);
    let (blocks, to) = linked(&mut b);
    let of = |rows: &[usize]| Links(rows.iter().map(|at| to[*at].clone()).collect());
    let start = |b: &mut Board| {
        let gone = row(&mut b.w, &b.table.clone());
        b.set(0, &blocks, Links(vec![gone.clone(), to[1].clone()]));
        b.set(1, &blocks, Links(vec![gone.clone()]));
        b.set(2, &blocks, Links(vec![gone.clone()]));
        deleted(b, &gone);
        assert_eq!(b.held(&blocks), [of(&[1]), Empty, Empty]);
    };
    start(&mut b);
    let add = b.change(&[0, 1, 2], swap(&blocks, of(&[2]), Empty));
    b.edit(&add).unwrap();
    assert_eq!(b.held(&blocks), [of(&[1, 2]), of(&[2]), of(&[2])]);

    start(&mut b);
    let remove = b.change(&[0, 1, 2], swap(&blocks, Empty, of(&[1])));
    b.edit(&remove).unwrap();
    assert_eq!(b.held(&blocks), [Empty, Empty, Empty]);

    start(&mut b);
    let carried = |b: &Board, onto: Cell| RowsEdit {
        carried: true,
        ..b.change(&[0], swap(&blocks, onto, of(&[1])))
    };
    let edit = carried(&b, of(&[2]));
    b.edit(&edit).unwrap();
    assert_eq!(b.held(&blocks)[0], of(&[2]));

    start(&mut b);
    let edit = carried(&b, Empty);
    b.edit(&edit).unwrap();
    assert_eq!(b.held(&blocks)[0], Empty, "no other value shows");

    for (onto, left) in [(of(&[2]), of(&[2])), (Empty, Empty)] {
        start(&mut b);
        let drag = MoveRow {
            block: b.table.clone(),
            row: b.rows[0].clone(),
            place: Place::First,
            group: Some((blocks.clone(), onto)),
            from: Some(of(&[1])),
            sub: None,
        };
        apply(&mut b.w, drag).unwrap();
        assert_eq!(b.held(&blocks)[0], left, "one card follows the same rule");
    }
}

#[test]
fn a_value_the_row_already_holds_beside_others_starts_no_automation() {
    let mut b = Board::new(2);
    let (tags, web, table) = (b.tags.clone(), b.web.clone(), b.table.clone());
    let said = Step::Notify {
        message: "Tagged".into(),
    };
    b.automation(Trigger::FieldChanged(table, tags.clone()), vec![said]);
    b.set(0, &tags, Options(vec![web.clone()]));
    let add = b.change(&[0, 1], swap(&tags, Options(vec![web]), Empty));
    assert_eq!(b.edit(&add).unwrap().ran.len(), 1);
}

#[test]
fn no_agent_starts_for_a_row_that_another_automation_brought_in() {
    let mut b = Board::new(10);
    let (table, status, done) = (b.table.clone(), b.status.clone(), b.done.clone());
    let (tags, web, app) = (b.tags.clone(), b.web.clone(), b.app.clone());
    let changed = Trigger::FieldChanged(table.clone(), status.clone());
    let (web, app) = (Options(vec![web]), Options(vec![app]));
    let name = b.name.clone();
    let sorts = Step::Set {
        field: tags.clone(),
        value: web.clone(),
    };
    let on = |field: &FieldId, matches: Match| Filter {
        field: field.clone(),
        matches,
    };
    let sorting = b.automation(changed.clone(), vec![sorts]);
    b.only_if(&sorting, on(&tags, Match::AnyOf(app.clone())));
    let assigning = b.automation(changed, vec![assign()]);
    b.only_if(&assigning, on(&tags, Match::AnyOf(web.clone())));
    for row in 0..6 {
        b.set(row, &tags, web.clone());
    }
    for row in 6..10 {
        b.set(row, &tags, app.clone());
    }
    b.set(9, &name, Text("Last".into()));
    let rows: Vec<usize> = (0..10).collect();
    let edit = b.change(&rows, to(&status, Select(done)));
    let edit = RowsDeed::Edit(edit);
    let asked = b.act(edit.clone(), None).unwrap().asked.unwrap();
    assert_eq!(named(&asked), b.rows, "also the rows the first one tagged");
    b.act(edit, answer(&asked, 0)).unwrap();
    assert_eq!(b.w.starts().unwrap(), [], "none is none");
    assert_eq!(b.held(&tags), vec![web; 10]);
}

#[test]
fn many_agents_are_asked_for_before_anything_is_written() {
    let mut b = Board::new(8);
    let (status, done) = (b.status.clone(), b.done.clone());
    let automation = b.assigns_when_done();
    b.set(0, &status, Select(done.clone()));
    let rows: Vec<usize> = (0..8).collect();
    let edit = RowsDeed::Edit(b.change(&rows, to(&status, Select(done))));
    let now = |b: &mut Board| {
        let starts = b.w.starts().unwrap().len();
        (
            b.held(&status),
            entries(&mut b.w)[0].actions.clone(),
            starts,
        )
    };
    let before = now(&mut b);
    let asking = b.act(edit.clone(), None).unwrap();
    assert_eq!((asking.applied, asking.ran), (None, Vec::new()));
    let asked = asking.asked.unwrap();
    assert_eq!(named(&asked), b.of(&[1, 2, 3, 4, 5, 6, 7]));
    let [by] = &asked.by[..] else {
        panic!("one Automation")
    };
    assert_eq!((&by.automation, by.rows), (&automation, 7));
    assert_eq!(by.titles, ["Row 1", "Row 2", "Row 3"]);
    assert_eq!(now(&mut b), before, "asking writes nothing");
    let done = b.act(edit, answer(&asked, 5)).unwrap();
    assert_eq!((done.applied.is_some(), done.asked), (true, None));
    let starts = b.w.starts().unwrap();
    let ready = starts.iter().filter(|it| it.state == StartState::Ready);
    let ready: Vec<_> = ready.map(|start| start.title.as_str()).collect();
    assert_eq!(ready, ["Row 1", "Row 2", "Row 3", "Row 4", "Row 5"]);
    assert_eq!(starts.len(), 6, "and the one before");
    let other = b.change(&rows, to(&status, Select(b.ready.clone())));
    b.edit(&other).unwrap();
}

#[test]
fn agents_of_several_automations_count_together() {
    let mut b = Board::new(8);
    let (table, status, done) = (b.table.clone(), b.status.clone(), b.done.clone());
    let (tags, web, app) = (b.tags.clone(), b.web.clone(), b.app.clone());
    let trigger = Trigger::FieldChanged(table, status.clone());
    let mut by = Vec::new();
    for tag in [&web, &app] {
        let automation = b.automation(trigger.clone(), vec![assign()]);
        let tagged = Filter {
            field: tags.clone(),
            matches: Match::AnyOf(Options(vec![tag.clone()])),
        };
        b.only_if(&automation, tagged);
        by.push(automation);
    }
    for row in 0..6 {
        let tag = [&web, &app][row % 2].clone();
        b.set(row, &tags, Options(vec![tag]));
    }
    let edit = RowsDeed::Edit(b.change(&[5, 4, 3, 2, 1, 0, 6, 7], to(&status, Select(done))));
    let asked = b.act(edit.clone(), None).unwrap().asked.unwrap();
    assert_eq!(
        named(&asked),
        b.of(&[5, 4, 3, 2, 1, 0]),
        "in the order shown"
    );
    let named = asked.by.iter().map(|it| (it.automation.clone(), it.rows));
    let named: Vec<_> = named.collect();
    assert_eq!(named, [(by[1].clone(), 3), (by[0].clone(), 3)]);
    b.act(edit, answer(&asked, 5)).unwrap();
    let starts = b.w.starts().unwrap();
    let mut titles: Vec<_> = starts.iter().map(|start| start.title.as_str()).collect();
    titles.sort_unstable();
    assert_eq!(titles, ["Row 1", "Row 2", "Row 3", "Row 4", "Row 5"]);
}

#[test]
fn an_answer_does_not_cover_agents_it_did_not_name() {
    let mut b = Board::new(8);
    let (status, done) = (b.status.clone(), b.done.clone());
    b.assigns_when_done();
    let six = b.change(&[0, 1, 2, 3, 4, 5], to(&status, Select(done.clone())));
    let six = b.act(RowsDeed::Edit(six), None).unwrap().asked.unwrap();
    let rows: Vec<usize> = (0..8).collect();
    let edit = RowsDeed::Edit(b.change(&rows, to(&status, Select(done))));
    let again = b.act(edit.clone(), answer(&six, 6)).unwrap();
    assert_eq!(named(&again.asked.unwrap()), b.rows, "it asks again");
    assert_eq!(b.held(&status), vec![Empty; 8]);
    b.act(edit, answer(&six, 0)).unwrap();
    assert_eq!(b.w.starts().unwrap(), [], "none is none");
}

#[test]
fn an_answer_covers_only_what_the_automation_was_set_to_do() {
    let mut b = Board::new(6);
    let table = b.table.clone();
    let button = field(&mut b.w, &table, "Assign", Kind::Button);
    let trigger = Trigger::Clicked(table, button.clone());
    let first = b.automation(trigger.clone(), vec![assign()]);
    let press = b.press(&button);
    let asked = b.act(press.clone(), None).unwrap().asked.unwrap();
    let mut other = assign();
    if let Step::Assign(to) = &mut other {
        to.host = "server".into();
    }
    let known = b.w.automations().unwrap();
    let mut setup = known[0].setup.clone();
    setup.steps = vec![other.into()];
    let change = SetAutomation {
        automation: first.clone(),
        setup: Box::new(setup),
    };
    apply(&mut b.w, change).unwrap();
    for confirmed in [6, 5] {
        let again = b.act(press.clone(), answer(&asked, confirmed)).unwrap();
        assert_eq!(again.asked.unwrap().by[0].to.host, "server");
        assert_eq!(b.started(), []);
    }
    let asked = b.act(press.clone(), None).unwrap().asked.unwrap();
    let off = SetAutomationOn {
        automation: first,
        on: false,
    };
    apply(&mut b.w, off).unwrap();
    let second = b.automation(trigger, vec![assign()]);
    let again = b.act(press.clone(), answer(&asked, 6)).unwrap();
    let again = again.asked.unwrap();
    assert_eq!(again.by[0].automation, second);
    b.act(press, answer(&again, 6)).unwrap();
    assert_eq!(b.started().len(), 6);
}

#[test]
fn a_partial_answer_asks_again_for_agents_it_did_not_name() {
    let mut b = Board::new(8);
    let (tags, web, status) = (b.tags.clone(), b.web.clone(), b.status.clone());
    let automation = b.assigns_when_done();
    let tagged = Match::AnyOf(Options(vec![web.clone()]));
    let tagged = Filter {
        field: tags.clone(),
        matches: tagged,
    };
    b.only_if(&automation, tagged);
    for row in 0..7 {
        b.set(row, &tags, Options(vec![web.clone()]));
    }
    let rows: Vec<usize> = (0..8).collect();
    let edit = b.change(&rows, to(&status, Select(b.done.clone())));
    let edit = RowsDeed::Edit(edit);
    let asked = b.act(edit.clone(), None).unwrap().asked.unwrap();
    assert_eq!(asked.starts.len(), 7);
    b.set(7, &tags, Options(vec![web]));
    let again = b.act(edit.clone(), answer(&asked, 5)).unwrap();
    let again = again.asked.unwrap();
    assert_eq!(named(&again), b.rows, "the last row was not named");
    assert_eq!(b.held(&status), vec![Empty; 8]);
    b.act(edit, answer(&again, 5)).unwrap();
    assert_eq!(b.started().len(), 5);
}

#[test]
fn rows_dropped_below_a_row_that_is_gone_take_its_place() {
    let mut b = Board::new(8);
    let (status, done) = (b.status.clone(), b.done.clone());
    b.assigns_when_done();
    let drop_below = |b: &Board, rows: &[usize], anchor: RowId| {
        RowsDeed::Edit(RowsEdit {
            place: Some(Place::After(anchor)),
            carried: true,
            ..b.change(rows, to(&status, Select(done.clone())))
        })
    };
    let anchor = row(&mut b.w, &b.table.clone());
    let below = MoveRow {
        block: b.table.clone(),
        row: anchor.clone(),
        place: Place::After(b.rows[1].clone()),
        group: None,
        from: None,
        sub: None,
    };
    apply(&mut b.w, below).unwrap();
    let drag = drop_below(&b, &[1, 7, 6, 5, 4, 3], anchor.clone());
    let asked = b.act(drag.clone(), None).unwrap().asked.unwrap();
    deleted(&mut b, &anchor);
    b.act(drag, answer(&asked, 0)).unwrap();
    assert_eq!(b.order(), [0, 1, 7, 6, 5, 4, 3, 2]);
    let unknown = drop_below(&b, &[0], RowId::new().unwrap());
    b.act(unknown, None).unwrap();
    assert_eq!(b.order(), [1, 7, 6, 5, 4, 3, 2, 0], "at the end");
}

#[test]
fn moving_many_rows_asks_before_it_starts_agents_in_the_other_table() {
    let mut b = Board::new(7);
    let from = b.table.clone();
    let area = area(&mut b.w, "Work");
    let page = page(&mut b.w, &area, "Plan");
    let onto = table(&mut b.w, &page, "Tasks").0;
    b.automation(Trigger::RowAdded(onto.clone()), vec![assign()]);
    let database = b.w.database(&from).unwrap().unwrap();
    let fields = database.fields.iter().skip(1);
    let deed = RowsDeed::Move {
        table: from.clone(),
        rows: b.rows.clone(),
        to: onto.clone(),
        fields: fields
            .map(|field| (field.id.clone(), FieldMove::LeaveOut))
            .collect(),
        apart: false,
    };
    let count = |b: &mut Board, table: &BlockId| b.w.rows(table, &all()).unwrap().rows.len();
    let before = entries(&mut b.w)[0].actions.clone();
    let asking = b.act(deed.clone(), None).unwrap();
    assert_eq!(asking.applied, None);
    let asked = asking.asked.unwrap();
    assert_eq!(named(&asked), b.rows, "the rows the person picked");
    assert_eq!(asked.by[0].titles, ["Row 0", "Row 1", "Row 2"]);
    assert_eq!((count(&mut b, &from), count(&mut b, &onto)), (7, 0));
    assert_eq!(entries(&mut b.w)[0].actions, before);
    assert_eq!(b.started(), []);
    let done = b.act(deed, answer(&asked, 5)).unwrap();
    assert_eq!((done.applied.is_some(), done.asked), (true, None));
    assert_eq!((count(&mut b, &from), count(&mut b, &onto)), (0, 7));
    let titles = ["Row 0", "Row 1", "Row 2", "Row 3", "Row 4"];
    let ready = titles.map(|title| (title.to_owned(), StartState::Ready));
    assert_eq!(b.started(), ready);
}

#[test]
fn a_row_that_left_the_view_stays_as_it_is() {
    let mut b = Board::new(6);
    let (tags, status) = (b.tags.clone(), b.status.clone());
    let (web, app) = (b.web.clone(), b.app.clone());
    let (ready, done) = (b.ready.clone(), b.done.clone());
    let is = |field: &FieldId, matches: Match| Filter {
        field: field.clone(),
        matches,
    };
    let tagged = |option: &OptionId| is(&tags, Match::AnyOf(Options(vec![option.clone()])));
    b.set(0, &tags, Options(vec![web.clone()]));
    b.set(1, &tags, Options(vec![web.clone(), app.clone()]));
    b.set(2, &tags, Options(vec![app.clone()]));
    b.set(3, &status, Select(done.clone()));
    let gone = b.rows[4].clone();
    deleted(&mut b, &gone);
    let mut query = all();
    query.filters = vec![is(&status, Match::Empty)];
    let shown = RowsShown {
        query,
        groups: vec![GroupsShown {
            shown: vec![tagged(&web)],
            hidden: vec![tagged(&app)],
        }],
    };
    let stays = b.of(&[0, 1, 5]);
    assert_eq!(b.w.rows_in_view(&b.table, &shown).unwrap(), stays);
    let rows = b.rows.clone();
    let deed = |rows: &[RowId]| {
        RowsDeed::Edit(RowsEdit {
            table: b.table.clone(),
            rows: vec![(rows.to_vec(), vec![to(&status, Select(ready.clone()))])],
            place: None,
            carried: false,
        })
    };
    let (all_rows, only_left) = (deed(&rows), deed(&rows[2..5]));
    let done_now = b.act_on(all_rows, &shown, None).unwrap();
    assert_eq!((done_now.applied.is_some(), done_now.left_out), (true, 3));
    let set = Select(ready.clone());
    let held = b.w.rows(&b.table, &all()).unwrap().rows;
    let held = held.iter().map(|row| row.cell(&status).cloned());
    let held: Vec<_> = held.map(|cell| cell.unwrap_or(Empty)).collect();
    assert_eq!(held, [set.clone(), set.clone(), Empty, Select(done), set]);
    let before = entries(&mut b.w)[0].actions.clone();
    let none = b.act_on(only_left, &shown, None).unwrap();
    assert_eq!((none.applied, none.left_out), (None, 3));
    let remove = RowsDeed::Remove {
        table: b.table.clone(),
        rows: vec![rows[2].clone()],
    };
    let none = b.act_on(remove, &shown, None).unwrap();
    assert_eq!((none.applied, none.left_out), (None, 1));
    assert_eq!(entries(&mut b.w)[0].actions, before, "nothing is written");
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
    let press = RowsDeed::Press {
        table,
        rows,
        field: button,
    };
    let ran = b.act(press, None).unwrap().ran;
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
    let deed = RowsDeed::Press {
        table,
        rows: b.rows.clone(),
        field: button,
    };
    let asked = b.act(deed.clone(), None).unwrap().asked.unwrap();
    assert_eq!(named(&asked), b.rows);
    assert_eq!(asked.by[0].automation, automation);
    let ran = b.act(deed, answer(&asked, 7)).unwrap().ran;
    assert!(ran.iter().all(|ran| ran.outcome.is_ok()));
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
