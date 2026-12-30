use crate::common;

use automerge::AutoCommit;
use common::*;
use liquid_core::{
    ActionId, AgentsAnswer, AiMark, Answer, Applied, Ask, AskState, Asking, Assignee, AutomationId,
    AutomationSetup, AutomationStep, BlockId,
    Cell::{self, *},
    CellChange, CellFill, CellInput, CellRange, ChangeRows, Changed, Choice, Clipboard, Document,
    Entry, EntryQuery, Error, FieldId, FieldKind as Kind, FieldMove, Fill, FillLimit, Grant,
    KeptKind, MAX_FAILURES, MarkState, Match, MemoryStore,
    Mutation::{self, *},
    OptionId, Origin, PageId, Paste, PasteReport, PasteTarget, Pasted, Purge, Ran, RangeRow,
    RangeTable, Regroup, RoleSetup, Row, RowChange, RowId, RowQuery, RowsDeed, RowsEdit, RowsShown,
    RowsWaiting,
    Step::{self, Set},
    Store, TableChange, Target, Template, Trial, Trigger, TypedCell, Work, Write,
};

const MAC: &str = "Work Mac";

struct Desk {
    w: Workspace,
    page: PageId,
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

struct Done {
    table: BlockId,
    priority: FieldId,
    high: OptionId,
    low: OptionId,
    notes: FieldId,
}

impl Done {
    fn level(&self, d: &Desk) -> FieldMove {
        FieldMove::Into {
            field: self.priority.clone(),
            options: vec![
                (d.high.clone(), self.high.clone()),
                (d.low.clone(), self.low.clone()),
            ],
        }
    }

    fn examples(&self, d: &mut Desk, field: &FieldId) -> Vec<String> {
        let title = d.w.database(&self.table).unwrap().unwrap().fields[0]
            .id
            .clone();
        let mut fill = d.fill(&[field]);
        if let Step::Fill(asked) = &mut fill {
            asked.read = vec![title.clone()];
        }
        let mut setup = d.setup(vec![fill.into()]);
        setup.trigger = Some(Trigger::RowAdded(self.table.clone()));
        let automation = automate(&mut d.w, Box::new(setup));
        apply(&mut d.w, switch_on(&automation)).unwrap();
        let added = new_row(&self.table, vec![(title, Text("New".into()))]);
        apply(&mut d.w, added).unwrap();
        let (_, _, ask) = d.next();
        ask.examples
            .iter()
            .map(|like| like.row[0].1.clone())
            .collect()
    }

    fn row(&self, d: &mut Desk) -> Row {
        d.w.rows(&self.table, &all()).unwrap().rows.remove(0)
    }

    fn back(&self, d: &mut Desk, row: &RowId) {
        let moving = MoveRows {
            from: self.table.clone(),
            rows: vec![row.clone()],
            to: d.table.clone(),
            fields: vec![
                (
                    self.priority.clone(),
                    FieldMove::Into {
                        field: d.priority.clone(),
                        options: vec![
                            (self.high.clone(), d.high.clone()),
                            (self.low.clone(), d.low.clone()),
                        ],
                    },
                ),
                (self.notes.clone(), FieldMove::LeaveOut),
            ],
            apart: false,
        };
        apply(&mut d.w, moving).unwrap();
    }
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
    fn waiting(name: &str) -> Self {
        let mut d = Self::filling(|_| Vec::new());
        d.add(name);
        d
    }

    fn id(&self) -> AutomationId {
        self.automation.clone().unwrap()
    }

    fn new_run(&mut self, fields: &[&FieldId]) -> ActionId {
        self.automation = None;
        self.save(vec![self.fill(fields).into()]).unwrap();
        self.w.fill_empty_rows(&owner(), &self.id()).unwrap();
        self.newest()
    }

    fn question(&mut self, id: &str) -> (u64, Ask) {
        match self.w.ask(id).unwrap() {
            Asking::Ask(question, ask) => (question, ask),
            other => panic!("a question, not {other:?}"),
        }
    }

    fn with_unreadable_run(mut self) -> Self {
        let mut store = self.w.into_store();
        let (id, _) = store.kept_under(KeptKind::Run, "").unwrap().remove(0);
        let unreadable = Write::Keep {
            kind: KeptKind::Run,
            id,
            value: Some("{}".into()),
        };
        store.migrate(&[unreadable]).unwrap();
        self.w = Workspace::open(store).unwrap();
        self.w.set_computer(MAC);
        self
    }

    fn stored(&mut self, write: Write) {
        let mut store = std::mem::replace(&mut self.w, workspace()).into_store();
        store.migrate(&[write]).unwrap();
        self.w = Workspace::open(store).unwrap();
    }

    fn choice(&mut self) -> Cell {
        self.cell(&self.priority.clone())
    }

    fn new() -> Self {
        let mut w = workspace();
        w.set_computer(MAC);
        let area = area(&mut w, "Support");
        let page = page(&mut w, &area, "Board");
        let table = table(&mut w, &page, "Tickets").0;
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
            page,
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
            unsure: FillLimit::default(),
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
        *rule("Triage", Trigger::RowAdded(self.table.clone()), steps)
    }

