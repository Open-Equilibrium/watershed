#![allow(clippy::unwrap_used)]

mod common;

use automerge::AutoCommit;
use common::*;
use liquid_core::{
    AiMark, Answer, Applied, Ask, AskState, Asking, Assign, Assignee, AutomationId,
    AutomationSetup, AutomationStep, BlockId,
    Cell::{self, *},
    Choice, Created, Document, Entry, EntryQuery, Error, FieldId, FieldKind as Kind, Fill, Filter,
    Grant, MarkState, Match, MemoryStore, ModelPick,
    Mutation::{self, *},
    NewThread, OptionId, Place, Purge, Ran, Row, RowId,
    Step::{self, Notify, Set},
    Store, Target, Template, ThreadPermissions, Trial, Trigger, Unsure, Write,
};

const MAC: &str = "Work Mac";

struct Desk {
    w: Workspace,
    table: BlockId,
    name: FieldId,
    priority: FieldId,
    high: OptionId,
    low: OptionId,
    urgent: FieldId,
    points: FieldId,
    row: RowId,
    automation: Option<AutomationId>,
}

fn answer(percents: &[u8]) -> Answer {
    Answer {
        percents: percents.to_vec(),
        unsure: None,
    }
}

fn refusal(error: &Error) -> &str {
    let Error::Refused(text) = error else {
        panic!("a reason, not {error:?}")
    };
    text
}

fn ran(asking: Asking) -> Ran {
    match asking {
        Asking::Ran(ran) => *ran,
        other => panic!("a run, not {other:?}"),
    }
}

fn table_doc(store: &mut MemoryStore, table: &BlockId) -> AutoCommit {
    let table = Document::Table(table.clone());
    AutoCommit::load(&store.chunks(&table).unwrap().concat()).unwrap()
}

impl Desk {
    fn new() -> Self {
        let mut w = workspace();
        w.set_computer(MAC);
        let area = area(&mut w, "Support");
        let table = table_in_area(&mut w, &area, "Tickets");
        let name = w.database(&table).unwrap().unwrap().fields[0].id.clone();
        let priority = field(&mut w, &table, "Priority", Kind::Select);
        let high = option(&mut w, &table, &priority, "High");
        let low = option(&mut w, &table, &priority, "Low");
        let urgent = field(&mut w, &table, "Urgent", Kind::Checkbox);
        let points = field(&mut w, &table, "Points", Kind::Number);
        let row = row(&mut w, &table);
        set_cell(&mut w, &table, &row, &name, Text("Export breaks".into()));
        Self {
            w,
            table,
            name,
            priority,
            high,
            low,
            urgent,
            points,
            row,
            automation: None,
        }
    }

    fn filling(steps: impl FnOnce(&Self) -> Vec<AutomationStep>) -> Self {
        let mut d = Self::new();
        let mut all = vec![d.fill(&[&d.priority]).into()];
        all.extend(steps(&d));
        d.save(all).unwrap();
        d.on();
        d
    }

    fn fill(&self, fields: &[&FieldId]) -> Step {
        Step::Fill(Box::new(Fill {
            read: vec![self.name.clone()],
            fill: fields.iter().map(|field| (*field).clone()).collect(),
            instruction: "High when customers are waiting".into(),
            like: 10,
            unsure: Unsure::default(),
        }))
    }

    fn change_fill(&mut self, change: impl FnOnce(&mut Fill)) {
        let mut setup = self.w.automations().unwrap().remove(0).setup;
        for step in &mut setup.steps {
            if let Step::Fill(fill) = &mut step.act {
                change(fill);
                break;
            }
        }
        match self.save(setup.steps) {
            Ok(()) | Err(Error::NoChange) => {}
            Err(error) => panic!("{error:?}"),
        }
    }

    fn setup(&self, steps: Vec<AutomationStep>) -> AutomationSetup {
        AutomationSetup {
            name: "Triage".into(),
            trigger: Some(Trigger::RowAdded(self.table.clone())),
            conditions: Vec::new(),
            steps,
            outside: false,
        }
    }

    fn save(&mut self, steps: Vec<AutomationStep>) -> Result<(), Error> {
        let setup = Box::new(self.setup(steps));
        let Some(automation) = self.automation.clone() else {
            let made = apply(&mut self.w, CreateAutomation { setup })?.created;
            let Some(Created::Automation(id)) = made else {
                panic!("an Automation")
            };
            self.automation = Some(id);
            return Ok(());
        };
        apply(&mut self.w, SetAutomation { automation, setup }).map(drop)
    }

    fn switch(&mut self, on: bool) {
        let automation = self.automation.clone().unwrap();
        apply(&mut self.w, SetAutomationOn { automation, on }).unwrap();
    }

