use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use liquid_core::{
    ActionId, Actor, AgentProfileId, Applied, AutomationId, AutomationSetup, BlockId, Cell,
    Created, Error, FieldId, FieldKind, Fill, FillLimit, GroupUnit, Layout, ModelState, Mutation,
    Origin, PageId, Place, Request, RowId, RowQuery, SectionEdit, Step as Act, Template, Trigger,
    Workspace,
};
use serde_json::json;

use super::space::{all_of, mutation, query};
use super::typing::Failing;
use crate::api::replica::LiquidWorkspace;
use crate::api::workspace::{BridgeResource, BridgeResourceKind};
use crate::fake_model::FakeModel;
use crate::replica_store::{Fails, Replica};
use crate::state::{Inner, locked};

const ROW: usize = 2;
const FILLED: usize = 3;
const NOTES: &str = "Notes";
const TITLE: usize = 4;
const TABLE: usize = 5;
const WORKSPACE: usize = 4;

struct Dice(u64);

impl Dice {
    fn below(&mut self, sides: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % sides
    }
}

#[derive(Clone, Debug)]
struct Step {
    on: usize,
    before: String,
}

#[derive(Default)]
struct Seen {
    held: usize,
    unread: usize,
    refused: usize,
    undone: usize,
    redone: usize,
    elsewhere: usize,
    moved: usize,
    moved_held: usize,
    filled: usize,
    filled_typing: usize,
    filled_held: usize,
}

struct Model {
    failing: Failing,
    texts: [(PageId, BlockId); 4],
    tables: [BlockId; 2],
    tickets: Tickets,
    scribe: Actor,
    now: [String; 6],
    shown: [String; 4],
    heard: Arc<Mutex<Vec<usize>>>,
    stored: Vec<Step>,
    draft: Option<(ActionId, Step)>,
    redo: Vec<Step>,
    sealed: bool,
    unread: bool,
    was_held: bool,
    letters: u32,
    seen: Seen,
}

fn read(inner: &mut Inner, (page, block): &(PageId, BlockId)) -> String {
    let section = inner.workspace.section(page, block).unwrap().unwrap();
    let [line] = &section[..] else {
        panic!("one line, not {}", section.len())
    };
    line.text()
}

impl Model {
    fn new(seed: u64) -> Self {
        let failing = Failing::new(&format!("typing-model-{seed}"));
        let made = failing
            .workspace
            .make(mutation!(AddSection, page = &failing.other, text = ""));
        let id = |page: &str, block: &str| {
            let page = PageId::parse(page).unwrap();
            (page, BlockId::parse(block).unwrap())
        };
        let texts = [
            id(&failing.page, &failing.block),
            id(&failing.other, &made.block.unwrap()),
        ];
        let (tables, row) = row_with_a_page(&failing);
        let tickets = Tickets::new(&failing);
        let [first, second] = texts;
        let texts = [first, second, row, tickets.text.clone()];
        let scribe = scribe(&failing.workspace);
        let mut model = Self {
            texts,
            tables,
            tickets,
            scribe,
            now: ["", "", "", NOTES, "Lisbon", "0"].map(String::from),
            shown: Default::default(),
            heard: Arc::default(),
            stored: Vec::new(),
            draft: None,
            redo: Vec::new(),
            sealed: false,
            unread: false,
            was_held: false,
            letters: 0x4E00,
            seen: Seen::default(),
            failing,
        };
        model.show();
        model
    }

    fn workspace(&self) -> &LiquidWorkspace {
        &self.failing.workspace
    }

    fn fails(&self) -> Fails {
        self.failing.fails()
    }

    fn show(&mut self) {
        locked(&self.workspace().inner).typing = Some(channel().0);
        self.heard = Arc::default();
        for (at, (page, block)) in self.texts.clone().into_iter().enumerate() {
            self.follow(
                at,
                BridgeResource {
                    page: Some(page.to_string()),
                    block: Some(block.to_string()),
                    ..all_of(BridgeResourceKind::Block)
                },
            );
        }
        self.follow(WORKSPACE, all_of(BridgeResourceKind::Workspace));
        self.heard.lock().unwrap().clear();
        self.shown = self.read();
    }

