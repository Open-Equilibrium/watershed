use crate::common;

use common::*;
use liquid_core::{
    AgentsAgreed, AgentsAnswer, AgentsAsked, Applied, Assign, Assignee, AutomationId,
    AutomationSetup, AutomationStep, BlockId,
    Cell::{self, *},
    Created, Error, FieldId, FieldKind as Kind, FieldMove, Filter, GroupsShown, Match, ModelPick,
    Mutation::*,
    NewThread, OptionId, Origin, Place, Regroup, RowId, RowsDeed, RowsDone, RowsEdit, RowsShown,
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
        self.set_up(automation, |setup| setup.conditions = vec![condition]);
    }

    fn set_up(&mut self, automation: &AutomationId, change: impl FnOnce(&mut AutomationSetup)) {
        let mut known = self.w.automations().unwrap().into_iter();
        let mut setup = known.find(|known| known.id == *automation).unwrap().setup;
        change(&mut setup);
        let change = SetAutomation {
            automation: automation.clone(),
            setup: Box::new(setup),
        };
        apply(&mut self.w, change).unwrap();
    }

    fn button(&mut self, name: &str, step: Step) -> (AutomationId, Trigger, RowsDeed) {
        let table = self.table.clone();
        let field = field(&mut self.w, &table, name, Kind::Button);
        let trigger = Trigger::Clicked(table.clone(), field.clone());
        let automation = self.automation(trigger.clone(), vec![step]);
        let rows = self.rows.clone();
        (automation, trigger, RowsDeed::Press { table, rows, field })
    }

    fn finish(&self, rows: &[usize]) -> RowsDeed {
        let done = Select(self.done.clone());
        RowsDeed::Edit(self.change(rows, to(&self.status, done)))
    }

    fn asked(&mut self, deed: &RowsDeed) -> AgentsAsked {
        self.act(deed.clone(), None).unwrap().asked.unwrap()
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
        let done = Match::Is(Select(self.done.clone()));
        self.only_if(&automation, only(&self.status, done));
        automation
    }
}

fn only(field: &FieldId, matches: Match) -> Filter {
    Filter {
        field: field.clone(),
        matches,
    }
}

