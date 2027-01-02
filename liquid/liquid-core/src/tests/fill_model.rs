use std::collections::{HashMap, HashSet};

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ROOT, ReadDoc};
use serde_json::Value;

use super::changes::{cell_change, filter, new_field, remove_row, request_by, several_change};
use super::commands::{agent, table_on};
use super::wander::Dice;
use super::{Flaky, apply, created, new_page, newest, row_query};
use crate::ai_mark::{AiMark, choices, mark_key};
use crate::local_model::{Answer, Ask};
use crate::proposal::Staged;
use crate::revision_undo::undone_by;
use crate::workspace::Written;
use crate::{
    Action, ActionId, Actor, Applied, AskState, Asking, Assign, Assignee, AutomationId,
    AutomationSetup, AutomationStep, BlockId, Cell, CellInput, Changed, Created, Document,
    EntryQuery, Error, FieldId, FieldKind, FieldMove, Fill, FillLimit, KeptKind, MAX_FAILURES,
    MarkState, Match, MemoryStore, ModelPick, Mutation, NewThread, Operation, OptionId, Origin,
    OutsideState, PageId, Permission, PersonId, Place, Regroup, Row, RowChange, RowId, RowQuery,
    StartFor, StartState, Step, Store, TableChange, Task, Template, ThreadPermissions, Trigger,
    ValueChange, Work, Workspace, Write,
};

const ROUNDS: u64 = 4;
const TURNS: usize = 150;
const LIKE: u8 = 3;

type Example = (String, Vec<Cell>);

fn owner() -> Actor {
    Actor::Person(PersonId::new("benni"))
}