    fn follow(&self, at: usize, resource: BridgeResource) {
        let heard = self.heard.clone();
        let deliver = move |_| {
            heard.lock().unwrap().push(at);
            true
        };
        let id = i64::try_from(at).unwrap();
        self.workspace().watch(id, resource, deliver).unwrap();
    }

    fn read(&self) -> [String; 4] {
        let mut inner = locked(&self.workspace().inner);
        self.texts.each_ref().map(|text| read(&mut inner, text))
    }

    fn row(&self) -> (usize, RowId) {
        let mut inner = locked(&self.workspace().inner);
        let query = ten();
        let mut rows = self.tables.iter().enumerate().flat_map(|(at, table)| {
            let rows = inner.workspace.rows(table, &query).unwrap().rows;
            rows.into_iter().map(move |row| (at, row.id))
        });
        let row = rows.next().unwrap();
        assert!(rows.next().is_none(), "one row in one Table");
        row
    }

    fn held(&self) -> bool {
        let inner = locked(&self.workspace().inner);
        inner.workspace.typing_held().is_some()
    }

    fn waits(&self) -> bool {
        let inner = locked(&self.workspace().inner);
        inner.workspace.typing_held().is_some() || inner.workspace.typing_rests_in().is_some()
    }

    fn joins(&self, step: &Step) -> bool {
        let last = self.stored.last().filter(|_| !self.sealed);
        last.is_some_and(|last| last.on == step.on && step.on < TITLE)
    }

    fn store(&mut self, step: Step) {
        if !self.joins(&step) {
            self.stored.push(step);
        }
        self.sealed = false;
        self.redo.clear();
    }

    fn store_draft(&mut self) {
        if !self.waits()
            && let Some((_, step)) = self.draft.take()
        {
            self.store(step);
        }
    }

    fn key(&mut self, dice: &mut Dice) -> Result<(), String> {
        let on = [0, 0, 1, ROW, FILLED][dice.below(5)];
        let end = self.now[on].chars().count();
        let at = if dice.below(4) == 0 {
            dice.below(end + 1)
        } else {
            end
        };
        let least = usize::from(on == FILLED);
        let delete = usize::from(dice.below(3) == 0 && at > 0 && end > least);
        let from = at - delete;
        let letter = (delete == 0).then(|| char::from_u32(self.letters).unwrap());
        self.letters += 1;
        let (page, block) = self.texts[on].clone();
        let edit = SectionEdit::Splice {
            at: 1 + from,
            delete,
            insert: letter.map(String::from).unwrap_or_default(),
        };
        let fails = self.fails();
        let elsewhere = self.draft.as_ref().is_some_and(|(_, step)| step.on != on);
        self.seen.elsewhere += usize::from(elsewhere && fails == Fails::NextWrite);
        let outcome = self.workspace().mutate(Mutation::EditSection {
            page,
            block,
            edits: vec![edit],
        });
        self.unread &= fails == Fails::Draft;
        match outcome {
            Ok(Applied { action, .. }) => {
                assert!(!self.unread, "a key is taken while its Page is unknown");
                let before = self.now[on].clone();
                let mut text: Vec<char> = before.chars().collect();
                text.splice(from..from + delete, letter);
                self.now[on] = text.into_iter().collect();
                if self.draft.as_ref().is_some_and(|(id, _)| *id == action) {
                    return Ok(());
                }
                let step = Step { on, before };
                if self.held() {
                    self.store(step);
                    return Ok(());
                }
                if let Some((_, step)) = self.draft.take() {
                    self.store(step);
                }
                self.draft = Some((action, step));
                self.store_draft();
                Ok(())
            }
            Err(error) => {
                let may = match fails {
                    Fails::Nothing | Fails::RoutineOnceWritten | Fails::Routine => false,
                    Fails::NextWrite => !elsewhere,
                    Fails::Draft => self.unread,
                    Fails::PageWrites | Fails::EveryWrite => true,
                };
                assert!(may, "a key is refused for another Page: {error:?}");
                self.store_draft();
                Err(told(error))
            }
        }
    }