fn ready(rows: std::ops::Range<usize>) -> Vec<(String, StartState)> {
    rows.map(|row| (format!("Row {row}"), StartState::Ready))
        .collect()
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

fn titles(asked: &AgentsAsked) -> Vec<&str> {
    let titles = asked
        .starts
        .iter()
        .filter_map(|start| start.title.as_deref());
    titles.collect()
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
    let all = [done.clone(), done.clone(), Empty, done];
    assert_eq!(b.held(&status), all);
    let listed = entries(&mut b.w);
    assert_eq!(listed[1].actions, before, "one entry");
    assert_eq!(listed[0].title, "Set “Status” on 3 rows of “Tickets”");
    b.set(3, &status, Select(ready.clone()));
    let left = b.w.revert(&owner(), &listed[0].actions).unwrap().left;
    assert_eq!(left.cells, 1, "it says what stays");
    let ready = Select(ready);
    assert_eq!(b.held(&status), [Empty, ready.clone(), Empty, ready]);

    let page = b.w.row_page(&b.table, &b.rows[1]).unwrap();
    let write = AddSection {
        page,
        after: None,
        text: "Mine".into(),
        id: None,
    };
    apply(&mut b.w, write).unwrap();
    assert_eq!(b.w.held_in_rows(&b.table, &b.rows).unwrap().pages, 1);

    let close = Step::Set {
        field: status.clone(),
        value: Select(b.done.clone()),
    };
    let (_, _, press) = b.button("Close", close);
    b.act(press, None).unwrap();
    let listed = entries(&mut b.w);
    b.w.revert(&owner(), &listed[0].actions).unwrap();
    assert_eq!(b.held(&status)[0], Empty, "one press is one entry");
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
        rows: vec![(b.of(&[4]), sets(web.clone())), (b.of(&[1]), sets(app))],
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
    let own = option(&mut b.w, &b.table.clone(), &tags, "Own");
    b.set(2, &tags, Options(vec![own]));
    let onto = swap(
        &tags,
        Options(vec![b.app.clone()]),
        Options(vec![b.web.clone()]),
    );
    let carried = RowsEdit {
        carried: true,
        ..b.change(&[2], onto)
    };
    b.edit(&carried).unwrap();
    assert_eq!(b.held(&tags)[2], Options(vec![b.app.clone()]));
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
    let gone = b.rows[39].clone();
    deleted(&mut b, &gone);
    moved(&mut b, &[38, 37], Place::After(gone)).unwrap();
    assert_eq!(b.order()[36..], [36, 38, 37]);
}

fn deleted(b: &mut Board, row: &RowId) {
    let remove = RemoveRow {
        block: b.table.clone(),
        row: row.clone(),
    };
    apply(&mut b.w, remove).unwrap();
}

#[test]
fn many_agents_are_asked_for_before_anything_is_written() {
    let mut b = Board::new(8);
    let (status, done) = (b.status.clone(), b.done.clone());
    let automation = b.assigns_when_done();
    b.set(0, &status, Select(done));
    let rows: Vec<usize> = (0..8).collect();
    let edit = b.finish(&rows);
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
    assert_eq!(titles(&asked), ["Row 1", "Row 2", "Row 3"]);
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
fn an_answer_does_not_cover_agents_it_did_not_name() {
    let mut b = Board::new(8);
    let status = b.status.clone();
    b.assigns_when_done();
    let six = b.finish(&[0, 1, 2, 3, 4, 5]);
    let six = b.asked(&six);
    let rows: Vec<usize> = (0..8).collect();
    let edit = b.finish(&rows);
    let again = b.act(edit.clone(), answer(&six, 6)).unwrap();
    assert_eq!(named(&again.asked.unwrap()), b.rows, "it asks again");
    assert_eq!(b.held(&status), vec![Empty; 8]);
    b.act(edit, answer(&six, 0)).unwrap();
    assert_eq!(b.w.starts().unwrap(), [], "none is none");
}

#[test]
fn an_answer_covers_only_the_titles_it_showed() {
    let mut b = Board::new(7);
    let (_, _, press) = b.button("Assign", assign());
    let asked = b.asked(&press);
    let name = b.name.clone();
    b.set(3, &name, Text("Not shown".into()));
    let gone = b.rows[4].clone();
    deleted(&mut b, &gone);
    b.set(1, &name, Text("Another task".into()));
    let again = b.act(press.clone(), answer(&asked, 7)).unwrap();
    assert_eq!(b.started(), []);
    let again = again.asked.unwrap();
    assert_eq!(titles(&again), ["Row 0", "Another task", "Row 2"]);
    b.set(6, &name, Text("Not shown either".into()));
    let done = b.act(press, answer(&again, 7)).unwrap();
    assert_eq!((done.asked, done.ran_on), (None, 6));
}

#[test]
fn an_answer_covers_only_what_the_automation_was_set_to_do() {
    let mut b = Board::new(6);
    let (first, trigger, press) = b.button("Assign", assign());
    let asked = b.asked(&press);
    let mut other = assign();
    if let Step::Assign(to) = &mut other {
        to.host = "server".into();
    }
    b.set_up(&first, |setup| setup.steps = vec![other.into()]);
    for confirmed in [6, 5] {
        let again = b.act(press.clone(), answer(&asked, confirmed)).unwrap();
        assert_eq!(again.asked.unwrap().by[0].to.host, "server");
        assert_eq!(b.started(), []);
    }
    let asked = b.asked(&press);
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
fn an_agent_starts_for_a_row_that_another_automation_brought_in() {
    let mut b = Board::new(10);
    let (tags, web) = (b.tags.clone(), Options(vec![b.web.clone()]));
    let changed = Trigger::FieldChanged(b.table.clone(), b.status.clone());
    let sorts = Step::Set {
        field: tags.clone(),
        value: web.clone(),
    };
    b.automation(changed.clone(), vec![sorts]);
    let assigning = b.automation(changed, vec![assign()]);
    b.only_if(&assigning, only(&tags, Match::AnyOf(web)));
    let edit = b.finish(&(0..10).collect::<Vec<_>>());
    assert_eq!(named(&b.asked(&edit)), b.rows);
}

#[test]
fn the_agents_of_all_automations_count_together() {
    let mut b = Board::new(6);
    let (tags, web, app) = (b.tags.clone(), b.web.clone(), b.app.clone());
    for (tag, rows) in [(web, [0, 1, 2]), (app, [3, 4, 5])] {
        let automation = b.assigns_when_done();
        let tagged = Match::AnyOf(Options(vec![tag.clone()]));
        b.only_if(&automation, only(&tags, tagged));
        for row in rows {
            b.set(row, &tags, Options(vec![tag.clone()]));
        }
    }
    let edit = b.finish(&[0, 1, 2, 3, 4, 5]);
    b.asked(&edit);
}

#[test]
fn moving_many_rows_asks_before_it_starts_agents_in_the_other_table() {
    for together in [false, true] {
        let mut b = Board::new(7);
        let from = b.table.clone();
        let area = area(&mut b.w, "Work");
        let page = page(&mut b.w, &area, "Plan");
        let onto = table(&mut b.w, &page, "Tasks").0;
        let mut step = assign();
        if let Step::Assign(assign) = &mut step
            && let Assignee::Thread(thread) = &mut assign.to
        {
            thread.together = together;
        }
        b.automation(Trigger::RowAdded(onto.clone()), vec![step]);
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
        assert_eq!(titles(&asked), ["Row 0", "Row 1", "Row 2"]);
        assert_eq!((count(&mut b, &from), count(&mut b, &onto)), (7, 0));
        assert_eq!(entries(&mut b.w)[0].actions, before);
        assert_eq!(b.started(), []);
        let done = b.act(deed, answer(&asked, 5)).unwrap();
        assert_eq!((done.applied.is_some(), done.asked), (true, None));
        assert_eq!((count(&mut b, &from), count(&mut b, &onto)), (0, 7));
        assert_eq!(b.started(), ready(0..5));
        let threads = b.w.starts().unwrap().into_iter();
        let threads: std::collections::HashSet<_> = threads.map(|start| start.together).collect();
        assert_eq!((threads.len(), threads.contains(&None)), (1, !together));
    }
}

#[test]
fn a_row_that_left_the_view_stays_as_it_is() {
    let mut b = Board::new(6);
    let (tags, status) = (b.tags.clone(), b.status.clone());
    let (web, app) = (b.web.clone(), b.app.clone());
    let (ready, done) = (b.ready.clone(), b.done.clone());
    let tagged = |option: &OptionId| only(&tags, Match::AnyOf(Options(vec![option.clone()])));
    b.set(0, &tags, Options(vec![web.clone()]));
    b.set(1, &tags, Options(vec![web.clone(), app.clone()]));
    b.set(2, &tags, Options(vec![app.clone()]));
    b.set(3, &status, Select(done.clone()));
    let gone = b.rows[4].clone();
    deleted(&mut b, &gone);
    let mut query = all();
    query.filters = vec![only(&status, Match::Empty)];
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
fn a_button_asks_before_it_starts_many_agents() {
    let mut b = Board::new(7);
    let (automation, _, deed) = b.button("Assign", assign());
    let asked = b.asked(&deed);
    assert_eq!(named(&asked), b.rows);
    assert_eq!(asked.by[0].automation, automation);
    let done = b.act(deed, answer(&asked, 5)).unwrap();
    assert!(done.ran.iter().all(|ran| ran.outcome.is_ok()));
    assert_eq!((done.ran_on, b.started()), (5, ready(0..5)));
}

#[test]
fn every_option_the_rows_hold_is_counted() {
    let mut b = Board::new(210);
    let (table, status) = (b.table.clone(), b.status.clone());
    for row in 0..210 {
        let own = option(&mut b.w, &table, &status, &format!("Own {row}"));
        b.set(row, &status, Select(own));
    }
    let held = b.w.held_in_rows(&table, &b.rows).unwrap();
    let held = held.fields.iter().find(|held| held.field == status);
    assert_eq!(held.unwrap().parts.len(), 210);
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
