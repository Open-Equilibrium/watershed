use std::collections::{HashMap, HashSet};

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ROOT, ReadDoc};
use serde_json::Value;

use super::commands::agent;
use super::{Flaky, apply, created, new_page};
use crate::ai_mark::choices;
use crate::local_model::{Answer, Ask};
use crate::{
    ActionId, Actor, Applied, AskState, Asking, Assign, Assignee, AutomationId, AutomationSetup,
    AutomationStep, BlockId, Cell, CellInput, Changed, Created, Document, EntryQuery, Error,
    FieldId, FieldKind, Fill, Filter, KeptKind, MAX_FAILURES, MarkState, Match, MemoryStore,
    ModelPick, Mutation, NewThread, Operation, OptionId, Origin, OutsideState, PageId, PersonId,
    Place, Regroup, Request, Row, RowId, RowQuery, StartState, Step, Store, Task, Template,
    ThreadPermissions, Trigger, Unsure, ValueChange, Work, Workspace, Write,
};

const ROUNDS: u64 = 4;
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
type Spot = (RowId, FieldId, String);
type Known = HashMap<Spot, Held>;
type Diff = Vec<(Spot, Option<Held>, Option<Held>)>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum By {
    Person,
    Other,
    Unclear,
}

#[derive(Clone, Debug, PartialEq)]
struct Held {
    cell: Cell,
    by: By,
    mark: Option<(String, Cell)>,
}

impl Held {
    fn by(cell: Cell, by: By) -> Self {
        let mark = None;
        Self { cell, by, mark }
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
    left: bool,
    unclear: bool,
}

fn unclear(held: Option<&Held>) -> bool {
    held.is_some_and(|held| held.by == By::Unclear)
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
        left: false,
        unclear: false,
    };
    let changes = diffs.iter().rev().flat_map(|(as_words, diff)| {
        let changes = diff.iter();
        changes.map(|(spot, was, made)| (converted(&spot.1, *as_words), spot, was, made))
    });
    for (converted, spot, was, made) in changes {
        let now = taken.known.get(spot);
        taken.unclear |= [now, was.as_ref(), made.as_ref()].into_iter().any(unclear);
        let differs = now != was.as_ref() && (converted || now != made.as_ref());
        if !rows.contains(&spot.0) || differs {
            taken.left = true;
        } else if now == made.as_ref() && now != was.as_ref() {
            taken.restores = true;
            match was {
                Some(was) => taken.known.insert(spot.clone(), was.clone()),
                None => taken.known.remove(spot),
            };
        }
    }
    taken
}