    fn on(&mut self) {
        self.switch(true);
    }

    fn add(&mut self, name: &str) -> Applied {
        let added = AddRow {
            block: self.table.clone(),
            place: Place::Last,
            cells: vec![(self.name.clone(), Text(name.into()))],
        };
        let applied = apply(&mut self.w, added).unwrap();
        let Some(Created::Row(row)) = applied.created.clone() else {
            panic!("a row")
        };
        self.row = row;
        applied
    }

    fn confirm(&mut self) {
        let asks = self.w.asks().unwrap();
        let ids: Vec<_> = asks.into_iter().map(|waiting| waiting.id).collect();
        self.w.confirm_asks(&ids, &[]).unwrap();
    }

    fn next(&mut self) -> (String, Ask) {
        self.confirm();
        let id = self.w.asks().unwrap().remove(0).id;
        match self.w.ask(&id).unwrap() {
            Asking::Ask(ask) => (id, ask),
            other => panic!("a question, not {other:?}"),
        }
    }

    fn answers(&mut self, percents: &[&[u8]]) -> Ran {
        let (id, _) = self.next();
        let answers: Vec<_> = percents.iter().map(|percents| answer(percents)).collect();
        ran(self.w.answer(&id, &answers).unwrap())
    }

    fn set(&mut self, field: &FieldId, value: Cell) -> Applied {
        let set = SetCell {
            block: self.table.clone(),
            row: self.row.clone(),
            field: field.clone(),
            value,
        };
        apply(&mut self.w, set).unwrap()
    }

    fn choose(&mut self, option: &OptionId) -> Applied {
        self.set(&self.priority.clone(), Select(option.clone()))
    }

    fn shown(&mut self) -> Row {
        let rows = self.w.rows(&self.table, &all()).unwrap().rows;
        rows.into_iter().find(|row| row.id == self.row).unwrap()
    }

    fn cell(&mut self, field: &FieldId) -> Cell {
        self.shown().cell(field).cloned().unwrap_or(Empty)
    }

    fn mark(&mut self) -> Option<AiMark> {
        let priority = self.priority.clone();
        let mut marks = self.shown().marks.into_iter();
        marks
            .find(|(field, _)| *field == priority)
            .map(|(_, mark)| mark)
    }

    fn waits(&mut self) -> bool {
        let state = self.mark().map(|mark| mark.state);
        state
            == Some(MarkState::Waits {
                computer: MAC.into(),
            })
    }

    fn entries(&mut self) -> Vec<Entry> {
        self.w.entries(&everything(100)).unwrap().entries
    }

    fn if_high(&self, act: Step) -> AutomationStep {
        AutomationStep {
            act,
            only_if: vec![Filter {
                field: self.priority.clone(),
                matches: Match::Is(Select(self.high.clone())),
            }],
        }
    }
}

fn notify(message: &str) -> Step {
    let message = message.into();
    Notify { message }
}

fn everything(limit: usize) -> EntryQuery {
    EntryQuery {
        page: None,
        actor: None,
        origin: None,
        before: None,
        block: None,
        agents: false,
        to_review: false,
        limit,
    }
}

#[test]
fn an_answer_fills_the_empty_field_and_keeps_how_sure_ai_was() {
    let mut d = Desk::filling(|_| Vec::new());
    let applied = d.add("Customers cannot sign in");
    assert!(applied.ran[0].outcome.is_ok());
    assert!(d.waits());
    assert_eq!(d.cell(&d.priority.clone()), Empty);

    let (id, ask) = d.next();
    assert_eq!(ask.instruction, "High when customers are waiting");
    assert_eq!(
        ask.row,
        [("Name".to_owned(), "Customers cannot sign in".to_owned())]
    );
    assert_eq!(ask.questions[0].field, "Priority");
    assert_eq!(ask.questions[0].options, ["High", "Low"]);
    let done = ran(d.w.answer(&id, &[answer(&[88, 12])]).unwrap());
    done.outcome.unwrap();

    assert_eq!(d.cell(&d.priority.clone()), Select(d.high.clone()));
    let mark = d.mark().unwrap();
    assert_eq!(
        mark.state,
        MarkState::Filled(Choice::Option(d.high.clone()))
    );
    let percents: Vec<_> = mark.chances.iter().map(|chance| chance.percent).collect();
    assert_eq!(percents, [88, 12]);
    assert_eq!(Some(&mark.automation), d.automation.as_ref());
    assert!(mark.at > 0);
    assert!(d.w.asks().unwrap().is_empty());
}

