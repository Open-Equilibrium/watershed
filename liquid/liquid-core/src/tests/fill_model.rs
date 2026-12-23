use std::collections::{HashMap, HashSet};

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ROOT, ReadDoc};
use serde_json::Value;

use super::{Flaky, apply, created, new_page};
use crate::local_model::{Answer, Ask};
use crate::{
    ActionId, Actor, AskState, Asking, Assign, Assignee, AutomationId, AutomationSetup,
    AutomationStep, BlockId, Cell, CellInput, Created, Document, EntryQuery, Error, FieldId,
    FieldKind, Fill, Filter, KeptKind, MAX_FAILURES, MarkState, Match, MemoryStore, ModelPick,
    Mutation, NewThread, OptionId, OutsideState, PageId, PersonId, Place, Row, RowId, RowQuery,
    StartState, Step, Store, Task, ThreadPermissions, Trigger, Unsure, Work, Workspace, Write,
};

const ROUNDS: u64 = 8;
const TURNS: usize = 150;
const LIKE: u8 = 3;

type Example = (String, Vec<Cell>);

struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((mixed ^ (mixed >> 31)) % sides as u64) as usize
    }

    fn pick<'a, T>(&mut self, from: &'a [T]) -> Option<&'a T> {
        (!from.is_empty()).then(|| &from[self.roll(from.len())])
    }
}

fn owner() -> Actor {
    Actor::Person(PersonId::new("benni"))
}

fn whole() -> RowQuery {
    RowQuery {
        sorts: Vec::new(),
        filters: Vec::new(),
        unit: crate::GroupUnit::default(),
        within: Vec::new(),
        start: 0,
        limit: 1_000,
        search: None,
        totals: Vec::new(),
    }
}

fn stored(store: &mut MemoryStore, document: &Document) -> AutoCommit {
    AutoCommit::load(&store.chunks(document).unwrap().concat()).unwrap()
}

fn answered(ask: &Ask) -> Vec<Answer> {
    let seed: usize = (ask.row.iter())
        .flat_map(|(_, text)| text.bytes())
        .chain(ask.instruction.bytes())
        .map(usize::from)
        .sum();
    let given = ask.questions.iter().enumerate().map(|(at, question)| {
        let sure = [95, 75, 50][(seed + at) % 3];
        let mut percents = vec![0; question.options.len()];
        percents[(seed / 3 + at) % 2] = sure;
        percents[(seed / 3 + at + 1) % 2] = 100 - sure;
        Answer {
            percents,
            unsure: None,
        }
    });
    given.collect()
}

type Key = (AutomationId, RowId);

#[derive(Clone, Debug, PartialEq)]
struct Going {
    id: String,
    first: String,
    question: u64,
    starts: bool,
    stored: Value,
}

struct Shop {
    w: Workspace<Flaky>,
    dice: Dice,
    page: PageId,
    table: BlockId,
    log: BlockId,
    title: FieldId,
    name: FieldId,
    sort: FieldId,
    done: FieldId,
    points: FieldId,
    options: [OptionId; 2],
    automations: Vec<AutomationId>,
    versions: HashMap<AutomationId, usize>,
    begun_under: HashMap<String, usize>,
    ids: HashMap<(String, RowId), String>,
    by_person: HashMap<(RowId, FieldId), Cell>,
    by_both: HashSet<(RowId, FieldId)>,
    spoiled: HashSet<RowId>,
    stopped: HashSet<String>,
    reverted: HashSet<String>,
    latest: HashMap<String, u64>,
    flying: Vec<(Task, Ask)>,
    other: Option<Workspace<MemoryStore>>,
    names: usize,
}

