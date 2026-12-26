use crate::common;

use automerge::AutoCommit;
use common::*;
use liquid_core::{
    ActionId, AgentsAnswer, AiMark, Answer, Applied, Ask, AskState, Asking, Assign, Assignee,
    AutomationId, AutomationSetup, AutomationStep, BlockId,
    Cell::{self, *},
    CellChange, CellFill, CellInput, CellRange, ChangeRows, Changed, Choice, Clipboard, Created,
    Document, Entry, EntryQuery, Error, FieldId, FieldKind as Kind, FieldMove, Fill, Filter, Grant,
    KeptKind, MAX_FAILURES, MarkState, Match, MemoryStore, ModelPick,
    Mutation::{self, *},
    NewThread, Operation, OptionId, Origin, PageId, Paste, PasteReport, PasteTarget, Pasted, Place,
    Purge, Ran, RangeRow, RangeTable, Region, Regroup, RoleSetup, Row, RowChange, RowId, RowQuery,
    RowsDeed, RowsEdit, RowsShown, RowsWaiting, Sort,
    Step::{self, Notify, Set},
    Store, TableChange, Target, Template, ThreadPermissions, Trial, Trigger, TypedCell, Unsure,
    Work, Write,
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
        let setup = Box::new(setup);
        let Created::Automation(automation) = created(&mut d.w, CreateAutomation { setup }) else {
            panic!("an Automation")
        };
        apply(
            &mut d.w,
            SetAutomationOn {
                automation,
                on: true,
            },
        )
        .unwrap();
        let added = AddRow {
            block: self.table.clone(),
            place: Place::Last,
            cells: vec![(title, Text("New".into()))],
        };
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
        let set = SetCell {
            block: self.table.clone(),
            row: self.row.clone(),
            field: field.clone(),
            value,
        };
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
        match self.w.paste_cells(owner(), Origin::Ui, &paste).unwrap() {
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

    fn at_once(&mut self, there: impl FnOnce(&mut Self), here: impl FnOnce(&mut Self)) {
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
        let convert = SetFieldKind {
            block: self.table.clone(),
            field: field.clone(),
            kind,
            several: false,
        };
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
        let Some(Created::Rows(made)) = apply(&mut self.w, moving).unwrap().created else {
            panic!("rows")
        };
        made[0].clone()
    }

    fn button(&mut self, steps: Vec<AutomationStep>) -> FieldId {
        let button = field(&mut self.w, &self.table, "Do it", Kind::Button);
        let mut setup = self.setup(steps);
        setup.trigger = Some(Trigger::Clicked(self.table.clone(), button.clone()));
        let setup = Box::new(setup);
        let Created::Automation(automation) = created(&mut self.w, CreateAutomation { setup })
        else {
            panic!("an Automation")
        };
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

    fn chosen_by(&mut self, agent: &liquid_core::Actor, option: &OptionId) {
        let mutation = SetCell {
            block: self.table.clone(),
            row: self.row.clone(),
            field: self.priority.clone(),
            value: Select(option.clone()),
        };
        let request = liquid_core::Request {
            actor: agent.clone(),
            origin: liquid_core::Origin::Cli,
            mutation,
        };
        self.w.apply(request).unwrap();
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
        self.w.entries(&everything(100)).unwrap().entries
    }

    fn assign(&self) -> Step {
        Step::Assign(Box::new(Assign {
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
                ask_access: false,
                together: false,
            })),
            task: format!("Fix it. Priority: {{{}}}", self.priority),
            field: None,
        }))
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

fn region() -> Region {
    Region {
        decimal: '.',
        group: ',',
        day_first: false,
        currency: "USD".into(),
        language: "en".into(),
        months: Vec::new(),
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
fn a_box_ai_left_unticked_is_cleared_and_an_open_one_takes_a_pasted_no() {
    let mut d = Desk::new();
    let urgent = d.urgent.clone();
    d.save(vec![d.fill(&[&urgent]).into()]).unwrap();
    d.on();
    d.add("Slow list");
    d.answers(&[&[1, 99]]).outcome.unwrap();
    assert_eq!(d.cell(&urgent), Checkbox(false));
    let range = d.range(&urgent, &[&d.row]);
    d.w.clear_cells(owner(), Origin::Ui, &range).unwrap();
    assert_eq!(d.cell(&urgent), Empty);
    assert!(d.shown().marks.is_empty());
    d.add("Slow page");
    d.answers(&[&[50, 50]]).outcome.unwrap();
    assert_eq!(d.shown().marks.len(), 1);
    d.paste(&urgent, "no");
    assert_eq!(d.cell(&urgent), Checkbox(false));
    assert!(d.shown().marks.is_empty());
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
        let request = liquid_core::Request {
            actor: if by_agent { agent } else { owner() },
            origin: Origin::Cli,
            mutation: ChangeTables { tables },
        };
        d.w.apply(request).unwrap();
        assert_eq!(d.is_persons(&priority), !by_agent);
        d.paste(&priority, "Low");
        assert!(d.is_persons(&priority));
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
    assert_eq!(d.cell(&d.priority.clone()), Select(d.high.clone()));
    assert_eq!(d.cell(&d.urgent.clone()), Checkbox(false));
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
        assert_eq!(d.cell(&d.priority.clone()), Empty);
        assert!(d.waits());
        asked = d.next();
        assert_eq!(asked.0, id);
        assert!(asked.1 > question && asked.2 != before);
        assert_eq!(d.w.answer(&id, question, &late).unwrap(), None);
        assert_eq!(d.cell(&d.priority.clone()), Empty);
    }
    assert_eq!(asked.2.row[0].1, "Nobody can sign in");
    assert_eq!(asked.2.examples[0].answers, [1]);
}

#[test]
fn a_changed_setup_ends_every_waiting_run_and_says_so_once() {
    for once in [false, true] {
        let mut d = Desk::new();
        let step = d.fill(&[&d.priority]);
        d.save(vec![step.into()]).unwrap();
        if once {
            d.add("Slow list");
            let automation = d.automation.clone().unwrap();
            d.w.fill_empty_rows(&owner(), &automation).unwrap();
        } else {
            d.on();
            d.add("Slow list");
            d.add("Slow page");
        }
        let (id, question, _) = d.next();
        d.change_fill(|fill| fill.instruction = "Low, always".into());
        let late = d.w.answer(&id, question, &[answer(&[0, 100])]).unwrap();
        assert_eq!(late, None);
        let states: Vec<_> = (d.w.asks().unwrap().into_iter())
            .map(|waiting| waiting.state)
            .collect();
        assert_eq!(states, [AskState::Due, AskState::Due]);
        let ended = ran(d.w.ask(&id).unwrap());
        let told = "“Triage” was changed while 2 rows waited for AI, so AI left them as they were";
        assert_eq!(refusal(&ended.outcome.unwrap_err()), told);
        assert!(d.w.asks().unwrap().is_empty());
        for row in d.w.rows(&d.table, &all()).unwrap().rows {
            d.row = row.id;
            assert_eq!(d.mark(), None);
            assert_eq!(d.cell(&d.priority.clone()), Empty);
        }
    }
}

#[test]
fn a_run_keeps_its_id_and_never_starts_twice_on_a_row() {
    let mut d = Desk::new();
    let steps = vec![
        d.fill(&[&d.priority]).into(),
        d.if_high(d.fill(&[&d.urgent])),
    ];
    let mut setup = d.setup(steps);
    setup.trigger = Some(Trigger::FieldChanged(d.table.clone(), d.name.clone()));
    let setup = Box::new(setup);
    let made = created(&mut d.w, CreateAutomation { setup });
    let Created::Automation(automation) = made else {
        panic!("an Automation")
    };
    d.automation = Some(automation.clone());
    d.on();
    d.set(&d.name.clone(), Text("One".into()));
    let (id, first, _) = d.next();
    let again = d.set(&d.name.clone(), Text("Two".into()));
    assert!(again.ran.is_empty());
    let test = d.w.test(&owner(), &automation).unwrap();
    let busy = "“Two” already waits for AI in this Automation";
    assert_eq!(refusal(&test.outcome.unwrap_err()), busy);
    d.answers(&[&[95, 5]]).outcome.unwrap();
    let (same, second, ask) = d.next();
    assert_eq!(same, id);
    assert!(second > first);
    assert_eq!(ask.questions[0].field, "Urgent");
    assert_eq!(d.w.fill_empty_rows(&owner(), &automation).unwrap().0, 0);
}

#[test]
fn a_row_that_fails_goes_behind_the_others_and_is_shown_as_failed_after_three_times() {
    assert_eq!(MAX_FAILURES, 3);
    let mut d = Desk::filling(|_| Vec::new());
    d.add("Broken");
    let broken = d.row.clone();
    d.add("Fine");
    for at in 1..=MAX_FAILURES {
        d.confirm();
        let asks = d.w.asks().unwrap();
        let waiting = asks.iter().find(|waiting| waiting.row == broken).unwrap();
        let Asking::Ask(question, _) = d.w.ask(&waiting.id).unwrap() else {
            panic!("a question")
        };
        assert!(d.w.unanswered(&waiting.id, question, "It stopped").unwrap());
        assert!(!d.w.unanswered(&waiting.id, question, "It stopped").unwrap());
        let late = [answer(&[99, 1])];
        assert_eq!(d.w.answer(&waiting.id, question, &late).unwrap(), None);
        let asks = d.w.asks().unwrap();
        assert_eq!((asks[0].title.as_str(), asks.len()), ("Fine", 2));
        let failed = asks[1].state == AskState::Failed("It stopped".into());
        assert_eq!(failed, at == MAX_FAILURES);
    }
    d.row = broken;
    let id = d.w.asks().unwrap().remove(1).id;
    assert_eq!(d.w.ask(&id).unwrap(), Asking::Gone);
    d.confirm();
    let again = d.w.asks().unwrap().remove(1);
    assert_eq!((again.id, again.state), (id, AskState::Ready));
    d.answers(&[&[99, 1]]).outcome.unwrap();
    d.answers(&[&[99, 1]]).outcome.unwrap();
    assert_eq!(d.cell(&d.priority.clone()), Select(d.high.clone()));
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
        (Unsure::FillAll, [34, 33], Some(33), true),
        (Unsure::Below60, [59, 41], None, false),
        (Unsure::Below60, [60, 40], None, true),
        (Unsure::Below90, [89, 11], None, false),
        (Unsure::Below90, [90, 10], None, true),
        (Unsure::Below60, [40, 0], Some(60), false),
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
        assert_eq!(d.cell(&d.priority.clone()) == Empty, !fills);
    }
}

#[test]
fn examples_are_rows_a_person_filled_in_and_never_ones_ai_did() {
    let mut d = Desk::filling(|_| Vec::new());
    d.choose(&d.high.clone());
    for at in 0..12 {
        d.add(&format!("Ticket {at}"));
        d.choose(&d.low.clone());
    }
    d.add("By AI");
    d.answers(&[&[1, 99]]);
    d.add("The new one");
    let (_, _, ask) = d.next();
    assert_eq!(ask.examples.len(), 10);
    assert_eq!(ask.examples[9].row[0].1, "Ticket 11");
    assert_eq!(ask.examples[9].answers, [1]);
    assert!(ask.examples.iter().all(|like| like.row[0].1 != "By AI"));
    d.answers(&[&[1, 99]]);
    d.change_fill(|fill| fill.like = 0);
    d.add("Another");
    let (_, _, ask) = d.next();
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
fn rows_of_one_press_wait_for_each_other_while_ai_still_fills_one() {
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
fn only_a_persons_value_settles_a_field_ai_left_open() {
    let mut d = Desk::filling(|d| vec![d.if_high(notify("Now"))]);
    d.add("Hm");
    d.answers(&[&[55, 45]]);
    let set = SetCell {
        block: d.table.clone(),
        row: d.row.clone(),
        field: d.priority.clone(),
        value: Select(d.high.clone()),
    };
    let request = liquid_core::Request {
        actor: scribe(&mut d.w, Template::CanManage),
        origin: liquid_core::Origin::Cli,
        mutation: set,
    };
    assert!(d.w.apply(request).unwrap().ran.is_empty());
    assert_eq!(d.w.open_rows().unwrap().len(), 1);
    assert_eq!(d.w.next_work(true).unwrap(), Work::Idle);
    let same = d.choose(&d.high.clone());
    assert_eq!(same.ran[0].notices, ["Now"]);
    assert!(d.w.open_rows().unwrap().is_empty());
}

#[test]
fn a_person_who_fills_a_waiting_row_lets_the_run_go_on_without_the_model() {
    for pasted in [false, true] {
        let mut d = Desk::filling(|d| vec![d.if_high(notify("Now"))]);
        d.add("Hm");
        let applied = match pasted {
            true => d.paste(&d.priority.clone(), "High").applied.unwrap(),
            false => d.choose(&d.high.clone()),
        };
        assert_eq!(applied.ran[0].notices, ["Now"]);
        assert!(d.w.asks().unwrap().is_empty());
    }
}

#[test]
fn a_value_set_in_many_rows_confirms_what_ai_wrote_in_each_of_them() {
    let mut d = Desk::filling(|d| vec![d.if_high(notify("Now"))]);
    let agent = scribe(&mut d.w, Template::CanManage);
    let high = d.high.clone();
    let mut rows = Vec::new();
    for sure in [97, 97, 55] {
        d.add("Hm");
        d.answers(&[&[sure, 100 - sure]]);
        if d.cell(&d.priority.clone()) == Empty {
            d.chosen_by(&agent, &high);
        }
        rows.push(d.row.clone());
    }
    d.row = rows[1].clone();
    d.choose(&high);
    assert_eq!(d.w.open_rows().unwrap().len(), 1);
    let applied = d.set_in_rows(&rows, Select(high.clone()));
    assert_eq!(applied.ran.len(), 1, "the run that waited goes on");
    assert_eq!(applied.ran[0].notices, ["Now"]);
    assert!(d.w.open_rows().unwrap().is_empty());
    for row in &rows {
        d.row = row.clone();
        assert!(d.is_persons(&d.priority.clone()));
        assert_eq!(d.cell(&d.priority.clone()), Select(high.clone()));
    }
    let titles: Vec<_> = d.entries().into_iter().map(|entry| entry.title).collect();
    let set = titles
        .iter()
        .find(|title| title.contains("Set “Priority” on"));
    assert!(set.unwrap().contains("on 2 rows"), "{titles:?}");
}

#[test]
fn clearing_many_rows_takes_the_wait_for_ai_away() {
    let mut d = Desk::filling(|d| vec![d.if_high(notify("Now"))]);
    let mut rows = Vec::new();
    for name in ["One", "Two"] {
        d.add(name);
        assert!(d.waits());
        rows.push(d.row.clone());
    }
    d.add("Three");
    d.set_in_rows(&rows, Empty);
    assert!(d.waits(), "the row that was not picked still waits");
    for row in rows {
        d.row = row;
        assert_eq!(d.mark(), None);
    }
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
        for (at, row) in rows.iter().enumerate() {
            d.row = row.id.clone();
            let kept = match at {
                _ if at >= changed => Empty,
                0 => Select(d.high.clone()),
                _ => Select(d.low.clone()),
            };
            assert_eq!(d.cell(&d.priority.clone()), kept);
            assert_eq!(d.mark(), None);
        }
    }
}

#[test]
fn reverting_a_run_counts_the_values_in_rows_that_moved_away() {
    for moved in 1..=2 {
        let mut d = Desk::new();
        let done = d.done();
        d.add("Slow list");
        d.save(vec![d.fill(&[&d.priority]).into()]).unwrap();
        let automation = d.automation.clone().unwrap();
        d.w.fill_empty_rows(&owner(), &automation).unwrap();
        for _ in 0..2 {
            d.answers(&[&[97, 3]]);
        }
        let actions = d.entries().remove(0).actions;
        let rows = d.w.rows(&d.table, &all()).unwrap().rows;
        for row in &rows[..moved] {
            d.row = row.id.clone();
            d.move_over(&done, done.level(&d));
        }
        let reverted = d.w.revert(&owner(), &actions);
        assert_eq!(reverted.unwrap().left.cells, moved);
        for row in d.w.rows(&d.table, &all()).unwrap().rows {
            assert_eq!(row.cell(&d.priority), None);
        }
        let stays = done.row(&mut d);
        assert_eq!(stays.cell(&done.priority), Some(&Select(done.high.clone())));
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
            ..everything(1)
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
        ..everything(10)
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
    assert_eq!(d.cell(&d.priority.clone()), Empty);
    d.row = second;
    assert_eq!(d.cell(&d.priority.clone()), Select(d.high.clone()));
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
    assert_eq!(d.cell(&d.priority.clone()), Select(d.high.clone()));
    assert_eq!(d.mark(), None);
    d.w.revert(&owner(), &[chosen]).unwrap();
    assert_eq!(d.cell(&d.priority.clone()), Empty);
}

#[test]
fn a_revert_never_changes_whose_value_a_field_holds() {
    let (agent, person) = (true, false);
    let (high, low) = (true, false);
    let cases = [
        (
            vec![(agent, low), (agent, high), (person, low)],
            1,
            (person, low),
        ),
        (vec![(agent, high), (person, high)], 0, (person, high)),
        (vec![(agent, high), (agent, low)], 0, (agent, low)),
        (
            vec![(person, low), (agent, high), (agent, low)],
            1,
            (agent, low),
        ),
        (vec![(person, high), (agent, low)], 1, (person, high)),
        (vec![(agent, high), (person, low)], 1, (agent, high)),
    ];
    for (steps, reverted, (writer, value)) in cases {
        let mut d = Desk::new();
        let scribe = scribe(&mut d.w, Template::CanManage);
        let Step::Fill(fill) = d.fill(&[&d.priority]) else {
            panic!("the step")
        };
        let (is_high, is_low) = (d.high.clone(), d.low.clone());
        let option = |high| Select(if high { &is_high } else { &is_low }.clone());
        let mut actions = Vec::new();
        for (by_agent, value) in &steps {
            let request = liquid_core::Request {
                actor: if *by_agent { scribe.clone() } else { owner() },
                origin: liquid_core::Origin::Cli,
                mutation: SetCell {
                    block: d.table.clone(),
                    row: d.row.clone(),
                    field: d.priority.clone(),
                    value: option(*value),
                },
            };
            actions.push(d.w.apply(request).unwrap().action);
        }
        drop(d.w.revert(&owner(), &[actions[reverted].clone()]));
        assert_eq!(d.cell(&d.priority.clone()), option(value), "{steps:?}");
        let sorted = d.w.trial_ask(&d.table, &d.row, &fill).unwrap().is_some();
        assert_eq!(sorted, writer == person, "{steps:?}");
    }
}

#[test]
fn a_converted_field_still_knows_whose_value_it_holds() {
    let ways = [
        (true, vec![Kind::Select]),
        (true, vec![Kind::Select, Kind::Checkbox]),
        (true, vec![Kind::Text, Kind::Checkbox]),
        (false, vec![Kind::Text, Kind::Select]),
    ];
    for by_agent in [true, false] {
        for (checkbox, kinds) in &ways {
            let mut d = Desk::new();
            let scribe = scribe(&mut d.w, Template::CanManage);
            let (field, value) = match checkbox {
                true => (d.urgent.clone(), Checkbox(true)),
                false => (d.priority.clone(), Select(d.high.clone())),
            };
            let request = liquid_core::Request {
                actor: if by_agent { scribe } else { owner() },
                origin: liquid_core::Origin::Cli,
                mutation: SetCell {
                    block: d.table.clone(),
                    row: d.row.clone(),
                    field: field.clone(),
                    value,
                },
            };
            d.w.apply(request).unwrap();
            for kind in kinds {
                let convert = SetFieldKind {
                    block: d.table.clone(),
                    field: field.clone(),
                    kind: *kind,
                    several: false,
                };
                apply(&mut d.w, convert).unwrap();
            }
            assert_ne!(d.cell(&field), Empty, "{kinds:?}");
            let Step::Fill(fill) = d.fill(&[&field]) else {
                panic!("the step")
            };
            let sorted = d.w.trial_ask(&d.table, &d.row, &fill).unwrap().is_some();
            assert_eq!(sorted, !by_agent, "{kinds:?}");
        }
    }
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
    assert_eq!(d.cell(&d.priority.clone()), Empty);
    assert_eq!(d.mark(), None);
    assert!(d.w.asks().unwrap().is_empty());
}

#[test]
fn what_is_undone_after_a_restart_brings_no_waiting_mark_back() {
    for removes in [true, false] {
        let mut d = Desk::filling(|_| Vec::new());
        d.add("Slow list");
        assert!(d.waits());
        if removes {
            let (block, row) = (d.table.clone(), d.row.clone());
            apply(&mut d.w, RemoveRow { block, row }).unwrap();
        } else {
            d.choose(&d.high.clone());
        }
        while let Work::Ran(ran) = d.w.next_work(true).unwrap() {
            ran.outcome.unwrap();
        }
        d.w = Workspace::open(d.w.into_store()).unwrap();
        d.w.database(&d.table).unwrap();
        d.w.undo(&owner()).unwrap().unwrap();
        assert_eq!(d.cell(&d.priority.clone()), Empty);
        assert_eq!(d.mark(), None);
        assert!(d.w.asks().unwrap().is_empty());
    }
}

#[test]
fn a_choice_over_an_answer_that_came_back_after_a_restart_stays_a_persons() {
    let mut d = Desk::filling(|_| Vec::new());
    d.add("Slow list");
    d.answers(&[&[99, 1]]).outcome.unwrap();
    d.choose(&d.low.clone());
    d.w = Workspace::open(d.w.into_store()).unwrap();
    assert_eq!(d.mark(), None);
    d.w.undo(&owner()).unwrap().unwrap();
    assert!(d.mark().is_some());
    let high = d.high.clone();
    d.choose(&high);
    d.w = Workspace::open(d.w.into_store()).unwrap();
    assert_eq!(
        (d.cell(&d.priority.clone()), d.mark()),
        (Select(high), None)
    );
}

#[test]
fn undoing_a_choice_made_while_another_computer_began_to_wait_leaves_no_waiting_mark() {
    let mut d = Desk::new();
    let high = d.high.clone();
    let waits_there = |d: &mut Desk| {
        d.save(vec![d.fill(&[&d.priority]).into()]).unwrap();
        let automation = d.automation.clone().unwrap();
        d.w.fill_empty_rows(&owner(), &automation).unwrap();
        assert!(matches!(d.mark().unwrap().state, MarkState::Waits { .. }));
    };
    d.at_once(waits_there, |d| drop(d.choose(&high)));
    assert_eq!(d.cell(&d.priority.clone()), Select(high));
    assert_eq!(d.mark(), None);
    d.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(d.cell(&d.priority.clone()), Empty);
    assert_eq!(d.mark(), None);
}

#[test]
fn a_reverted_run_puts_no_old_kind_of_value_into_a_converted_field() {
    let mut d = Desk::new();
    let urgent = d.urgent.clone();
    let clear = Set {
        field: urgent.clone(),
        value: Empty,
    };
    let button = d.button(vec![clear.into(), d.fill(&[&urgent]).into()]);
    d.set(&urgent, Checkbox(true));
    d.press(&button);
    assert_eq!(d.cell(&urgent), Empty);
    let run = d.newest();
    d.convert(&urgent, Kind::Select);
    let reverted = d.w.revert(&owner(), &[run]).unwrap();
    assert_eq!(reverted.left.cells, 1);
    assert_eq!(d.cell(&urgent), Empty);
    assert_eq!(d.shown().marks, []);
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
            assert_eq!(d.cell(&d.priority.clone()), Select(low.clone()));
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
fn an_answer_does_not_decide_which_of_two_persons_values_shows() {
    for _ in 0..12 {
        let mut d = Desk::filling(|_| Vec::new());
        let third = option(&mut d.w, &d.table, &d.priority, "Later");
        d.add("Slow list");
        let low = d.low.clone();
        d.at_once(
            |there| {
                there.at_once(
                    |one| drop(one.choose(&third)),
                    |other| drop(other.choose(&low)),
                );
                assert_eq!(there.cell(&there.priority.clone()), Select(low.clone()));
            },
            |here| drop(here.answers(&[&[98, 1, 1]])),
        );
        let priority = d.priority.clone();
        assert_eq!(d.cell(&priority), Select(low.clone()));
        d.choose(&third);
        d.w.undo(&owner()).unwrap().unwrap();
        assert_eq!(d.cell(&priority), Select(low));
    }
}

#[test]
fn a_row_that_comes_back_shows_the_same_of_two_values_chosen_at_once() {
    for by_ai in [true, false] {
        for _ in 0..8 {
            let mut d = Desk::filling(|_| Vec::new());
            d.set(&d.name.clone(), Text("Export".into()));
            let before = d.newest();
            d.add("Slow list");
            let (high, low) = (d.high.clone(), d.low.clone());
            d.at_once(
                |there| drop(there.choose(&low)),
                |here| match by_ai {
                    true => drop(here.answers(&[&[98, 2]])),
                    false => drop(here.choose(&high)),
                },
            );
            let shown = d.cell(&d.priority.clone());
            assert_eq!(shown, Select(if by_ai { low } else { high }));
            d.w.restore(&owner(), &d.page, &before).unwrap();
            d.w.undo(&owner()).unwrap().unwrap();
            assert_eq!(d.cell(&d.priority.clone()), shown);
        }
    }
}

#[test]
fn undo_takes_back_the_choice_between_two_values_chosen_at_once() {
    for _ in 0..8 {
        for high_here in [true, false] {
            let mut d = Desk::new();
            let (high, low) = (d.high.clone(), d.low.clone());
            let (here, there) = match high_here {
                true => (&high, &low),
                false => (&low, &high),
            };
            d.at_once(|d| drop(d.choose(there)), |d| drop(d.choose(here)));
            let before = d.cell(&d.priority.clone());
            assert_eq!(before, Select(high));
            let picked = d.choose(&low);
            d.w.undo(&owner()).unwrap().unwrap();
            assert_eq!(d.cell(&d.priority.clone()), before);
            let newest = d.w.history(None, 1).unwrap().remove(0);
            let Operation::Revert { reverted, .. } = newest.operation else {
                panic!("a revert")
            };
            assert_eq!(reverted, [picked.action]);
        }
    }
}

#[test]
fn a_revert_of_two_actions_shows_the_value_another_device_chose_at_once() {
    for _ in 0..8 {
        let mut d = Desk::new();
        let (high, low, points) = (d.high.clone(), d.low.clone(), d.points.clone());
        let first = d.set(&points, Number(1.0)).action;
        d.set(&points, Number(2.0));
        let mut here = None;
        d.at_once(
            |d| drop(d.choose(&low)),
            |d| here = Some(d.choose(&high).action),
        );
        assert_eq!(d.cell(&d.priority.clone()), Select(high));
        d.w.revert(&owner(), &[first, here.unwrap()]).unwrap();
        assert_eq!(d.cell(&d.priority.clone()), Select(low));
        assert_eq!(d.cell(&points), Number(2.0));
    }
}

#[test]
fn an_answer_that_was_cleared_since_can_still_be_reverted() {
    let mut d = Desk::filling(|_| Vec::new());
    d.add("Slow list");
    d.answers(&[&[90, 10]]).outcome.unwrap();
    let answered = d.newest();
    d.set(&d.priority.clone(), Empty);
    let reverted = d.w.revert(&owner(), &[answered]).unwrap();
    assert_eq!(reverted.left.cells, 0);
    assert_eq!(d.cell(&d.priority.clone()), Empty);
    assert_eq!(d.mark(), None);
}

#[test]
fn a_restored_page_neither_wakes_an_ended_run_nor_ends_a_waiting_one() {
    let mut d = Desk::filling(|_| Vec::new());
    d.add("Slow list");
    let waiting = d.newest();
    d.choose(&d.high.clone());
    d.w.next_work(true).unwrap();
    d.w.restore(&owner(), &d.page, &waiting).unwrap();
    assert_eq!(d.cell(&d.priority.clone()), Empty);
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
fn a_restored_page_shows_ais_value_again_although_two_people_chose_at_once() {
    let mut d = Desk::filling(|_| Vec::new());
    d.add("Slow list");
    d.answers(&[&[99, 1]]);
    let (high, low) = (d.high.clone(), d.low.clone());
    let (filled, page) = (d.newest(), d.page.clone());
    d.at_once(
        |there| drop(there.choose(&low)),
        |here| drop(here.choose(&high)),
    );
    d.w.restore(&owner(), &page, &filled).unwrap();
    assert_eq!(d.cell(&d.priority.clone()), Select(high.clone()));
    let state = d.mark().map(|mark| mark.state);
    assert_eq!(state, Some(MarkState::Filled(Choice::Option(high))));
}

#[test]
fn a_restored_page_keeps_a_persons_value_that_was_chosen_beside_ais_at_once() {
    let mut d = Desk::filling(|_| Vec::new());
    d.add("Slow list");
    let (low, page) = (d.low.clone(), d.page.clone());
    let chosen = d.choose(&low).action;
    d.set(&d.priority.clone(), Empty);
    let automation = d.automation.clone().unwrap();
    let row = d.row.clone();
    d.w.fill_empty_rows(&owner(), &automation).unwrap();
    d.confirm();
    let mut asks = d.w.asks().unwrap().into_iter();
    let id = asks.find(|waiting| waiting.row == row).unwrap().id;
    d.at_once(
        |there| drop(there.choose(&low)),
        |here| {
            let Asking::Ask(question, _) = here.w.ask(&id).unwrap() else {
                panic!("a question")
            };
            here.w.answer(&id, question, &[answer(&[99, 1])]).unwrap();
        },
    );
    assert_eq!(d.cell(&d.priority.clone()), Select(low.clone()));
    d.w.restore(&owner(), &page, &chosen).unwrap();
    assert_eq!(d.cell(&d.priority.clone()), Select(low));
    assert_eq!(d.mark(), None);
}

#[test]
fn restored_fields_stay_the_value_of_whoever_wrote_them() {
    for moved in [false, true] {
        for by_ai in [true, false] {
            let mut d = Desk::filling(|_| Vec::new());
            let done = d.done();
            d.add("Slow list");
            if by_ai {
                d.answers(&[&[10, 90]]);
            } else {
                let agent = scribe(&mut d.w, Template::CanManage);
                let request = liquid_core::Request {
                    actor: agent,
                    origin: liquid_core::Origin::Cli,
                    mutation: SetCell {
                        block: d.table.clone(),
                        row: d.row.clone(),
                        field: d.priority.clone(),
                        value: Select(d.low.clone()),
                    },
                };
                d.w.apply(request).unwrap();
            }
            let (mark, then) = (d.mark(), d.newest());
            assert_eq!(mark.is_some(), by_ai);
            let page = d.w.row_page(&d.table, &d.row).unwrap();
            d.choose(&d.high.clone());
            let (field, low) = match moved {
                true => (done.priority.clone(), done.low.clone()),
                false => (d.priority.clone(), d.low.clone()),
            };
            if moved {
                d.move_over(&done, done.level(&d));
            }
            d.w.restore_fields(&owner(), &page, &then).unwrap();
            if moved {
                let row = done.row(&mut d);
                assert_eq!(row.cell(&field), Some(&Select(low)));
                assert_eq!(row.marks.len(), usize::from(by_ai));
                assert!(done.examples(&mut d, &field).is_empty());
            } else {
                assert_eq!(d.cell(&field), Select(low));
                assert_eq!(d.mark(), mark);
                d.add("New");
                assert!(d.next().2.examples.is_empty());
            }
        }
    }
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
    assert_eq!(d.cell(&d.priority.clone()), Select(d.low.clone()));
}

#[test]
fn a_run_whose_mark_another_automation_replaced_ends_when_it_is_reverted() {
    let mut d = Desk::new();
    let mut runs = Vec::new();
    for _ in 0..2 {
        d.automation = None;
        d.save(vec![d.fill(&[&d.priority]).into()]).unwrap();
        let automation = d.automation.clone().unwrap();
        d.w.fill_empty_rows(&owner(), &automation).unwrap();
        runs.push(d.newest());
    }
    assert_eq!(d.w.asks().unwrap().len(), 2);
    d.set(&d.points.clone(), Number(3.0));
    let ended = d.w.revert(&owner(), &runs[..1]).unwrap();
    assert!(ended.changed.contains(&Changed::Asks));
    assert_eq!(d.w.asks().unwrap().len(), 1);
    assert!(d.waits());
    assert_eq!(d.mark().map(|mark| mark.automation), d.automation);
    d.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(d.cell(&d.points.clone()), Empty);
    assert!(d.waits());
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
    let add = AddField {
        block: log.clone(),
        place: Place::Last,
        name: "From".into(),
        kind: Kind::Text,
    };
    let request = liquid_core::Request {
        actor: agent,
        origin: liquid_core::Origin::Cli,
        mutation: add,
    };
    let added = d.w.apply(request).unwrap();
    let Some(Created::Field(from)) = added.created else {
        panic!("a field")
    };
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
    let told = d.w.work_reverted_with(&[added.action]).unwrap().unwrap();
    let by = liquid_core::Actor::Automation(d.automation.unwrap());
    let work = &told.work[0];
    assert_eq!((work.values, work.uses), (1, 1));
    assert_eq!(work.by, [by, owner()]);
}

#[test]
fn a_waiting_run_reverted_with_a_drag_takes_back_what_nobody_changed_since() {
    let mut d = Desk::new();
    d.add("Dragged");
    let dragged = d.row.clone();
    let drag = |d: &mut Desk, points, to: &OptionId| {
        let moved = MoveRow {
            block: d.table.clone(),
            row: dragged.clone(),
            place: Place::First,
            group: Some((d.points.clone(), Number(points))),
            from: None,
            sub: Some(Box::new(Regroup {
                field: d.priority.clone(),
                value: Select(to.clone()),
                from: None,
            })),
        };
        apply(&mut d.w, moved).unwrap().action
    };
    let high = d.high.clone();
    let first = drag(&mut d, 1.0, &high);
    let above = AddRow {
        block: d.table.clone(),
        place: Place::First,
        cells: Vec::new(),
    };
    apply(&mut d.w, above).unwrap();
    drag(&mut d, 9.0, &high);
    d.save(vec![d.fill(&[&d.priority]).into()]).unwrap();
    let automation = d.automation.clone().unwrap();
    d.w.fill_empty_rows(&owner(), &automation).unwrap();
    let run = d.newest();
    let reverted = d.w.revert(&owner(), &[run, first]).unwrap();
    assert!(d.w.asks().unwrap().is_empty());
    assert_eq!(d.mark(), None);
    d.row = dragged;
    assert_eq!(d.cell(&d.points.clone()), Number(9.0));
    assert_eq!(d.cell(&d.priority.clone()), Empty);
    assert_eq!(reverted.left.cells, 2);
}

#[test]
fn a_choice_between_two_values_wins_over_clearing_the_field_at_once() {
    for _ in 0..8 {
        let mut d = Desk::new();
        let (high, low) = (d.high.clone(), d.low.clone());
        d.at_once(|d| drop(d.choose(&low)), |d| drop(d.choose(&high)));
        let priority = d.priority.clone();
        d.at_once(|d| drop(d.set(&priority, Empty)), |d| drop(d.choose(&low)));
        assert_eq!(d.cell(&priority), Select(low));
    }
}

#[test]
fn a_pasted_choice_between_two_values_wins_over_clearing_the_field_at_once() {
    for _ in 0..8 {
        let mut d = Desk::new();
        let (high, low) = (d.high.clone(), d.low.clone());
        d.at_once(|d| drop(d.choose(&low)), |d| drop(d.choose(&high)));
        let priority = d.priority.clone();
        d.at_once(
            |d| drop(d.set(&priority, Empty)),
            |d| drop(d.paste(&priority, "Low")),
        );
        assert_eq!(d.cell(&priority), Select(low));
    }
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
    assert_eq!(d.cell(&d.priority.clone()), Select(low.clone()));
    d.at_once(
        |there| drop(there.choose(&low)),
        |here| {
            let mutation = SetCell {
                block: here.table.clone(),
                row: here.row.clone(),
                field: here.priority.clone(),
                value: Select(high.clone()),
            };
            let request = liquid_core::Request {
                actor: agent,
                origin: liquid_core::Origin::Cli,
                mutation,
            };
            here.w.apply(request).unwrap();
        },
    );
    assert_eq!(d.cell(&d.priority.clone()), Select(high));
    d.add("The next one");
    let (_, _, ask) = d.next();
    assert!(ask.examples.is_empty());
}

#[test]
fn a_choice_an_agent_made_again_since_stays_the_agents() {
    let mut d = Desk::new();
    let agent = scribe(&mut d.w, Template::CanManage);
    let (high, low) = (d.high.clone(), d.low.clone());
    d.choose(&high);
    let first = d.newest();
    d.choose(&low);
    let second = d.newest();
    d.chosen_by(&agent, &high);
    for (step, refused) in [(second, Error::NoChange), (first, Error::Conflict)] {
        assert_eq!(d.w.revert(&owner(), &[step]).err(), Some(refused));
        assert_eq!(d.cell(&d.priority.clone()), Select(high.clone()));
    }
}

#[test]
fn an_older_step_leaves_a_value_alone_that_a_newer_one_had_to_leave() {
    let mut d = Desk::new();
    let agent = scribe(&mut d.w, Template::CanManage);
    let (high, low) = (d.high.clone(), d.low.clone());
    let mut steps = Vec::new();
    for (theirs, mine) in [(&high, &low), (&low, &high)] {
        d.choose(mine);
        d.chosen_by(&agent, theirs);
        d.choose(mine);
        steps.push(d.newest());
    }
    d.choose(&low);
    assert_eq!(d.w.revert(&owner(), &steps).err(), Some(Error::Conflict));
}

#[test]
fn a_value_a_person_cleared_since_stays_empty_whatever_happened_between_the_steps() {
    for between in [false, true] {
        let mut d = Desk::new();
        let row = d.row.clone();
        let other = d.add("Typo").created;
        let Some(Created::Row(other)) = other else {
            panic!("a row")
        };
        let link = field(&mut d.w, &d.table, "Same as", Kind::Link);
        let target = SetFieldLink {
            block: d.table.clone(),
            field: link.clone(),
            table: Some(d.table.clone()),
        };
        apply(&mut d.w, target).unwrap();
        let single = SetFieldSeveral {
            block: d.table.clone(),
            field: link.clone(),
            several: false,
            rest: None,
        };
        apply(&mut d.w, single).unwrap();
        let links = |row: &RowId| Links(vec![row.clone()]);
        let (priority, high, low) = (d.priority.clone(), d.high.clone(), d.low.clone());
        for (field, first, second) in [
            (&priority, Select(high.clone()), Select(low.clone())),
            (&link, links(&row), links(&other)),
        ] {
            d.row = row.clone();
            d.set(field, first);
            let mut steps = Vec::new();
            for value in [Empty, second] {
                d.set(field, value);
                steps.push(d.newest());
                if between {
                    d.add("Slow list");
                    d.row = row.clone();
                }
            }
            d.set(field, Empty);
            let reverted = d.w.revert(&owner(), &steps);
            assert_eq!(reverted.err(), Some(Error::Conflict));
            assert_eq!(d.cell(field), Empty);
        }

        d.choose(&high);
        let clear = Step::Set {
            field: priority.clone(),
            value: Empty,
        };
        let button = d.button(vec![clear.into(), d.fill(&[&priority]).into()]);
        d.press(&button);
        if between {
            d.add("Slow list");
            d.row = row;
        }
        d.answers(&[&[3, 97]]);
        assert_eq!(d.cell(&priority), Select(low));
        let run = d.entries().remove(0).actions;
        assert_eq!(run.len(), 2);
        d.set(&priority, Empty);
        assert_eq!(d.w.revert(&owner(), &run).unwrap().left.cells, 1);
        assert_eq!(d.cell(&priority), Empty);
    }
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
    assert_eq!(d.cell(&d.priority.clone()), Select(d.high.clone()));
    assert_eq!(reverted.left.cells, 0);
}

#[test]
fn a_reverted_wait_asks_nothing_more() {
    let mut d = Desk::filling(|_| Vec::new());
    d.add("Slow list");
    let actions = d.entries().remove(0).actions;
    d.w.revert(&owner(), &actions).unwrap();
    assert!(d.w.asks().unwrap().is_empty());
}

#[test]
fn a_waiting_row_that_cannot_be_read_is_shown_and_kept_until_the_person_decides() {
    for (again, declined) in [(true, false), (true, true), (false, true)] {
        let mut d = Desk::filling(|_| Vec::new());
        d.add("Slow list");
        let mut store = d.w.into_store();
        let (id, _) = store.kept_under(KeptKind::Run, "").unwrap().remove(0);
        let unreadable = Write::Keep {
            kind: KeptKind::Run,
            id,
            value: Some("{}".into()),
        };
        store.migrate(&[unreadable]).unwrap();
        d.w = Workspace::open(store).unwrap();
        d.w.set_computer(MAC);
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
            assert_eq!(d.cell(&d.priority.clone()), Select(d.high.clone()));
        } else {
            assert_eq!(d.mark(), None);
        }
        assert!(d.w.asks().unwrap().is_empty());
    }
}

#[test]
fn what_ends_or_wakes_a_waiting_run_says_that_waiting_rows_changed() {
    let mut d = Desk::filling(|_| Vec::new());
    let automation = d.automation.clone().unwrap();
    let switch = |on| SetAutomationOn {
        automation: automation.clone(),
        on,
    };
    let changed = d.setup(vec![d.fill(&[&d.urgent]).into()]);
    let told = |applied: &Applied| applied.changed.contains(&Changed::Asks);
    assert!(!told(&apply(&mut d.w, switch(false)).unwrap()));
    apply(&mut d.w, switch(true)).unwrap();
    d.add("Slow list");
    let (block, row) = (d.table.clone(), d.row.clone());
    let elsewhere = d.w.rows(&block, &all()).unwrap().rows[0].id.clone();
    assert!(told(&apply(&mut d.w, switch(false)).unwrap()));
    assert!(told(&d.w.undo(&owner()).unwrap().unwrap()));
    let remove = |row| RemoveRow {
        block: block.clone(),
        row,
    };
    assert!(!told(&apply(&mut d.w, remove(elsewhere)).unwrap()));
    assert!(told(&apply(&mut d.w, remove(row)).unwrap()));
    assert!(told(&d.w.undo(&owner()).unwrap().unwrap()));
    let setup = Box::new(changed);
    let set = SetAutomation {
        automation: automation.clone(),
        setup,
    };
    assert!(told(&apply(&mut d.w, set).unwrap()));
    assert!(told(
        &apply(&mut d.w, RemoveAutomation { automation }).unwrap()
    ));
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
fn a_button_that_reaches_a_waiting_row_says_that_waiting_rows_changed() {
    let mut d = Desk::filling(|_| Vec::new());
    let high = Set {
        field: d.priority.clone(),
        value: Select(d.high.clone()),
    };
    let button = d.button(vec![high.into()]);
    d.add("Slow list");
    let ran = d.press(&button);
    assert!(ran.iter().any(|ran| ran.changed.contains(&Changed::Asks)));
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
    assert_eq!(d.cell(&d.priority.clone()), Select(d.high.clone()));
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
    let formula = SetFieldFormula {
        block: block.clone(),
        field: twice.clone(),
        formula: format!("{{{}}} * 2", d.points),
    };
    apply(&mut d.w, formula).unwrap();
    let own = |row: &Row| {
        let mut states = row.marks.iter().map(|(_, mark)| &mark.state);
        states.any(|state| matches!(state, MarkState::Waits { here: true, .. }))
    };
    for limit in [usize::MAX, 10] {
        let query = RowQuery {
            limit,
            sorts: vec![Sort {
                field: twice.clone(),
                descending: false,
            }],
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
fn reverting_two_runs_that_wait_for_one_field_leaves_no_waiting_mark() {
    for later_first in [false, true] {
        for wider_first in [None, Some(false), Some(true)] {
            let mut d = Desk::new();
            let mut actions = Vec::new();
            for first in [true, false] {
                d.automation = None;
                let step = match wider_first {
                    Some(wider) if wider == first => d.fill(&[&d.priority, &d.urgent]),
                    _ => d.fill(&[&d.priority]),
                };
                d.save(vec![step.into()]).unwrap();
                let automation = d.automation.clone().unwrap();
                d.w.fill_empty_rows(&owner(), &automation).unwrap();
                actions.extend(d.entries().remove(0).actions);
            }
            if later_first {
                actions.reverse();
            }
            d.w.revert(&owner(), &actions).unwrap();
            assert_eq!(d.shown().marks, [], "{later_first} {wider_first:?}");
            assert!(d.w.asks().unwrap().is_empty());
        }
    }
}

#[test]
fn a_run_that_ends_leaves_what_waits_on_another_computer() {
    let mut d = Desk::filling(|_| Vec::new());
    d.add("Slow list");
    let mut store = d.w.into_store();
    let replica = Write::Keep {
        kind: KeptKind::Replica,
        id: String::new(),
        value: Some("another".into()),
    };
    store.migrate(&[replica]).unwrap();
    d.w = Workspace::open(store).unwrap();
    let ids: Vec<_> = d.w.asks().unwrap().into_iter().map(|run| run.id).collect();
    d.w.confirm_asks(&[], &ids).unwrap();
    assert!(d.w.asks().unwrap().is_empty());
    let waiting = d.w.rows_waiting(&d.table.clone()).unwrap();
    assert_eq!(waiting.iter().map(|known| known.rows).sum::<usize>(), 1);
}

#[test]
fn a_row_waits_for_another_computer_by_its_replica_not_by_its_name() {
    let mut d = Desk::new();
    d.save(vec![d.fill(&[&d.priority, &d.urgent]).into()])
        .unwrap();
    d.on();
    for name in ["One", "Two", "Three"] {
        d.add(name);
    }
    let (table, row) = (d.table.clone(), d.row.clone());
    assert!(d.waits());
    assert_eq!(d.w.rows_waiting(&table).unwrap(), []);

    let store = std::mem::replace(&mut d.w, workspace()).into_store();
    let mut theirs = store.clone();
    for kind in [KeptKind::Run, KeptKind::Armed, KeptKind::Replica] {
        for (id, _) in theirs.kept_under(kind, "").unwrap() {
            let value = None;
            theirs.migrate(&[Write::Keep { kind, id, value }]).unwrap();
        }
    }
    for (store, elsewhere) in [(store, 0), (theirs, 3)] {
        d.w = Workspace::open(store).unwrap();
        d.w.set_computer(MAC);
        d.row = row.clone();
        assert_eq!(d.waits(), elsewhere == 0);
        let same_name = RowsWaiting {
            computer: MAC.into(),
            rows: elsewhere,
        };
        let expected = Vec::from_iter((elsewhere > 0).then_some(same_name));
        assert_eq!(d.w.rows_waiting(&table).unwrap(), expected);
        d.switch(false);
        d.on();
        d.add("Mine");
        assert!(d.waits());
        assert_eq!(d.w.rows_waiting(&table).unwrap(), expected);
    }
}

#[test]
fn a_card_waits_in_the_open_column_and_moves_once_ai_filled_it_in() {
    let mut d = Desk::filling(|_| Vec::new());
    d.add("Slow list");
    let (table, row) = (d.table.clone(), d.row.clone());
    let (priority, urgent) = (d.priority.clone(), d.urgent.clone());
    let set = SetCell {
        block: table.clone(),
        row: row.clone(),
        field: urgent.clone(),
        value: Checkbox(true),
    };
    apply(&mut d.w, set).unwrap();
    let column = |d: &mut Desk| {
        let query = RowQuery {
            within: vec![Filter {
                field: urgent.clone(),
                matches: Match::Is(Checkbox(true)),
            }],
            ..all()
        };
        let groups = d.w.groups(&table, &query, &priority).unwrap().groups;
        let holds = |group: &liquid_core::Group| group.rows.iter().any(|known| known.id == row);
        let mut found = groups.into_iter().filter(holds);
        let shown = found.next().unwrap();
        assert!(found.next().is_none(), "one column");
        (shown.value, shown.count)
    };
    assert_eq!(column(&mut d), (Empty, 1));
    d.answers(&[&[90, 10]]).outcome.unwrap();
    assert_eq!(column(&mut d), (Select(d.high.clone()), 1));
    let filled = d.entries().remove(0).actions;
    d.w.revert(&owner(), &filled).unwrap();
    assert_eq!(column(&mut d), (Empty, 1));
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
        assert_eq!(d.cell(&d.priority.clone()), Select(d.high.clone()));
        assert_eq!(d.mark(), None);
        let sorted = d.w.trial_ask(&d.table, row, &fill).unwrap();
        assert_eq!(sorted, None, "no example a person sorted");
    }
    d.w.revert(&owner(), &[set]).unwrap();
    let shown = d.w.rows(&d.table, &all()).unwrap().rows;
    assert!(shown.iter().all(|row| row.cell(&d.priority).is_none()));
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
    let (id, question, _) = d.next();
    d.w.confirm_asks(&[], std::slice::from_ref(&id)).unwrap();
    let late = d.w.answer(&id, question, &[answer(&[90, 10])]).unwrap();
    assert_eq!(late, None);
    assert_eq!(d.cell(&d.priority.clone()), Empty);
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
    for _ in 0..=whole.len() {
        let query = EntryQuery {
            before: paged.last().map(|entry| entry.cursor.clone()),
            ..everything(1)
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
            ..everything(1)
        };
        let alone = d.w.entries(&query).unwrap().entries.remove(0);
        assert_eq!(alone.title, whole[at].title);
    }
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
    assert_eq!(over.state, AskState::Due);
    d.w.ask(&over.id).unwrap();
    assert_eq!(d.mark(), None);
    assert!(d.w.asks().unwrap().is_empty());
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
    let edit = Grant {
        allows: EDIT,
        ..here.clone()
    };
    let role = role(&mut d.w, vec![edit], vec![]);
    let automation = test.clone();
    let chosen = SetAutomationRole {
        automation,
        role: role.clone(),
    };
    apply(&mut d.w, chosen).unwrap();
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
fn a_field_that_holds_several_values_is_never_filled() {
    let several = |d: &mut Desk, field: &FieldId| {
        let change = SetFieldSeveral {
            block: d.table.clone(),
            field: field.clone(),
            several: true,
            rest: None,
        };
        apply(&mut d.w, change).unwrap();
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
    assert_eq!(d.cell(&d.priority.clone()), Empty);
    d.row = filled;
    let kept = Options(vec![d.high.clone()]);
    assert_eq!((d.cell(&d.priority.clone()), d.mark()), (kept, None));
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
fn an_agent_starts_only_while_conditions_on_fields_ai_did_not_fill_hold() {
    let mut d = Desk::new();
    let steps = vec![d.fill(&[&d.priority]).into(), d.if_high(d.assign())];
    let mut setup = d.setup(steps);
    setup.conditions = [&d.priority, &d.points]
        .map(|field| Filter {
            field: field.clone(),
            matches: Match::Empty,
        })
        .to_vec();
    let setup = Box::new(setup);
    let made = created(&mut d.w, CreateAutomation { setup });
    let Created::Automation(automation) = made else {
        panic!("an Automation")
    };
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
        setup.conditions = vec![Filter {
            field: d.priority.clone(),
            matches: Match::Empty,
        }];
        let setup = Box::new(setup);
        let Created::Automation(automation) = created(&mut d.w, CreateAutomation { setup }) else {
            panic!("an Automation")
        };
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
fn a_step_over_the_rows_of_its_own_table_waits_for_what_its_conditions_read() {
    let mut d = Desk::filling(|d| {
        let marks = Step::ChangeRows(Box::new(ChangeRows {
            table: d.table.clone(),
            filters: vec![Filter {
                field: d.priority.clone(),
                matches: Match::Is(Select(d.high.clone())),
            }],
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
        assert_eq!(d.cell(&d.priority.clone()), Select(d.low.clone()));
        assert_eq!(d.mark(), None);
    }
}

#[test]
fn a_persons_value_settles_a_field_an_agent_set_at_once_on_another_computer() {
    for (agent_high, person_high, settled) in [
        (false, true, true),
        (true, false, false),
        (true, true, false),
    ] {
        let mut d = Desk::filling(|d| vec![d.if_high(notify("Now"))]);
        d.add("Hm");
        d.answers(&[&[55, 45]]);
        let agent = scribe(&mut d.w, Template::CanManage);
        let (high, low) = (d.high.clone(), d.low.clone());
        let option = |is_high| Select(if is_high { &high } else { &low }.clone());
        let store = d.w.into_store();
        let mut other = Workspace::open(store.clone()).unwrap();
        set_cell(
            &mut other,
            &d.table,
            &d.row,
            &d.priority,
            option(person_high),
        );
        d.w = Workspace::open(store).unwrap();
        let request = liquid_core::Request {
            actor: agent,
            origin: liquid_core::Origin::Cli,
            mutation: SetCell {
                block: d.table.clone(),
                row: d.row.clone(),
                field: d.priority.clone(),
                value: option(agent_high),
            },
        };
        d.w.apply(request).unwrap();
        let mut store = d.w.into_store();
        let mut both = table_doc(&mut store, &d.table);
        both.merge(&mut table_doc(&mut other.into_store(), &d.table))
            .unwrap();
        let write = Write::Replace {
            document: Document::Table(d.table.clone()),
            snapshot: both.save(),
        };
        store.migrate(&[write]).unwrap();
        d.w = Workspace::open(store).unwrap();
        d.w.set_computer(MAC);
        d.w.next_work(true).unwrap();
        assert_eq!(d.cell(&d.priority.clone()), Select(high.clone()));
        let open = d.w.open_rows().unwrap();
        assert_eq!(open.is_empty(), settled, "{agent_high} {person_high}");
        d.choose(&high);
        assert!(d.w.open_rows().unwrap().is_empty());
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
        trial.add(&ask, &own, &[answer(&percents)]).unwrap();
        for wrong in [vec![], vec![answer(&[255, 5])], vec![answer(&[95, 95])]] {
            assert!(trial.add(&ask, &own, &wrong).is_err());
        }
    }
    assert_eq!(trial.rows, 4);
    assert_eq!(trial.counts.map(|count| count.limit), Unsure::ALL);
    assert_eq!(trial.counts.map(|count| count.filled), [4, 3, 2]);
    assert_eq!(trial.counts.map(|count| count.wrong), [1, 1, 1]);
    d.add("By AI");
    let row = d.row.clone();
    assert!(d.w.trial_ask(&d.table, &row, &fill).unwrap().is_none());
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
    assert_eq!(d.cell(&d.priority.clone()), Select(d.low.clone()));
    assert_eq!(d.mark(), Some(mark));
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
            let convert = SetFieldKind {
                block: done.table.clone(),
                field: field.clone(),
                kind: Kind::Select,
                several: false,
            };
            apply(&mut d.w, convert).unwrap();
        }
        assert_eq!(done.examples(&mut d, field), ["Mine"]);
    }
}

#[test]
fn a_waiting_row_that_moves_ends_its_run_and_comes_back_without_the_mark() {
    for answered in [false, true] {
        let mut d = Desk::new();
        let done = d.done();
        let steps = vec![d.fill(&[&d.priority]).into(), d.if_high(notify("Now"))];
        let button = d.button(steps);
        d.press(&button);
        if answered {
            d.answers(&[&[55, 45]]);
        }
        assert!(d.mark().is_some());
        let made = d.move_over(&done, done.level(&d));
        assert!(done.row(&mut d).marks.is_empty());
        while let Work::Ran(ran) = d.w.next_work(true).unwrap() {
            assert!(ran.outcome.is_ok() && ran.notices.is_empty());
        }
        assert!(d.w.asks().unwrap().is_empty());
        assert!(d.w.open_rows().unwrap().is_empty());

        done.back(&mut d, &made);
        assert_eq!(d.mark(), None);
        assert!(d.choose(&d.high.clone()).ran.is_empty());
    }
}

#[test]
fn undo_brings_a_moved_row_back_with_ais_value() {
    let mut d = Desk::filling(|_| Vec::new());
    let done = d.done();
    d.add("By AI");
    d.answers(&[&[10, 90]]);
    let before = d.shown();
    d.move_over(&done, done.level(&d));
    d.w.undo(&owner()).unwrap();
    assert_eq!(d.shown(), before);
    assert!(d.w.rows(&done.table, &all()).unwrap().rows.is_empty());
}