#[test]
fn a_persons_choice_takes_the_mark_away_even_when_it_is_the_same_value() {
    let mut d = Desk::filling(|_| Vec::new());
    for same in [true, false] {
        d.add("Slow list");
        d.answers(&[&[10, 90]]);
        assert!(d.mark().is_some());
        let chosen = if same { d.low.clone() } else { d.high.clone() };
        d.choose(&chosen);
        assert_eq!(d.mark(), None);
        assert_eq!(d.cell(&d.priority.clone()), Select(chosen));
    }
}

#[test]
fn a_value_entered_while_the_model_works_is_never_overwritten() {
    let mut d = Desk::new();
    let both = d.fill(&[&d.priority, &d.urgent]);
    d.save(vec![both.into()]).unwrap();
    d.on();
    d.add("Slow list");
    let (id, _) = d.next();
    d.choose(&d.high.clone());
    let again =
        d.w.answer(&id, &[answer(&[1, 99]), answer(&[1, 99])])
            .unwrap();
    let Asking::Ask(ask) = again else {
        panic!("the smaller question")
    };
    assert_eq!(ask.questions.len(), 1);
    assert_eq!(ask.questions[0].field, "Urgent");
    ran(d.w.answer(&id, &[answer(&[2, 98])]).unwrap())
        .outcome
        .unwrap();
    assert_eq!(d.cell(&d.priority.clone()), Select(d.high.clone()));
    assert_eq!(d.cell(&d.urgent.clone()), Checkbox(false));
}

#[test]
fn an_answer_to_a_changed_row_or_instruction_is_not_written() {
    let mut d = Desk::filling(|_| Vec::new());
    d.add("Slow list");
    let (id, _) = d.next();
    d.set(&d.name.clone(), Text("Nobody can sign in".into()));
    let Asking::Ask(ask) = d.w.answer(&id, &[answer(&[0, 100])]).unwrap() else {
        panic!("the question again")
    };
    assert_eq!(ask.row[0].1, "Nobody can sign in");
    d.change_fill(|fill| fill.instruction = "Low, always".into());
    let Asking::Ask(ask) = d.w.answer(&id, &[answer(&[0, 100])]).unwrap() else {
        panic!("the question again")
    };
    assert_eq!(ask.instruction, "Low, always");
    assert!(d.waits());
}

#[test]
fn an_answer_that_does_not_fit_the_question_is_refused_and_the_row_keeps_waiting() {
    let mut d = Desk::filling(|_| Vec::new());
    d.add("Slow list");
    let bad: [&[Answer]; 4] = [
        &[],
        &[answer(&[100])],
        &[answer(&[101, 0])],
        &[answer(&[50, 50]), answer(&[50, 50])],
    ];
    for answers in bad {
        let (id, _) = d.next();
        assert!(matches!(d.w.answer(&id, answers), Err(Error::Refused(_))));
        assert!(d.waits());
    }
    assert_eq!(
        d.w.answer("unknown", &[answer(&[1, 99])]).unwrap(),
        Asking::Gone
    );
}

#[test]
fn the_persons_limit_decides_what_stays_open() {
    let cases = [
        (Unsure::FillAll, [34, 33], None, true),
        (Unsure::Below60, [59, 41], None, false),
        (Unsure::Below60, [60, 40], None, true),
        (Unsure::Below90, [89, 11], None, false),
        (Unsure::Below90, [90, 10], None, true),
        (Unsure::Below60, [60, 0], Some(61), false),
    ];
    let mut d = Desk::filling(|_| Vec::new());
    for (limit, percents, unsure, fills) in cases {
        d.change_fill(|fill| fill.unsure = limit);
        d.add("Slow list");
        let (id, _) = d.next();
        let given = Answer {
            percents: percents.to_vec(),
            unsure,
        };
        ran(d.w.answer(&id, &[given]).unwrap()).outcome.unwrap();
        let mark = d.mark().unwrap();
        assert_eq!(mark.state == MarkState::Unsure, !fills, "{percents:?}");
        assert_eq!(mark.unsure, unsure);
        assert_eq!(mark.chances.len(), 2);
        assert_eq!(d.cell(&d.priority.clone()) == Empty, !fills);
    }
}

#[test]
fn examples_are_rows_a_person_filled_in_and_never_ones_ai_did() {
    let mut d = Desk::filling(|_| Vec::new());
    d.choose(&d.high.clone());
    d.add("By AI");
    d.answers(&[&[1, 99]]);
    for at in 0..12 {
        d.add(&format!("Ticket {at}"));
        d.choose(&d.low.clone());
    }
    d.add("The new one");
    let (_, ask) = d.next();
    assert_eq!(ask.examples.len(), 10);
    assert_eq!(ask.examples[9].row[0].1, "Ticket 11");
    assert_eq!(ask.examples[9].answers, [1]);
    assert!(ask.examples.iter().all(|like| like.row[0].1 != "By AI"));
    d.change_fill(|fill| fill.like = 0);
    let (_, ask) = d.next();
    assert!(ask.examples.is_empty());
}