struct Own {
    id: ActionId,
    ends: Vec<ActionId>,
    counts: bool,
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
    title: FieldId,
    name: FieldId,
    sort: FieldId,
    done: FieldId,
    points: FieldId,
    labels: FieldId,
    options: [OptionId; 2],
    words: Option<[OptionId; 2]>,
    tags: Vec<OptionId>,
    agent: Actor,
    automations: Vec<AutomationId>,
    versions: HashMap<AutomationId, usize>,
    begun_under: HashMap<String, usize>,
    ids: HashMap<(String, RowId), String>,
    known: Known,
    written: Vec<(ActionId, bool, Diff)>,
    own: Vec<Own>,
    converted: Option<Conversion>,
    kinds: HashSet<ActionId>,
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
        let labels = add("Labels", FieldKind::Select);
        let several = Mutation::SetFieldSeveral {
            block: table.clone(),
            field: labels.clone(),
            several: true,
            rest: None,
        };
        apply(&mut w, several).unwrap();
        let role = Template::CanManage.id();
        let agent = agent(&mut w, role);
        let mut option = |field: &FieldId, name: &str| {
            let option = Mutation::AddOption {
                block: table.clone(),
                field: field.clone(),
                name: name.into(),
                color: 0,
            };
            let Created::Option(option) = created(&mut w, option) else {
                panic!("an option")
            };
            option
        };
        let options = ["One", "Two"].map(|name| option(&sort, name));
        let tags = ["Red", "Green", "Blue"].map(|name| option(&labels, name));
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
            labels,
            options,
            words: None,
            tags: tags.into(),
            agent,
            automations: Vec::new(),
            versions: HashMap::new(),
            begun_under: HashMap::new(),
            ids: HashMap::new(),
            known: HashMap::new(),
            written: Vec::new(),
            own: Vec::new(),
            converted: None,
            kinds: HashSet::new(),
            heard: Vec::new(),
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
        let applied = self.w.apply(Request {
            actor,
            origin,
            mutation,
        })?;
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
                    let held = Held {
                        by: match noted(if several { choice } else { choices(&cell)[0] }) {
                            true => By::Other,
                            false => By::Person,
                        },
                        mark: mark.map(|mark| (mark.id.clone(), cell.clone())),
                        cell,
                    };
                    let spot = (row.id.clone(), field.clone(), choice.to_owned());
                    found.insert(spot, held);
                }
            }
        }
        found
    }

    fn agrees(&mut self) {
        let read = self.read();
        let shown: HashMap<_, _> = (self.known.iter())
            .map(|(spot, held)| {
                let mut held = held.clone();
                held.mark = held.mark.filter(|(_, filled)| *filled == held.cell);
                if held.by == By::Unclear
                    && let Some(read) = read.get(spot)
                {
                    held = Held {
                        cell: held.cell,
                        ..read.clone()
                    };
                }
                (spot.clone(), held)
            })
            .collect();
        assert_eq!(diff(&shown, &read), [], "each value and who wrote it");
    }

    fn becomes(&mut self, action: &ActionId, known: Known) {
        let diff = diff(&self.known, &known);
        let as_words = self.words.is_some();
        self.written.push((action.clone(), as_words, diff));
        self.known = known;
    }

    fn owns(&mut self, id: &ActionId, ends: Vec<ActionId>, counts: bool) {
        let id = id.clone();
        self.own.push(Own { id, ends, counts });
    }

    fn values(&mut self) -> HashMap<(RowId, FieldId), Cell> {
        let read = self.read().into_iter();
        read.filter(|((_, field, _), _)| *field != self.labels)
            .map(|((row, field, _), held)| ((row, field), self.plain(&held.cell)))
            .collect()
    }

    fn sorted(&self, row: &RowId, field: &FieldId) -> Option<(Cell, By)> {
        let spot = (row.clone(), field.clone(), String::new());
        let held = self.known.get(&spot)?;
        (held.by != By::Other).then(|| (self.plain(&held.cell), held.by))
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
        let add = Mutation::AddRow {
            block,
            place,
            cells,
        };
        self.quietly(add).map(drop)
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
            roll => {
                let by_agent = roll == 2 && !withheld;
                return self.sort(&row, by_agent);
            }
        };
        let set = Mutation::SetCell {
            block: self.table.clone(),
            row,
            field: field.clone(),
            value,
        };
        let by_agent = field == self.name && self.dice.roll(3) == 0;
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
        let (Some(row), option) = (self.row(), self.dice.roll(3)) else {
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
            _ => known.insert(spot, Held::by(cell.clone(), By::Person)),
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
            Ok(applied) => self.becomes(&applied.action, known),
            Err(Error::NoChange) => {}
            Err(error) => return Err(error),
        }
        Ok(())
    }

    fn sort(&mut self, row: &RowId, by_agent: bool) -> Result<(), Error> {
        let mut known = self.known.clone();
        let by = if by_agent { By::Other } else { By::Person };
        let (block, row) = (self.table.clone(), row.clone());
        let set = if self.dice.roll(2) == 0 {
            let (field, value) = self.sorting();
            let spot = (row.clone(), field.clone(), String::new());
            let cell = self.stored_as(&value);
            let same = known.get(&spot).is_some_and(|held| held.cell == cell);
            if value == Cell::Empty {
                known.remove(&spot);
            } else if !(same && by_agent) {
                known.insert(spot, Held::by(cell.clone(), by));
            }
            let cells = vec![(field, cell)];
            match by_agent {
                true => Mutation::SetRows {
                    block,
                    sets: vec![(vec![row], cells)],
                },
                false => Mutation::SetCells { block, row, cells },
            }
        } else {
            let field = self.labels.clone();
            let tag = self.dice.pick(&self.tags).unwrap().clone();
            let value = Cell::Options(vec![tag.clone()]);
            let (add, remove) = match self.dice.roll(3) {
                0 => (Cell::Empty, value),
                _ => (value, Cell::Empty),
            };
            let spot = (row.clone(), field.clone(), tag.to_string());
            if add == Cell::Empty {
                known.remove(&spot);
            } else {
                let held = Held::by(Cell::Select(tag), by);
                known.entry(spot).or_insert(held);
            }
            Mutation::ChangeValues {
                block,
                row,
                cells: Vec::new(),
                values: vec![ValueChange { field, add, remove }],
            }
        };
        let applied = match by_agent {
            true => self.apply(self.agent.clone(), Origin::Cli, set),
            false => self.apply(owner(), Origin::Ui, set),
        };
        match applied {
            Ok(applied) => {
                self.becomes(&applied.action, known);
                if !by_agent {
                    self.owns(&applied.action, Vec::new(), true);
                }
                Ok(())
            }
            Err(Error::NoChange) => {
                assert_eq!(diff(&self.known, &known), [], "a change is written");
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

    fn kind(&mut self, field: &FieldId, kind: FieldKind) -> Result<ActionId, Error> {
        let several = kind == FieldKind::Select && *field == self.labels;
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
        if self.dice.roll(3) == 0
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
            return self.name_words();
        }
        let through_text = self.dice.roll(2) == 0;
        let before = self.known.clone();
        let mut after = before.clone();
        if self.dice.roll(3) == 0 {
            let field = self.labels.clone();
            let noted: HashSet<RowId> = (before.iter())
                .filter(|((_, of, _), held)| *of == field && held.by != By::Person)
                .map(|((row, _, _), _)| row.clone())
                .collect();
            for ((row, of, _), held) in &mut after {
                if *of == field && noted.contains(row) {
                    held.by = By::Other;
                }
            }
            self.known = after;
            self.kind(&field, FieldKind::Text)?;
            self.kind(&field, FieldKind::Select)?;
            return Ok(());
        }
        let field = self.done.clone();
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
            let (by, mark) = (held.by, None);
            after.insert(spot, Held { cell, by, mark });
        }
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
            if self.dice.roll(3) > 0 {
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
        let Some(id) = self.dice.pick(&ids).cloned() else {
            return Ok(());
        };
        let changed = self.w.confirm_asks(&[], std::slice::from_ref(&id))?;
        self.heard.extend(changed);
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
            let own = fields.iter().map(|field| self.sorted(&row.id, field));
            let Some(own) = own.collect::<Option<Vec<_>>>() else {
                continue;
            };
            let certain = own.iter().all(|(_, by)| *by == By::Person);
            let own = own.into_iter().map(|(cell, _)| cell).collect();
            found.push((certain, (self.named(&row), own)));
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
        self.quietly(set)?;
        self.versions.insert(automation, version);
        Ok(())
    }

    fn once(&mut self) -> Result<(), Error> {
        let at = self.dice.roll(self.automations.len());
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
        let Some((mut other, then)) = self.other.take() else {
            let mut store = self.w.store.inner.clone();
            for kind in [KeptKind::Run, KeptKind::Start, KeptKind::Replica] {
                for (id, _) in store.kept_under(kind, "")? {
                    let value = None;
                    store.migrate(&[Write::Keep { kind, id, value }])?;
                }
            }
            self.other = Some((Workspace::open(store)?, self.written.len()));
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
                value: self.stored_as(&value),
            };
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
                continue;
            }
            let spot = (row, field, String::new());
            let mut since = self.written[then..].iter().flat_map(|(.., diff)| diff);
            let at_once = since.any(|(of, ..)| *of == spot);
            let ours = self.known.get(&spot);
            let ours = ours.filter(|held| at_once && held.mark.is_none());
            let ours = ours.map(|held| self.plain(&held.cell));
            let now = read.get(&spot).unwrap();
            let shown = Some(self.plain(&now.cell));
            assert!(shown == Some(value) || (ours.is_some() && shown == ours));
            let by = match self.known.get(&spot) {
                Some(held) if held.by != By::Person => By::Unclear,
                _ => By::Person,
            };
            self.known.insert(spot, Held::by(now.cell.clone(), by));
        }
        Ok(())
    }

    fn revert(&mut self) -> Result<(), Error> {
        let mut entries = self.w.entries(&asked(None, None, 20))?.entries;
        entries.retain(|entry| {
            let automation = matches!(entry.actor, Actor::Automation(_));
            entry.revertable
                && (automation || self.written.iter().any(|(id, ..)| *id == entry.actions[0]))
        });
        let several = 1 + self.dice.roll(2);
        let mut chosen: Vec<_> = (0..several)
            .filter_map(|_| self.dice.pick(&entries).cloned())
            .collect();
        chosen.dedup_by(|one, other| one.actions == other.actions);
        if chosen.is_empty() {
            return Ok(());
        }
        let ids: Vec<ActionId> = chosen
            .iter()
            .flat_map(|entry| entry.actions.iter().cloned())
            .collect();
        let standing = self.standing(&ids);
        let expected = self.expected(&standing);
        match self.w.revert(&owner(), &ids) {
            Ok(reverted) => {
                for entry in &chosen {
                    if matches!(entry.actor, Actor::Automation(_)) {
                        self.reverted.insert(entry.actions[0].to_string());
                    }
                }
                self.takes(&reverted, expected, true);
                Ok(())
            }
            Err(Error::Storage(text)) => Err(Error::Storage(text)),
            Err(error) => {
                let refused = !expected.restores || expected.unclear;
                assert!(refused, "nothing else changed it, so {error:?} is wrong");
                Ok(())
            }
        }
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
        let again = |id: &ActionId| {
            let mut id = id.clone();
            while let Some(redone) = by(&id).and_then(by) {
                id = redone.clone();
            }
            id
        };
        ids.iter().map(again).collect()
    }

    fn expected(&mut self, ids: &[ActionId]) -> TakenBack {
        let table = self.table.clone();
        let rows = self.rows(&table).into_iter().map(|row| row.id).collect();
        let diffs = self.written.iter().filter(|(id, ..)| ids.contains(id));
        let diffs: Vec<_> = diffs.map(|(_, as_words, diff)| (*as_words, diff)).collect();
        let converted =
            |field: &FieldId, as_words| *field == self.done && as_words != self.words.is_some();
        taken_back(&self.known, &rows, converted, &diffs)
    }

    fn takes(&mut self, reverted: &Applied, expected: TakenBack, counts: bool) {
        self.hear(reverted);
        let stored = self.w.store.inner.action(&reverted.action);
        let Operation::Revert {
            reverted: ids,
            passed,
            ..
        } = stored.unwrap().unwrap().operation
        else {
            panic!("a revert")
        };
        let known = match expected.unclear {
            true => {
                let mut read = self.read();
                for (spot, held) in &mut read {
                    if let Some(known) =
                        self.known.get(spot).filter(|known| known.cell == held.cell)
                    {
                        *held = known.clone();
                    } else {
                        held.by = By::Unclear;
                    }
                }
                read
            }
            false => expected.known,
        };
        self.becomes(&reverted.action, known);
        let ends = ids.into_iter().chain(passed).collect();
        self.owns(&reverted.action, ends, counts);
    }

    fn undo(&mut self) -> Result<(), Error> {
        let mut ended: HashSet<&ActionId> = HashSet::new();
        let mut open = Vec::new();
        for own in self.own.iter().rev() {
            if !ended.contains(&own.id) {
                ended.extend(&own.ends);
                if own.counts {
                    open.push(own.id.clone());
                }
            }
        }
        let mut steps = Vec::new();
        for id in open {
            let expected = self.expected(std::slice::from_ref(&id));
            if expected.unclear || self.kinds.contains(&id) {
                return Ok(());
            }
            let last = expected.restores;
            steps.push((id, expected));
            if last {
                break;
            }
        }
        if !steps.last().is_some_and(|(_, expected)| expected.restores) {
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
                let mut refused = self.w.told.difference(&told);
                let refused = refused.next().expect("a step is refused once");
                let step = steps.iter().find(|(id, _)| id == refused);
                let (_, expected) = step.expect("no step before the newest");
                assert!(!expected.restores, "nothing else changed it");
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
        self.heard.clear();
        let fails = self.dice.roll(6) == 0;
        if fails {
            match self.dice.roll(3) {
                0 => self.w.store.device_failing = true,
                left => self.w.store.writes_left = Some(left - 1),
            }
        }
        let before = self.values();
        let choice = self.dice.roll(30);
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
            _ => Ok(()),
        };
        self.w.store.device_failing = false;
        self.w.store.writes_left = None;
        let finished = outcome.is_ok();
        match outcome {
            Ok(()) | Err(Error::Refused(_)) => {}
            Err(Error::Storage(_)) if fails => {}
            Err(error) => panic!("{choice}: {error:?}"),
        }
        if matches!(choice, 7..=15 | 19..=22) {
            assert_eq!(self.values(), before, "only an answer or a person writes");
        }
        if finished && !matches!(choice, 7 | 12..=18 | 21 | 22) && self.waiting() != waiting {
            let told = self.heard.contains(&Changed::Asks);
            assert!(told, "{choice}: what waits changed");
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
                        self.known = self.filled();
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
            let settled = |field: &FieldId| {
                (self.sorted(&open.row, field)).is_some_and(|(_, by)| by == By::Person)
            };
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