fn whole() -> RowQuery {
    RowQuery {
        limit: 1_000,
        ..row_query()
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
type Spot = (RowId, FieldId, String);
type Known = HashMap<Spot, Held>;
type Diff = Vec<(Spot, Option<Held>, Option<Held>)>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum By {
    Person,
    Other,
}

#[derive(Clone, Debug, PartialEq)]
struct Held {
    cell: Cell,
    by: By,
    mark: Option<(String, Cell)>,
    again: usize,
}

impl Held {
    fn by(cell: Cell, by: By) -> Self {
        Self {
            cell,
            by,
            mark: None,
            again: 0,
        }
    }
}

fn diff(before: &Known, after: &Known) -> Diff {
    let spots: HashSet<&Spot> = before.keys().chain(after.keys()).collect();
    let changed = spots.into_iter().filter_map(|spot| {
        let (was, made) = (before.get(spot).cloned(), after.get(spot).cloned());
        (was != made).then(|| (spot.clone(), was, made))
    });
    changed.collect()
}

struct TakenBack {
    known: Known,
    restores: bool,
    nothing: bool,
    left: bool,
    rows_again: HashSet<RowId>,
    spots_again: HashSet<Spot>,
}

fn taken_back(
    known: &Known,
    rows: &HashSet<RowId>,
    converted: impl Fn(&FieldId, bool) -> bool,
    diffs: &[(bool, &Diff)],
) -> TakenBack {
    let mut taken = TakenBack {
        known: known.clone(),
        restores: false,
        nothing: true,
        left: false,
        rows_again: HashSet::new(),
        spots_again: HashSet::new(),
    };
    let mut first: HashMap<&Spot, &Option<Held>> = HashMap::new();
    let mut last: HashMap<&Spot, &Option<Held>> = HashMap::new();
    for (spot, was, made) in diffs.iter().flat_map(|(_, diff)| diff.iter()) {
        last.insert(spot, made);
        if let Some(was) = first.get(spot)
            && *was == made
        {
            taken.spots_again.insert(spot.clone());
        }
        first.entry(spot).or_insert(was);
    }
    let cell = |held: &Option<Held>| held.as_ref().map(|held| (held.cell.clone(), held.by));
    taken.nothing = first
        .iter()
        .all(|(spot, was)| cell(was) == cell(last[spot]));
    let changes = diffs.iter().rev().flat_map(|(as_words, diff)| {
        let changes = diff.iter();
        changes.map(|(spot, was, made)| (converted(&spot.1, *as_words), spot, was, made))
    });
    let (mut changed, mut stays) = (HashSet::new(), HashSet::new());
    for (converted, spot, was, made) in changes {
        let now = taken.known.get(spot);
        if converted || now != made.as_ref() {
            changed.insert(spot);
        }
        if now == was.as_ref() {
            stays.remove(spot);
        } else if !rows.contains(&spot.0) || changed.contains(spot) {
            stays.insert(spot);
        } else {
            taken.restores = true;
            match was {
                Some(was) => taken.known.insert(spot.clone(), was.clone()),
                None => taken.known.remove(spot),
            };
        }
    }
    taken.left = !stays.is_empty();
    taken
}

fn again_by(reverts: &[(ActionId, Vec<ActionId>)], id: &ActionId) -> HashSet<ActionId> {
    let of = |id: &ActionId| {
        let mut reverts = reverts.iter();
        reverts
            .find(|(by, _)| by == id)
            .map(|(_, reverted)| reverted)
    };
    let undone = of(id).into_iter().flatten().map(of);
    let undone: Option<Vec<_>> = undone.collect();
    match undone.filter(|undone| !undone.is_empty()) {
        Some(undone) => (undone.into_iter().flatten())
            .flat_map(|id| again_by(reverts, id))
            .collect(),
        None => HashSet::from([id.clone()]),
    }
}

struct Own {
    id: ActionId,
    ends: Vec<ActionId>,
    passed: Vec<ActionId>,
    counts: bool,
}

struct Gone {
    row: RowId,
    as_words: bool,
    conversions: usize,
}

struct Version {
    after: ActionId,
    known: Known,
    words: Option<[OptionId; 2]>,
}

struct Conversion {
    id: ActionId,
    field: FieldId,
    before: Known,
    after: Known,
}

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
    away: BlockId,
    title: FieldId,
    name: FieldId,
    sort: FieldId,
    done: FieldId,
    points: FieldId,
    labels: FieldId,
    clear: FieldId,
    first: FieldId,
    app: BlockId,
    hot: Option<RowId>,
    options: [OptionId; 2],
    words: Option<[OptionId; 2]>,
    tags: Vec<OptionId>,
    agent: Actor,
    automations: Vec<AutomationId>,
    versions: HashMap<AutomationId, usize>,
    begun_under: HashMap<String, usize>,
    ids: HashMap<(String, RowId), String>,
    known: Known,
    picked: HashSet<Spot>,
    clash: Option<Spot>,
    clashes: HashSet<Spot>,
    beneath: HashMap<Spot, Cell>,
    theirs: Vec<(Spot, Option<(Cell, By)>)>,
    ran_at_once: HashSet<(Spot, OptionId)>,
    veiled: HashSet<(RowId, FieldId)>,
    revived: HashSet<(RowId, FieldId)>,
    back: HashSet<RowId>,
    tried: HashMap<String, u32>,
    poisoned: HashSet<String>,
    drags: HashSet<ActionId>,
    turned: Vec<(FieldId, usize)>,
    written: Vec<(ActionId, bool, Diff)>,
    own: Vec<Own>,
    converted: Option<Conversion>,
    kinds: HashSet<ActionId>,
    conversions: usize,
    gone: HashMap<ActionId, Gone>,
    saved: Vec<Version>,
    restored: bool,
    heard: Vec<Changed>,
    spoiled: HashSet<RowId>,
    stopped: HashSet<String>,
    reverted: HashSet<String>,
    latest: HashMap<String, u64>,
    flying: Vec<(Task, Ask)>,
    other: Option<(Workspace<MemoryStore>, usize)>,
    names: usize,
}

impl Shop {
    fn new(seed: u64) -> Self {
        let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
        w.set_computer("Work Mac");
        let (_, page) = new_page(&mut w);
        let table = table_on(&mut w, &page, "Tickets");
        let log = table_on(&mut w, &page, "Log");
        let away = table_on(&mut w, &page, "Away");
        let first = |w: &mut Workspace<Flaky>, table: &BlockId| {
            w.database(table).unwrap().unwrap().fields[0].id.clone()
        };
        let (name, title) = (first(&mut w, &table), first(&mut w, &log));
        let mut add = |name: &str, kind| {
            let field = new_field(&table, name, kind);
            id_of!(Field, created(&mut w, field))
        };
        let sort = add("Sort", FieldKind::Select);
        let done = add("Done", FieldKind::Checkbox);
        let points = add("Points", FieldKind::Number);
        let labels = add("Labels", FieldKind::Select);
        let clear = add("Clear", FieldKind::Button);
        let first = add("First", FieldKind::Button);
        apply(&mut w, several_change(&table, &labels, true)).unwrap();
        let role = Template::CanManage.id();
        let agent = agent(&mut w, role);
        let mut option = |field: &FieldId, name: &str| {
            let option = Mutation::AddOption {
                block: table.clone(),
                field: field.clone(),
                name: name.into(),
                color: 0,
            };
            id_of!(Option, created(&mut w, option))
        };
        let options = ["One", "Two"].map(|name| option(&sort, name));
        let tags = ["Red", "Green", "Blue"].map(|name| option(&labels, name));
        let mut shop = Self {
            w,
            dice: Dice(seed),
            page,
            table,
            log,
            away,
            title,
            name,
            sort,
            done,
            points,
            labels,
            clear,
            first,
            app: BlockId::stored("app"),
            hot: None,
            options,
            words: None,
            tags: tags.into(),
            agent,
            automations: Vec::new(),
            versions: HashMap::new(),
            begun_under: HashMap::new(),
            ids: HashMap::new(),
            known: HashMap::new(),
            picked: HashSet::new(),
            clash: None,
            clashes: HashSet::new(),
            beneath: HashMap::new(),
            theirs: Vec::new(),
            ran_at_once: HashSet::new(),
            veiled: HashSet::new(),
            revived: HashSet::new(),
            back: HashSet::new(),
            tried: HashMap::new(),
            poisoned: HashSet::new(),
            drags: HashSet::new(),
            turned: Vec::new(),
            written: Vec::new(),
            own: Vec::new(),
            converted: None,
            kinds: HashSet::new(),
            conversions: 0,
            gone: HashMap::new(),
            saved: Vec::new(),
            restored: false,
            heard: Vec::new(),
            spoiled: HashSet::new(),
            stopped: HashSet::new(),
            reverted: HashSet::new(),
            latest: HashMap::new(),
            flying: Vec::new(),
            other: None,
            names: 0,
        };
        for at in 0..5 {
            let setup = Box::new(shop.setup(at, 0));
            let made = created(&mut shop.w, Mutation::CreateAutomation { setup });
            let automation = id_of!(Automation, made);
            shop.versions.insert(automation.clone(), 0);
            shop.automations.push(automation.clone());
            shop.switch(&automation, true).unwrap();
        }
        shop
    }

    fn setup(&self, at: usize, version: usize) -> AutomationSetup {
        let fill = |fields: &[&FieldId]| -> AutomationStep {
            Step::Fill(Box::new(Fill {
                read: vec![self.name.clone()],
                fill: fields.iter().map(|field| (*field).clone()).collect(),
                instruction: format!("Automation {at}, version {version}"),
                like: LIKE,
                unsure: FillLimit::Below60,
            }))
            .into()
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
                together: false,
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
            3 => (
                Trigger::Clicked(table, self.clear.clone()),
                Vec::new(),
                vec![
                    Step::Set {
                        field: self.done.clone(),
                        value: Cell::Empty,
                    }
                    .into(),
                    fill(&[&self.done]),
                ],
            ),
            4 => (
                Trigger::Clicked(table, self.first.clone()),
                Vec::new(),
                vec![
                    Step::Set {
                        field: self.sort.clone(),
                        value: Cell::Select(self.options[0].clone()),
                    }
                    .into(),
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
        match self.quietly(Mutation::SetAutomationOn { automation, on }) {
            Ok(_) | Err(Error::NoChange) => Ok(()),
            Err(error) => Err(error),
        }
    }

    fn rows(&mut self, table: &BlockId) -> Vec<Row> {
        self.w.rows(table, &whole()).unwrap().rows
    }

    fn apply(
        &mut self,
        actor: Actor,
        origin: Origin,
        mutation: Mutation,
    ) -> Result<Applied, Error> {
        let applied = self.w.apply(request_by(&actor, origin, mutation))?;
        self.hear(&applied);
        Ok(applied)
    }

    fn quietly(&mut self, mutation: Mutation) -> Result<Applied, Error> {
        self.apply(owner(), Origin::Api, mutation)
    }

    fn hear(&mut self, applied: &Applied) {
        self.heard.extend(applied.changed.iter().cloned());
        let ran = applied.ran.iter().flat_map(|ran| &ran.changed);
        self.heard.extend(ran.cloned());
    }

    fn plain(&self, cell: &Cell) -> Cell {
        match (cell, &self.words) {
            (Cell::Select(option), Some([yes, no])) if option == yes || option == no => {
                Cell::Checkbox(option == yes)
            }
            (cell, _) => cell.clone(),
        }
    }

    fn stored_as(&self, cell: &Cell) -> Cell {
        match (cell, &self.words) {
            (Cell::Checkbox(ticked), Some([yes, no])) => {
                Cell::Select(if *ticked { yes } else { no }.clone())
            }
            (cell, _) => cell.clone(),
        }
    }

    fn read(&mut self) -> Known {
        let fields = [&self.sort, &self.done, &self.labels].map(FieldId::clone);
        let mut found = HashMap::new();
        for row in &self.w.table_index(&self.table).unwrap().1.rows {
            for field in &fields {
                let Some(cell) = row.cells.get(field.as_str()) else {
                    continue;
                };
                let noted = |choice: &str| {
                    let mut notes = row.not_sorted.iter();
                    notes.any(|(of, noted)| of == field.as_str() && noted == choice)
                };
                let several = matches!(cell, Cell::Options(_));
                let own = row.chosen_by_person(field).is_some();
                assert_eq!(own, !choices(cell).into_iter().any(noted));
                for choice in choices(cell) {
                    let (choice, cell) = match several {
                        true => (choice, Cell::Select(OptionId::stored(choice))),
                        false => ("", cell.clone()),
                    };
                    let mark = row.marks.get(field.as_str());
                    let mark = mark.filter(|mark| !mark.open());
                    let filled = |mark: &AiMark| match &mark.state {
                        MarkState::Filled(choice) => (mark.id.clone(), choice.cell()),
                        open => panic!("{open:?} is an open mark"),
                    };
                    let held = Held {
                        by: match noted(if several { choice } else { choices(&cell)[0] }) {
                            true => By::Other,
                            false => By::Person,
                        },
                        mark: mark.map(filled),
                        again: 0,
                        cell,
                    };
                    let spot = (row.id.clone(), field.clone(), choice.to_owned());
                    found.insert(spot, held);
                }
            }
        }
        found
    }

    fn stored_marks(&mut self) -> HashMap<(RowId, FieldId), (String, Cell)> {
        let doc = stored(
            &mut self.w.store.inner,
            &Document::Table(self.table.clone()),
        );
        let mut rows = ROOT;
        for key in ["blocks", self.table.as_str(), "rows"] {
            rows = doc.get(&rows, key).unwrap().unwrap().1;
        }
        let mut found = HashMap::new();
        for row in doc.keys(&rows) {
            let entry = doc.get(&rows, &row).unwrap().unwrap().1;
            for field in [&self.sort, &self.done] {
                let Some((mark, _)) = doc.get(&entry, mark_key(field)).unwrap() else {
                    continue;
                };
                let mark: AiMark = serde_json::from_str(mark.as_str().unwrap()).unwrap();
                if let MarkState::Filled(choice) = mark.state {
                    let of = (RowId::stored(&row), field.clone());
                    found.insert(of, (mark.id, choice.cell()));
                }
            }
        }
        found
    }

    fn veil(&mut self) -> HashMap<(RowId, FieldId), (String, Cell)> {
        let (marks, read) = (self.stored_marks(), self.read());
        let hidden = marks.iter().filter(|((row, field), (_, filled))| {
            let shown = read.get(&(row.clone(), field.clone(), String::new()));
            shown.is_none_or(|shown| shown.cell != *filled)
        });
        self.veiled.extend(hidden.map(|(of, _)| of.clone()));
        marks
    }

    fn agrees(&mut self) {
        let read = self.read();
        let shown: HashMap<_, _> = (self.known.iter())
            .map(|(spot, held)| {
                let mut held = held.clone();
                held.mark = held.mark.filter(|(_, filled)| *filled == held.cell);
                held.again = 0;
                (spot.clone(), held)
            })
            .collect();
        assert_eq!(diff(&shown, &read), [], "each value and who wrote it");
    }

    fn becomes(&mut self, action: &ActionId, known: Known) {
        let diff = diff(&self.known, &known);
        let as_words = self.words.is_some();
        let holds = |known: &Known, row: &RowId| known.keys().any(|spot| spot.0 == *row);
        for (spot, ..) in &diff {
            if holds(&self.known, &spot.0) && holds(&known, &spot.0) {
                self.beneath.remove(spot);
            }
        }
        self.written.push((action.clone(), as_words, diff));
        self.known = known;
    }

    fn owns(&mut self, id: &ActionId, ends: Vec<ActionId>, counts: bool) {
        self.own.push(Own {
            id: id.clone(),
            ends,
            passed: Vec::new(),
            counts,
        });
    }

    fn values(&mut self) -> HashMap<(RowId, FieldId), Cell> {
        let read = self.read().into_iter();
        read.filter(|((_, field, _), _)| *field != self.labels)
            .map(|((row, field, _), held)| ((row, field), self.plain(&held.cell)))
            .collect()
    }

    fn sorted(&self, row: &RowId, field: &FieldId) -> Option<Cell> {
        let spot = (row.clone(), field.clone(), String::new());
        let held = self.known.get(&spot)?;
        (held.by == By::Person).then(|| self.plain(&held.cell))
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
        self.agrees();
        let held = self.w.held_rows(&owner(), &table).unwrap();
        for row in &self.spoiled {
            let listed = held.iter().find(|held| held.row == *row);
            let readable = listed.map_or(!self.restored, |held| held.readable);
            assert!(!readable, "an unreadable row is listed");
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
        let poison = if self.dice.below(8) == 0 {
            " poison"
        } else {
            ""
        };
        format!("{from} {}{poison}", self.names)
    }

    fn row(&mut self) -> Option<RowId> {
        let table = self.table.clone();
        let rows: Vec<RowId> = self.rows(&table).into_iter().map(|row| row.id).collect();
        let again = self.hot.take_if(|hot| rows.contains(hot));
        let again = again.filter(|_| self.dice.below(2) == 0);
        self.hot = again.or_else(|| self.dice.one_of(&rows).cloned());
        self.hot.clone()
    }

    fn other_than(&self, spot: &Spot) -> Cell {
        let held = self.known.get(spot).map(|held| self.plain(&held.cell));
        let [one, two] = match spot.1 == self.sort {
            true => self.options.clone().map(Cell::Select),
            false => [true, false].map(Cell::Checkbox),
        };
        if held.as_ref() == Some(&one) {
            two
        } else {
            one
        }
    }

    fn cleared_then_converted(&mut self) -> Result<(), Error> {
        let done = self.known.keys().filter(|spot| spot.1 == self.done);
        let mut done: Vec<Spot> = done.cloned().collect();
        done.sort();
        let Some((row, ..)) = self.dice.one_of(&done).cloned() else {
            return Ok(());
        };
        if self.other.is_some() {
            return Ok(());
        }
        let known = self.known.clone();
        self.press_on(row, true)?;
        if diff(&known, &self.known).is_empty() {
            return Ok(());
        }
        let pressed = self.newest().id;
        self.conversions += 1;
        self.turn_done(false)?;
        let mut entries = self.w.entries(&asked(None, None, 20))?.entries;
        entries.retain(|entry| entry.actions.contains(&pressed));
        self.revert_all(&entries)
    }

    fn chosen_at_once(&mut self) -> Result<(), Error> {
        if self.other.is_none() {
            self.sync()?;
        }
        match self.dice.below(2) {
            0 => {
                for _ in 0..4 {
                    self.work()?;
                    self.holds();
                    self.resolve()?;
                }
            }
            _ => self.drag()?,
        }
        self.clash = None;
        self.sync()?;
        self.holds();
        let Some(spot) = self.clash.take() else {
            return Ok(());
        };
        if self.dice.below(3) == 0 {
            self.conversions += 1;
            return self.there_and_back();
        }
        let other = self.other_than(&spot);
        self.pick(spot, &other)?;
        self.holds();
        self.undo()
    }

    fn sorting(&mut self) -> (FieldId, Cell) {
        match self.dice.below(6) {
            0 => (self.sort.clone(), Cell::Empty),
            1 => (self.done.clone(), Cell::Empty),
            2 | 3 => {
                let option = self.dice.below(2);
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
        let add = Mutation::AddRow {
            block,
            place,
            cells,
        };
        self.quietly(add).map(drop)
    }

    fn cells_set(&mut self, row: RowId, cells: Vec<(FieldId, Cell)>) -> Mutation {
        let block = self.table.clone();
        if self.dice.below(2) == 0 {
            return Mutation::SetCells { block, row, cells };
        }
        let tables = vec![TableChange {
            rows: vec![RowChange::of(row, cells)],
            ..TableChange::of(block)
        }];
        Mutation::ChangeTables { tables }
    }

    fn write(&mut self) -> Result<(), Error> {
        let Some(row) = self.row() else {
            return Ok(());
        };
        let table = self.table.clone();
        let rows = self.rows(&table);
        let known = rows.iter().find(|known| known.id == row).unwrap();
        let withheld = known.outside.is_some_and(OutsideState::withheld);
        let (field, value) = match self.dice.below(4) {
            0 if !withheld => {
                let from = match known.outside {
                    Some(_) => "outside",
                    None => "ticket",
                };
                (self.name.clone(), Cell::Text(self.name(from)))
            }
            1 => {
                let points = [1., 9.][self.dice.below(2)];
                (self.points.clone(), Cell::Number(points))
            }
            roll => {
                let by_agent = roll == 2 && !withheld;
                return self.sort(&row, by_agent);
            }
        };
        let set = self.cells_set(row, vec![(field.clone(), value)]);
        let by_agent = field == self.name && self.dice.below(3) == 0;
        let written = match by_agent {
            true => self.apply(self.agent.clone(), Origin::Cli, set),
            false => self.quietly(set),
        };
        match written {
            Ok(_) | Err(Error::NoChange) => Ok(()),
            Err(error) => Err(error),
        }
    }

    fn drag(&mut self) -> Result<(), Error> {
        let (Some(row), option) = (self.row(), self.dice.below(3)) else {
            return Ok(());
        };
        let cell = match self.options.get(option) {
            Some(option) => Cell::Select(option.clone()),
            None => Cell::Empty,
        };
        let spot = (row.clone(), self.sort.clone(), String::new());
        let mut known = self.known.clone();
        match cell {
            Cell::Empty => known.remove(&spot),
            _ => known.insert(spot.clone(), Held::by(cell.clone(), By::Person)),
        };
        let moved = Mutation::MoveRow {
            block: self.table.clone(),
            row,
            place: Place::First,
            group: Some((self.points.clone(), Cell::Number(1.))),
            from: None,
            sub: Some(Box::new(Regroup {
                field: self.sort.clone(),
                value: cell,
                from: None,
            })),
        };
        match self.quietly(moved) {
            Ok(applied) => {
                self.picked.insert(spot);
                self.drags.insert(applied.action.clone());
                self.becomes(&applied.action, known);
            }
            Err(Error::NoChange) => {}
            Err(error) => return Err(error),
        }
        Ok(())
    }

    fn sort(&mut self, row: &RowId, by_agent: bool) -> Result<(), Error> {
        let mut known = self.known.clone();
        let by = if by_agent { By::Other } else { By::Person };
        let (block, row) = (self.table.clone(), row.clone());
        let mut picked = None;
        let set = if self.dice.below(2) == 0 {
            let (field, value) = self.sorting();
            let spot = (row.clone(), field.clone(), String::new());
            let cell = self.stored_as(&value);
            let same = known.get(&spot).is_some_and(|held| held.cell == cell);
            picked = Some(spot.clone());
            if value == Cell::Empty {
                known.remove(&spot);
            } else if !(same && by_agent) {
                known.insert(spot, Held::by(cell.clone(), by));
            }
            let cells = vec![(field, cell)];
            match by_agent && self.dice.below(2) == 0 {
                true => Mutation::SetRows {
                    block,
                    sets: vec![(vec![row], cells)],
                    placed: None,
                },
                false => self.cells_set(row, cells),
            }
        } else {
            let field = self.labels.clone();
            let tag = self.dice.one_of(&self.tags).unwrap().clone();
            let value = Cell::Options(vec![tag.clone()]);
            let (add, remove) = match self.dice.below(3) {
                0 => (Cell::Empty, value),
                _ => (value, Cell::Empty),
            };
            let spot = (row.clone(), field.clone(), tag.to_string());
            if add == Cell::Empty {
                known.remove(&spot);
            } else {
                let again = self.written.len();
                let held = Held::by(Cell::Select(tag), by);
                let known = known.entry(spot).and_modify(|held| held.again = again);
                known.or_insert(held);
            }
            Mutation::ChangeValues {
                block,
                row,
                cells: Vec::new(),
                values: vec![ValueChange { field, add, remove }],
            }
        };
        self.chosen(set, known, (picked, by_agent))
    }

    fn pick(&mut self, spot: Spot, value: &Cell) -> Result<(), Error> {
        let mut known = self.known.clone();
        let cell = self.stored_as(value);
        known.insert(spot.clone(), Held::by(cell.clone(), By::Person));
        let set = self.cells_set(spot.0.clone(), vec![(spot.1.clone(), cell)]);
        self.chosen(set, known, (Some(spot), false))
    }

    fn chosen(
        &mut self,
        set: Mutation,
        known: Known,
        (picked, by_agent): (Option<Spot>, bool),
    ) -> Result<(), Error> {
        let applied = match by_agent {
            true => self.apply(self.agent.clone(), Origin::Cli, set),
            false => self.apply(owner(), Origin::Ui, set),
        };
        match applied {
            Ok(applied) => {
                self.picked.extend(picked);
                self.becomes(&applied.action, known);
                if !by_agent {
                    self.owns(&applied.action, Vec::new(), true);
                }
                Ok(())
            }
            Err(Error::NoChange) => {
                let cells = |known: &Known| -> HashMap<Spot, (Cell, By)> {
                    let held = known.iter();
                    held.map(|(spot, held)| (spot.clone(), (held.cell.clone(), held.by)))
                        .collect()
                };
                assert_eq!(cells(&self.known), cells(&known), "a change is written");
                Ok(())
            }
            Err(error) => Err(error),
        }
    }

    fn remove(&mut self) -> Result<(), Error> {
        let Some(row) = self.row().filter(|row| !self.spoiled.contains(row)) else {
            return Ok(());
        };
        let rows = vec![row.clone()];
        let block = self.table.clone();
        self.quietly(Mutation::RemoveRows { block, rows })?;
        self.known.retain(|(of, _, _), _| *of != row);
        Ok(())
    }

    fn away_and_undone(&mut self) -> Result<(), Error> {
        let Some(row) = self.row() else {
            return Ok(());
        };
        let table = self.table.clone();
        let fields = [&self.sort, &self.done, &self.labels].map(FieldId::clone);
        let to = self.away.clone();
        let moving = Mutation::MoveRows {
            from: table,
            rows: vec![row.clone()],
            to: to.clone(),
            fields: fields
                .iter()
                .map(|field| (field.clone(), FieldMove::Add))
                .collect(),
            apart: false,
        };
        let withheld = self.withheld(&row);
        let moved = match self.apply(owner(), Origin::Ui, moving) {
            Err(error @ Error::Refused(_)) => {
                assert!(withheld || self.going().iter().any(|((_, of), _)| *of == row));
                return Err(error);
            }
            moved => moved?,
        };
        assert!(!withheld, "a held back row stays where it is");
        self.owns(&moved.action, Vec::new(), true);
        let added = self.w.database(&to)?.unwrap().fields;
        let added = &added[added.len() - fields.len()..];
        let shown = self.w.table_index(&to)?.1.rows.last().unwrap();
        for (field, now) in fields.iter().zip(added) {
            let of_field = |spot: &Spot| spot.0 == row && spot.1 == *field;
            let known: Vec<_> = (self.known.iter())
                .filter(|(spot, _)| of_field(spot))
                .map(|(_, held)| held)
                .collect();
            let held = shown
                .cells
                .get(now.id.as_str())
                .map_or(0, |cell| choices(cell).len());
            assert_eq!(held, known.len(), "every value goes along");
            let others = known.iter().filter(|held| held.by == By::Other).count();
            assert_eq!(shown.by_ai(&now.id).len(), others, "and who wrote it");
            let marked = known.iter().any(|held| {
                held.mark
                    .as_ref()
                    .is_some_and(|(_, filled)| *filled == held.cell)
            });
            let mark = shown.marks.get(now.id.as_str());
            assert_eq!(mark.is_some(), marked, "and what AI filled in");
        }
        let undone = self.w.undo(&owner())?.expect("the row goes back");
        self.hear(&undone);
        self.owns(&undone.action, vec![moved.action], false);
        assert!(self.rows(&to).is_empty());
        Ok(())
    }

    fn withheld(&mut self, row: &RowId) -> bool {
        let table = self.table.clone();
        let rows = self.rows(&table);
        let shown = rows.iter().find(|shown| shown.id == *row).unwrap();
        shown.outside.is_some_and(OutsideState::withheld)
    }

    fn press(&mut self) -> Result<(), Error> {
        let Some(row) = self.row() else {
            return Ok(());
        };
        let clears = self.dice.below(2) == 0;
        self.press_on(row, clears)
    }

    fn press_on(&mut self, row: RowId, clears: bool) -> Result<(), Error> {
        if self.withheld(&row) {
            return Ok(());
        }
        let button = if clears { &self.clear } else { &self.first };
        let (table, button) = (self.table.clone(), button.clone());
        let ran = self.w.press(&owner(), &table, &row, &button)?;
        self.heard
            .extend(ran.iter().flat_map(|ran| ran.changed.iter().cloned()));
        let Some(last) = ran.into_iter().next_back() else {
            return Ok(());
        };
        let action = match last.outcome {
            Ok(Some(action)) => action,
            Err(Error::Storage(text)) => return Err(Error::Storage(text)),
            _ => return Ok(()),
        };
        let mut known = self.known.clone();
        let field = if clears { &self.done } else { &self.sort };
        let spot = (row, field.clone(), String::new());
        self.picked.insert(spot.clone());
        if clears {
            known.remove(&spot);
        } else {
            let cell = Cell::Select(self.options[0].clone());
            let held = known.entry(spot);
            let held = held.or_insert_with(|| Held::by(cell.clone(), By::Other));
            if held.cell != cell {
                *held = Held::by(cell, By::Other);
            }
        }
        self.becomes(&action, known);
        self.owns(&action, Vec::new(), true);
        Ok(())
    }

    fn app_removes(&mut self) -> Result<(), Error> {
        let Some(row) = self.row().filter(|row| !self.spoiled.contains(row)) else {
            return Ok(());
        };
        let step = Staged::of(remove_row(&self.table, &row));
        let applied = self.w.approve_run(
            self.agent.clone(),
            &owner(),
            &Permission::Owner,
            &(self.app.clone(), "remove".into()),
            &[step],
            Written::default(),
        )?;
        self.hear(&applied);
        let mut known = self.known.clone();
        known.retain(|(of, _, _), _| *of != row);
        self.becomes(&applied.action, known);
        self.owns(&applied.action, Vec::new(), true);
        let gone = Gone {
            row,
            as_words: self.words.is_some(),
            conversions: self.conversions,
        };
        self.gone.insert(applied.action, gone);
        Ok(())
    }

    fn newest(&mut self) -> Action {
        self.w.store.inner.history(None, 1).unwrap().remove(0)
    }

    fn save(&mut self, before: &ActionId) {
        let newest = self.newest();
        let table = Document::Table(self.table.clone());
        let mut written = newest.changes.iter();
        if newest.id != *before && written.any(|(document, _)| *document == table) {
            if self.saved.len() == 4 {
                self.saved.remove(0);
            }
            self.saved.push(Version {
                after: newest.id,
                known: self.known.clone(),
                words: self.words.clone(),
            });
        }
    }

    fn restore(&mut self) -> Result<(), Error> {
        if self.other.is_some() || self.saved.is_empty() {
            return Ok(());
        }
        let at = self.dice.below(self.saved.len());
        let Version {
            after,
            known,
            words,
        } = &self.saved[at];
        let version = (known.clone(), words.clone());
        let (page, after) = (self.page.clone(), after.clone());
        let restored = match self.w.restore(&owner(), &page, &after) {
            Err(Error::NoChange) => return Ok(()),
            restored => restored?,
        };
        self.hear(&restored);
        let known = std::mem::replace(&mut self.known, version.0);
        let words = std::mem::replace(&mut self.words, version.1);
        let marks = self.veil();
        self.revived.extend(self.veiled.iter().cloned());
        for ((row, field, _), held) in &mut self.known {
            held.mark = marks.get(&(row.clone(), field.clone())).cloned();
        }
        (self.converted, self.restored) = (None, true);
        self.conversions += 1;
        self.owns(&restored.action, Vec::new(), true);
        self.kinds.insert(restored.action.clone());
        self.kinds.extend(self.gone.keys().cloned());
        let others = self.theirs.len();
        let since = self.written.iter().rposition(|(id, ..)| *id == after);
        let since = self.written.iter().skip(since.unwrap_or_default());
        let mut spots: HashSet<Spot> = since
            .flat_map(|(.., diff)| diff.iter().map(|(spot, ..)| spot.clone()))
            .chain(self.theirs.iter().map(|(spot, _)| spot.clone()))
            .collect();
        spots.extend(diff(&known, &self.known).into_iter().map(|(spot, ..)| spot));
        for spot in spots {
            let made = self.known.get(&spot);
            let made = made.map(|held| (self.plain(&held.cell), held.by));
            self.theirs.push((spot, made));
        }
        let turns = self.turned.len();
        if words != self.words {
            self.turned.push((self.done.clone(), self.written.len()));
        }
        if self.dice.below(2) == 0 {
            let undone = self.w.undo(&owner())?.expect("the restored Page goes back");
            self.hear(&undone);
            let stored = self.w.store.inner.action(&undone.action)?.unwrap();
            let Operation::Revert { reverted, .. } = stored.operation else {
                panic!("a revert")
            };
            assert_eq!(reverted, [restored.action], "exactly the last step");
            (self.known, self.words) = (known, words);
            self.owns(&undone.action, reverted, false);
            self.theirs.truncate(others);
            self.turned.truncate(turns);
        }
        Ok(())
    }

    fn there_and_back(&mut self) -> Result<(), Error> {
        let field = self.sort.clone();
        let there = self.kind(&field, FieldKind::Text)?;
        let back = self.w.revert(&owner(), std::slice::from_ref(&there))?;
        self.hear(&back);
        self.owns(&back.action, vec![there], true);
        self.kinds.insert(back.action);
        Ok(())
    }

    fn kind(&mut self, field: &FieldId, kind: FieldKind) -> Result<ActionId, Error> {
        let several = kind == FieldKind::Select && *field == self.labels;
        self.turned.push((field.clone(), self.written.len()));
        let set = Mutation::SetFieldKind {
            block: self.table.clone(),
            field: field.clone(),
            kind,
            several,
        };
        Ok(self.quietly(set)?.action)
    }

    fn convert(&mut self) -> Result<(), Error> {
        if self.other.is_some() {
            return Ok(());
        }
        self.conversions += 1;
        if self.dice.below(3) == 0 {
            return self.there_and_back();
        }
        if self.dice.below(3) == 0
            && let Some(last) = self.converted.take()
        {
            let of = |known: &Known| -> Known {
                let known = known
                    .iter()
                    .filter(|((_, field, _), _)| *field == last.field);
                known
                    .map(|(spot, held)| (spot.clone(), held.clone()))
                    .collect()
            };
            if of(&self.known) != of(&last.after) {
                return Ok(());
            }
            self.known.retain(|(_, field, _), _| *field != last.field);
            (self.turned).push((last.field.clone(), self.written.len()));
            let table = self.table.clone();
            let rows: HashSet<RowId> = self.rows(&table).into_iter().map(|row| row.id).collect();
            let before = of(&last.before).into_iter();
            self.known
                .extend(before.filter(|((row, ..), _)| rows.contains(row)));
            self.words = None;
            let reverted = self.w.revert(&owner(), std::slice::from_ref(&last.id))?;
            self.hear(&reverted);
            self.owns(&reverted.action, vec![last.id], true);
            self.kinds.insert(reverted.action);
            self.name_words()?;
            let back = std::mem::take(&mut self.back);
            let again = |spot: &Spot| spot.1 == last.field && back.contains(&spot.0);
            self.known.retain(|spot, _| !again(spot));
            let read = self.read().into_iter();
            self.known.extend(read.filter(|(spot, _)| again(spot)));
            return Ok(());
        }
        let through_text = self.dice.below(2) == 0;
        let before = self.known.clone();
        let mut after = before.clone();
        if self.dice.below(3) == 0 {
            let field = self.labels.clone();
            let noted: HashSet<RowId> = (before.iter())
                .filter(|((_, of, _), held)| *of == field && held.by != By::Person)
                .map(|((row, _, _), _)| row.clone())
                .collect();
            for ((row, of, _), held) in &mut after {
                if *of == field {
                    held.again = 0;
                    if noted.contains(row) {
                        held.by = By::Other;
                    }
                }
            }
            self.known = after;
            self.kind(&field, FieldKind::Text)?;
            self.kind(&field, FieldKind::Select)?;
            return Ok(());
        }
        self.turn_done(through_text)
    }

    fn turn_done(&mut self, through_text: bool) -> Result<(), Error> {
        let field = self.done.clone();
        let before = self.known.clone();
        let mut after = before.clone();
        if through_text {
            self.kind(&field, FieldKind::Text)?;
        }
        let to = match self.words {
            Some(_) => FieldKind::Checkbox,
            None => FieldKind::Select,
        };
        let id = self.kind(&field, to)?;
        let plain: Vec<_> = (before.into_iter())
            .filter(|((_, of, _), _)| *of == field)
            .map(|(spot, held)| (spot, self.plain(&held.cell), held))
            .collect();
        self.words = None;
        self.name_words()?;
        for (spot, plain, held) in plain {
            if to == FieldKind::Select && plain == Cell::Checkbox(false) {
                after.remove(&spot);
                continue;
            }
            let cell = self.stored_as(&plain);
            after.insert(spot, Held::by(cell, held.by));
        }
        self.back.clear();
        let before = std::mem::replace(&mut self.known, after.clone());
        self.converted = (!through_text).then_some(Conversion {
            id,
            field,
            before,
            after,
        });
        Ok(())
    }

    fn name_words(&mut self) -> Result<(), Error> {
        let table = self.table.clone();
        let database = self.w.database(&table)?.unwrap();
        let known = database.field(&self.done)?.clone();
        if known.kind != FieldKind::Select {
            return Ok(());
        }
        let mut words = Vec::new();
        for name in ["true", "false"] {
            let mut options = known.options.iter();
            let option = match options.find(|option| option.name == name) {
                Some(option) => option.id.clone(),
                None => {
                    let add = Mutation::AddOption {
                        block: table.clone(),
                        field: self.done.clone(),
                        name: name.into(),
                        color: 0,
                    };
                    match self.quietly(add)?.created {
                        Some(Created::Option(option)) => option,
                        other => panic!("an option, not {other:?}"),
                    }
                }
            };
            words.push(option);
        }
        self.words = words.try_into().ok();
        Ok(())
    }

    fn receive(&mut self) -> Result<(), Error> {
        let cells = [(self.name.clone(), Cell::Text(self.name("outside")))];
        let table = self.table.clone();
        let (row, _) = self.w.receive_row(&table, &cells)?;
        if self.dice.below(3) == 0 {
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
        let Some(held) = self.dice.one_of(&held).cloned() else {
            return Ok(());
        };
        let state = match self.dice.below(3) {
            0 => OutsideState::Held,
            _ => OutsideState::LetThrough,
        };
        let set = Mutation::SetOutsideRow {
            block: table,
            row: held.row.clone(),
            state,
            left_out: held.left_out.into_iter().map(|out| out.field).collect(),
        };
        let judged = self.quietly(set);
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
            if self.dice.below(3) > 0 {
                confirmed.push(waiting.id);
            }
        }
        let changed = self.w.confirm_asks(&confirmed, &[])?;
        self.heard.extend(changed);
        Ok(())
    }

    fn stop(&mut self) -> Result<(), Error> {
        let mut ids: Vec<String> = (self.going().into_values().flatten())
            .map(|run| run.id)
            .collect();
        ids.sort();
        let Some(id) = self.dice.one_of(&ids).cloned() else {
            return Ok(());
        };
        let changed = self.w.confirm_asks(&[], std::slice::from_ref(&id))?;
        self.heard.extend(changed);
        self.stopped.insert(id);
        Ok(())
    }

    fn work(&mut self) -> Result<(), Error> {
        let ready = self.dice.below(5) > 0;
        if let Work::Decide(task, ask) = self.w.next_work(ready)? {
            assert!(ready, "nothing is asked without a model");
            self.flying.push((task, ask));
        }
        Ok(())
    }

    fn sorted_by_person(&mut self, except: &RowId, fields: &[FieldId]) -> Vec<Example> {
        let table = self.table.clone();
        let mut found = Vec::new();
        for row in self.rows(&table) {
            if row.id == *except || row.outside.is_some_and(OutsideState::withheld) {
                continue;
            }
            let own = fields.iter().map(|field| self.sorted(&row.id, field));
            if let Some(own) = own.collect() {
                found.push((self.named(&row), own));
            }
        }
        found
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
            _ => {
                let ticked = ["yes", "true"].contains(&question.options[chosen(at)].as_str());
                (self.done.clone(), Cell::Checkbox(ticked))
            }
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
        let known = self.filled();
        self.becomes(&ActionId::stored(&going.first), known);
    }

    fn filled(&mut self) -> Known {
        let mut known = self.known.clone();
        for (spot, was, made) in diff(&known, &self.read()) {
            if was.is_none() && made.as_ref().is_some_and(|made| made.mark.is_some()) {
                known.insert(spot, made.unwrap());
            }
        }
        known
    }

    fn resolve(&mut self) -> Result<(), Error> {
        if self.flying.is_empty() {
            return Ok(());
        }
        let at = self.dice.below(self.flying.len());
        let (task, ask) = match self.dice.below(4) {
            0 => self.flying[at].clone(),
            _ => self.flying.swap_remove(at),
        };
        let poison = ask.row.iter().any(|(_, text)| text.contains("poison"));
        let tried = match &task {
            Task::Fill { id, .. } => id.clone(),
            Task::Check { row, .. } => row.to_string(),
        };
        if poison {
            self.poisoned.insert(tried.clone());
        }
        let tried = self.tried.entry(tried).or_default();
        let roll = match self.dice.below(6) {
            _ if poison => 0,
            0 | 1 if *tried + 1 >= MAX_FAILURES => 2,
            roll => roll,
        };
        *tried += u32::from(roll < 2);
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
                wrong[0].percents[0] = [101, 255][self.dice.below(2)];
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
            let most = examples.len().saturating_sub(usize::from(LIKE));
            let examples = examples.split_off(most);
            assert_eq!(shown, examples, "examples are what a person sorted");
            self.was_right_to_write(id, *question, &ask, run.as_ref().unwrap(), &before);
        }
        if decided.is_err() && self.running(id).is_none() {
            assert!(run.is_none(), "interrupted storage keeps the question");
        }
        decided.map(drop)
    }

    fn change(&mut self) -> Result<(), Error> {
        let at = self.dice.below(self.automations.len());
        let automation = self.automations[at].clone();
        if self.dice.below(2) == 0 {
            let on = self.dice.below(3) > 0;
            return self.switch(&automation, on);
        }
        if at == 4 {
            return Ok(());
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
        self.quietly(set)?;
        self.versions.insert(automation, version);
        Ok(())
    }

    fn once(&mut self) -> Result<(), Error> {
        let at = self.dice.below(4);
        let automation = self.automations[at].clone();
        let before = self.going();
        let (_, changed) = self.w.fill_empty_rows(&owner(), &automation)?;
        self.heard.extend(changed);
        let after = self.going();
        for (key, run) in before {
            assert_eq!(after.get(&key), Some(&run), "a waiting run is not replaced");
        }
        Ok(())
    }

    fn start(&mut self) -> Result<(), Error> {
        let starts = self.w.starts()?;
        let Some(start) = self.dice.one_of(&starts).cloned() else {
            return Ok(());
        };
        let ids = [start.id.clone()];
        match start.state {
            StartState::Asked if start.outside => {
                self.w.start_outside(&owner(), &start.id)?;
            }
            StartState::Asked => self.w.confirm_starts(&ids, &[])?,
            StartState::Ready => {
                let order = self.w.start_order(&start.id, None)?.unwrap();
                if order.stale.is_none() {
                    let StartFor::Row {
                        automation, row, ..
                    } = &start.what
                    else {
                        panic!("{start:?}");
                    };
                    self.may_start(row, automation);
                    let thread = format!("t{}", self.names);
                    self.w.send_order(&ids, &thread, None, None)?;
                } else {
                    self.w.cancel_start(&start.id)?;
                }
            }
            StartState::Sending if self.dice.below(4) == 0 => {
                self.w.refuse_start(&start.id, "no")?;
            }
            StartState::Sending => {
                self.w.accept_start(&start.id, None, None)?;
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
        let Some((mut other, then)) = self.other.take() else {
            let mut store = self.w.store.inner.clone();
            for kind in [KeptKind::Run, KeptKind::Start, KeptKind::Replica] {
                for (id, _) in store.kept_under(kind, "")? {
                    let value = None;
                    store.migrate(&[Write::Keep { kind, id, value }])?;
                }
            }
            self.picked.clear();
            self.other = Some((Workspace::open(store)?, self.written.len()));
            return Ok(());
        };
        let table = self.table.clone();
        let mut theirs = HashMap::new();
        let written = self.written[then..].iter();
        let at_once: Vec<Spot> = written
            .filter(|(id, ..)| !self.gone.contains_key(id) && !self.kinds.contains(id))
            .flat_map(|(.., diff)| diff.iter().map(|(spot, ..)| spot.clone()))
            .chain(self.picked.drain())
            .collect();
        for _ in 0..3 {
            let rows = other.rows(&table, &whole())?.rows;
            let ids: Vec<RowId> = rows.iter().map(|row| row.id.clone()).collect();
            let row = self.dice.one_of(&ids).cloned();
            let (Some(mut row), (mut field, mut value)) = (row, self.sorting()) else {
                continue;
            };
            if self.dice.below(3) > 0
                && let Some(spot) = self.dice.one_of(&at_once)
                && ids.contains(&spot.0)
            {
                row.clone_from(&spot.0);
                if spot.1 != self.labels {
                    field.clone_from(&spot.1);
                    value = self.other_than(spot);
                }
            }
            let known = rows.iter().find(|known| known.id == row).unwrap();
            let same = |cell: &Cell| self.plain(cell) == value;
            if value == Cell::Empty || known.cell(&field).is_some_and(same) {
                continue;
            }
            let set = cell_change(&table, &row, &field, self.stored_as(&value));
            match apply(&mut other, set) {
                Ok(_) => theirs.insert((row, field), value),
                Err(_) => continue,
            };
        }
        let document = Document::Table(table);
        let mut merged = stored(&mut self.w.store.inner, &document);
        merged.merge(&mut stored(&mut other.into_store(), &document))?;
        self.replace(document, merged)?;
        let table = self.table.clone();
        let rows = self.rows(&table).into_iter();
        let merged_rows: HashSet<RowId> = rows.map(|row| row.id).collect();
        let read = self.read();
        let gone = |row: &RowId| !merged_rows.contains(row);
        for ((row, field), value) in theirs {
            if gone(&row) {
                let removed = self.gone.iter().filter(|(_, gone)| gone.row == row);
                self.kinds.extend(removed.map(|(id, _)| id.clone()));
                continue;
            }
            let spot = (row, field, String::new());
            let theirs = Some((value.clone(), By::Person));
            self.theirs.push((spot.clone(), theirs));
            let ours = self.known.get(&spot).cloned();
            let ours = ours.filter(|_| at_once.contains(&spot));
            let runs = self.written[then..].iter().flat_map(|(.., diff)| diff);
            let runs = runs.filter(|(of, ..)| *of == spot);
            let runs = runs.filter_map(|(.., made)| made.as_ref());
            let runs = runs.filter_map(|held| match (&held.cell, held.by) {
                (Cell::Select(option), By::Other) => Some((spot.clone(), option.clone())),
                _ => None,
            });
            self.ran_at_once.extend(runs);
            let now = read.get(&spot).unwrap().cell.clone();
            let shown = self.plain(&now);
            if (ours.as_ref()).is_some_and(|held| self.plain(&held.cell) != value) {
                self.clash = Some(spot.clone());
                self.clashes.insert(spot.clone());
            }
            let stays = ours.filter(|held| self.plain(&held.cell) == shown);
            if let Some(held) = stays {
                assert!(
                    held.mark.is_none() || shown == value,
                    "a person comes first"
                );
                if shown == value {
                    self.known.insert(spot.clone(), read[&spot].clone());
                }
                self.beneath.insert(spot.clone(), value);
            } else {
                assert_eq!(shown, value);
                self.hot = Some(spot.0.clone());
                let hidden = (spot.0.clone(), spot.1.clone());
                let is_met = |of: &(Spot, OptionId)| {
                    of.0 == spot && Cell::Select(of.1.clone()) == read[&spot].cell
                };
                let is_mixed = self.ran_at_once.iter().any(is_met);
                let held = match is_mixed || self.veiled.contains(&hidden) {
                    true => read[&spot].clone(),
                    false => Held::by(now, By::Person),
                };
                self.known.insert(spot, held);
            }
        }
        self.veil();
        Ok(())
    }

    fn revert(&mut self) -> Result<(), Error> {
        let mut entries = self.w.entries(&asked(None, None, 20))?.entries;
        entries.retain(|entry| {
            let automation = matches!(entry.actor, Actor::Automation(_));
            entry.revertable
                && (automation || self.written.iter().any(|(id, ..)| *id == entry.actions[0]))
        });
        let several = 1 + self.dice.below(2);
        let mut chosen: Vec<_> = (0..several)
            .filter_map(|_| self.dice.one_of(&entries).cloned())
            .collect();
        chosen.dedup_by(|one, other| one.actions == other.actions);
        self.revert_all(&chosen)
    }

    fn revert_all(&mut self, chosen: &[crate::Entry]) -> Result<(), Error> {
        if chosen.is_empty() {
            return Ok(());
        }
        let ids: Vec<ActionId> = chosen
            .iter()
            .flat_map(|entry| entry.actions.iter().cloned())
            .collect();
        let standing = self.standing(&ids);
        if standing.iter().any(|id| self.is_unsaid(id)) {
            return Ok(());
        }
        let expected = self.expected(&standing);
        let mut going = self.going().into_values().flatten();
        let ends = going.any(|run| ids.iter().any(|id| *id.as_str() == run.first));
        match self.w.revert(&owner(), &ids) {
            Ok(reverted) => {
                for entry in chosen {
                    if matches!(entry.actor, Actor::Automation(_)) {
                        self.reverted.insert(entry.actions[0].to_string());
                    }
                }
                let mut going = self.going().into_values().flatten();
                let ended = going.all(|run| ids.iter().all(|id| *id.as_str() != run.first));
                assert!(ended, "a reverted run ends");
                self.takes(&reverted, expected, true);
                Ok(())
            }
            Err(Error::Storage(text)) => Err(Error::Storage(text)),
            Err(error) => {
                assert!(!ends, "a waiting run ends, so {error:?} is wrong");
                let dragged = ids.iter().any(|id| self.drags.contains(id));
                let moved = dragged && error == Error::Conflict;
                let veiled = error == Error::Conflict && self.is_veiled(&standing);
                let mut again = diff(&self.known, &expected.known).into_iter();
                let same = again.all(|(spot, known, _)| self.stands_twice(&spot, known.as_ref()));
                let same = same && error == Error::NoChange;
                let beside = error == Error::Conflict && self.is_written_again(&standing);
                let refused =
                    expected.nothing || moved || veiled || same || beside || !expected.restores;
                assert!(refused, "nothing else changed it, so {error:?} is wrong");
                Ok(())
            }
        }
    }

    fn is_veiled(&self, ids: &[ActionId]) -> bool {
        let written = self.written.iter().filter(|(id, ..)| ids.contains(id));
        let mut spots = written.flat_map(|(.., diff)| diff);
        spots.any(|((row, field, _), ..)| self.veiled.contains(&(row.clone(), field.clone())))
    }

    fn is_written_again(&self, ids: &[ActionId]) -> bool {
        let first = self.written.iter().position(|(id, ..)| ids.contains(id));
        let written = self.written[first.unwrap_or_default()..].iter();
        let (chosen, later): (Vec<_>, Vec<_>) = written.partition(|(id, ..)| ids.contains(id));
        let later = later.into_iter().flat_map(|(.., diff)| diff);
        let others = later.map(|(spot, ..)| spot);
        let others: HashSet<_> = others
            .chain(self.theirs.iter().map(|(spot, _)| spot))
            .collect();
        let mut spots = chosen.into_iter().flat_map(|(.., diff)| diff);
        spots.any(|(spot, ..)| others.contains(spot) || self.is_turned(spot))
    }

    fn is_turned(&self, spot: &Spot) -> bool {
        let of = |diff: &Diff| {
            diff.iter()
                .any(|((row, field, _), ..)| (row, field) == (&spot.0, &spot.1))
        };
        let first = self.written.iter().position(|(.., diff)| of(diff));
        let mut turned = self.turned.iter();
        turned.any(|(field, at)| *field == spot.1 && first.is_some_and(|first| first < *at))
    }

    fn stands_twice(&self, spot: &Spot, known: Option<&Held>) -> bool {
        let known = known.filter(|known| known.by == By::Person);
        let beneath = self.beneath.get(spot);
        beneath.is_some_and(|value| known.is_some_and(|known| self.plain(&known.cell) == *value))
    }

    fn is_unsaid(&self, id: &ActionId) -> bool {
        let words = |gone: &Gone| gone.as_words && self.words.is_none();
        self.kinds.contains(id) || self.gone.get(id).is_some_and(words)
    }

    fn standing(&mut self, ids: &[ActionId]) -> Vec<ActionId> {
        let actions = self.w.store.inner.history(None, usize::MAX).unwrap();
        let reverts = actions
            .into_iter()
            .filter_map(|action| match action.operation {
                Operation::Revert { reverted, .. } => Some((action.id, reverted)),
                _ => None,
            });
        let reverts: Vec<_> = reverts.collect();
        let by = |id: &ActionId| {
            let mut newest = reverts.iter();
            newest
                .find(|(_, reverted)| reverted.contains(id))
                .map(|(by, _)| by)
        };
        let wanted: HashSet<ActionId> = ids.iter().flat_map(|id| again_by(&reverts, id)).collect();
        let again = |id: &ActionId| {
            let mut id = id.clone();
            while let Some(redone) = by(&id).and_then(by)
                && again_by(&reverts, redone).is_subset(&wanted)
            {
                id = redone.clone();
            }
            id
        };
        ids.iter().map(again).collect()
    }

    fn expected(&mut self, ids: &[ActionId]) -> TakenBack {
        let table = self.table.clone();
        let rows = self.rows(&table).into_iter().map(|row| row.id);
        let mut rows: HashSet<RowId> = rows.collect();
        let back = ids.iter().filter_map(|id| self.gone.get(id));
        let back: Vec<&Gone> = back.filter(|gone| !rows.contains(&gone.row)).collect();
        rows.extend(back.iter().map(|gone| gone.row.clone()));
        let diffs = self.written.iter().filter(|(id, ..)| ids.contains(id));
        let diffs: Vec<_> = diffs.map(|(_, as_words, diff)| (*as_words, diff)).collect();
        let converted =
            |field: &FieldId, as_words| *field == self.done && as_words != self.words.is_some();
        let mut taken = taken_back(&self.known, &rows, converted, &diffs);
        if let Some(words) = &self.words {
            let shown = |cell: &Cell| matches!(cell, Cell::Select(word) if words.contains(word));
            (taken.known).retain(|spot, held| spot.1 != self.done || shown(&held.cell));
        }
        taken.restores |= !back.is_empty();
        taken.nothing &= back.is_empty();
        let since = back
            .iter()
            .filter(|gone| gone.conversions != self.conversions);
        taken.rows_again = since.map(|gone| gone.row.clone()).collect();
        taken
    }

    fn counting(&mut self, [now, wanted]: [&Known; 2]) -> HashSet<Spot> {
        let actions = self.w.store.inner.history(None, usize::MAX).unwrap();
        let reverts = actions.iter().filter_map(|action| match &action.operation {
            Operation::Revert { reverted, .. } => Some((&action.id, &reverted[..])),
            _ => None,
        });
        let undone = undone_by(reverts.clone());
        let reverts: HashSet<&ActionId> = reverts.map(|(id, _)| id).collect();
        let written = self.written.iter();
        let written = written.filter(|(id, ..)| !undone.contains(id) && !reverts.contains(id));
        let of = |held: &Held| (self.plain(&held.cell), held.by);
        let made: Vec<_> = written
            .flat_map(|(.., diff)| diff)
            .map(|(spot, _, made)| (spot, made.as_ref().map(of)))
            .chain((self.theirs.iter()).map(|(spot, made)| (spot, made.clone())))
            .collect();
        let counts = |known: &Known, spot| made.contains(&(spot, known.get(spot).map(of)));
        let spots = now.keys().chain(wanted.keys());
        spots
            .filter(|spot| counts(now, spot) || !now.contains_key(spot) && !counts(wanted, spot))
            .cloned()
            .collect()
    }

    fn takes(&mut self, reverted: &Applied, expected: TakenBack, counts: bool) {
        self.hear(reverted);
        let stored = self.w.store.inner.action(&reverted.action);
        let stored = stored.unwrap().unwrap();
        let counts = counts && !stored.changes.is_empty();
        let Operation::Revert {
            reverted: ids,
            passed,
            ..
        } = stored.operation
        else {
            panic!("a revert")
        };
        let mut known = expected.known;
        let now = self.read();
        let counting = self.counting([&now, &known]);
        let by = |known: &Known, spot| known.get(spot).map(|held| held.by);
        let beside = (self.clashes.iter()).filter(|spot| {
            by(&known, spot) == Some(By::Other) && by(&now, spot) == Some(By::Person)
        });
        let beneath = (self.beneath.iter()).filter(|(spot, value)| {
            let held = now.get(spot).filter(|held| held.by == By::Person);
            held.is_some_and(|held| self.plain(&held.cell) == **value)
        });
        let beneath = beneath.map(|(spot, _)| spot);
        let of_run = (self.ran_at_once.iter()).filter(|(spot, option)| {
            let held = now.get(spot).filter(|held| held.by == By::Other);
            held.is_some_and(|held| held.cell == Cell::Select(option.clone()))
                && by(&known, spot) == Some(By::Person)
        });
        let of_run = of_run.map(|(spot, _)| spot);
        let beside: HashSet<Spot> = (beside.chain(beneath).chain(of_run)).cloned().collect();
        let is_theirs = |spot: &Spot| {
            let cell = |known: &Known| known.get(spot).map(|held| (held.cell.clone(), held.by));
            let is_left = reverted.left.cells > 0 && self.is_turned(spot);
            (is_left || self.theirs.iter().any(|(of, _)| of == spot))
                && cell(&self.known) == cell(&now)
        };
        let of_theirs: HashSet<Spot> = (known.keys().chain(self.known.keys()))
            .filter(|spot| is_theirs(spot))
            .cloned()
            .collect();
        let again = |spot: &Spot| {
            of_theirs.contains(spot)
                || expected.rows_again.contains(&spot.0)
                || expected.spots_again.contains(spot)
                || beside.contains(spot)
                || counting.contains(spot)
                || self.revived.contains(&(spot.0.clone(), spot.1.clone()))
        };
        for (row, field) in &self.veiled {
            let spot = (row.clone(), field.clone(), String::new());
            let was = self.known.get(&spot);
            let cell = |held: Option<&Held>| held.map(|held| (held.cell.clone(), held.by));
            if reverted.left.cells > 0 && cell(was) == cell(now.get(&spot)) {
                match was {
                    Some(was) => known.insert(spot, was.clone()),
                    None => known.remove(&spot),
                };
            }
        }
        let mut read = Vec::new();
        if ids.iter().any(|id| self.drags.contains(id)) {
            self.drags.insert(reverted.action.clone());
        }
        let diffs = self.written.iter().filter(|(id, ..)| ids.contains(id));
        let spots = diffs.flat_map(|(.., diff)| diff.iter().map(|(spot, ..)| spot.clone()));
        self.picked.extend(spots);
        for (spot, mut held) in now.into_iter().filter(|(spot, _)| again(spot)) {
            held.again = known.get(&spot).map_or(0, |held| held.again);
            read.push((spot, held));
        }
        known.retain(|spot, _| !again(spot));
        known.extend(read);
        let moved: Vec<_> = ids.iter().filter_map(|id| self.gone.get(id)).collect();
        self.back.extend(moved.iter().map(|gone| gone.row.clone()));
        if !moved.is_empty() {
            self.kinds.insert(reverted.action.clone());
        }
        self.becomes(&reverted.action, known);
        self.own.push(Own {
            id: reverted.action.clone(),
            ends: ids,
            passed,
            counts,
        });
    }

    fn undo(&mut self) -> Result<(), Error> {
        let mut ended: HashSet<&ActionId> = HashSet::new();
        let mut passed: HashSet<&ActionId> = HashSet::new();
        let mut open = Vec::new();
        for own in self.own.iter().rev() {
            if !ended.contains(&own.id) {
                ended.extend(&own.ends);
                passed.extend(&own.passed);
                if own.counts && !passed.contains(&own.id) {
                    open.push(own.id.clone());
                }
            }
        }
        let (mut steps, mut is_sure) = (Vec::new(), false);
        for id in open {
            let expected = self.expected(std::slice::from_ref(&id));
            if self.is_unsaid(&id) {
                return Ok(());
            }
            let step = std::slice::from_ref(&id);
            let may_refuse = self.drags.contains(&id) || self.is_veiled(step);
            let may_refuse = may_refuse || self.is_written_again(step);
            is_sure = expected.restores && !may_refuse;
            steps.push((id, expected));
            if is_sure {
                break;
            }
        }
        if !is_sure {
            return Ok(());
        }
        let told = self.w.told.clone();
        match self.w.undo(&owner()) {
            Ok(None) => panic!("a step that can go back"),
            Ok(Some(undone)) => {
                let stored = self.w.store.inner.action(&undone.action)?.unwrap();
                let Operation::Revert { reverted, .. } = &stored.operation else {
                    panic!("a revert")
                };
                let at = steps.iter().position(|(id, _)| reverted.contains(id));
                let (_, expected) = steps.swap_remove(at.expect("no step before the newest"));
                self.takes(&undone, expected, false);
                Ok(())
            }
            Err(Error::Conflict) => {
                let refused: HashSet<ActionId> = self.w.told.difference(&told).cloned().collect();
                let mut refused = steps.iter().filter(|(id, _)| refused.contains(id));
                let may = |(id, expected): &(ActionId, TakenBack)| {
                    let id = std::slice::from_ref(id);
                    let moved = self.drags.contains(&id[0]) || self.is_veiled(id);
                    !expected.restores || moved || self.is_written_again(id)
                };
                assert!(refused.any(may), "nothing else changed it");
                Ok(())
            }
            Err(error) => Err(error),
        }
    }

    fn waiting(&mut self) -> Vec<(String, AskState)> {
        let asks = self.w.asks().unwrap().into_iter();
        let mut asks: Vec<_> = asks.map(|waiting| (waiting.id, waiting.state)).collect();
        asks.sort_by(|one, other| one.0.cmp(&other.0));
        asks
    }

    fn turn(&mut self) {
        let waiting = self.waiting();
        let newest = self.newest().id;
        self.heard.clear();
        let fails = self.dice.below(6) == 0;
        if fails {
            match self.dice.below(3) {
                0 => self.w.store.device_failing = true,
                left => self.w.store.writes_left = Some(left - 1),
            }
        }
        let before = self.values();
        let choice = self.dice.below(42);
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
            23 | 24 => self.revert(),
            25 | 26 => self.undo(),
            27 if !fails => self.convert(),
            28 => self.remove(),
            29 => self.drag(),
            30..=32 => self.press(),
            33 => self.app_removes(),
            34 | 35 => self.restore(),
            36 => self.undo(),
            37 | 38 if !fails => self.cleared_then_converted(),
            39 | 40 if !fails => self.chosen_at_once(),
            41 if !fails => self.away_and_undone(),
            _ => Ok(()),
        };
        self.w.store.device_failing = false;
        self.w.store.writes_left = None;
        self.w.finish_typing().unwrap();
        let finished = outcome.is_ok();
        match outcome {
            Ok(()) | Err(Error::Refused(_)) => {}
            Err(Error::Storage(_)) if fails => {}
            Err(error) => panic!("{choice}: {error:?}"),
        }
        if matches!(choice, 7..=15 | 19..=22) {
            assert_eq!(self.values(), before, "only an answer or a person writes");
        }
        if finished
            && !matches!(choice, 7 | 12..=18 | 21 | 22 | 39 | 40)
            && self.waiting() != waiting
        {
            let told = self.heard.contains(&Changed::Asks);
            assert!(told, "{choice}: what waits changed");
        }
        self.holds();
        if finished && !fails && !matches!(choice, 7 | 39 | 40) && self.dice.below(6) == 0 {
            self.save(&newest);
        }
        match self.dice.below(12) {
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
                        self.poisoned.insert(of.clone());
                        let failed = failures.entry(of).or_default();
                        *failed += 1;
                        assert!(*failed <= MAX_FAILURES, "a failing row ends");
                        self.w.undecided(&task, "It stopped").unwrap();
                    } else {
                        self.w.decided(&task, &ask, &answered(&ask)).unwrap();
                        self.known = self.filled();
                    }
                }
            }
            self.holds();
        }
        let asks = self.w.asks().unwrap();
        for waiting in asks {
            assert_eq!(waiting.state, AskState::Failed("It stopped".into()));
            assert!(self.poisoned.contains(&waiting.id));
            assert_eq!(self.w.ask(&waiting.id).unwrap(), Asking::Gone);
        }
        let table = self.table.clone();
        let rows = self.rows(&table);
        for open in self.w.open_rows().unwrap() {
            assert!(rows.iter().any(|row| row.id == open.row));
            let settled = |field: &FieldId| self.sorted(&open.row, field).is_some();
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
            let limit = 1 + self.dice.below(7);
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
        before,
        ..newest(limit)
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