#[test]
fn a_step_that_needs_an_open_field_waits_until_a_person_fills_it() {
    let mut d = Desk::filling(|d| {
        let score = Set {
            field: d.points.clone(),
            value: Number(8.),
        };
        vec![score.into(), d.if_high(notify("A customer is waiting"))]
    });
    d.add("Hm");
    let done = d.answers(&[&[55, 45]]);
    assert!(done.notices.is_empty());
    assert_eq!(d.cell(&d.points.clone()), Number(8.));
    assert_eq!(d.mark().unwrap().state, MarkState::Unsure);
    assert!(d.w.asks().unwrap().is_empty());
    let open = d.w.open_rows().unwrap().remove(0);
    assert_eq!(
        (&open.row, &open.needs[..]),
        (&d.row, &[d.priority.clone()][..])
    );

    let applied = d.choose(&d.high.clone());
    assert_eq!(applied.ran[0].notices, ["A customer is waiting"]);
    assert!(d.w.open_rows().unwrap().is_empty());
    assert!(d.choose(&d.low.clone()).ran.is_empty());
    assert_eq!(d.entries()[1].title, "AI was not sure about “Priority”");
}

#[test]
fn a_person_who_fills_a_waiting_row_lets_the_run_go_on_without_the_model() {
    let mut d = Desk::filling(|d| vec![d.if_high(notify("Now"))]);
    d.add("Hm");
    let applied = d.choose(&d.high.clone());
    assert_eq!(applied.ran[0].notices, ["Now"]);
    assert!(d.w.asks().unwrap().is_empty());
}

#[test]
fn an_open_run_ends_when_the_automation_is_changed_off_or_reverted() {
    for how in 0..3 {
        let mut d = Desk::filling(|d| vec![d.if_high(notify("Now"))]);
        d.add("Hm");
        d.answers(&[&[55, 45]]);
        match how {
            0 => d.change_fill(|fill| fill.like = 3),
            1 => d.switch(false),
            _ => {
                let actions = d.entries().remove(0).actions;
                d.w.revert(&owner(), &actions).unwrap();
            }
        }
        let applied = d.choose(&d.high.clone());
        assert!(applied.ran.iter().all(|ran| ran.notices.is_empty()));
    }
}

#[test]
fn one_run_is_one_entry_that_one_revert_takes_back() {
    let mut d = Desk::filling(|d| vec![d.if_high(notify("Now"))]);
    d.add("Everything is down");
    assert_eq!(d.entries()[0].title, "Ran “Triage”");
    d.answers(&[&[97, 3]]);
    let entry = d.entries().remove(0);
    assert_eq!(entry.title, "Filled in “Priority” with AI");
    assert_eq!(entry.actions.len(), 2);
    assert_eq!(d.entries()[1].title, "Added a row to “Tickets”");
    let told = format!("{:?}", d.w.changes(&entry.actions).unwrap());
    assert!(told.contains("Everything is down") && !told.contains("percent"));
    d.w.revert(&owner(), &entry.actions).unwrap();
    assert_eq!(d.cell(&d.priority.clone()), Empty);
    assert_eq!(d.mark(), None);
    let listed = d.entries();
    assert_eq!(listed[0].title, "Reverted: Filled in “Priority” with AI");
    assert!(listed[1].undone && !listed[1].revertable);
}

#[test]
fn a_reverted_wait_asks_nothing_more() {
    let mut d = Desk::filling(|_| Vec::new());
    d.add("Slow list");
    let actions = d.entries().remove(0).actions;
    d.w.revert(&owner(), &actions).unwrap();
    let waiting = d.w.asks().unwrap().remove(0);
    assert_eq!(waiting.state, AskState::Over);
    ran(d.w.ask(&waiting.id).unwrap()).outcome.unwrap();
    assert!(d.w.asks().unwrap().is_empty());
}

#[test]
fn the_empty_rows_are_filled_in_one_run_and_one_entry() {
    let mut d = Desk::new();
    let step = d.fill(&[&d.priority]);
    let score = d.if_high(notify("Not for old rows"));
    for at in 0..3 {
        d.add(&format!("Ticket {at}"));
    }
    d.choose(&d.low.clone());
    d.save(vec![step.into(), score]).unwrap();
    let automation = d.automation.clone().unwrap();
    d.on();
    assert_eq!(d.w.rows_to_fill(&automation).unwrap(), 3);
    let (count, _) = d.w.fill_empty_rows(&owner(), &automation).unwrap();
    assert_eq!(count, 3);
    assert_eq!(d.w.fill_empty_rows(&owner(), &automation).unwrap().0, 0);
    for percents in [[90, 10], [50, 50], [5, 95]] {
        assert!(d.answers(&[&percents]).notices.is_empty());
    }
    let listed = d.entries();
    let title = "Filled in “Priority” in 2 of 3 rows with AI, 1 not sure";
    assert_eq!(listed[0].title, title);
    assert_eq!(listed[0].actions.len(), 4);
    assert!(
        listed
            .iter()
            .skip(1)
            .all(|entry| !entry.title.contains("AI"))
    );
    let last = d.w.automations().unwrap().remove(0).last.unwrap();
    assert_eq!((last.filled, last.unsure), (2, 1));
}