    fn rename(&mut self) -> Result<(), String> {
        self.letters += 1;
        let title = format!("Page {}", self.letters);
        let rename = Mutation::RenamePage {
            page: self.texts[1].0.clone(),
            title: title.clone(),
        };
        let (fails, drafted) = (self.fails(), self.draft.is_some());
        let outcome = self.workspace().mutate(rename);
        self.unread &= fails == Fails::Draft;
        self.store_draft();
        match outcome {
            Ok(_) => {
                let before = std::mem::replace(&mut self.now[TITLE], title);
                self.store(Step { on: TITLE, before });
                Ok(())
            }
            Err(error) => {
                let may = fails == Fails::EveryWrite || (fails == Fails::NextWrite && !drafted);
                assert!(may, "a rename is refused for a draft: {error:?}");
                Err(told(error))
            }
        }
    }

    fn move_row(&mut self) -> Result<(), String> {
        let (from, row) = self.row();
        let to = 1 - from;
        let moving = Mutation::MoveRows {
            from: self.tables[from].clone(),
            rows: vec![row],
            to: self.tables[to].clone(),
            fields: Vec::new(),
            apart: false,
        };
        let (fails, drafted) = (self.fails(), self.draft.is_some());
        let outcome = self.workspace().mutate(moving);
        self.unread &= fails == Fails::Draft;
        self.store_draft();
        match outcome {
            Ok(_) => {
                self.seen.moved += 1;
                let waits = self.draft.iter().any(|(_, step)| step.on == ROW);
                self.seen.moved_held += usize::from(waits);
                let before = std::mem::replace(&mut self.now[TABLE], to.to_string());
                self.store(Step { on: TABLE, before });
                Ok(())
            }
            Err(error) => {
                let may = fails == Fails::EveryWrite || (fails == Fails::NextWrite && !drafted);
                assert!(may, "a move is refused for a draft: {error:?}");
                Err(told(error))
            }
        }
    }

    fn changed(&self) -> bool {
        let differs = |step: &Step| self.now[step.on] != step.before;
        let drafted = self.draft.iter().map(|(_, step)| step);
        let mut alone = drafted.filter(|step| !self.joins(step));
        alone.any(differs) || self.stored.iter().any(differs)
    }

    fn undo(&mut self) -> Result<(), String> {
        let fails = self.fails();
        if !self.changed() {
            return Ok(());
        }
        let outcome = self.workspace().undo();
        self.unread &= fails == Fails::Draft;
        self.store_draft();
        if self.held() {
            assert!(outcome.is_err(), "Undo passes over a draft: {outcome:?}");
        }
        if outcome.is_err() {
            assert!(fails != Fails::Nothing, "Undo is refused: {outcome:?}");
            return outcome.map(|_| ());
        }
        while let Some(Step { on, before }) = self.stored.pop() {
            if self.now[on] != before {
                let before = std::mem::replace(&mut self.now[on], before);
                self.redo.push(Step { on, before });
                self.sealed = true;
                self.seen.undone += 1;
                break;
            }
        }
        Ok(())
    }

    fn redo(&mut self) -> Result<(), String> {
        if self.redo.is_empty() {
            return Ok(());
        }
        let fails = self.fails();
        let outcome = self.workspace().redo();
        self.unread &= fails == Fails::Draft;
        self.store_draft();
        if self.held() {
            assert!(outcome.is_err(), "Redo passes over a draft: {outcome:?}");
        }
        match outcome {
            Err(error) => {
                assert!(fails != Fails::Nothing, "Redo is refused: {error}");
                return Err(error);
            }
            Ok(done) => assert_eq!(done.is_some(), !self.redo.is_empty(), "Redo"),
        }
        if let Some(Step { on, before }) = self.redo.pop() {
            let before = std::mem::replace(&mut self.now[on], before);
            self.stored.push(Step { on, before });
            self.sealed = true;
            self.seen.redone += 1;
        }
        Ok(())
    }

    fn reopen(&mut self) {
        let store = {
            let mut inner = locked(&self.workspace().inner);
            inner.workspace.replace_store(Replica::Closed)
        };
        self.unread = self.fails() == Fails::Draft;
        let core = Workspace::open(store).unwrap();
        self.failing.workspace = LiquidWorkspace::around(Inner::new(core, None), false);
        self.was_held = false;
        self.show();
        self.heard.lock().unwrap().push(WORKSPACE);
    }