    fn save(&mut self, steps: Vec<AutomationStep>) -> Result<(), Error> {
        let setup = Box::new(self.setup(steps));
        let Some(automation) = self.automation.clone() else {
            let made = apply(&mut self.w, CreateAutomation { setup })?.created;
            let id = id_of!(Automation, made.unwrap());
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
        let added = new_row(&self.table, vec![(self.name.clone(), Text(name.into()))]);
        let applied = apply(&mut self.w, added).unwrap();
        let row = id_of!(Row, applied.created.clone().unwrap());
        self.row = row;
        applied
    }

    fn confirm(&mut self) {
        let asks = self.w.asks().unwrap();
        let ids: Vec<_> = asks.into_iter().map(|waiting| waiting.id).collect();
        self.w.confirm_asks(&ids, &[]).unwrap();
    }

    fn next(&mut self) -> (String, u64, Ask) {
        self.confirm();
        let id = self.w.asks().unwrap().remove(0).id;
        match self.w.ask(&id).unwrap() {
            Asking::Ask(question, ask) => (id, question, ask),
            other => panic!("a question, not {other:?}"),
        }
    }

    fn answers(&mut self, percents: &[&[u8]]) -> Ran {
        let (id, question, _) = self.next();
        let answers: Vec<_> = percents.iter().map(|percents| answer(percents)).collect();
        self.w.answer(&id, question, &answers).unwrap().unwrap()
    }

    fn set(&mut self, field: &FieldId, value: Cell) -> Applied {
        let set = cell_change(&self.table, &self.row, field, value);
        apply(&mut self.w, set).unwrap()
    }

    fn range(&self, field: &FieldId, rows: &[&RowId]) -> CellRange {
        let rows = rows.iter().map(|row| RangeRow {
            table: 0,
            row: (*row).clone(),
        });
        CellRange {
            tables: vec![RangeTable {
                table: self.table.clone(),
                fields: vec![Some(field.clone())],
            }],
            rows: rows.collect(),
        }
    }

    fn paste(&mut self, field: &FieldId, text: &str) -> PasteReport {
        let paste = Paste {
            clipboard: Clipboard {
                text: Some(text.into()),
                ..Clipboard::default()
            },
            target: PasteTarget {
                range: self.range(field, &[&self.row]),
                height: 1,
                width: 1,
                grows: false,
                fill: Vec::new(),
            },
            region: region(),
            answers: None,
        };
        match self
            .w
            .paste_cells_as(owner(), Origin::Ui, &paste, false)
            .unwrap()
        {
            Pasted::Written(report) => *report,
            asked => panic!("{asked:?}"),
        }
    }

    fn fill_down(&mut self, field: &FieldId, from: &RowId) {
        let fill = CellFill {
            from: self.range(field, &[from]),
            onto: self.range(field, &[&self.row]).rows,
            added: 0,
            up: false,
            repeat: false,
            values: Vec::new(),
        };
        self.w
            .fill_cells(owner(), Origin::Ui, &fill, &region(), None)
            .unwrap();
    }

    fn is_persons(&mut self, field: &FieldId) -> bool {
        let Step::Fill(fill) = self.fill(&[field]) else {
            panic!("the step")
        };
        let asked = self.w.trial_ask(&self.table, &self.row, &fill);
        asked.unwrap().is_some()
    }

    fn choose(&mut self, option: &OptionId) -> Applied {
        self.set(&self.priority.clone(), Select(option.clone()))
    }

    fn set_in_rows(&mut self, rows: &[RowId], value: Cell) -> Applied {
        let set = Regroup {
            field: self.priority.clone(),
            value,
            from: None,
        };
        let edit = RowsEdit {
            table: self.table.clone(),
            rows: vec![(rows.to_vec(), vec![set])],
            place: None,
            carried: false,
        };
        let shown = RowsShown {
            query: all(),
            groups: Vec::new(),
        };
        let agents = AgentsAnswer::default();
        let edit = RowsDeed::Edit(edit);
        let done = self
            .w
            .change_together(&owner(), Origin::Ui, edit, &shown, &agents);
        done.unwrap().applied.unwrap()
    }

    fn at_once<A, B>(
        &mut self,
        there: impl FnOnce(&mut Self) -> A,
        here: impl FnOnce(&mut Self) -> B,
    ) {
        let store = std::mem::replace(&mut self.w, workspace()).into_store();
        self.w = Workspace::open(store.clone()).unwrap();
        there(self);
        let mut theirs = std::mem::replace(&mut self.w, workspace()).into_store();
        self.w = Workspace::open(store).unwrap();
        self.w.set_computer(MAC);
        here(self);
        let mut store = std::mem::replace(&mut self.w, workspace()).into_store();
        let mut both = table_doc(&mut store, &self.table);
        both.merge(&mut table_doc(&mut theirs, &self.table))
            .unwrap();
        let write = Write::Replace {
            document: Document::Table(self.table.clone()),
            snapshot: both.save(),
        };
        store.migrate(&[write]).unwrap();
        self.w = Workspace::open(store).unwrap();
        self.w.set_computer(MAC);
    }

    fn convert(&mut self, field: &FieldId, kind: Kind) -> Applied {
        let convert = kind_change(&self.table, field, kind);
        apply(&mut self.w, convert).unwrap()
    }

    fn done(&mut self) -> Done {
        let table = table(&mut self.w, &self.page, "Done").0;
        let priority = field(&mut self.w, &table, "Level", Kind::Select);
        let low = option(&mut self.w, &table, &priority, "Minor");
        let high = option(&mut self.w, &table, &priority, "Major");
        let notes = field(&mut self.w, &table, "Notes", Kind::Text);
        Done {
            table,
            priority,
            high,
            low,
            notes,
        }
    }

    fn move_over(&mut self, done: &Done, how: FieldMove) -> RowId {
        let moving = MoveRows {
            from: self.table.clone(),
            rows: vec![self.row.clone()],
            to: done.table.clone(),
            fields: vec![
                (self.priority.clone(), how),
                (self.urgent.clone(), FieldMove::LeaveOut),
                (self.points.clone(), FieldMove::LeaveOut),
            ],
            apart: false,
        };
        let made = id_of!(Rows, apply(&mut self.w, moving).unwrap().created.unwrap());
        made[0].clone()
    }

    fn button(&mut self, steps: Vec<AutomationStep>) -> FieldId {
        let button = field(&mut self.w, &self.table, "Do it", Kind::Button);
        let mut setup = self.setup(steps);
        setup.trigger = Some(Trigger::Clicked(self.table.clone(), button.clone()));
        let automation = automate(&mut self.w, Box::new(setup));
        if !self
            .w
            .automations()
            .unwrap()
            .iter()
            .any(|made| made.id == automation && made.on)
        {
            let on = true;
            apply(&mut self.w, SetAutomationOn { automation, on }).unwrap();
        }
        button
    }

    fn press(&mut self, button: &FieldId) -> Vec<Ran> {
        self.w
            .press(&owner(), &self.table, &self.row, button)
            .unwrap()
    }

    fn newest(&mut self) -> ActionId {
        self.w.history(None, 1).unwrap().remove(0).id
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
        matches!(state, Some(MarkState::Waits { computer, here: true, .. }) if computer == MAC)
    }

    fn entries(&mut self) -> Vec<Entry> {
        self.w.entries(&newest(100)).unwrap().entries
    }

    fn assign(&self) -> Step {
        let task = format!("Fix it. Priority: {{{}}}", self.priority);
        common::assign(MAC, &task)
    }

    fn if_high(&self, act: Step) -> AutomationStep {
        AutomationStep {
            act,
            only_if: vec![filter(&self.priority, Match::Is(Select(self.high.clone())))],
        }
    }
}

#[test]
fn an_answer_fills_the_empty_field_and_keeps_how_sure_ai_was() {
    let mut d = Desk::filling(|_| Vec::new());
    let applied = d.add("Customers cannot sign in");
    assert!(applied.ran[0].outcome.is_ok());
    assert!(d.waits());
    assert_eq!(d.choice(), Empty);

    let (id, question, ask) = d.next();
    assert_eq!(ask.instruction, "High when customers are waiting");
    assert_eq!(
        ask.row,
        [("Name".to_owned(), "Customers cannot sign in".to_owned())]
    );
    assert_eq!(ask.questions[0].field, "Priority");
    assert_eq!(ask.questions[0].options, ["High", "Low"]);
    let done =
        d.w.answer(&id, question, &[answer(&[88, 12])])
            .unwrap()
            .unwrap();
    done.outcome.unwrap();

    assert_eq!(d.choice(), Select(d.high.clone()));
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
        assert_eq!(d.choice(), Select(chosen));
    }
    d.add("Slow list");
    d.answers(&[&[10, 90]]);
    d.set_in_rows(&[d.row.clone()], Select(d.low.clone()));
    assert_eq!(d.mark(), None);
    d.add("Later");
    d.set_in_rows(&[d.row.clone()], Empty);
    assert_eq!(d.mark(), None);
}

#[test]
fn a_command_over_ais_values_ends_their_marks_and_one_undo_brings_them_back() {
    type Act = fn(&mut Desk, &RowId);
    let (high, low) = (0, 1);
    let acts: [(&str, Option<usize>, Act); 6] = [
        ("paste the same", Some(low), |d, _| {
            d.paste(&d.priority.clone(), "Low");
        }),
        ("paste another", Some(high), |d, _| {
            d.paste(&d.priority.clone(), "High");
        }),
        ("paste an empty one", None, |d, _| {
            d.paste(&d.priority.clone(), "\n");
        }),
        ("fill", Some(low), |d, from| {
            d.fill_down(&d.priority.clone(), from);
        }),
        ("clear", None, |d, _| {
            let range = d.range(&d.priority, &[&d.row]);
            d.w.clear_cells(owner(), Origin::Ui, &range).unwrap();
        }),
        ("cut", None, |d, _| {
            let range = d.range(&d.priority, &[&d.row]);
            let copied = d.w.copy_cells(&range, None, &region()).unwrap();
            d.w.cut_cells(owner(), Origin::Ui, &range, &region(), &copied)
                .unwrap();
        }),
    ];
    for (name, chosen, act) in acts {
        let mut d = Desk::filling(|_| Vec::new());
        d.choose(&d.low.clone());
        let from = d.row.clone();
        d.add("Slow list");
        d.answers(&[&[10, 90]]);
        let mark = d.mark();
        assert!(mark.is_some());
        let priority = d.priority.clone();
        assert!(!d.is_persons(&priority), "{name}");
        act(&mut d, &from);
        let options = [d.high.clone(), d.low.clone()];
        let expected = chosen.map_or(Empty, |at| Select(options[at].clone()));
        assert_eq!((d.mark(), d.cell(&priority)), (None, expected), "{name}");
        assert_eq!(d.is_persons(&priority), chosen.is_some(), "{name}");
        d.w.undo(&owner()).unwrap().unwrap();
        let back = (mark, Select(d.low.clone()));
        assert_eq!((d.mark(), d.cell(&priority)), back, "{name}");
        assert!(!d.is_persons(&priority), "{name}");
    }
}

#[test]
fn a_change_of_tables_says_who_wrote_each_value() {
    for by_agent in [true, false] {
        let mut d = Desk::new();
        let agent = scribe(&mut d.w, Template::CanManage);
        let priority = d.priority.clone();
        let tables = vec![TableChange {
            rows: vec![RowChange::of(
                d.row.clone(),
                vec![(priority.clone(), Select(d.high.clone()))],
            )],
            ..TableChange::of(d.table.clone())
        }];
        let by = if by_agent { agent } else { owner() };
        apply_as(&mut d.w, &by, ChangeTables { tables }).unwrap();
        assert_eq!(d.is_persons(&priority), !by_agent);
        d.paste(&priority, "Low");
        assert!(d.is_persons(&priority));
        let urgent = d.urgent.clone();
        let tick = cell_change(&d.table, &d.row, &urgent, Checkbox(true));
        apply_as(&mut d.w, &by, tick).unwrap();
        let then = d.newest();
        let page = d.w.row_page(&d.table, &d.row).unwrap();
        d.set(&urgent, Checkbox(false));
        d.w.restore_fields(&owner(), &page, &then).unwrap();
        d.convert(&urgent, Kind::Select);
        assert_eq!(d.is_persons(&urgent), !by_agent);
    }
}

#[test]
fn a_found_field_that_turns_still_knows_whose_values_it_holds() {
    let mut d = Desk::new();
    let made = d.w.add_found_field(owner(), Origin::Ui, &d.table).unwrap();
    let found = made.field;
    let types = |d: &mut Desk, text: &str| {
        let typed = TypedCell {
            table: d.table.clone(),
            row: d.row.clone(),
            field: found.clone(),
            text: text.into(),
        };
        let typed = d.w.type_found(owner(), Origin::Ui, &typed, &region());
        typed.unwrap().turned.map(|(kind, _)| kind)
    };
    let person = d.row.clone();
    assert_eq!(types(&mut d, "yes"), Some(Kind::Checkbox));
    d.save(vec![d.fill(&[&found]).into()]).unwrap();
    d.on();
    d.add("Slow list");
    let ai = d.row.clone();
    d.answers(&[&[99, 1]]).outcome.unwrap();
    assert_eq!((d.cell(&found), d.shown().marks.len()), (Checkbox(true), 1));
    d.switch(false);
    d.add("Later");
    assert_eq!(types(&mut d, "maybe"), Some(Kind::Text));
    let later = d.row.clone();
    let kind = Kind::Select;
    d.w.choose_found_kind(
        owner(),
        Origin::Ui,
        &d.table,
        &found,
        (kind, None),
        &region(),
    )
    .unwrap();
    for (row, persons) in [(person, true), (ai, false), (later, true)] {
        d.row = row;
        assert_ne!(d.cell(&found), Empty);
        assert!(d.shown().marks.is_empty());
        assert_eq!(d.is_persons(&found), persons);
    }
}

#[test]
fn a_value_entered_while_the_model_works_is_never_overwritten() {
    let mut d = Desk::new();
    let both = d.fill(&[&d.priority, &d.urgent]);
    d.save(vec![both.into()]).unwrap();
    d.on();
    d.add("Slow list");
    let (id, question, _) = d.next();
    d.choose(&d.high.clone());
    let both = [answer(&[1, 99]), answer(&[1, 99])];
    assert_eq!(d.w.answer(&id, question, &both).unwrap(), None);
    let (same, next, ask) = d.next();
    assert_eq!((same, next), (id.clone(), question + 1));
    assert_eq!(ask.questions.len(), 1);
    assert_eq!(ask.questions[0].field, "Urgent");
    assert_eq!(d.w.answer(&id, question, &both[..1]).unwrap(), None);
    assert_eq!(d.cell(&d.urgent.clone()), Empty);
    d.answers(&[&[2, 98]]).outcome.unwrap();
    assert_eq!(d.choice(), Select(d.high.clone()));
    assert_eq!(d.cell(&d.urgent.clone()), Checkbox(false));
    let range = d.range(&d.urgent, &[&d.row]);
    d.w.clear_cells(owner(), Origin::Ui, &range).unwrap();
    assert!(d.shown().marks.is_empty());
}

#[test]
fn an_answer_to_a_changed_row_or_example_is_not_written() {
    let mut d = Desk::filling(|_| Vec::new());
    d.choose(&d.high.clone());
    let example = d.row.clone();
    d.add("Slow list");
    let row = d.row.clone();
    let mut asked = d.next();
    for change in [
        Some((false, "Nobody")),
        Some((true, "Nobody can sign in")),
        None,
    ] {
        if let Some((pasted, name)) = change {
            let field = d.name.clone();
            if pasted {
                let written = d.paste(&field, name).applied.unwrap();
                assert!(written.changed.contains(&Changed::Asks));
            } else {
                d.set(&field, Text(name.into()));
            }
        } else {
            d.row = example.clone();
            d.choose(&d.low.clone());
            d.row = row.clone();
        }
        let (id, question, before) = asked;
        let late = [answer(&[0, 100])];
        assert_eq!(d.w.answer(&id, question, &late).unwrap(), None);
        assert_eq!(d.choice(), Empty);
        assert!(d.waits());
        asked = d.next();
        assert_eq!(asked.0, id);
        assert!(asked.1 > question && asked.2 != before);
        assert_eq!(d.w.answer(&id, question, &late).unwrap(), None);
        assert_eq!(d.choice(), Empty);
    }
    assert_eq!(asked.2.row[0].1, "Nobody can sign in");
    assert_eq!(asked.2.examples[0].answers, [1]);
    d.add("Slow page");
    let (id, _, _) = d.next();
    d.change_fill(|fill| fill.instruction = "Low, always".into());
    ran(d.w.ask(&id).unwrap());
    assert!(d.w.asks().unwrap().is_empty());
}

#[test]
fn a_waiting_row_takes_no_second_start_or_report_and_is_over_without_its_automation() {
    let mut d = Desk::waiting("Slow list");
    let automation = d.id();
    let tried = d.w.test(&owner(), &automation).unwrap();
    assert!(tried.outcome.is_err());
    let (id, question, _) = d.next();
    assert!(d.w.unanswered(&id, question, "It stopped").unwrap());
    assert!(!d.w.unanswered(&id, question, "It stopped").unwrap());
    d.switch(false);
    apply(&mut d.w, RemoveAutomation { automation }).unwrap();
    assert_eq!(d.w.asks().unwrap().len(), 1);
}

#[test]
fn a_failure_of_an_outdated_question_does_not_count_against_the_changed_one() {
    let mut d = Desk::filling(|_| Vec::new());
    d.add("Slow list");
    for at in 0..=MAX_FAILURES {
        let (id, question, _) = d.next();
        d.set(&d.name.clone(), Text(format!("Slow list {at}")));
        assert!(!d.w.unanswered(&id, question, "It stopped").unwrap());
    }
    let (id, question, ask) = d.next();
    assert_eq!(ask.row[0].1, format!("Slow list {MAX_FAILURES}"));
    assert!(d.w.unanswered(&id, question, "It stopped").unwrap());
    for _ in 1..MAX_FAILURES {
        assert_eq!(d.w.asks().unwrap()[0].state, AskState::Ready);
        let (id, question, _) = d.next();
        assert!(d.w.unanswered(&id, question, "It stopped").unwrap());
    }
    let failed = AskState::Failed("It stopped".into());
    assert_eq!(d.w.asks().unwrap()[0].state, failed);
    let edited = d.paste(&d.name.clone(), "Slow list again").applied;
    assert!(edited.unwrap().changed.contains(&Changed::Asks));
    assert_eq!(d.w.asks().unwrap()[0].state, AskState::Ready);
}

#[test]
fn an_answer_that_does_not_fit_the_question_is_refused_and_the_row_keeps_waiting() {
    let mut d = Desk::filling(|_| Vec::new());
    d.add("Slow list");
    let unsure = |unsure| Answer {
        percents: vec![50, 50],
        unsure: Some(unsure),
    };
    let bad: [&[Answer]; 10] = [
        &[],
        &[answer(&[100])],
        &[answer(&[101, 0])],
        &[answer(&[255, 75])],
        &[answer(&[0, 0])],
        &[answer(&[34, 33])],
        &[answer(&[50, 51])],
        &[answer(&[50, 49])],
        &[unsure(100)],
        &[answer(&[50, 50]), answer(&[50, 50])],
    ];
    for answers in bad {
        let (id, question, _) = d.next();
        let refused = d.w.answer(&id, question, answers);
        assert!(matches!(refused, Err(Error::Refused(_))), "{answers:?}");
        assert!(d.waits());
    }
    assert_eq!(d.w.answer("unknown", 1, &[answer(&[1, 99])]).unwrap(), None);
}

#[test]
fn the_persons_limit_decides_what_stays_open() {
    let cases = [
        (FillLimit::FillAll, [34, 33], Some(33), true),
        (FillLimit::Below60, [59, 41], None, false),
        (FillLimit::Below60, [60, 40], None, true),
        (FillLimit::Below90, [89, 11], None, false),
        (FillLimit::Below90, [90, 10], None, true),
        (FillLimit::Below60, [40, 0], Some(60), false),
    ];
    let mut d = Desk::filling(|_| Vec::new());
    for (limit, percents, unsure, fills) in cases {
        d.change_fill(|fill| fill.unsure = limit);
        d.add("Slow list");
        let (id, question, _) = d.next();
        let given = Answer {
            percents: percents.to_vec(),
            unsure,
        };
        let ran = d.w.answer(&id, question, &[given]).unwrap();
        ran.unwrap().outcome.unwrap();
        let mark = d.mark().unwrap();
        assert_eq!(mark.state == MarkState::Unsure, !fills, "{percents:?}");
        assert_eq!(mark.unsure, unsure);
        assert_eq!(mark.chances.len(), 2);
        assert_eq!(d.choice() == Empty, !fills);
    }
}

fn two_rows_started_together() -> Desk {
    let mut d = Desk::new();
    let mut assign = d.assign();
    let Step::Assign(step) = &mut assign else {
        panic!("an assignment")
    };
    let Assignee::Thread(thread) = &mut step.to else {
        panic!("a thread")
    };
    thread.together = true;
    let button = d.button(vec![d.fill(&[&d.priority]).into(), assign.into()]);
    let mut rows = Vec::new();
    for name in ["First", "Second"] {
        d.add(name);
        rows.push(d.row.clone());
    }
    press_rows(&mut d.w, &d.table, &rows, &button);
    d.answers(&[&[99, 1]]);
    d
}

#[test]
fn rows_of_one_press_wait_for_each_other_while_ai_still_fills_one() {
    let mut d = two_rows_started_together();
    let first = d.w.starts().unwrap().remove(0);
    assert!(first.gathers);
    d.answers(&[&[99, 1]]);
    let starts = d.w.starts().unwrap();
    assert_eq!(starts.len(), 2);
    assert!(starts.iter().all(|start| !start.gathers));
    assert_eq!(starts[0].together, starts[1].together);
    let ids: Vec<String> = starts.into_iter().map(|start| start.id).collect();
    d.w.confirm_starts(&ids, &[]).unwrap();
    let order = d.w.start_order(&ids[0], None).unwrap().unwrap();
    assert_eq!(order.rows.len(), 2);
}

#[test]
fn a_row_does_not_wait_for_a_run_that_cannot_go_on() {
    let mut d = two_rows_started_together();
    let automations = d.w.automations().unwrap().into_iter();
    let assigns = automations.filter(|made| made.setup.assigns().is_some());
    let automation = assigns.map(|made| made.id).next().unwrap();
    let mut gathers = |on| {
        let automation = automation.clone();
        apply(&mut d.w, SetAutomationOn { automation, on }).unwrap();
        d.w.starts().unwrap().remove(0).gathers
    };
    assert!(!gathers(false));
    assert!(gathers(true));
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
    assert_eq!(d.choice(), Empty);
    assert_eq!(d.mark(), None);
    let listed = d.entries();
    assert_eq!(listed[0].title, "Reverted: Filled in “Priority” with AI");
    assert!(listed[1].undone && !listed[1].revertable);
}

#[test]
fn reverting_a_run_keeps_and_counts_the_values_a_person_changed_since() {
    for changed in 0..=4 {
        let mut d = Desk::new();
        let step = d.fill(&[&d.priority]);
        for name in ["Slow list", "Export breaks", "Typo"] {
            d.add(name);
        }
        d.save(vec![step.into()]).unwrap();
        let automation = d.automation.clone().unwrap();
        d.w.fill_empty_rows(&owner(), &automation).unwrap();
        for _ in 0..4 {
            d.answers(&[&[97, 3]]);
        }
        let actions = d.entries().remove(0).actions;
        let rows = d.w.rows(&d.table, &all()).unwrap().rows;
        for (at, row) in rows.iter().take(changed).enumerate() {
            d.row = row.id.clone();
            let chosen = if at == 0 { &d.high } else { &d.low };
            d.choose(&chosen.clone());
        }
        let reverted = d.w.revert(&owner(), &actions).unwrap();
        assert_eq!(reverted.left.cells, changed);
        assert!(reverted.went.is_empty(), "{:?}", reverted.went);
        for (at, row) in rows.iter().enumerate() {
            d.row = row.id.clone();
            let kept = match at {
                _ if at >= changed => Empty,
                0 => Select(d.high.clone()),
                _ => Select(d.low.clone()),
            };
            assert_eq!(d.choice(), kept);
            assert_eq!(d.mark(), None);
        }
    }
}

#[test]
fn history_offers_a_run_for_reverting_whenever_a_revert_takes_something_back() {
    let mut d = Desk::new();
    let points = d.points.clone();
    let set = Set {
        field: points.clone(),
        value: Number(8.0),
    };
    let button = d.button(vec![set.into(), d.fill(&[&d.priority]).into()]);
    d.press(&button);
    d.answers(&[&[97, 3]]);
    let answered = d.newest();
    let parts = d.entries().remove(0).actions;
    assert_eq!(parts.len(), 2);
    d.w.revert(&owner(), std::slice::from_ref(&answered))
        .unwrap();
    let undone = d.newest();
    d.choose(&d.low.clone());
    let row = d.row.clone();
    let mut waits = Vec::new();
    for _ in 0..2 {
        d.automation = None;
        d.save(vec![d.fill(&[&d.urgent]).into()]).unwrap();
        let other = d.automation.clone().unwrap();
        d.w.fill_empty_rows(&owner(), &other).unwrap();
        waits.push(d.newest());
    }
    d.add("Typo");
    d.press(&button);
    d.row = row;
    d.w.revert(&owner(), &[undone, waits.remove(0)]).unwrap();
    assert!(d.w.history(None, 1).unwrap()[0].changes.is_empty());

    let entries = d.entries();
    let run = entries.iter().find(|entry| entry.actions == parts).unwrap();
    assert!(run.revertable && !run.undone);
    d.w.revert(&owner(), &parts).unwrap();
    assert_eq!(d.cell(&points), Empty);
}

#[test]
fn the_history_of_a_page_shows_a_run_as_undone_once_nothing_of_it_is_left_there() {
    let mut d = Desk::new();
    let area = area(&mut d.w, "Log");
    let other = page(&mut d.w, &area, "Log");
    let log = table(&mut d.w, &other, "Log").0;
    let log_it = Step::AddRow {
        table: log,
        cells: Vec::new(),
    };
    d.save(vec![d.fill(&[&d.priority]).into(), log_it.into()])
        .unwrap();
    d.on();
    d.add("Slow list");
    let parts = |d: &mut Desk, page: &PageId| {
        let query = EntryQuery {
            page: Some(page.clone()),
            ..newest(1)
        };
        d.w.entries(&query).unwrap().entries.remove(0)
    };
    let waited = d.newest();
    d.answers(&[&[97, 3]]);
    let answered = d.newest();
    let whole = parts(&mut d, &other);
    assert_eq!(whole.actions, [waited.clone(), answered.clone()]);
    d.w.revert(&owner(), std::slice::from_ref(&answered))
        .unwrap();

    let query = EntryQuery {
        page: Some(other),
        ..newest(10)
    };
    let there = d.w.entries(&query).unwrap().entries;
    assert!(there[1].undone && !there[1].revertable);
    assert_eq!(there[1].actions, [answered]);
    let here = d.entries().remove(1);
    assert!(!here.undone);
    assert_eq!(here.actions, [waited]);
}

#[test]
fn an_older_run_is_taken_back_after_a_newer_one_of_the_same_automation() {
    let mut d = Desk::filling(|_| Vec::new());
    d.add("Slow list");
    let first = d.row.clone();
    d.answers(&[&[90, 10]]).outcome.unwrap();
    let actions = d.entries().remove(0).actions;
    d.add("Export breaks");
    let second = std::mem::replace(&mut d.row, first);
    d.answers(&[&[90, 10]]).outcome.unwrap();
    d.w.revert(&owner(), &actions).unwrap();
    assert_eq!(d.choice(), Empty);
    d.row = second;
    assert_eq!(d.choice(), Select(d.high.clone()));
}

#[test]
fn a_choice_is_taken_back_although_ai_was_asked_about_the_field_since() {
    let mut d = Desk::new();
    d.save(vec![d.fill(&[&d.priority]).into()]).unwrap();
    let automation = d.automation.clone().unwrap();
    let chosen = d.choose(&d.high.clone()).action;
    let cleared = d.set(&d.priority.clone(), Empty).action;
    d.w.fill_empty_rows(&owner(), &automation).unwrap();
    assert!(d.waits());
    d.w.revert(&owner(), &[cleared]).unwrap();
    assert_eq!(d.choice(), Select(d.high.clone()));
    assert_eq!(d.mark(), None);
    d.w.revert(&owner(), &[chosen]).unwrap();
    assert_eq!(d.choice(), Empty);
}

#[test]
fn a_row_brought_back_after_a_conversion_shows_the_same_after_a_restart() {
    let mut d = Desk::new();
    let urgent = d.urgent.clone();
    d.set(&urgent, Checkbox(true));
    let (block, row) = (d.table.clone(), d.row.clone());
    let removed = apply(&mut d.w, RemoveRow { block, row }).unwrap().action;
    d.convert(&urgent, Kind::Select);
    d.w.revert(&owner(), &[removed]).unwrap();
    d.convert(&urgent, Kind::Checkbox);
    let shown = d.cell(&urgent);
    d.w = Workspace::open(d.w.into_store()).unwrap();
    assert_eq!(d.cell(&urgent), shown);
}

#[test]
fn undoing_a_choice_brings_no_waiting_mark_back() {
    let mut d = Desk::filling(|_| Vec::new());
    d.add("Slow list");
    assert!(d.waits());
    d.choose(&d.high.clone());
    d.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(d.choice(), Empty);
    assert_eq!(d.mark(), None);
    assert!(d.w.asks().unwrap().is_empty());
}

#[test]
fn a_persons_value_beside_an_answer_comes_back_after_a_conversion_and_after_a_third_value() {
    for converted in [true, false] {
        for _ in 0..8 {
            let mut d = Desk::filling(|_| Vec::new());
            let third = option(&mut d.w, &d.table, &d.priority, "Later");
            d.add("Slow list");
            let low = d.low.clone();
            d.at_once(
                |there| drop(there.choose(&low)),
                |here| drop(here.answers(&[&[98, 1, 1]])),
            );
            assert_eq!(d.choice(), Select(low.clone()));
            let priority = d.priority.clone();
            let changed = if converted {
                d.convert(&priority, Kind::Text).action
            } else {
                d.choose(&third).action
            };
            d.w.revert(&owner(), &[changed]).unwrap();
            assert_eq!(d.cell(&priority), Select(low), "{converted}");
            assert_eq!(d.mark(), None);
        }
    }
}

#[test]
fn a_restored_page_neither_wakes_an_ended_run_nor_ends_a_waiting_one() {
    let mut d = Desk::filling(|_| Vec::new());
    d.add("Slow list");
    let waiting = d.newest();
    d.choose(&d.high.clone());
    d.w.next_work(true).unwrap();
    d.w.restore(&owner(), &d.page, &waiting).unwrap();
    assert_eq!(d.choice(), Empty);
    assert_eq!((d.mark(), d.w.asks().unwrap().len()), (None, 0));

    let mut d = Desk::new();
    d.save(vec![d.fill(&[&d.priority]).into()]).unwrap();
    d.set(&d.name.clone(), Text("Slow list".into()));
    let before = d.newest();
    let automation = d.automation.clone().unwrap();
    d.w.fill_empty_rows(&owner(), &automation).unwrap();
    d.set(&d.name.clone(), Text("Slow page".into()));
    let restored = d.w.restore(&owner(), &d.page, &before).unwrap();
    assert!(restored.changed.contains(&Changed::Asks));
    assert_eq!(d.cell(&d.name.clone()), Text("Slow list".into()));
    assert!(d.waits());
    assert_eq!(d.w.asks().unwrap().len(), 1);
}

#[test]
fn a_restored_page_leaves_one_value_where_two_were_chosen_at_once() {
    let mut d = Desk::waiting("Slow list");
    d.answers(&[&[99, 1]]);
    let (high, low, page) = (d.high.clone(), d.low.clone(), d.page.clone());
    let filled = d.newest();
    d.at_once(|there| there.choose(&low), |here| here.choose(&high));
    d.w.restore(&owner(), &page, &filled).unwrap();
    assert_eq!(d.choice(), Select(high));

    let mut d = Desk::waiting("Slow list");
    let (low, page, row) = (d.low.clone(), d.page.clone(), d.row.clone());
    let chosen = d.choose(&low).action;
    d.set(&d.priority.clone(), Empty);
    let automation = d.id();
    d.w.fill_empty_rows(&owner(), &automation).unwrap();
    let mut asks = d.w.asks().unwrap().into_iter();
    let id = asks.find(|waiting| waiting.row == row).unwrap().id;
    d.at_once(
        |there| there.choose(&low),
        |here| {
            let (question, _) = here.question(&id);
            here.w.answer(&id, question, &[answer(&[99, 1])]).unwrap();
        },
    );
    d.w.restore(&owner(), &page, &chosen).unwrap();
    assert_eq!((d.choice(), d.mark()), (Select(low), None));
}

#[test]
fn a_waiting_run_ends_when_it_is_reverted_with_a_step_that_no_longer_stands() {
    let mut d = Desk::new();
    let chosen = d.choose(&d.high.clone()).action;
    d.w.undo(&owner()).unwrap().unwrap();
    let undone = d.newest();
    d.choose(&d.low.clone());
    let mut runs = Vec::new();
    for _ in 0..2 {
        d.automation = None;
        d.save(vec![d.fill(&[&d.urgent]).into()]).unwrap();
        let automation = d.automation.clone().unwrap();
        d.w.fill_empty_rows(&owner(), &automation).unwrap();
        runs.push(d.newest());
    }
    let [first, second] = runs.try_into().unwrap();
    d.w.revert(&owner(), &[undone, first]).unwrap();
    assert_eq!(d.w.asks().unwrap().len(), 1);
    let nothing = d.w.revert(&owner(), std::slice::from_ref(&chosen));
    assert_eq!(nothing.unwrap_err(), Error::Conflict);
    d.w.revert(&owner(), &[chosen, second]).unwrap();
    assert!(d.w.asks().unwrap().is_empty());
    assert_eq!(d.choice(), Select(d.low.clone()));
}

#[test]
fn a_waiting_run_ends_whatever_happened_since_to_the_row_it_added() {
    for removed in [true, false] {
        let mut d = Desk::new();
        let log = table(&mut d.w, &d.page.clone(), "Log").0;
        let title = d.w.database(&log).unwrap().unwrap().fields[0].id.clone();
        let cells = vec![(title.clone(), CellInput::Trigger(d.name.clone()))];
        let table = log.clone();
        let log_it = Step::AddRow { table, cells };
        d.save(vec![log_it.into(), d.fill(&[&d.priority]).into()])
            .unwrap();
        d.on();
        d.add("Slow list");
        let run = d.newest();
        assert!(d.waits());
        let row = d.w.rows(&log, &all()).unwrap().rows[0].id.clone();
        if removed {
            let block = log.clone();
            apply(&mut d.w, RemoveRow { block, row }).unwrap();
        } else {
            set_cell(&mut d.w, &log, &row, &title, Text("Seen".into()));
        }
        let ended = d.w.revert(&owner(), &[run]).unwrap();
        assert_eq!(ended.left.cells, usize::from(!removed));
        let stays = d.w.rows(&log, &all()).unwrap().rows.len();
        assert_eq!(stays, usize::from(!removed));
        assert_eq!(d.mark(), None);
        assert!(d.w.asks().unwrap().is_empty());
    }
}

#[test]
fn a_value_that_the_revert_of_a_waiting_run_left_is_told_before_its_field_goes() {
    let mut d = Desk::new();
    let agent = scribe(&mut d.w, Template::CanManage);
    let log = table(&mut d.w, &d.page.clone(), "Log").0;
    let title = d.w.database(&log).unwrap().unwrap().fields[0].id.clone();
    let add = new_field(&log, "From", Kind::Text);
    let added = apply_as(&mut d.w, &agent, add).unwrap();
    let from = id_of!(Field, added.created.unwrap());
    let name = || CellInput::Trigger(d.name.clone());
    let cells = vec![(title.clone(), name()), (from.clone(), name())];
    let table = log.clone();
    let log_it = Step::AddRow { table, cells };
    d.save(vec![log_it.into(), d.fill(&[&d.priority]).into()])
        .unwrap();
    d.on();
    d.add("Slow list");
    let run = d.newest();
    let row = d.w.rows(&log, &all()).unwrap().rows[0].id.clone();
    set_cell(&mut d.w, &log, &row, &title, Text("Seen".into()));
    d.w.revert(&owner(), &[run]).unwrap();
    let left = d.w.rows(&log, &all()).unwrap().rows.remove(0);
    assert_eq!(left.cell(&from), Some(&Text("Slow list".into())));
    let went = d.w.revert(&owner(), &[added.action]).unwrap().went;
    assert!(went.iter().any(|went| went.by_others), "{went:?}");
}

#[test]
fn a_waiting_run_reverted_takes_back_what_nobody_changed_since() {
    let mut d = Desk::new();
    let (priority, points) = (d.priority.clone(), d.points.clone());
    let cells = vec![
        (priority, Select(d.high.clone())),
        (points.clone(), Number(1.0)),
    ];
    let tables = vec![TableChange {
        rows: vec![RowChange::of(d.row.clone(), cells)],
        ..TableChange::of(d.table.clone())
    }];
    let first = apply(&mut d.w, ChangeTables { tables }).unwrap().action;
    d.set(&points, Number(9.0));
    let run = d.new_run(&[&d.urgent.clone()]);
    d.w.revert(&owner(), &[run, first]).unwrap();
    assert_eq!(d.choice(), Empty);
}

#[test]
fn a_value_an_agent_writes_over_a_persons_choice_never_becomes_an_example() {
    let mut d = Desk::filling(|_| Vec::new());
    d.add("Slow list");
    let agent = scribe(&mut d.w, Template::CanManage);
    let (high, low) = (d.high.clone(), d.low.clone());
    d.at_once(
        |there| drop(there.choose(&low)),
        |here| drop(here.answers(&[&[99, 1]])),
    );
    assert_eq!(d.choice(), Select(low.clone()));
    d.at_once(
        |there| drop(there.choose(&low)),
        |here| {
            let mutation = SetCell {
                block: here.table.clone(),
                row: here.row.clone(),
                field: here.priority.clone(),
                value: Select(high.clone()),
            };
            apply_as(&mut here.w, &agent, mutation).unwrap();
        },
    );
    assert_eq!(d.choice(), Select(high));
    d.add("The next one");
    let (_, _, ask) = d.next();
    assert!(ask.examples.is_empty());
}

#[test]
fn a_step_is_not_taken_back_over_what_someone_wrote_since() {
    let mut d = Desk::new();
    let agent = scribe(&mut d.w, Template::CanManage);
    let (priority, high, low) = (d.priority.clone(), d.high.clone(), d.low.clone());
    d.choose(&high);
    let first = d.newest();
    let cleared = d.set(&priority, Empty).action;
    let row = d.row.clone();
    d.add("Slow list");
    d.row = row;
    let lowered = d.choose(&low).action;
    d.set(&priority, Empty);
    let reverted = d.w.revert(&owner(), &[cleared, lowered]);
    assert_eq!(reverted.err(), Some(Error::Conflict));
    assert_eq!(d.choice(), Empty);
    let again = cell_change(&d.table, &d.row, &priority, Select(high));
    apply_as(&mut d.w, &agent, again).unwrap();
    assert!(d.w.revert(&owner(), &[first]).is_err());
}

#[test]
fn a_step_that_only_moved_a_waiting_mark_changed_no_value() {
    let mut d = Desk::new();
    d.choose(&d.high.clone());
    let clear = Step::Set {
        field: d.priority.clone(),
        value: Empty,
    };
    let fill = d.fill(&[&d.priority]);
    let clears = d.button(vec![clear.into(), fill.clone().into()]);
    let fills = d.button(vec![fill.into()]);
    d.press(&clears);
    let cleared = d.newest();
    let low = d.low.clone();
    d.at_once(
        |there| drop(there.choose(&low)),
        |here| drop(here.press(&fills)),
    );
    let waited = d.newest();
    assert_ne!(cleared, waited);
    d.w.revert(&owner(), &[waited]).unwrap();
    let ended = d.newest();
    d.set(&d.priority.clone(), Empty);
    let reverted = d.w.revert(&owner(), &[cleared, ended]).unwrap();
    assert_eq!((d.choice(), reverted.left.cells), (Empty, 1));
}

#[test]
fn a_run_goes_on_waiting_when_steps_before_it_are_reverted() {
    let mut d = Desk::new();
    let chosen = d.choose(&d.high.clone()).action;
    d.set(&d.priority.clone(), Empty);
    let cleared = d.newest();
    let fills = d.button(vec![d.fill(&[&d.priority]).into()]);
    d.press(&fills);
    d.w.revert(&owner(), &[chosen, cleared]).unwrap();
    assert!(d.waits());
}

#[test]
fn a_waiting_row_that_cannot_be_read_is_shown_and_kept_until_the_person_decides() {
    for (again, declined) in [(true, false), (true, true), (false, true)] {
        let mut d = Desk::filling(|_| Vec::new());
        d.add("Slow list");
        let mut d = d.with_unreadable_run();
        let automation = d.automation.clone().unwrap();
        assert_eq!(d.w.next_work(true).unwrap(), Work::Idle);
        assert_eq!(d.w.rows_to_fill(&automation).unwrap(), 1);
        let (table, row) = (d.table.clone(), d.row.clone());
        let tried = d.w.test(&owner(), &automation).unwrap();
        let refused = tried.outcome.unwrap_err();
        assert!(refusal(&refused).contains("cannot read"), "{refused:?}");
        let shown = d.w.asks().unwrap();
        assert_eq!(shown.len(), 1);
        assert!(matches!(&shown[0].state, AskState::Failed(_)));
        assert_eq!((&shown[0].table, &shown[0].row), (&table, &row));
        assert_eq!(
            (&shown[0].title[..], &shown[0].name[..]),
            ("Slow list", "Triage")
        );
        let ids = [shown[0].id.clone()];
        let confirmed = if again { &ids[..] } else { &[] };
        d.w.confirm_asks(confirmed, if declined { &ids } else { &[] })
            .unwrap();
        if !declined {
            assert!(d.waits());
            d.answers(&[&[90, 10]]).outcome.unwrap();
            assert_eq!(d.choice(), Select(d.high.clone()));
        } else {
            assert_eq!(d.mark(), None);
        }
        assert!(d.w.asks().unwrap().is_empty());
    }
}

#[test]
fn retrying_an_unreadable_fill_respects_a_broken_condition() {
    let mut d = Desk::new();
    let added = apply(&mut d.w, new_field(&d.table, "Extra", Kind::Text)).unwrap();
    let extra = id_of!(Field, added.created.unwrap());
    let mut setup = d.setup(vec![d.fill(&[&d.priority]).into()]);
    setup.conditions.push(filter(&extra, Match::Empty));
    let automation = automate(&mut d.w, Box::new(setup));
    apply(&mut d.w, switch_on(&automation)).unwrap();
    d.add("Slow list");
    let mut d = d.with_unreadable_run();
    d.w.revert(&owner(), &[added.action]).unwrap();
    let refused = d.w.fill_empty_rows(&owner(), &automation).unwrap_err();
    assert_eq!(
        refusal(&refused),
        "its condition uses a field that was deleted"
    );
    d.confirm();
    assert!(d.w.asks().unwrap().is_empty());
    assert_eq!((d.mark(), d.choice()), (None, Empty));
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
fn a_field_two_automations_wait_to_fill_is_filled_once() {
    let mut d = Desk::new();
    let step = d.fill(&[&d.priority]);
    let mut asked = Vec::new();
    for _ in 0..2 {
        d.automation = None;
        d.save(vec![step.clone().into()]).unwrap();
        let automation = d.automation.clone().unwrap();
        assert_eq!(d.w.fill_empty_rows(&owner(), &automation).unwrap().0, 1);
    }
    for waiting in d.w.asks().unwrap() {
        match d.w.ask(&waiting.id).unwrap() {
            Asking::Ask(question, _) => asked.push((waiting.id, question)),
            other => panic!("a question, not {other:?}"),
        }
    }
    let [(first, one), (second, two)] = &asked[..] else {
        panic!("two questions")
    };
    d.w.answer(first, *one, &[answer(&[90, 10])]).unwrap();
    let late = d.w.answer(second, *two, &[answer(&[5, 95])]).unwrap();
    assert_eq!(late, None);
    ran(d.w.ask(second).unwrap()).outcome.unwrap();
    assert_eq!(d.choice(), Select(d.high.clone()));
    assert!(d.w.asks().unwrap().is_empty());
}

#[test]
fn a_row_is_not_marked_for_an_automation_that_changed_since_it_waited() {
    let mut d = Desk::new();
    let step = d.fill(&[&d.priority]);
    let mut automations = Vec::new();
    for _ in 0..2 {
        d.automation = None;
        d.save(vec![step.clone().into()]).unwrap();
        let automation = d.automation.clone().unwrap();
        d.w.fill_empty_rows(&owner(), &automation).unwrap();
        automations.push(automation);
    }
    d.automation = Some(automations[0].clone());
    d.change_fill(|fill| fill.instruction = "High for outages".into());
    let mut asks = d.w.asks().unwrap().into_iter();
    let later = asks.find(|waiting| waiting.automation == automations[1]);
    d.w.confirm_asks(&[], &[later.unwrap().id]).unwrap();
    assert_eq!(d.mark(), None);
}

#[test]
fn a_waiting_row_is_known_as_ones_own_however_the_rows_are_read() {
    let mut d = Desk::filling(|_| Vec::new());
    d.add("Slow list");
    let (block, row) = (d.table.clone(), d.row.clone());
    let twice = field(&mut d.w, &block, "Twice", Kind::Formula);
    let formula = formula_change(&block, &twice, &format!("{{{}}} * 2", d.points));
    apply(&mut d.w, formula).unwrap();
    let own = |row: &Row| {
        let mut states = row.marks.iter().map(|(_, mark)| &mark.state);
        states.any(|state| matches!(state, MarkState::Waits { here: true, .. }))
    };
    for limit in [usize::MAX, 10] {
        let query = RowQuery {
            limit,
            sorts: vec![sorted_by(&twice, false)],
            ..all()
        };
        let read = d.w.rows(&block, &query).unwrap().rows;
        let groups = d.w.groups(&block, &query, &twice).unwrap().groups;
        let grouped = groups.into_iter().flat_map(|group| group.rows);
        for rows in [read, grouped.collect()] {
            let found = rows.iter().find(|known| known.id == row).unwrap();
            assert!(own(found), "{limit}");
        }
    }
}

#[test]
fn what_waits_on_another_computer_stays_when_the_run_ends_here() {
    let mut d = Desk::waiting("Slow list");
    d.stored(Write::Keep {
        kind: KeptKind::Replica,
        id: String::new(),
        value: Some("another".into()),
    });
    d.w.set_computer(MAC);
    let table = d.table.clone();
    let elsewhere = [RowsWaiting {
        computer: MAC.into(),
        rows: 1,
    }];
    assert_eq!(d.w.rows_waiting(&table).unwrap(), elsewhere);
    let ids: Vec<_> = d.w.asks().unwrap().into_iter().map(|run| run.id).collect();
    d.w.confirm_asks(&[], &ids).unwrap();
    assert_eq!(d.w.rows_waiting(&table).unwrap(), elsewhere);
}

#[test]
fn liq_sets_many_waiting_rows_as_an_agent_in_one_step() {
    let mut d = Desk::filling(|_| Vec::new());
    let mut rows = Vec::new();
    for at in 0..200 {
        d.add(&format!("Ticket {at}"));
        rows.push(d.row.clone());
    }
    let agent = scribe(&mut d.w, Template::CanManage);
    let ids: Vec<_> = rows.iter().map(ToString::to_string).collect();
    let asked = serde_json::json!({
        "table": d.table.to_string(), "rows": ids, "set": ["Priority=High"],
    });
    let (_, changed) = d.w.cli(agent, "row set", asked).unwrap();
    assert!(changed.contains(&Changed::Asks));
    let set = d.w.history(None, 1).unwrap().remove(0).id;
    let Step::Fill(fill) = d.fill(&[&d.priority]) else {
        panic!("the step")
    };
    for row in [&rows[0], &rows[199]] {
        d.row = row.clone();
        assert_eq!(d.choice(), Select(d.high.clone()));
        assert_eq!(d.mark(), None);
        let sorted = d.w.trial_ask(&d.table, row, &fill).unwrap();
        assert_eq!(sorted, None, "no example a person sorted");
    }
    d.w.revert(&owner(), &[set]).unwrap();
    let shown = d.w.rows(&d.table, &all()).unwrap().rows;
    assert!(shown.iter().all(|row| row.cell(&d.priority).is_none()));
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
    for _ in 0..=whole.len() {
        let query = EntryQuery {
            before: paged.last().map(|entry| entry.cursor.clone()),
            ..newest(1)
        };
        let page = d.w.entries(&query).unwrap();
        paged.extend(page.entries);
        if !page.more {
            break;
        }
    }
    assert_eq!(paged, whole);
    assert_eq!(
        whole
            .iter()
            .filter(|entry| entry.title.contains("AI"))
            .count(),
        1
    );
}

#[test]
fn a_reverted_run_has_the_same_title_however_little_was_loaded() {
    let mut d = Desk::new();
    let step = d.fill(&[&d.priority]);
    d.add("One");
    d.add("Two");
    d.save(vec![step.into()]).unwrap();
    let automation = d.automation.clone().unwrap();
    d.w.fill_empty_rows(&owner(), &automation).unwrap();
    for percents in [[90, 10], [50, 50], [5, 95]] {
        d.answers(&[&percents]);
    }
    for at in 0..70 {
        d.set(&d.points.clone(), Number(f64::from(at)));
    }
    let filled = d
        .entries()
        .into_iter()
        .find(|entry| entry.actions.len() == 4);
    let filled = filled.unwrap();
    let title = "Filled in “Priority” in 2 of 3 rows with AI, 1 not sure";
    assert_eq!(filled.title, title);
    d.w.revert(&owner(), &filled.actions).unwrap();
    d.w.undo(&owner()).unwrap().unwrap();
    d.w.redo(&owner()).unwrap().unwrap();
    let whole = d.entries();
    for (at, begins) in ["Redo: Reverted: ", "Undo: Reverted: ", "Reverted: "]
        .into_iter()
        .enumerate()
    {
        assert_eq!(whole[at].title, format!("{begins}{title}"));
        let query = EntryQuery {
            before: at.checked_sub(1).map(|at| whole[at].cursor.clone()),
            ..newest(1)
        };
        let alone = d.w.entries(&query).unwrap().entries.remove(0);
        assert_eq!(alone.title, whole[at].title);
    }
}

#[test]
fn a_reverted_run_whose_record_was_left_behind_asks_nothing() {
    let mut d = Desk::filling(|_| Vec::new());
    d.add("Slow list");
    let (waiting, _, _) = d.next();
    let mut store = d.w.into_store();
    let (id, value) = store.kept_under(KeptKind::Run, "").unwrap().remove(0);
    d.w = Workspace::open(store).unwrap();
    let actions = d.entries().remove(0).actions;
    d.w.revert(&owner(), &actions).unwrap();
    let mut store = d.w.into_store();
    let left = Write::Keep {
        kind: KeptKind::Run,
        id,
        value: Some(value),
    };
    store.migrate(&[left]).unwrap();
    d.w = Workspace::open(store).unwrap();
    d.set(&d.name.clone(), Text("Slow list again".into()));
    if let Asking::Ask(..) = d.w.ask(&waiting).unwrap() {
        panic!("nothing is asked")
    }
    assert!(d.w.asks().unwrap().is_empty());
}

#[test]
fn a_waiting_row_survives_a_restart() {
    let mut d = Desk::filling(|_| Vec::new());
    d.add("Slow list");
    let (id, question, _) = d.next();
    d.w = Workspace::open(d.w.into_store()).unwrap();
    assert!(d.waits());
    let answered = d.w.answer(&id, question, &[answer(&[99, 1])]).unwrap();
    answered.unwrap().outcome.unwrap();
    assert_eq!(d.choice(), Select(d.high.clone()));
}

#[test]
fn a_field_the_role_may_not_read_never_reaches_the_model() {
    let mut d = Desk::new();
    let private = area(&mut d.w, "Private");
    let pay = table_in_area(&mut d.w, &private, "Pay");
    let amount = field(&mut d.w, &pay, "Amount", Kind::Number);
    let salary = field(&mut d.w, &d.table, "Salary", Kind::Formula);
    let formula = formula_change(&d.table, &salary, &format!("SUM({{{pay}.{amount}}})"));
    apply(&mut d.w, formula).unwrap();
    let step = d.fill(&[&d.priority]);
    d.save(vec![step.into()]).unwrap();
    d.change_fill(|fill| fill.read.push(salary.clone()));
    let here = grant(Target::Table(d.table.clone()), EDIT);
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
    let here = grant(Target::Table(d.table.clone()), READ);
    let edit = Grant {
        allows: EDIT,
        ..here.clone()
    };
    let role = role(&mut d.w, vec![edit], vec![]);
    apply(&mut d.w, role_change(&test, role.clone())).unwrap();
    d.w.test(&owner(), &test).unwrap().outcome.unwrap();
    let setup = RoleSetup {
        name: "Narrow".into(),
        grants: vec![here],
        sensitive: Vec::new(),
    };
    apply(&mut d.w, SetRole { role, setup }).unwrap();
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
    let request = |mutation: Mutation| request_by(&scribe, liquid_core::Origin::Cli, mutation);
    let automation = d.automation.clone().unwrap();
    let on = switch_on(&automation);
    assert_eq!(d.w.apply(request(on)), Err(Error::NotAllowed));
    let mut setup = d.w.automations().unwrap().remove(0).setup;
    setup.name = "Mine".into();
    let setup = Box::new(setup);
    d.w.apply(request(SetAutomation { automation, setup }))
        .unwrap();
    let proposed = d.w.proposals().unwrap().remove(0).description;
    assert!(
        proposed.contains("fill in “Priority” with AI (reads “Name”"),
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
    d.save(vec![d.fill(&[&d.priority]).into()]).unwrap();
    apply(&mut d.w, remove_field(&d.table, &d.priority)).unwrap();
    assert!(d.w.automations().unwrap()[0].setup.steps.is_empty());
}

#[test]
fn a_field_that_holds_several_values_is_never_filled() {
    let several = |d: &mut Desk, field: &FieldId| {
        apply(&mut d.w, several_change(&d.table, field, true)).unwrap();
    };
    let mut d = Desk::new();
    let labels = field(&mut d.w, &d.table, "Labels", Kind::Select);
    several(&mut d, &labels);
    let step = d.fill(&[&labels]);
    assert_eq!(d.save(vec![step.into()]), Err(Error::WrongKind));

    let mut d = Desk::filling(|_| Vec::new());
    d.add("Slow list");
    d.answers(&[&[97, 3]]);
    let filled = d.row.clone();
    d.add("Export breaks");
    d.confirm();
    let priority = d.priority.clone();
    several(&mut d, &priority);
    for waiting in d.w.asks().unwrap() {
        assert!(!matches!(d.w.ask(&waiting.id).unwrap(), Asking::Ask(..)));
    }
    assert_eq!(d.choice(), Empty);
    d.row = filled;
    let kept = Options(vec![d.high.clone()]);
    assert_eq!((d.choice(), d.mark()), (kept, None));
}

#[test]
fn an_agent_starts_only_while_conditions_on_fields_ai_did_not_fill_hold() {
    let mut d = Desk::new();
    let steps = vec![d.fill(&[&d.priority]).into(), d.if_high(d.assign())];
    let mut setup = d.setup(steps);
    setup.conditions = [&d.priority, &d.points]
        .map(|field| filter(field, Match::Empty))
        .to_vec();
    let setup = Box::new(setup);
    let automation = automate(&mut d.w, setup);
    d.automation = Some(automation);
    d.on();
    d.add("Nobody can sign in");
    d.answers(&[&[95, 5]]).outcome.unwrap();
    let start = d.w.starts().unwrap().remove(0).id;
    d.w.confirm_starts(std::slice::from_ref(&start), &[])
        .unwrap();
    assert_eq!(d.w.start_order(&start, None).unwrap().unwrap().stale, None);
    d.set(&d.points.clone(), Number(3.0));
    let stale = d.w.start_order(&start, None).unwrap().unwrap().stale;
    assert_eq!(
        stale.as_deref(),
        Some("the row no longer meets the conditions")
    );
}

#[test]
fn an_agent_starts_no_more_once_a_person_changed_what_ai_filled_in() {
    for confirms in [true, false] {
        let mut d = Desk::new();
        let mut setup = d.setup(vec![d.fill(&[&d.priority]).into(), d.assign().into()]);
        setup.conditions = vec![filter(&d.priority, Match::Empty)];
        let automation = automate(&mut d.w, Box::new(setup));
        d.automation = Some(automation);
        d.on();
        d.add("Nobody can sign in");
        d.answers(&[&[95, 5]]).outcome.unwrap();
        let start = d.w.starts().unwrap().remove(0).id;
        assert_eq!(d.w.start_order(&start, None).unwrap().unwrap().stale, None);
        d.choose(&if confirms { &d.high } else { &d.low }.clone());
        let stale = d.w.start_order(&start, None).unwrap().unwrap().stale;
        assert_eq!(
            stale.as_deref(),
            Some("the row no longer meets the conditions")
        );
    }
}

#[test]
fn an_agent_starts_only_after_the_answer_and_only_when_it_says_so() {
    for (percents, starts) in [([95, 5], 1), ([5, 95], 0)] {
        let mut d = Desk::new();
        let steps = vec![d.fill(&[&d.priority]).into(), d.if_high(d.assign())];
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
        let order = d.w.start_order(&start, None).unwrap().unwrap();
        assert_eq!(order.stale, None);
        assert!(order.message.contains("Priority: \"High\"") || order.message.contains("High"));
        assert!(d.w.send_start(&start, "t1", None).unwrap());
        d.w.accept_start(&start, None, None)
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
    let (id, question, _) = d.next();
    let mut store = d.w.into_store();
    store
        .migrate(&[Write::Replace {
            document: Document::Table(log),
            snapshot: AutoCommit::new().save(),
        }])
        .unwrap();
    d.w = Workspace::open(store).unwrap();
    d.w.set_computer(MAC);
    let ended = d.w.answer(&id, question, &[answer(&[99, 1])]).unwrap();
    let ended = ended.unwrap();
    assert!(ended.outcome.is_err());
    assert_eq!(d.choice(), Select(d.high.clone()));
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
fn a_step_over_the_rows_of_its_own_table_waits_for_what_its_conditions_read() {
    let mut d = Desk::filling(|d| {
        let marks = Step::ChangeRows(Box::new(ChangeRows {
            table: d.table.clone(),
            filters: vec![filter(&d.priority, Match::Is(Select(d.high.clone())))],
            cells: vec![(
                d.urgent.clone(),
                CellChange::Set(CellInput::Value(Checkbox(true))),
            )],
        }));
        vec![marks.into()]
    });
    let automation = d.automation.clone().unwrap();
    let plan = d.w.test_plan(&automation).unwrap();
    let waits = "depends on what AI fills in for “Priority”";
    assert_eq!(plan.steps[1].waits.as_deref(), Some(waits));
    d.add("Slow list");
    assert_eq!(d.cell(&d.urgent.clone()), Empty);
    d.answers(&[&[99, 1]]).outcome.unwrap();
    assert_eq!(d.cell(&d.urgent.clone()), Checkbox(true));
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
        assert_eq!(d.choice(), Select(d.low.clone()));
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
    let mut store = d.w.into_store();
    let mut held = store.remembered_under("").unwrap();
    held.extend(store.kept_under(KeptKind::Run, "").unwrap());
    for (key, value) in held {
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
    apply(&mut d.w, duplicate_table(&page, &d.table, "Copy")).unwrap();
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
        trial.add(&ask, &own, &[answer(&percents)]).unwrap();
        for wrong in [vec![], vec![answer(&[255, 5])], vec![answer(&[95, 95])]] {
            assert!(trial.add(&ask, &own, &wrong).is_err());
        }
    }
    assert_eq!(trial.rows, 4);
    assert_eq!(trial.counts.map(|count| count.limit), FillLimit::ALL);
    assert_eq!(trial.counts.map(|count| count.filled), [4, 3, 2]);
    assert_eq!(trial.counts.map(|count| count.wrong), [1, 1, 1]);
    d.add("By AI");
    let row = d.row.clone();
    assert!(d.w.trial_ask(&d.table, &row, &fill).unwrap().is_none());
    let unlike = Fill { like: 0, ..*fill };
    let asked = d.w.trial_ask(&d.table, &tried[0], &unlike).unwrap();
    assert!(asked.unwrap().0.examples.is_empty());
}

#[test]
fn a_moved_row_keeps_what_ai_filled_in_and_how_sure_it_was() {
    let mut d = Desk::filling(|_| Vec::new());
    let done = d.done();
    d.add("By AI");
    d.answers(&[&[10, 90]]);
    let mark = d.mark().unwrap();
    let made = d.move_over(&done, done.level(&d));

    let moved = done.row(&mut d);
    assert_eq!(moved.cell(&done.priority), Some(&Select(done.low.clone())));
    let [(field, carried)] = &moved.marks[..] else {
        panic!("one mark, not {:?}", moved.marks)
    };
    assert_eq!((field, &carried.id), (&done.priority, &mark.id));
    let low = Choice::Option(done.low.clone());
    assert_eq!(carried.state, MarkState::Filled(low));
    let chances = carried.chances.iter();
    let chances: Vec<_> = chances
        .map(|one| (one.choice.cell(), one.percent))
        .collect();
    let mut expected = vec![
        (Select(done.high.clone()), 10),
        (Select(done.low.clone()), 90),
    ];
    expected.sort_by_key(|(cell, _)| chances.iter().position(|(known, _)| known == cell));
    assert_eq!(chances, expected);

    done.back(&mut d, &made);
    assert_eq!(d.choice(), Select(d.low.clone()));
    assert_eq!(d.mark(), Some(mark));
    let before = d.shown();
    d.move_over(&done, done.level(&d));
    d.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(d.shown(), before);
}

#[test]
fn chances_of_options_that_become_one_are_added_up_when_the_row_moves() {
    let mut d = Desk::filling(|_| Vec::new());
    let done = d.done();
    let urgent = option(&mut d.w, &d.table, &d.priority, "Urgent");
    d.add("By AI");
    d.answers(&[&[60, 10, 30]]);
    let mut how = done.level(&d);
    if let FieldMove::Into { options, .. } = &mut how {
        options.push((urgent, done.high.clone()));
    }
    d.move_over(&done, how);
    let mark = done.row(&mut d).marks.remove(0).1;
    let mut chances: Vec<_> = (mark.chances.into_iter())
        .map(|one| (one.choice.cell() == Select(done.high.clone()), one.percent))
        .collect();
    chances.sort_unstable();
    assert_eq!(chances, [(false, 10), (true, 90)]);
}

#[test]
fn ais_value_never_becomes_a_persons_by_moving_the_row() {
    for as_text in [false, true] {
        let mut d = Desk::filling(|_| Vec::new());
        let done = d.done();
        let (field, how) = match as_text {
            true => (
                &done.notes,
                FieldMove::Into {
                    field: done.notes.clone(),
                    options: Vec::new(),
                },
            ),
            false => (&done.priority, done.level(&d)),
        };
        for (name, by_ai) in [("By AI", true), ("Mine", false)] {
            d.add(name);
            match by_ai {
                true => drop(d.answers(&[&[1, 99]])),
                false => drop(d.choose(&d.low.clone())),
            }
            d.move_over(&done, how.clone());
        }
        if as_text {
            apply(&mut d.w, kind_change(&done.table, field, Kind::Select)).unwrap();
        }
        assert_eq!(done.examples(&mut d, field), ["Mine"]);
    }
}

#[test]
fn a_run_that_waits_for_a_person_goes_on_once_and_ends_with_its_row() {
    let mut d = Desk::filling(|d| vec![d.if_high(notify("Now"))]);
    d.add("Hm");
    d.answers(&[&[55, 45]]);
    assert_eq!(d.choose(&d.high.clone()).ran[0].notices, ["Now"]);
    assert!(d.w.open_rows().unwrap().is_empty());
    assert!(d.choose(&d.low.clone()).ran.is_empty());

    let mut d = Desk::new();
    let done = d.done();
    let steps = vec![d.fill(&[&d.priority]).into(), d.if_high(notify("Now"))];
    let button = d.button(steps);
    d.press(&button);
    d.answers(&[&[55, 45]]);
    let made = d.move_over(&done, done.level(&d));
    while let Work::Ran(_) = d.w.next_work(true).unwrap() {}
    assert!(d.w.open_rows().unwrap().is_empty());
    done.back(&mut d, &made);
    assert!(d.choose(&d.high.clone()).ran.is_empty());
}