#[test]
fn the_empty_rows_can_be_filled_once_without_switching_the_automation_on() {
    let mut d = Desk::new();
    let step = d.fill(&[&d.priority]);
    d.add("Old");
    d.save(vec![step.into()]).unwrap();
    let automation = d.automation.clone().unwrap();
    assert_eq!(d.w.fill_empty_rows(&owner(), &automation).unwrap().0, 2);
    d.add("New");
    for percents in [[90, 10], [5, 95]] {
        d.answers(&[&percents]).outcome.unwrap();
    }
    assert!(d.w.asks().unwrap().is_empty());
    assert_eq!(d.mark(), None);
}

#[test]
fn stopping_a_run_leaves_the_other_rows_as_they_were() {
    let mut d = Desk::new();
    let step = d.fill(&[&d.priority]);
    d.add("Second");
    d.save(vec![step.into()]).unwrap();
    d.on();
    let automation = d.automation.clone().unwrap();
    d.w.fill_empty_rows(&owner(), &automation).unwrap();
    d.answers(&[&[90, 10]]).outcome.unwrap();
    let (id, _) = d.next();
    d.w.confirm_asks(&[], std::slice::from_ref(&id)).unwrap();
    assert!(matches!(
        d.w.answer(&id, &[answer(&[90, 10])]).unwrap(),
        Asking::Gone
    ));
    assert_eq!(d.mark(), None);
    assert!(d.w.asks().unwrap().is_empty());
}

#[test]
fn history_pages_neither_repeat_a_run_nor_lose_what_lies_between() {
    let mut d = Desk::new();
    let step = d.fill(&[&d.priority]);
    d.add("One");
    d.save(vec![step.into()]).unwrap();
    d.on();
    let automation = d.automation.clone().unwrap();
    d.w.fill_empty_rows(&owner(), &automation).unwrap();
    for (at, percents) in [[90, 10], [5, 95]].into_iter().enumerate() {
        d.set(&d.points.clone(), Number(at as f64));
        d.answers(&[&percents]);
    }
    let whole = d.entries();
    let mut paged: Vec<Entry> = Vec::new();
    loop {
        let query = EntryQuery {
            before: paged
                .last()
                .map(|entry| entry.actions.last().unwrap().clone()),
            ..everything(1)
        };
        let page = d.w.entries(&query).unwrap();
        paged.extend(page.entries);
        if !page.more {
            break;
        }
    }
    let titles = |listed: &[Entry]| -> Vec<String> {
        listed.iter().map(|entry| entry.title.clone()).collect()
    };
    assert_eq!(titles(&paged), titles(&whole));
    assert_eq!(
        whole
            .iter()
            .filter(|entry| entry.title.contains("AI"))
            .count(),
        1
    );
}

#[test]
fn a_declined_question_leaves_no_waiting_row() {
    let mut d = Desk::filling(|_| Vec::new());
    d.add("Slow list");
    let waiting = d.w.asks().unwrap().remove(0);
    assert_eq!(waiting.state, AskState::Unconfirmed);
    assert_eq!(
        (waiting.title.as_str(), waiting.name.as_str()),
        ("Slow list", "Triage")
    );
    assert_eq!(d.w.ask(&waiting.id).unwrap(), Asking::Gone);
    d.w.confirm_asks(&[], &[waiting.id]).unwrap();
    assert!(d.w.asks().unwrap().is_empty());
    assert_eq!(d.mark(), None);
}

#[test]
fn a_waiting_row_rests_while_the_automation_is_off_and_ends_when_it_is_deleted() {
    let mut d = Desk::filling(|_| Vec::new());
    d.add("Slow list");
    d.switch(false);
    assert!(d.w.asks().unwrap().is_empty());
    assert!(d.waits());
    d.on();
    assert_eq!(d.w.asks().unwrap().len(), 1);
    let automation = d.automation.clone().unwrap();
    apply(&mut d.w, RemoveAutomation { automation }).unwrap();
    let over = d.w.asks().unwrap().remove(0);
    assert_eq!(over.state, AskState::Over);
    d.w.ask(&over.id).unwrap();
    assert_eq!(d.mark(), None);
    assert!(d.w.asks().unwrap().is_empty());
}