impl Shop {
    fn new(seed: u64) -> Self {
        let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
        w.set_computer("Work Mac");
        let (_, page) = new_page(&mut w);
        let table = Self::table(&mut w, &page, "Tickets");
        let log = Self::table(&mut w, &page, "Log");
        let first = |w: &mut Workspace<Flaky>, table: &BlockId| {
            w.database(table).unwrap().unwrap().fields[0].id.clone()
        };
        let (name, title) = (first(&mut w, &table), first(&mut w, &log));
        let mut add = |name: &str, kind| {
            let field = Mutation::AddField {
                block: table.clone(),
                place: Place::Last,
                name: name.into(),
                kind,
            };
            let Created::Field(field) = created(&mut w, field) else {
                panic!("a field")
            };
            field
        };
        let sort = add("Sort", FieldKind::Select);
        let done = add("Done", FieldKind::Checkbox);
        let points = add("Points", FieldKind::Number);
        let options = ["One", "Two"].map(|name| {
            let option = Mutation::AddOption {
                block: table.clone(),
                field: sort.clone(),
                name: name.into(),
                color: 0,
            };
            let Created::Option(option) = created(&mut w, option) else {
                panic!("an option")
            };
            option
        });
        let mut shop = Self {
            w,
            dice: Dice(seed),
            page,
            table,
            log,
            title,
            name,
            sort,
            done,
            points,
            options,
            automations: Vec::new(),
            versions: HashMap::new(),
            begun_under: HashMap::new(),
            ids: HashMap::new(),
            by_person: HashMap::new(),
            by_both: HashSet::new(),
            spoiled: HashSet::new(),
            stopped: HashSet::new(),
            reverted: HashSet::new(),
            latest: HashMap::new(),
            flying: Vec::new(),
            other: None,
            names: 0,
        };
        for at in 0..3 {
            let setup = Box::new(shop.setup(at, 0));
            let made = created(&mut shop.w, Mutation::CreateAutomation { setup });
            let Created::Automation(automation) = made else {
                panic!("an Automation")
            };
            shop.versions.insert(automation.clone(), 0);
            shop.automations.push(automation.clone());
            shop.switch(&automation, true).unwrap();
        }
        shop
    }

    fn table(w: &mut Workspace<Flaky>, page: &PageId, name: &str) -> BlockId {
        let block = Mutation::AddDatabaseBlock {
            id: None,
            page: page.clone(),
            after: None,
            name: name.into(),
            layout: crate::Layout::Table,
        };
        let Created::Block { block, .. } = created(w, block) else {
            panic!("a Table")
        };
        block
    }