    fn liq(&mut self, writes: bool) {
        let fails = self.fails();
        let page = self.texts[0].0.clone();
        let scribe = self.scribe.clone();
        let done = self.workspace().with_core(|core| {
            if writes {
                let mutation = Mutation::CreatePage {
                    id: None,
                    area: liquid_core::AreaId::parse(&self.failing.area).unwrap(),
                    parent: None,
                    title: "From liq".into(),
                    table: None,
                };
                let request = Request {
                    actor: scribe,
                    origin: Origin::Cli,
                    mutation,
                };
                core.apply(request).map(|_| ())
            } else {
                let args = json!({"page": page.to_string()});
                core.cli(scribe, "page read", args).unwrap();
                Ok(())
            }
        });
        let done = done.unwrap();
        let may = fails != Fails::Nothing || self.unread;
        assert!(done.is_ok() || may, "liq is refused: {done:?}");
    }

    fn after(&mut self, fails: Fails, refused: Option<&String>, what: &str) {
        self.unread &= fails == Fails::Draft;
        self.store_draft();
        let may = fails == Fails::EveryWrite || fails == Fails::NextWrite;
        assert!(refused.is_none() || may, "{what} is refused: {refused:?}");
    }

    fn fill(&mut self, dice: &mut Dice) -> Result<(), String> {
        let fails = self.fails();
        if self.tickets.is_filled(self.workspace()) {
            let cleared = self.tickets.clear(self.workspace(), &self.scribe);
            assert!(cleared.is_ok() || fails != Fails::Nothing, "{cleared:?}");
            return Ok(());
        }
        let automation = self.tickets.automation.to_string();
        let asked = self.workspace().fill_empty_rows(automation);
        self.after(fails, asked.as_ref().err(), "filling");
        let worked = self.work(dice);
        asked.map(drop).and(worked)
    }

    fn work(&mut self, dice: &mut Dice) -> Result<(), String> {
        let (asked, asks) = channel();
        let (answer, answers) = channel::<()>();
        let model = FakeModel::new(ModelState::Ready);
        *locked(&model.asked) = Some(Box::new(move || {
            asked.send(()).unwrap();
            answers.recv().unwrap();
        }));
        let mut worker = LiquidWorkspace::shared(self.workspace().inner.clone());
        worker.attach_model(model, "Work Mac");
        let mut fails = self.fails();
        let mut key = Ok(());
        let mut typed = false;
        let turn = std::thread::scope(|scope| {
            let working = scope.spawn(move || worker.work_on_next());
            if asks.recv().is_ok() {
                self.after(fails, None, "the next row");
                key = self.key(dice);
                typed = key.is_ok() && self.waits();
                fails = self.fails();
                answer.send(()).unwrap();
            }
            working.join().unwrap()
        });
        self.after(fails, turn.as_ref().err(), "a run");
        if turn.as_ref().is_ok_and(|turn| !turn.ran.is_empty()) {
            assert!(self.tickets.is_filled(self.workspace()));
            self.seen.filled += 1;
            self.seen.filled_typing += usize::from(typed);
            let held = self.draft.iter().any(|(_, step)| step.on == FILLED);
            self.seen.filled_held += usize::from(held);
        }
        key.and(turn.map(drop))
    }