#[test]
fn a_waiting_row_survives_a_restart() {
    let mut d = Desk::filling(|_| Vec::new());
    d.add("Slow list");
    d.w = Workspace::open(d.w.into_store()).unwrap();
    assert!(d.waits());
    d.answers(&[&[99, 1]]).outcome.unwrap();
    assert_eq!(d.cell(&d.priority.clone()), Select(d.high.clone()));
}

#[test]
fn a_field_the_role_may_not_read_never_reaches_the_model() {
    let mut d = Desk::new();
    let private = area(&mut d.w, "Private");
    let pay = table_in_area(&mut d.w, &private, "Pay");
    let amount = field(&mut d.w, &pay, "Amount", Kind::Number);
    let salary = field(&mut d.w, &d.table, "Salary", Kind::Formula);
    let formula = SetFieldFormula {
        block: d.table.clone(),
        field: salary.clone(),
        formula: format!("SUM({{{pay}.{amount}}})"),
    };
    apply(&mut d.w, formula).unwrap();
    let step = d.fill(&[&d.priority]);
    d.save(vec![step.into()]).unwrap();
    d.change_fill(|fill| fill.read.push(salary.clone()));
    let here = Grant {
        target: Target::Table(d.table.clone()),
        allows: EDIT,
    };
    let role = role(&mut d.w, vec![here], vec![]);
    let automation = d.automation.clone().unwrap();
    apply(&mut d.w, SetAutomationRole { automation, role }).unwrap();
    d.on();
    let applied = d.add("Slow list");
    let error = applied.ran[0].outcome.clone().unwrap_err();
    let reason = "step 1 uses “Salary”, which its Role may not read";
    assert_eq!(refusal(&error), reason);
    assert!(d.w.asks().unwrap().is_empty());
}

#[test]
fn a_role_that_may_no_longer_write_ends_the_question() {
    let mut d = Desk::filling(|_| Vec::new());
    let test = d.automation.clone().unwrap();
    d.w.test(&owner(), &test).unwrap().outcome.unwrap();
    let here = Grant {
        target: Target::Table(d.table.clone()),
        allows: READ,
    };
    let role = role(&mut d.w, vec![here], vec![]);
    apply(
        &mut d.w,
        SetAutomationRole {
            automation: test,
            role,
        },
    )
    .unwrap();
    let id = d.w.asks().unwrap().remove(0).id;
    let ended = ran(d.w.ask(&id).unwrap());
    assert!(matches!(ended.outcome, Err(Error::Denied { .. })));
    assert_eq!(d.mark(), None);
}

#[test]
fn only_a_persons_switch_on_this_device_lets_the_model_work() {
    let mut d = Desk::new();
    let step = d.fill(&[&d.priority]);
    d.save(vec![step.into()]).unwrap();
    assert!(!d.w.automations().unwrap()[0].on);
    assert!(d.add("Slow list").ran.is_empty());
    d.on();
    d.change_fill(|fill| fill.like = 2);
    assert!(d.w.automations().unwrap()[0].on);
    let scribe = scribe(&mut d.w, Template::CanManage);
    let request = |mutation: Mutation| liquid_core::Request {
        actor: scribe.clone(),
        origin: liquid_core::Origin::Cli,
        mutation,
    };
    let automation = d.automation.clone().unwrap();
    let on = SetAutomationOn {
        automation: automation.clone(),
        on: true,
    };
    assert_eq!(d.w.apply(request(on)), Err(Error::NotAllowed));
    let mut setup = d.w.automations().unwrap().remove(0).setup;
    setup.name = "Mine".into();
    let setup = Box::new(setup);
    d.w.apply(request(SetAutomation { automation, setup }))
        .unwrap();
    let proposed = d.w.proposals().unwrap().remove(0).description;
    assert!(
        proposed.ends_with("it lets AI read “Name” and fill in “Priority”"),
        "{proposed}"
    );
    assert_eq!(d.w.automations().unwrap()[0].setup.name, "Triage");
}