    fn setup(&self, at: usize, version: usize) -> AutomationSetup {
        let fill = |fields: &[&FieldId]| -> AutomationStep {
            Step::Fill(Box::new(Fill {
                read: vec![self.name.clone()],
                fill: fields.iter().map(|field| (*field).clone()).collect(),
                instruction: format!("Automation {at}, version {version}"),
                like: LIKE,
                unsure: Unsure::Below60,
            }))
            .into()
        };
        let filter = |field: &FieldId, matches| Filter {
            field: field.clone(),
            matches,
        };
        let first = |act| AutomationStep {
            act,
            only_if: vec![filter(
                &self.sort,
                Match::Is(Cell::Select(self.options[0].clone())),
            )],
        };
        let assign = Step::Assign(Box::new(Assign {
            host: "desk".into(),
            host_name: "Work Mac".into(),
            to: Assignee::Thread(Box::new(NewThread {
                root: "/code".into(),
                project: "code".into(),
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
            task: "Fix it.".into(),
            field: None,
        }));
        let table = self.table.clone();
        let (trigger, conditions, steps) = match at {
            0 => (
                Trigger::RowAdded(table),
                vec![
                    filter(&self.sort, Match::Empty),
                    filter(&self.points, Match::IsNot(Cell::Number(9.))),
                ],
                vec![fill(&[&self.sort]), first(assign), fill(&[&self.done])],
            ),
            1 => (
                Trigger::FieldChanged(table, self.name.clone()),
                Vec::new(),
                vec![
                    fill(&[&self.sort, &self.done]),
                    first(Step::Set {
                        field: self.points.clone(),
                        value: Cell::Number(5.),
                    }),
                ],
            ),
            _ => (
                Trigger::FieldChanged(table, self.points.clone()),
                Vec::new(),
                vec![
                    fill(&[&self.done]),
                    Step::AddRow {
                        table: self.log.clone(),
                        cells: vec![(self.title.clone(), CellInput::Trigger(self.name.clone()))],
                    }
                    .into(),
                ],
            ),
        };
        AutomationSetup {
            name: format!("Automation {at}"),
            trigger: Some(trigger),
            conditions,
            steps,
            outside: false,
        }
    }

    fn switch(&mut self, automation: &AutomationId, on: bool) -> Result<(), Error> {
        let automation = automation.clone();
        match apply(&mut self.w, Mutation::SetAutomationOn { automation, on }) {
            Ok(_) | Err(Error::NoChange) => Ok(()),
            Err(error) => Err(error),
        }
    }

    fn rows(&mut self, table: &BlockId) -> Vec<Row> {
        self.w.rows(table, &whole()).unwrap().rows
    }

    fn values(&mut self) -> HashMap<(RowId, FieldId), Cell> {
        let table = self.table.clone();
        let sorted = [self.sort.clone(), self.done.clone()];
        let mut found = HashMap::new();
        for row in self.rows(&table) {
            for (field, cell) in row.cells {
                if sorted.contains(&field) && cell != Cell::Empty {
                    found.insert((row.id.clone(), field), cell);
                }
            }
        }
        found
    }

    fn going(&mut self) -> HashMap<Key, Vec<Going>> {
        let mut found: HashMap<Key, Vec<Going>> = HashMap::new();
        for kind in [KeptKind::Run, KeptKind::Start] {
            for (key, stored) in self.w.store.inner.kept_under(kind, "").unwrap() {
                let stored: Value = serde_json::from_str(&stored).unwrap();
                let text = |key: &str| stored[key].as_str().map(str::to_owned);
                let starts = kind == KeptKind::Start;
                let of = (text("automation").unwrap(), text("row").unwrap());
                if !starts {
                    let table = text("table").unwrap();
                    assert_eq!(key, format!("{table} {} {}", of.1, of.0));
                }
                let id = text(if starts { "waited" } else { "id" });
                let Some(id) = id.filter(|_| stored["state"] != "Canceled") else {
                    continue;
                };
                let going = Going {
                    id,
                    first: text(if starts { "run" } else { "first" }).unwrap(),
                    question: stored["question"].as_u64().unwrap(),
                    starts,
                    stored,
                };
                let of = (AutomationId::stored(&of.0), RowId::stored(&of.1));
                found.entry(of).or_default().push(going);
            }
        }
        found
    }

    fn running(&mut self, id: &str) -> Option<(Key, Going)> {
        let mut going = self.going().into_iter();
        going.find_map(|(key, runs)| {
            let run = runs.into_iter().find(|run| run.id == id && !run.starts)?;
            Some((key, run))
        })
    }

    fn holds(&mut self) {
        let going = self.going();
        for ((automation, row), runs) in &going {
            assert_eq!(runs.len(), 1, "one run for each Automation and row");
            let run = &runs[0];
            assert!(!self.stopped.contains(&run.id), "a stopped run is gone");
            let known = self
                .ids
                .entry((format!("{}{automation}", run.first), row.clone()));
            assert_eq!(*known.or_insert(run.id.clone()), run.id, "the id stays");
            let version = self.versions[automation];
            self.begun_under.entry(run.id.clone()).or_insert(version);
            let latest = self.latest.entry(run.id.clone()).or_default();
            assert!(run.question >= *latest, "a number is never used again");
            *latest = run.question;
        }
        let table = self.table.clone();
        let rows = self.rows(&table);
        for row in &rows {
            for (_, mark) in &row.marks {
                if matches!(mark.state, MarkState::Waits { .. }) {
                    let key = (mark.automation.clone(), row.id.clone());
                    assert!(going.contains_key(&key), "a waiting mark has a run");
                }
            }
            if row.outside.is_some_and(OutsideState::withheld) {
                assert!(row.cells.iter().all(|(field, _)| *field != self.name));
            }
        }
        let values = self.values();
        for (place, value) in &self.by_person {
            assert_eq!(values.get(place), Some(value), "a person's value stays");
        }
        let held = self.w.held_rows(&owner(), &table).unwrap();
        for row in &self.spoiled {
            let listed = held.iter().find(|held| held.row == *row);
            assert!(!listed.unwrap().readable, "an unreadable row is listed");
        }
        let log = self.log.clone();
        for row in self.rows(&log) {
            let copied = row
                .cells
                .iter()
                .any(|(_, cell)| matches!(cell, Cell::Text(text) if text.starts_with("outside")));
            assert_eq!(copied, row.outside.is_some(), "the origin travels along");
        }
    }

    fn name(&mut self, from: &str) -> String {
        self.names += 1;
        let poison = if self.dice.roll(8) == 0 {
            " poison"
        } else {
            ""
        };
        format!("{from} {}{poison}", self.names)
    }

    fn row(&mut self) -> Option<RowId> {
        let table = self.table.clone();
        let rows: Vec<RowId> = self.rows(&table).into_iter().map(|row| row.id).collect();
        self.dice.pick(&rows).cloned()
    }

    fn sorting(&mut self) -> (FieldId, Cell) {
        match self.dice.roll(6) {
            0 => (self.sort.clone(), Cell::Empty),
            1 => (self.done.clone(), Cell::Empty),
            2 | 3 => {
                let option = self.dice.roll(2);
                (
                    self.sort.clone(),
                    Cell::Select(self.options[option].clone()),
                )
            }
            roll => (self.done.clone(), Cell::Checkbox(roll == 4)),
        }
    }

    fn add(&mut self) -> Result<(), Error> {
        let cells = vec![(self.name.clone(), Cell::Text(self.name("ticket")))];
        let block = self.table.clone();
        let place = Place::Last;
        apply(
            &mut self.w,
            Mutation::AddRow {
                block,
                place,
                cells,
            },
        )
        .map(drop)
    }

    fn write(&mut self) -> Result<(), Error> {
        let Some(row) = self.row() else {
            return Ok(());
        };
        let table = self.table.clone();
        let rows = self.rows(&table);
        let known = rows.iter().find(|known| known.id == row).unwrap();
        let withheld = known.outside.is_some_and(OutsideState::withheld);
        let (field, value) = match self.dice.roll(4) {
            0 if !withheld => {
                let from = match known.outside {
                    Some(_) => "outside",
                    None => "ticket",
                };
                (self.name.clone(), Cell::Text(self.name(from)))
            }
            1 => {
                let points = [1., 9.][self.dice.roll(2)];
                (self.points.clone(), Cell::Number(points))
            }
            _ => self.sorting(),
        };
        let set = Mutation::SetCell {
            block: self.table.clone(),
            row: row.clone(),
            field: field.clone(),
            value: value.clone(),
        };
        match apply(&mut self.w, set) {
            Ok(_) | Err(Error::NoChange) => {}
            Err(error) => return Err(error),
        }
        if field == self.sort || field == self.done {
            self.by_both.remove(&(row.clone(), field.clone()));
            match value {
                Cell::Empty => self.by_person.remove(&(row, field)),
                value => self.by_person.insert((row, field), value),
            };
        }
        Ok(())
    }

    fn receive(&mut self) -> Result<(), Error> {
        let cells = [(self.name.clone(), Cell::Text(self.name("outside")))];
        let table = self.table.clone();
        let row = self.w.receive_row(&table, &cells)?;
        if self.dice.roll(3) == 0 {
            let document = Document::Table(table.clone());
            let mut doc = stored(&mut self.w.store.inner, &document);
            let mut at = ROOT;
            for key in ["blocks", table.as_str(), "rows", row.as_str()] {
                at = doc.get(&at, key)?.unwrap().1;
            }
            doc.put(&at, "held", "a later format")?;
            self.replace(document, doc)?;
            self.spoiled.insert(row);
        }
        Ok(())
    }

    fn judge(&mut self) -> Result<(), Error> {
        let table = self.table.clone();
        let held = self.w.held_rows(&owner(), &table)?;
        let Some(held) = self.dice.pick(&held).cloned() else {
            return Ok(());
        };
        let state = match self.dice.roll(3) {
            0 => OutsideState::Held,
            _ => OutsideState::LetThrough,
        };
        let set = Mutation::SetOutsideRow {
            block: table,
            row: held.row.clone(),
            state,
        };
        let judged = apply(&mut self.w, set);
        if !held.readable && !state.withheld() {
            assert!(judged.is_err(), "an unreadable row is not let through");
            return Ok(());
        }
        match judged {
            Ok(_) | Err(Error::NoChange) => Ok(()),
            Err(error) => Err(error),
        }
    }

    fn confirm(&mut self) -> Result<(), Error> {
        let asks = self.w.asks()?;
        let mut confirmed = Vec::new();
        for waiting in asks {
            if self.dice.roll(3) > 0 {
                confirmed.push(waiting.id);
            }
        }
        self.w.confirm_asks(&confirmed, &[]).map(drop)
    }

    fn stop(&mut self) -> Result<(), Error> {
        let mut ids: Vec<String> = (self.going().into_values().flatten())
            .map(|run| run.id)
            .collect();
        ids.sort();
        let Some(id) = self.dice.pick(&ids).cloned() else {
            return Ok(());
        };
        self.w.confirm_asks(&[], std::slice::from_ref(&id))?;
        self.stopped.insert(id);
        Ok(())
    }

    fn work(&mut self) -> Result<(), Error> {
        let ready = self.dice.roll(5) > 0;
        if let Work::Decide(task, ask) = self.w.next_work(ready)? {
            assert!(ready, "nothing is asked without a model");
            self.flying.push((task, ask));
        }
        Ok(())
    }

    fn sorted_by_person(&mut self, except: &RowId, fields: &[FieldId]) -> Vec<(bool, Example)> {
        let table = self.table.clone();
        let mut found = Vec::new();
        for row in self.rows(&table) {
            if row.id == *except || row.outside.is_some_and(OutsideState::withheld) {
                continue;
            }
            let place = |field: &FieldId| (row.id.clone(), field.clone());
            let own = fields
                .iter()
                .map(|field| self.by_person.get(&place(field)).cloned());
            let Some(own) = own.collect() else {
                continue;
            };
            let certain = !fields
                .iter()
                .any(|field| self.by_both.contains(&place(field)));
            found.push((certain, (self.named(&row), own)));
        }
        found
    }

    fn chosen(&self, row: &RowId, field: &FieldId) -> Option<&Cell> {
        let place = (row.clone(), field.clone());
        let own = self.by_person.get(&place);
        own.filter(|_| !self.by_both.contains(&place))
    }

    fn named(&self, row: &Row) -> String {
        match row.cell(&self.name) {
            Some(Cell::Text(text)) => text.clone(),
            _ => String::new(),
        }
    }

    fn cells_of(&self, ask: &Ask, chosen: impl Fn(usize) -> usize) -> Vec<(FieldId, Cell)> {
        let of = |(at, question): (usize, &crate::Question)| match question.field.as_str() {
            "Sort" => (
                self.sort.clone(),
                Cell::Select(self.options[chosen(at)].clone()),
            ),
            _ => (self.done.clone(), Cell::Checkbox(chosen(at) == 0)),
        };
        ask.questions.iter().enumerate().map(of).collect()
    }

    fn was_right_to_write(
        &mut self,
        id: &str,
        question: u64,
        ask: &Ask,
        run: &(Key, Going),
        before: &HashMap<(RowId, FieldId), Cell>,
    ) {
        let ((automation, row), going) = run;
        assert!(!self.stopped.contains(id), "nothing after Stop");
        assert!(
            !self.reverted.contains(&going.first),
            "nothing after a revert"
        );
        assert_eq!(self.latest.get(id), Some(&question), "the current question");
        assert_eq!(self.begun_under[id], self.versions[automation]);
        let at = self
            .automations
            .iter()
            .position(|known| known == automation);
        let approved = (at.unwrap(), self.versions[automation]);
        let instruction = format!("Automation {}, version {}", approved.0, approved.1);
        assert_eq!(ask.instruction, instruction, "the approved setup");
        let table = self.table.clone();
        let shown = self.rows(&table);
        let shown = shown.iter().find(|shown| shown.id == *row).unwrap();
        assert_eq!(ask.row[0].1, self.named(shown), "the current text");
        let answers = answered(ask);
        let best = |at: usize| usize::from(answers[at].percents[1] > answers[at].percents[0]);
        let expected = self.cells_of(ask, best);
        let after = self.values();
        for (at, (field, cell)) in expected.into_iter().enumerate() {
            let place = (row.clone(), field);
            assert_eq!(before.get(&place), None, "only an empty field is filled");
            let sure = answers[at].percents.iter().any(|percent| *percent >= 60);
            assert_eq!(after.get(&place), sure.then_some(&cell));
        }
    }

    fn resolve(&mut self) -> Result<(), Error> {
        if self.flying.is_empty() {
            return Ok(());
        }
        let at = self.dice.roll(self.flying.len());
        let (task, ask) = match self.dice.roll(4) {
            0 => self.flying[at].clone(),
            _ => self.flying.swap_remove(at),
        };
        let poison = ask.row.iter().any(|(_, text)| text.contains("poison"));
        let roll = if poison { 0 } else { self.dice.roll(6) };
        let before = self.values();
        let mut examples = Vec::new();
        let run = match &task {
            Task::Fill { id, .. } => self.running(id),
            Task::Check { .. } => None,
        };
        if let Some(((_, row), _)) = &run {
            let fields: Vec<_> = (self.cells_of(&ask, |_| 0).into_iter())
                .map(|(field, _)| field)
                .collect();
            examples = self.sorted_by_person(row, &fields);
        }
        let decided = match roll {
            0 => self.w.undecided(&task, "It stopped"),
            1 => {
                let mut wrong = answered(&ask);
                wrong[0].percents[0] = [101, 255][self.dice.roll(2)];
                self.w.decided(&task, &ask, &wrong)
            }
            _ => self.w.decided(&task, &ask, &answered(&ask)),
        };
        let after = self.values();
        let Task::Fill { id, question } = &task else {
            assert_eq!(before, after);
            return decided.map(drop);
        };
        if after != before {
            assert!(roll > 1, "only a usable answer fills a field");
            let shown: Vec<_> = (ask.examples.iter())
                .map(|example| {
                    let own = self.cells_of(&ask, |at| example.answers[at]);
                    let cells = own.into_iter().map(|(_, cell)| cell).collect();
                    (example.row[0].1.clone(), cells)
                })
                .collect();
            examples.retain(|(certain, example)| *certain || shown.contains(example));
            let most = examples.len().saturating_sub(usize::from(LIKE));
            let examples: Vec<_> = examples.drain(most..).map(|(_, example)| example).collect();
            assert_eq!(shown, examples, "examples are what a person sorted");
            self.was_right_to_write(id, *question, &ask, run.as_ref().unwrap(), &before);
        }
        if decided.is_err() && self.running(id).is_none() {
            assert!(run.is_none(), "interrupted storage keeps the question");
        }
        decided.map(drop)
    }

    fn change(&mut self) -> Result<(), Error> {
        let at = self.dice.roll(self.automations.len());
        let automation = self.automations[at].clone();
        if self.dice.roll(2) == 0 {
            let on = self.dice.roll(3) > 0;
            return self.switch(&automation, on);
        }
        let version = self.versions[&automation] + 1;
        let mut setup = self.setup(at, version);
        let known = self.w.automation(&automation)?.setup;
        for (step, known) in setup.steps.iter_mut().zip(known.steps) {
            if let (Step::Assign(step), Step::Assign(known)) = (&mut step.act, known.act) {
                step.field = known.field;
            }
        }
        let set = Mutation::SetAutomation {
            automation: automation.clone(),
            setup: Box::new(setup),
        };
        apply(&mut self.w, set)?;
        self.versions.insert(automation, version);
        Ok(())
    }

    fn once(&mut self) -> Result<(), Error> {
        let at = self.dice.roll(self.automations.len());
        let automation = self.automations[at].clone();
        let before = self.going();
        self.w.fill_empty_rows(&owner(), &automation)?;
        let after = self.going();
        for (key, run) in before {
            assert_eq!(after.get(&key), Some(&run), "a waiting run is not replaced");
        }
        Ok(())
    }

    fn start(&mut self) -> Result<(), Error> {
        let starts = self.w.starts()?;
        let Some(start) = self.dice.pick(&starts).cloned() else {
            return Ok(());
        };
        let ids = [start.id.clone()];
        match start.state {
            StartState::Asked if start.outside => {
                self.w.start_outside(&owner(), &start.id)?;
            }
            StartState::Asked => self.w.confirm_starts(&ids, &[])?,
            StartState::Ready => {
                let order = self.w.start_order(&start.id)?.unwrap();
                if order.stale.is_none() {
                    self.may_start(&start.row, &start.automation);
                    self.w.send_start(&start.id, &format!("t{}", self.names))?;
                } else {
                    self.w.cancel_start(&start.id)?;
                }
            }
            StartState::Sending if self.dice.roll(4) == 0 => {
                self.w.refuse_start(&start.id, "no")?;
            }
            StartState::Sending => {
                self.w.accept_start(&start.id, None)?;
            }
            StartState::Refused(_) => {
                self.w.retry_start(&start.id)?;
            }
            StartState::Canceled => {
                self.w.drop_start(&start.id)?;
            }
        }
        Ok(())
    }

    fn may_start(&mut self, row: &RowId, automation: &AutomationId) {
        let table = self.table.clone();
        let rows = self.rows(&table);
        let shown = rows.iter().find(|shown| shown.id == *row).unwrap();
        assert_ne!(shown.cell(&self.points), Some(&Cell::Number(9.)));
        let first = Cell::Select(self.options[0].clone());
        assert_eq!(shown.cell(&self.sort), Some(&first));
        let going = self.going();
        for run in &going[&(automation.clone(), row.clone())] {
            assert_eq!(self.begun_under[&run.id], self.versions[automation]);
        }
        assert!(self.w.automation(automation).unwrap().on);
    }

    fn restart(&mut self) {
        let store = self.w.replace_store(Flaky::default());
        self.w = Workspace::open(store).unwrap();
        self.w.set_computer("Work Mac");
    }

    fn replace(&mut self, document: Document, mut doc: AutoCommit) -> Result<(), Error> {
        let snapshot = doc.save();
        let write = Write::Replace { document, snapshot };
        self.w.store.inner.migrate(&[write])?;
        self.restart();
        Ok(())
    }

    fn sync(&mut self) -> Result<(), Error> {
        let Some(mut other) = self.other.take() else {
            let mut store = self.w.store.inner.clone();
            for kind in [KeptKind::Run, KeptKind::Start, KeptKind::Replica] {
                for (id, _) in store.kept_under(kind, "")? {
                    let value = None;
                    store.migrate(&[Write::Keep { kind, id, value }])?;
                }
            }
            self.other = Some(Workspace::open(store)?);
            return Ok(());
        };
        let table = self.table.clone();
        let mut theirs = HashMap::new();
        for _ in 0..2 {
            let rows = other.rows(&table, &whole())?.rows;
            let ids: Vec<RowId> = rows.into_iter().map(|row| row.id).collect();
            let (Some(row), (field, value)) = (self.dice.pick(&ids).cloned(), self.sorting())
            else {
                continue;
            };
            if value == Cell::Empty {
                continue;
            }
            let set = Mutation::SetCell {
                block: table.clone(),
                row: row.clone(),
                field: field.clone(),
                value: value.clone(),
            };
            match apply(&mut other, set) {
                Ok(_) => theirs.insert((row, field), value),
                Err(_) => continue,
            };
        }
        let known = self.values();
        for place in theirs.keys() {
            if known.contains_key(place) && !self.by_person.contains_key(place) {
                self.by_both.insert(place.clone());
            }
        }
        let document = Document::Table(table);
        let mut merged = stored(&mut self.w.store.inner, &document);
        merged.merge(&mut stored(&mut other.into_store(), &document))?;
        self.replace(document, merged)?;
        let values = self.values();
        for (place, value) in theirs {
            let now = values.get(&place).cloned();
            let ours = self.by_person.get(&place).cloned();
            assert!(now == Some(value) || (ours.is_some() && now == ours));
            self.by_person.insert(place, now.unwrap());
        }
        Ok(())
    }

    fn revert(&mut self) -> Result<(), Error> {
        let mut entries = self.w.entries(&asked(None, None, 20))?.entries;
        entries.retain(|entry| entry.revertable && matches!(entry.actor, Actor::Automation(_)));
        let Some(entry) = self.dice.pick(&entries).cloned() else {
            return Ok(());
        };
        match self.w.revert(&owner(), &entry.actions) {
            Ok(_) => {
                self.reverted.insert(entry.actions[0].to_string());
                Ok(())
            }
            Err(Error::Storage(text)) => Err(Error::Storage(text)),
            Err(_) => Ok(()),
        }
    }

    fn turn(&mut self) {
        let fails = self.dice.roll(6) == 0;
        if fails {
            match self.dice.roll(3) {
                0 => self.w.store.device_failing = true,
                left => self.w.store.writes_left = Some(left - 1),
            }
        }
        let before = self.values();
        let choice = self.dice.roll(24);
        let outcome = match choice {
            0..=2 => self.add(),
            3..=6 => self.write(),
            7 => self.receive(),
            8 => self.judge(),
            9 | 10 => self.confirm(),
            11 => self.stop(),
            12..=15 => self.work(),
            16..=18 => self.resolve(),
            19 => self.change(),
            20 => self.once(),
            21 | 22 => self.start(),
            _ => self.revert(),
        };
        self.w.store.device_failing = false;
        self.w.store.writes_left = None;
        match outcome {
            Ok(()) | Err(Error::Refused(_)) => {}
            Err(Error::Storage(_)) if fails => {}
            Err(error) => panic!("{choice}: {error:?}"),
        }
        if matches!(choice, 7..=15 | 19..=22) {
            assert_eq!(self.values(), before, "only an answer or a person writes");
        }
        self.holds();
        match self.dice.roll(12) {
            0 => self.restart(),
            1 => self.sync().unwrap(),
            _ => return,
        }
        self.holds();
    }

    fn settles(&mut self) {
        for automation in self.automations.clone() {
            self.switch(&automation, true).unwrap();
        }
        let mut failures: HashMap<String, u32> = HashMap::new();
        for left in (0..1_000).rev() {
            assert!(left > 0, "the work comes to an end");
            let new: Vec<_> = (self.w.asks().unwrap().into_iter())
                .filter(|waiting| waiting.state == AskState::Unconfirmed)
                .map(|waiting| waiting.id)
                .collect();
            self.w.confirm_asks(&new, &[]).unwrap();
            match self.w.next_work(true).unwrap() {
                Work::Idle => break,
                Work::Ran(_) => {}
                Work::Decide(task, ask) => {
                    let poison = ask.row.iter().any(|(_, text)| text.contains("poison"));
                    if poison {
                        let of = match &task {
                            Task::Check { row, .. } => row.to_string(),
                            Task::Fill { id, .. } => id.clone(),
                        };
                        let failed = failures.entry(of).or_default();
                        *failed += 1;
                        assert!(*failed <= MAX_FAILURES, "a failing row ends");
                        self.w.undecided(&task, "It stopped").unwrap();
                    } else {
                        self.w.decided(&task, &ask, &answered(&ask)).unwrap();
                    }
                }
            }
            self.holds();
        }
        let asks = self.w.asks().unwrap();
        for waiting in asks {
            assert_eq!(waiting.state, AskState::Failed("It stopped".into()));
            assert!(waiting.title.contains("poison"));
            assert_eq!(self.w.ask(&waiting.id).unwrap(), Asking::Gone);
        }
        let table = self.table.clone();
        let rows = self.rows(&table);
        for open in self.w.open_rows().unwrap() {
            assert!(rows.iter().any(|row| row.id == open.row));
            let settled = |field: &FieldId| self.chosen(&open.row, field).is_some();
            assert!(
                !open.needs.iter().any(settled),
                "only a person is waited for"
            );
        }
    }

    fn history_pages_are_whole(&mut self) {
        for page in [None, Some(self.page.clone())] {
            let whole = self.w.entries(&asked(page.clone(), None, 10_000));
            let whole = whole.unwrap().entries;
            let limit = 1 + self.dice.roll(7);
            let mut paged = Vec::new();
            let mut before = None;
            for _ in 0..=whole.len() {
                let query = asked(page.clone(), before, limit);
                let listed = self.w.entries(&query).unwrap();
                before = listed.entries.last().map(|entry| entry.cursor.clone());
                paged.extend(listed.entries);
                if !listed.more {
                    break;
                }
            }
            assert_eq!(paged.len(), whole.len());
            assert_eq!(paged, whole);
        }
    }
}

fn asked(page: Option<PageId>, before: Option<ActionId>, limit: usize) -> EntryQuery {
    EntryQuery {
        page,
        actor: None,
        origin: None,
        before,
        block: None,
        agents: false,
        to_review: false,
        limit,
    }
}

#[test]
fn a_revert_and_the_end_of_its_run_are_one_write() {
    let mut shop = Shop::new(1);
    shop.add().unwrap();
    let automation = shop.automations[1].clone();
    let waits = |shop: &mut Shop| {
        let table = shop.table.clone();
        let rows = shop.rows(&table);
        let mut marks = rows.iter().flat_map(|row| &row.marks);
        let going = shop.going().into_iter();
        let run = going.filter(|((of, _), _)| *of == automation);
        let run = run.map(|(_, runs)| runs[0].first.clone()).next();
        (run, marks.any(|(_, mark)| mark.automation == automation))
    };
    let (first, marked) = waits(&mut shop);
    assert!(marked);
    let first = first.unwrap();
    for writes in [0, 1] {
        shop.w.store.writes_left = Some(writes);
        let reverted = shop.w.revert(&owner(), &[ActionId::stored(&first)]);
        shop.w.store.writes_left = None;
        assert_eq!(reverted.is_ok(), writes == 1);
        let left = (writes == 0).then(|| first.clone());
        assert_eq!(waits(&mut shop), (left, writes == 0));
    }
}

#[test]
fn whatever_happens_a_waiting_run_keeps_its_rules() {
    for seed in 0..ROUNDS {
        println!("seed {seed}");
        let mut shop = Shop::new(seed);
        for _ in 0..TURNS {
            shop.turn();
        }
        shop.settles();
        shop.history_pages_are_whole();
    }
}