    fn turn(&mut self, dice: &mut Dice) -> &'static str {
        if dice.below(3) == 0 {
            self.failing.fail(match dice.below(8) {
                0 => Fails::PageWrites,
                1 => Fails::EveryWrite,
                2 | 3 => Fails::NextWrite,
                _ => Fails::Nothing,
            });
        }
        let kind = dice.below(25);
        let (name, outcome) = match kind {
            0 => {
                let ended = locked(&self.workspace().inner).finish_typing();
                self.unread &= ended.is_err();
                ("typing thread", Ok(()))
            }
            1 => {
                self.workspace().find(query!(Areas));
                ("query", Ok(()))
            }
            2 => {
                let page = self.texts[0].0.to_string();
                let reader = self.workspace().versions_reader(page).unwrap();
                while reader.read().unwrap().more {}
                ("versions", Ok(()))
            }
            3 | 4 => {
                self.liq(kind == 3);
                ("liq", Ok(()))
            }
            5 => ("rename", self.rename()),
            6 | 7 => ("undo", self.undo()),
            8 | 10 => ("redo", self.redo()),
            9 => {
                if dice.below(2) == 0 {
                    self.failing.fail(Fails::Draft);
                }
                self.reopen();
                ("reopen", Ok(()))
            }
            20 | 21 => ("move", self.move_row()),
            22..25 => ("fill", self.fill(dice)),
            _ => ("key", self.key(dice)),
        };
        self.store_draft();
        self.seen.refused += usize::from(outcome.is_err());
        self.compare(name, outcome.err());
        name
    }

    fn compare(&mut self, name: &str, refused: Option<String>) {
        let mut told = usize::from(refused.is_some_and(|error| error.contains("disk")));
        let direct = loop {
            let heard = std::mem::take(&mut *self.heard.lock().unwrap());
            let direct = self.read();
            if heard.is_empty() {
                break direct;
            }
            for at in heard {
                if at == WORKSPACE {
                    told += usize::from(self.failing.told().is_some());
                } else {
                    self.shown[at].clone_from(&direct[at]);
                }
            }
        };
        self.store_draft();
        for (on, text) in direct.iter().enumerate() {
            let base = self.draft.as_ref().filter(|(_, step)| step.on == on);
            let base = base.filter(|_| self.unread).map(|(_, step)| &step.before);
            if base != Some(text) {
                assert_eq!(*text, self.now[on], "the text after {name}");
            }
        }
        assert_eq!(self.shown, direct, "a follower was not told after {name}");
        let table = self.row().0.to_string();
        assert_eq!(table, self.now[TABLE], "the row's Table after {name}");
        let held = self.held();
        if held && !self.was_held {
            assert_eq!(told, 1, "how often a failure is told after {name}");
        }
        self.seen.held += usize::from(held);
        self.seen.unread += usize::from(held && self.unread);
        self.was_held = held;
    }

    fn end(mut self) -> Seen {
        self.failing.fail(Fails::Nothing);
        locked(&self.workspace().inner).finish_typing().unwrap();
        self.unread = false;
        self.store_draft();
        self.compare("the end", None);
        while self.changed() {
            self.undo().unwrap();
            self.compare("undoing all", None);
        }
        self.reopen();
        self.compare("reopening", None);
        self.seen
    }
}

fn row_with_a_page(failing: &Failing) -> ([BlockId; 2], (PageId, BlockId)) {
    let workspace = &failing.workspace;
    let made = |mutation| workspace.mutate(mutation).unwrap().created.unwrap();
    let block = |mutation| match made(mutation) {
        Created::Block { block, .. } => block,
        other => panic!("a Block, not {other:?}"),
    };
    let tables = ["Tickets", "Requests"].map(|name| {
        block(Mutation::AddDatabaseBlock {
            id: None,
            page: PageId::parse(&failing.other).unwrap(),
            after: None,
            name: name.into(),
            layout: Layout::Table,
        })
    });
    let Created::Row(row) = made(Mutation::AddRow {
        block: tables[0].clone(),
        place: Place::Last,
        cells: Vec::new(),
    }) else {
        panic!("a row")
    };
    let page = locked(&workspace.inner)
        .workspace
        .row_page(&tables[0], &row);
    let page = page.unwrap();
    let text = block(Mutation::AddSection {
        id: None,
        page: page.clone(),
        after: None,
        text: String::new(),
    });
    (tables, (page, text))
}

struct Tickets {
    table: BlockId,
    row: RowId,
    priority: FieldId,
    automation: AutomationId,
    text: (PageId, BlockId),
}