#[test]
fn only_fields_that_can_be_answered_are_accepted() {
    let mut d = Desk::new();
    let formula = field(&mut d.w, &d.table, "Double", Kind::Formula);
    for wrong in [&d.name.clone(), &d.points.clone(), &formula] {
        let step = d.fill(&[wrong]);
        assert_eq!(d.save(vec![step.into()]), Err(Error::WrongKind));
    }
    let Step::Fill(fill) = d.fill(&[&d.priority]) else {
        panic!("the step")
    };
    let broken = |change: fn(&mut Fill)| {
        let mut fill = fill.clone();
        change(&mut fill);
        vec![Step::Fill(fill).into()]
    };
    let too_long = broken(|fill| fill.instruction = "a".repeat(1_001));
    let too_many = broken(|fill| fill.like = 11);
    let nothing_read = broken(|fill| fill.read.clear());
    let itself = broken(|fill| fill.read = fill.fill.clone());
    assert_eq!(d.save(too_long), Err(Error::TooLong));
    assert_eq!(d.save(too_many), Err(Error::TooMany));
    assert_eq!(d.save(nothing_read), Err(Error::NotFound));
    assert_eq!(d.save(itself), Err(Error::WrongKind));
}

#[test]
fn a_removed_field_leaves_the_step_or_takes_it_along() {
    let mut d = Desk::new();
    let both = d.fill(&[&d.priority, &d.urgent]);
    d.save(vec![both.into()]).unwrap();
    d.on();
    for (field, left) in [(d.urgent.clone(), 1), (d.priority.clone(), 0)] {
        let block = d.table.clone();
        apply(&mut d.w, RemoveField { block, field }).unwrap();
        let kept = d.w.automations().unwrap().remove(0);
        assert!(!kept.on && kept.attention.is_some());
        assert_eq!(kept.setup.steps.len(), left);
    }
}

#[test]
fn an_agent_starts_only_after_the_answer_and_only_when_it_says_so() {
    for (percents, starts) in [([95, 5], 1), ([5, 95], 0)] {
        let mut d = Desk::new();
        let assign = Step::Assign(Box::new(Assign {
            host: "desk".into(),
            host_name: MAC.into(),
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
            })),
            task: format!("Fix it. Priority: {{{}}}", d.priority),
            field: None,
        }));
        let steps = vec![d.fill(&[&d.priority]).into(), d.if_high(assign)];
        d.save(steps).unwrap();
        d.on();
        d.add("Nobody can sign in");
        assert!(d.w.starts().unwrap().is_empty());
        d.answers(&[&percents]).outcome.unwrap();
        let asked = d.w.starts().unwrap();
        assert_eq!(asked.len(), starts);
        let Some(start) = asked.first().map(|start| start.id.clone()) else {
            continue;
        };
        d.w.confirm_starts(std::slice::from_ref(&start), &[])
            .unwrap();
        let order = d.w.start_order(&start).unwrap().unwrap();
        assert_eq!(order.stale, None);
        assert!(order.message.contains("Priority: \"High\"") || order.message.contains("High"));
        assert!(d.w.send_start(&start, "t1").unwrap());
        d.w.accept_start(&start, None)
            .unwrap()
            .unwrap()
            .outcome
            .unwrap();
        let entry = d.entries().remove(0);
        assert_eq!(entry.title, "Filled in “Priority” with AI");
        assert_eq!(entry.actions.len(), 3);
    }
}

#[test]
fn a_later_step_that_fails_keeps_what_ai_filled_in() {
    let mut d = Desk::new();
    let log = {
        let area = area(&mut d.w, "Log");
        table_in_area(&mut d.w, &area, "Log")
    };
    let copy = Step::AddRow {
        table: log.clone(),
        cells: Vec::new(),
    };
    d.save(vec![d.fill(&[&d.priority]).into(), copy.into()])
        .unwrap();
    d.on();
    d.add("Slow list");
    let (id, _) = d.next();
    let mut store = d.w.into_store();
    store
        .migrate(&[Write::Replace {
            document: Document::Table(log),
            snapshot: AutoCommit::new().save(),
        }])
        .unwrap();
    d.w = Workspace::open(store).unwrap();
    d.w.set_computer(MAC);
    assert_eq!(d.w.answer(&id, &[answer(&[99, 1])]).unwrap(), Asking::Gone);
    let ended = d.answers(&[&[99, 1]]);
    assert!(ended.outcome.is_err());
    assert_eq!(d.cell(&d.priority.clone()), Select(d.high.clone()));
    assert!(d.w.asks().unwrap().is_empty());
}

#[test]
fn the_test_plan_says_which_steps_depend_on_the_answer() {
    let mut d = Desk::filling(|d| vec![notify("Hello").into(), d.if_high(notify("Now"))]);
    let automation = d.automation.clone().unwrap();
    let plan = d.w.test_plan(&automation).unwrap();
    let told: Vec<_> = (plan.steps.iter())
        .map(|step| (step.what.as_str(), step.waits.as_deref()))
        .collect();
    let waits = "depends on what AI fills in for “Priority”";
    assert_eq!(
        told,
        [
            ("fill in “Priority” with AI", None),
            ("show a notification", None),
            ("show a notification", Some(waits)),
        ]
    );
    assert_eq!(d.mark(), None);
}