impl Tickets {
    fn new(failing: &Failing) -> Self {
        let made = |mutation| failing.workspace.mutate(mutation).unwrap().created.unwrap();
        let ([table, _], text) = row_with_a_page(failing);
        let row = failing
            .workspace
            .with_core(|core| core.rows(&table, &ten()));
        let row = row.unwrap().unwrap().rows.remove(0).id;
        let known = failing.workspace.with_core(|core| core.database(&table));
        let name = known.unwrap().unwrap().unwrap().fields.remove(0).id;
        let write = Mutation::EditSection {
            page: text.0.clone(),
            block: text.1.clone(),
            edits: vec![SectionEdit::Splice {
                at: 1,
                delete: 0,
                insert: NOTES.into(),
            }],
        };
        failing.workspace.mutate(write).unwrap();
        let field = Mutation::AddField {
            block: table.clone(),
            place: Place::Last,
            name: "Priority".into(),
            kind: FieldKind::Select,
        };
        let Created::Field(priority) = made(field) else {
            panic!("a field")
        };
        for name in ["High", "Low"] {
            made(Mutation::AddOption {
                block: table.clone(),
                field: priority.clone(),
                name: name.into(),
                color: 0,
            });
        }
        let fill = Act::Fill(Box::new(Fill {
            read: vec![name],
            fill: vec![priority.clone()],
            instruction: "High when customers wait".into(),
            like: 0,
            unsure: FillLimit::Below60,
        }));
        let setup = AutomationSetup {
            name: "Priority".into(),
            trigger: Some(Trigger::RowAdded(table.clone())),
            conditions: Vec::new(),
            steps: vec![fill.into()],
            outside: false,
        };
        let create = Mutation::CreateAutomation {
            setup: Box::new(setup),
        };
        let Created::Automation(automation) = made(create) else {
            panic!("an Automation")
        };
        Self {
            table,
            row,
            priority,
            automation,
            text,
        }
    }

    fn is_filled(&self, workspace: &LiquidWorkspace) -> bool {
        let mut inner = locked(&workspace.inner);
        let row = inner.workspace.rows(&self.table, &ten()).unwrap().rows;
        let mut cells = row[0].cells.iter();
        cells.any(|(field, cell)| *field == self.priority && *cell != Cell::Empty)
    }

    fn clear(&self, workspace: &LiquidWorkspace, scribe: &Actor) -> Result<(), String> {
        let mutation = Mutation::SetCell {
            block: self.table.clone(),
            row: self.row.clone(),
            field: self.priority.clone(),
            value: Cell::Empty,
        };
        let request = Request {
            actor: scribe.clone(),
            origin: Origin::Cli,
            mutation,
        };
        let cleared = workspace.with_core(|core| core.apply(request));
        cleared.unwrap().map(drop).map_err(told)
    }
}

fn ten() -> RowQuery {
    RowQuery {
        sorts: Vec::new(),
        filters: Vec::new(),
        unit: GroupUnit::default(),
        within: Vec::new(),
        start: 0,
        limit: 10,
        search: None,
        totals: Vec::new(),
        empty_groups: None,
    }
}

fn scribe(workspace: &LiquidWorkspace) -> Actor {
    let profile = AgentProfileId::new("scribe");
    let allow = Mutation::AllowAgentGrant {
        host: "desk".into(),
        thread: "t".into(),
        profile: profile.clone(),
        role: Template::CanManage.id(),
        area: None,
        expires: None,
    };
    workspace.mutate(allow).unwrap();
    let actor = |core: &mut Workspace<Replica>| {
        core.agent_actor("desk", "t", Some(&profile), &mut Vec::new())
    };
    workspace.with_core(actor).unwrap().unwrap()
}

fn told(error: Error) -> String {
    crate::message::message(error)
}

#[test]
fn typing_between_calls_and_failures_reads_undoes_and_is_told_like_a_plain_text() {
    let mut all = Seen::default();
    for seed in 0..20 {
        let mut dice = Dice(seed);
        let mut model = Model::new(seed);
        let mut last = Instant::now();
        let in_time = (0..60).all(|_| {
            model.turn(&mut dice);
            std::mem::replace(&mut last, Instant::now()).elapsed() < Duration::from_millis(900)
        });
        if !in_time {
            continue;
        }
        let seen = model.end();
        all.held += seen.held;
        all.unread += seen.unread;
        all.refused += seen.refused;
        all.undone += seen.undone;
        all.redone += seen.redone;
        all.elsewhere += seen.elsewhere;
        all.moved += seen.moved;
        all.moved_held += seen.moved_held;
        all.filled += seen.filled;
        all.filled_typing += seen.filled_typing;
        all.filled_held += seen.filled_held;
    }
    let least = [
        all.held,
        all.unread,
        all.refused,
        all.undone,
        all.redone,
        all.elsewhere,
        all.moved,
        all.moved_held,
        all.filled,
        all.filled_typing,
        all.filled_held,
    ];
    assert!(least.iter().all(|times| *times > 0), "{least:?}");
}