#[test]
fn a_persons_value_wins_over_an_answer_from_another_computer() {
    for person_first in [true, false] {
        let mut d = Desk::filling(|_| Vec::new());
        d.add("Slow list");
        let mut one = d.w.into_store();
        let base = table_doc(&mut one, &d.table).save();
        d.w = Workspace::open(one).unwrap();
        d.answers(&[&[99, 1]]);
        let mut store = d.w.into_store();
        let mut by_ai = table_doc(&mut store, &d.table);
        let replace = |doc: &mut AutoCommit| Write::Replace {
            document: Document::Table(d.table.clone()),
            snapshot: doc.save(),
        };
        let mut other = AutoCommit::load(&base).unwrap();
        store.migrate(&[replace(&mut other)]).unwrap();
        d.w = Workspace::open(store).unwrap();
        set_cell(
            &mut d.w,
            &d.table,
            &d.row,
            &d.priority,
            Select(d.low.clone()),
        );
        let mut store = d.w.into_store();
        let mut by_person = table_doc(&mut store, &d.table);
        let both = if person_first {
            by_person.merge(&mut by_ai).unwrap();
            &mut by_person
        } else {
            by_ai.merge(&mut by_person).unwrap();
            &mut by_ai
        };
        let write = Write::Replace {
            document: Document::Table(d.table.clone()),
            snapshot: both.save(),
        };
        store.migrate(&[write]).unwrap();
        d.w = Workspace::open(store).unwrap();
        assert_eq!(d.cell(&d.priority.clone()), Select(d.low.clone()));
        assert_eq!(d.mark(), None);
    }
}

#[test]
fn delete_for_good_leaves_nothing_of_a_waiting_row_on_the_device() {
    let mut d = Desk::filling(|_| Vec::new());
    d.add("Secret");
    let (block, row) = (d.table.clone(), d.row.clone());
    apply(&mut d.w, RemoveRow { block, row }).unwrap();
    d.w.purge(&owner(), &Purge::Table(d.table.clone())).unwrap();
    for (key, value) in d.w.into_store().remembered_under("").unwrap() {
        assert!(
            !key.contains(d.row.as_str()) && !value.contains(d.row.as_str()),
            "{key}"
        );
    }
}

#[test]
fn a_copy_of_the_table_keeps_what_ai_filled_in_and_waits_for_nothing() {
    let mut d = Desk::filling(|_| Vec::new());
    d.add("Down");
    d.answers(&[&[99, 1]]);
    d.add("Hm");
    let area = area(&mut d.w, "Elsewhere");
    let page = page(&mut d.w, &area, "Copy");
    let copy = DuplicateTable {
        page,
        after: None,
        table: d.table.clone(),
        name: "Copy".into(),
        tabs: Vec::new(),
        id: None,
    };
    apply(&mut d.w, copy).unwrap();
    let copied = table_id(&mut d.w, "Copy");
    let rows = d.w.rows(&copied, &all()).unwrap().rows;
    let marks: Vec<_> = rows.iter().map(|row| row.marks.len()).collect();
    assert_eq!(marks, [0, 1, 0]);
}

#[test]
fn a_try_asks_about_rows_the_person_sorted_and_counts_for_every_limit() {
    let mut d = Desk::new();
    let Step::Fill(fill) = d.fill(&[&d.priority]) else {
        panic!("the step")
    };
    for at in 0..12 {
        d.add(&format!("Ticket {at}"));
        let option = if at < 4 {
            d.high.clone()
        } else {
            d.low.clone()
        };
        d.choose(&option);
    }
    d.add("Not sorted");
    let tried = d.w.trial_rows(&d.table, &fill).unwrap();
    assert_eq!(tried.len(), 12);
    let mut trial = Trial::default();
    let given = [[95, 5], [70, 30], [55, 45], [5, 95]];
    for (row, percents) in tried.iter().zip(given) {
        let (ask, own) = d.w.trial_ask(&d.table, row, &fill).unwrap().unwrap();
        assert_eq!(ask.examples.len(), 10);
        assert!(ask.examples.iter().all(|like| like.row != ask.row));
        assert_eq!(own, [0]);
        trial.add(&own, &[answer(&percents)]).unwrap();
    }
    assert_eq!(trial.rows, 4);
    assert_eq!(trial.counts.map(|count| count.limit), Unsure::ALL);
    assert_eq!(trial.counts.map(|count| count.filled), [4, 3, 2]);
    assert_eq!(trial.counts.map(|count| count.wrong), [1, 1, 1]);
    assert!(trial.add(&[0], &[]).is_err());
    d.add("By AI");
    let row = d.row.clone();
    assert!(d.w.trial_ask(&d.table, &row, &fill).unwrap().is_none());
}
