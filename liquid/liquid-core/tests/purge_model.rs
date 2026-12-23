#![allow(clippy::unwrap_used)]

mod common;

use std::collections::{BTreeMap, BTreeSet, HashSet};

use common::*;
use liquid_core::{
    Action, ActionId, Actor, AppCall, AppRuntime, Applied, AreaId, BlockId, BlockKind, Cell,
    ChartSource, ChartValue, CommentId, Created, Document, EntryQuery, Error, FieldId, FieldKind,
    Found, LineSetup, LineStyle, Mutation, Operation, Origin, PageId, Permission, Place, Purge,
    Request, RowId, SectionEdit, SourceId, Store, Template, TextMark, Used, ViewId,
};
use serde_json::json;

const APP: &str = r#"import { app, action, table, text } from "liquid:app";

const habits = table("Habits", { name: text() });

export default app({
  tables: { habits },
  queries: {},
  actions: {
    add: action({ description: "Add", args: { name: text() } }, (db, args) => { db.table(habits).insert({ name: args.name }); return "added"; }),
  },
});
"#;

struct Dice(u64);

impl Dice {
    fn below(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % sides.max(1)
    }

    fn pick<T: Clone>(&mut self, from: &[T]) -> Option<T> {
        (!from.is_empty()).then(|| from[self.below(from.len())].clone())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Page(String),
    Title(String),
    Under(String),
    View(String, String),
    Word(String, String, String),
    Value(String, String, String),
    Chart(String, String),
    Line(String, String),
    Table(String),
    Name(String),
    Field(String, String),
    Setup(String, String),
    Row(String, String),
    Cell(String, String, String),
    Source(String),
    Placed(String),
    App(String),
    Comment(String, String),
    Said(String, String),
    Closed(String, String),
}

impl Key {
    fn lives(&self) -> bool {
        matches!(
            self,
            Self::Page(_)
                | Self::View(..)
                | Self::Table(_)
                | Self::Field(..)
                | Self::Row(..)
                | Self::Source(_)
                | Self::App(_)
                | Self::Comment(..)
        )
    }

    fn merges(&self) -> bool {
        matches!(self, Self::Word(..) | Self::Value(..))
    }

    fn document(&self) -> String {
        match self {
            Self::Page(_) | Self::Title(_) | Self::Under(_) | Self::Source(_) | Self::Placed(_) => {
                "area".into()
            }
            Self::View(page, _)
            | Self::Word(page, ..)
            | Self::Value(page, ..)
            | Self::Chart(page, _)
            | Self::Line(page, _) => format!("page/{page}"),
            Self::Table(_) | Self::Name(_) | Self::App(_) => "workspace".into(),
            Self::Field(table, _)
            | Self::Setup(table, _)
            | Self::Row(table, _)
            | Self::Cell(table, ..) => format!("table/{table}"),
            Self::Comment(page, _) | Self::Said(page, _) | Self::Closed(page, _) => {
                format!("comments/{page}")
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Held {
    value: String,
    gone: bool,
    lost: bool,
}

type State = BTreeMap<Key, Held>;
type Seen = BTreeMap<Key, String>;
type Delta = Vec<(Key, Option<Held>, Option<Held>)>;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Kind {
    Setup,
    Made,
    Undo(Vec<usize>),
    Redo(Vec<usize>),
    Revert(Vec<usize>),
    Restore,
    Purge,
    Keep,
}

impl Kind {
    fn reverted(&self) -> &[usize] {
        match self {
            Self::Undo(ids) | Self::Redo(ids) | Self::Revert(ids) => ids,
            _ => &[],
        }
    }
}

struct Act {
    id: ActionId,
    own: bool,
    kind: Kind,
    passed: Vec<usize>,
    delta: Delta,
    documents: BTreeSet<String>,
    touched: BTreeSet<String>,
    made: BTreeSet<String>,
    state: State,
    stripped: bool,
    kept: bool,
    typed: Option<String>,
    at: i64,
    operation: String,
}

#[derive(Default)]
struct Known {
    pages: Vec<PageId>,
    tables: Vec<BlockId>,
    sources: Vec<SourceId>,
    apps: Vec<BlockId>,
    row_pages: BTreeMap<String, (BlockId, RowId)>,
    owned: BTreeMap<String, Vec<String>>,
    names: BTreeMap<String, FieldId>,
    moved: BTreeSet<String>,
    table_names: BTreeSet<String>,
    placed_rows: BTreeSet<Key>,
    order: BTreeMap<Key, usize>,
    said: BTreeMap<String, (Actor, Option<String>)>,
}

struct Model {
    w: Workspace,
    area: AreaId,
    scribe: Actor,
    folder: Folder,
    dice: Dice,
    known: Known,
    state: State,
    purged: BTreeSet<Key>,
    removed: Vec<Document>,
    rebuilt: BTreeMap<String, usize>,
    tokens: Vec<(String, String)>,
    dead: Vec<String>,
    acts: Vec<Act>,
    told: BTreeSet<usize>,
    rewritten: bool,
    made: usize,
    counts: BTreeMap<&'static str, usize>,
    trail: Vec<String>,
}

fn differences(before: &State, after: &State) -> Delta {
    let keys: BTreeSet<&Key> = before.keys().chain(after.keys()).collect();
    keys.into_iter()
        .filter(|key| before.get(*key) != after.get(*key))
        .map(|key| {
            (
                key.clone(),
                before.get(key).cloned(),
                after.get(key).cloned(),
            )
        })
        .collect()
}

fn is_owner(action: &Action) -> bool {
    match &action.actor {
        Actor::App { caller, .. } => **caller == owner(),
        actor => *actor == owner(),
    }
}

fn typed(operation: &Operation) -> Option<String> {
    match operation {
        Operation::Mutation(Mutation::EditSection { block, edits, .. })
            if edits
                .iter()
                .all(|edit| matches!(edit, SectionEdit::Splice { .. })) =>
        {
            Some(block.to_string())
        }
        _ => None,
    }
}

impl Known {
    fn page(&self, page: &str) -> Key {
        match self.row_pages.get(page) {
            Some((table, row)) => Key::Row(table.to_string(), row.to_string()),
            None => Key::Page(page.into()),
        }
    }

    fn holders(&self, key: &Key) -> Vec<Key> {
        match key {
            Key::Title(page) | Key::Under(page) => vec![Key::Page(page.clone())],
            Key::View(page, _) => vec![self.page(page)],
            Key::Comment(page, comment) => {
                let top = self.said[comment].1.iter();
                let top = top.map(|top| Key::Comment(page.clone(), top.clone()));
                top.chain([self.page(page)]).collect()
            }
            Key::Said(page, comment) | Key::Closed(page, comment) => {
                vec![Key::Comment(page.clone(), comment.clone())]
            }
            Key::Word(page, view, _)
            | Key::Value(page, view, _)
            | Key::Chart(page, view)
            | Key::Line(page, view) => vec![Key::View(page.clone(), view.clone())],
            Key::Name(table) | Key::Field(table, _) | Key::Row(table, _) => {
                vec![Key::Table(table.clone())]
            }
            Key::Setup(table, field) => vec![Key::Field(table.clone(), field.clone())],
            Key::Cell(table, row, field) => vec![
                Key::Row(table.clone(), row.clone()),
                Key::Field(table.clone(), field.clone()),
            ],
            Key::Placed(source) => vec![Key::Source(source.clone())],
            Key::Page(_) | Key::Table(_) | Key::Source(_) | Key::App(_) => Vec::new(),
        }
    }
}

fn settle_lost(state: &mut State) {
    let dead = |shown: &Key| state.get(shown).is_none_or(|held| held.gone);
    let mut turned = Vec::new();
    for (key, held) in state.iter().filter(|(key, _)| matches!(key, Key::View(..))) {
        let lost = shown_block(&held.value).is_some_and(|shown| dead(&shown));
        if if lost { !held.gone } else { held.lost } {
            turned.push((key.clone(), lost));
        }
    }
    for (key, lost) in turned {
        let held = state.get_mut(&key).unwrap();
        (held.gone, held.lost) = (lost, lost);
    }
}

fn shown_block(view: &str) -> Option<Key> {
    let (kind, block) = view.split_once(' ')?;
    Some(match kind {
        "Table" => Key::Table(block.into()),
        _ => Key::App(block.into()),
    })
}

impl Model {
    fn new(seed: u64) -> Self {
        let (mut w, area, first) = private_page("Start");
        w.set_app_runtime(Self::runtime());
        let scribe = scribe(&mut w, Template::CanEdit);
        let mut model = Self {
            w,
            area,
            scribe,
            folder: Folder::new(&format!("purge-model-{seed}")),
            dice: Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1),
            known: Known {
                pages: vec![first],
                ..Known::default()
            },
            state: State::new(),
            purged: BTreeSet::new(),
            removed: Vec::new(),
            rebuilt: BTreeMap::new(),
            tokens: Vec::new(),
            dead: Vec::new(),
            acts: Vec::new(),
            told: BTreeSet::new(),
            rewritten: false,
            made: 0,
            counts: BTreeMap::new(),
            trail: Vec::new(),
        };
        let seen = model.observe();
        model.state = model.absorbed(&seen);
        let setup = model.w.history(None, 100).unwrap();
        for action in setup.iter().rev() {
            let state = model.state.clone();
            model.record(action, Kind::Setup, Vec::new(), state);
        }
        model
    }

    fn runtime() -> AppRuntime {
        AppRuntime {
            program: worker_program(),
            confinement: confinement(),
        }
    }

    fn token(&mut self, owner: &str) -> String {
        self.made += 1;
        let token = format!("zq{}x", self.made);
        self.tokens.push((token.clone(), owner.to_string()));
        token
    }

    fn visible(&self, state: &State, key: &Key) -> bool {
        let Some(held) = state.get(key) else {
            return false;
        };
        if held.gone || self.purged.contains(key) {
            return false;
        }
        if matches!(key, Key::View(..))
            && shown_block(&held.value).is_some_and(|shown| self.purged.contains(&shown))
        {
            return false;
        }
        let holders = self.known.holders(key);
        holders.iter().all(|holder| self.visible(state, holder))
    }

    fn seen(&self, state: &State) -> Seen {
        state
            .iter()
            .filter(|(key, _)| self.visible(state, key))
            .map(|(key, held)| match key {
                Key::Under(_) if !self.visible(state, &Key::Page(held.value.clone())) => {
                    (key.clone(), String::new())
                }
                _ => (key.clone(), held.value.clone()),
            })
            .collect()
    }

    fn absorbed(&self, seen: &Seen) -> State {
        let mut state = self.state.clone();
        let before = self.seen(&self.state);
        for (key, value) in seen
            .iter()
            .filter(|(key, value)| before.get(key) != Some(value))
        {
            let held = Held {
                value: value.clone(),
                gone: false,
                lost: false,
            };
            state.insert(key.clone(), held);
        }
        for key in before.keys().filter(|key| !seen.contains_key(*key)) {
            let holders = self.known.holders(key);
            if !holders.iter().all(|holder| seen.contains_key(holder)) {
                continue;
            }
            if key.lives() {
                state.get_mut(key).unwrap().gone = true;
            } else {
                state.remove(key);
            }
        }
        settle_lost(&mut state);
        state
    }

    fn observe(&mut self) -> Seen {
        let mut seen = Seen::new();
        let mut pages = Vec::new();
        for page in self.w.pages(&self.area).unwrap() {
            let id = page.id.to_string();
            seen.insert(Key::Page(id.clone()), String::new());
            seen.insert(Key::Title(id.clone()), page.title);
            let parent = page.parent.map(|parent| parent.to_string());
            seen.insert(Key::Under(id), parent.unwrap_or_default());
            pages.push(page.id);
        }
        for table in self.w.tables().unwrap() {
            let id = table.id.to_string();
            seen.insert(Key::Table(id.clone()), String::new());
            seen.insert(Key::Name(id.clone()), table.name);
            for field in self.w.database(&table.id).unwrap().unwrap().fields {
                let key = field.id.to_string();
                seen.insert(Key::Field(id.clone(), key.clone()), String::new());
                let setup = format!("{} {:?} {}", field.name, field.kind, field.formula);
                seen.insert(Key::Setup(id.clone(), key), setup);
            }
            for row in self.w.rows(&table.id, &all()).unwrap().rows {
                let key = row.id.to_string();
                let held = Key::Row(id.clone(), key.clone());
                if row.page {
                    self.known.placed_rows.insert(held.clone());
                } else {
                    self.known.placed_rows.remove(&held);
                }
                seen.insert(held, String::new());
                for (field, cell) in row.cells {
                    if cell != Cell::Empty {
                        let cell = format!("{cell:?}");
                        seen.insert(Key::Cell(id.clone(), key.clone(), field.to_string()), cell);
                    }
                }
                let page = self.w.row_page(&table.id, &row.id).unwrap();
                assert_eq!(row.comments, self.w.open_comments(&page).unwrap());
                if self.known.row_pages.contains_key(page.as_str()) {
                    pages.push(page);
                } else {
                    assert!(!row.page && row.comments == 0);
                }
            }
        }
        for source in self.w.sources(&self.area).unwrap() {
            let id = source.id.to_string();
            seen.insert(Key::Source(id.clone()), String::new());
            let parent = source.parent.map(|parent| parent.to_string());
            seen.insert(Key::Placed(id), parent.unwrap_or_default());
        }
        for app in self.w.apps().unwrap() {
            seen.insert(Key::App(app.id.to_string()), String::new());
        }
        for page in pages {
            seen.extend(observe_page(&mut self.w, &page));
            seen.extend(self.observe_comments(&page));
        }
        seen
    }

    fn observe_comments(&mut self, page: &PageId) -> Seen {
        let mut seen = Seen::new();
        let (on, mut open) = (page.to_string(), 0);
        let mut resolved = false;
        for comment in self.w.comments(page).unwrap() {
            let id = comment.id.to_string();
            let top = comment.answers.map(|top| top.to_string());
            let known = (comment.author, top.clone());
            assert_eq!(
                self.known.said.entry(id.clone()).or_insert(known.clone()),
                &known
            );
            if top.is_none() {
                resolved = comment.resolved;
            }
            assert_eq!(comment.resolved, resolved, "an answer apart from its top");
            if comment.resolved && top.is_none() {
                seen.insert(Key::Closed(on.clone(), id.clone()), String::new());
            }
            let said = format!("{} {}", comment.text, comment.edited);
            seen.insert(Key::Said(on.clone(), id.clone()), said);
            seen.insert(Key::Comment(on.clone(), id), String::new());
            open += usize::from(!comment.resolved);
        }
        assert_eq!(self.w.open_comments(page).unwrap(), open);
        seen
    }

    fn undone(&self) -> HashSet<usize> {
        let mut undone = HashSet::new();
        for (at, act) in self.acts.iter().enumerate().rev() {
            if !undone.contains(&at) {
                undone.extend(act.kind.reverted().iter().copied());
            }
        }
        undone
    }

    fn done_with(&self) -> HashSet<usize> {
        let mut done = HashSet::new();
        for (at, act) in self.acts.iter().enumerate().rev() {
            if !done.contains(&at) {
                done.extend(act.kind.reverted().iter().chain(&act.passed).copied());
            }
        }
        done
    }

    fn position(&self, id: &ActionId) -> usize {
        self.acts.iter().position(|act| act.id == *id).unwrap()
    }

    fn record(&mut self, action: &Action, kind: Kind, delta: Delta, state: State) {
        let mut documents: BTreeSet<String> =
            delta.iter().map(|(key, ..)| key.document()).collect();
        let made = delta.iter().filter(|(_, before, _)| before.is_none());
        let mut made: BTreeSet<String> = made
            .filter_map(|(key, ..)| match key {
                Key::Source(source) => Some(format!("source/{source}")),
                Key::App(app) => Some(format!("app/{app}")),
                Key::Table(table) => Some(format!("table/{table}")),
                _ => None,
            })
            .collect();
        documents.extend(made.iter().cloned());
        for at in kind.reverted() {
            documents.extend(self.acts[*at].documents.iter().cloned());
            made.extend(self.acts[*at].made.iter().cloned());
        }
        if !kind.reverted().is_empty() {
            documents.retain(|document| !made.contains(document));
        }
        for (key, ..) in &delta {
            let next = self.known.order.len();
            self.known.order.entry(key.clone()).or_insert(next);
        }
        let touched = action.changes.iter().map(|(document, _)| document.key());
        self.acts.push(Act {
            id: action.id.clone(),
            own: is_owner(action),
            kind,
            passed: Vec::new(),
            delta,
            documents,
            touched: touched.collect(),
            made,
            state: state.clone(),
            stripped: false,
            kept: false,
            typed: typed(&action.operation),
            at: action.at,
            operation: serde_json::to_string(&action.operation).unwrap(),
        });
        self.state = state;
    }

    fn newest(&mut self) -> Action {
        let newest = self.w.history(None, 2).unwrap();
        assert_eq!(newest[1].id, self.acts.last().unwrap().id);
        newest[0].clone()
    }

    fn unrecorded(&mut self) {
        let newest = self.w.history(None, 1).unwrap();
        assert_eq!(newest[0].id, self.acts.last().unwrap().id);
    }

    fn say(&mut self, what: &'static str, detail: String) {
        *self.counts.entry(what).or_default() += 1;
        let at = self.acts.len();
        self.trail.push(format!("{at}: {what} {detail}"));
    }

    fn act(&mut self, what: &'static str, by: &Actor, mutation: Mutation) -> Applied {
        self.say(what, format!("{mutation:?}"));
        let agent = *by != owner();
        let request = Request {
            actor: by.clone(),
            origin: if agent { Origin::Cli } else { Origin::Ui },
            mutation,
        };
        let ended = self.ended(&request.mutation);
        let applied = self.w.apply(request).unwrap();
        self.absorb(what, &applied, &ended);
        applied
    }

    fn ended(&self, mutation: &Mutation) -> BTreeSet<Key> {
        let closed = |page: &PageId, comment: &CommentId| {
            let id = comment.to_string();
            let top = self.known.said[&id].1.clone();
            Key::Closed(page.to_string(), top.unwrap_or(id))
        };
        match mutation {
            Mutation::ResolveComment {
                page,
                comment,
                resolved: false,
            } => BTreeSet::from([closed(page, comment)]),
            Mutation::AddComment {
                page,
                answers: Some(comment),
                ..
            } => BTreeSet::from([closed(page, comment)]),
            Mutation::DeleteComment { page, comment } => {
                let (page, comment) = (page.to_string(), comment.to_string());
                let below = |(_, (_, top)): &(&String, &(Actor, Option<String>))| {
                    top.as_ref() == Some(&comment)
                };
                let below = self.known.said.iter().filter(below).map(|(id, _)| id);
                below
                    .chain([&comment])
                    .flat_map(|id| {
                        let (page, id) = (page.clone(), id.clone());
                        [
                            Key::Comment(page.clone(), id.clone()),
                            Key::Said(page.clone(), id.clone()),
                            Key::Closed(page, id),
                        ]
                    })
                    .collect()
            }
            _ => BTreeSet::new(),
        }
    }

    fn absorb(&mut self, what: &'static str, applied: &Applied, ended: &BTreeSet<Key>) {
        match &applied.created {
            Some(Created::Page(page)) => self.known.pages.push(page.clone()),
            Some(Created::Table(table)) => self.table_made(table),
            Some(Created::Source(source)) => self.known.sources.push(source.clone()),
            _ => {}
        }
        let seen = self.observe();
        let state = self.absorbed(&seen);
        let delta = differences(&self.state, &state);
        let removes = matches!(
            what,
            "delete page" | "delete table" | "remove view" | "remove row" | "remove source"
        );
        for (key, before, after) in &delta {
            let lost = before.as_ref().is_some_and(|held| !held.gone)
                && after.as_ref().is_none_or(|held| held.gone);
            let meant = match key {
                Key::Comment(..) | Key::Said(..) | Key::Closed(..) => ended.contains(key),
                _ => removes || key.merges() && what == "delete word",
            };
            assert!(meant || !lost, "{what} lost {key:?}");
        }
        let action = self.newest();
        assert_eq!(action.id, applied.action);
        self.record(&action, Kind::Made, delta, state);
    }

    fn table_made(&mut self, table: &BlockId) {
        let name = self.w.database(table).unwrap().unwrap().fields[0]
            .id
            .clone();
        self.known.tables.push(table.clone());
        self.known.names.insert(table.to_string(), name);
    }

    fn goes_with(&self, made: &BTreeSet<&Key>, key: &Key) -> bool {
        self.known.holders(key).iter().any(|holder| {
            let placed = match holder {
                Key::Page(_) | Key::Table(_) | Key::Source(_) | Key::App(_) => true,
                row => self.known.placed_rows.contains(row),
            };
            made.contains(holder) && placed || self.goes_with(made, holder)
        })
    }

    fn stays(&self, state: &State, delta: &Delta, key: &Key) -> bool {
        let Key::Cell(table, row, _) = key else {
            return false;
        };
        let row = Key::Row(table.clone(), row.clone());
        if delta.iter().any(|(touched, ..)| *touched == row) {
            return false;
        }
        let mut changes = delta.iter().filter(|(touched, ..)| touched == key);
        let lives = state.get(&row).is_some_and(|held| !held.gone);
        let now = state.get(key);
        !lives
            || changes.all(|(_, before, after)| ![before.as_ref(), after.as_ref()].contains(&now))
    }

    fn invert(&self, state: &mut State, delta: &Delta, left: &mut usize) -> Result<(), Key> {
        let start = state.clone();
        let made: BTreeSet<&Key> = delta
            .iter()
            .filter(|(_, before, _)| before.is_none())
            .map(|(key, ..)| key)
            .collect();
        for (key, before, after) in delta {
            let holders = self.known.holders(key);
            let gone = |key: &Key| self.purged.contains(key);
            if gone(key) || holders.iter().any(gone) {
                continue;
            }
            if self.stays(&start, delta, key) {
                *left += 1;
                continue;
            }
            let within = before.is_none() && holders.iter().any(|holder| made.contains(holder));
            let lost = |holder: &Key| made.contains(holder) && start[holder].gone;
            let hidden = within
                && (key.merges()
                    || matches!(key, Key::Setup(..))
                    || holders.iter().any(lost)
                    || self.goes_with(&made, key));
            let missing =
                before.is_none() && key.lives() && state.get(key).is_none_or(|held| held.gone);
            let shown = state.get(key).filter(|held| held.lost).map(|held| Held {
                gone: false,
                lost: false,
                ..held.clone()
            });
            let known = [before.as_ref(), after.as_ref()]
                .iter()
                .any(|then| *then == state.get(key) || shown.is_some() && *then == shown.as_ref());
            let away = before.as_ref().is_some_and(|held| held.lost)
                && state.get(key).is_some_and(|held| held.gone);
            if away {
                continue;
            }
            if !hidden && !missing && !key.merges() && !known {
                return Err(key.clone());
            }
            match before {
                Some(held) => {
                    state.insert(key.clone(), held.clone());
                }
                None if within => {}
                None if key.lives() => {
                    if let Some(held) = state.get_mut(key) {
                        held.gone = true;
                    }
                }
                None => {
                    state.remove(key);
                }
            }
        }
        Ok(())
    }

    fn taken_back(&self, group: &[usize]) -> Result<State, Key> {
        let mut state = self.state.clone();
        let mut left = 0;
        for at in group {
            self.invert(&mut state, &self.acts[*at].delta, &mut left)?;
        }
        if let Some(added) = self.stay(&mut state, group)
            && state == self.state
        {
            return Err(added);
        }
        if left > 0 && state == self.state {
            let mut touched = group.iter().flat_map(|at| &self.acts[*at].delta);
            let cell = touched.find(|(key, ..)| matches!(key, Key::Cell(..)));
            return Err(cell.unwrap().0.clone());
        }
        for key in state.keys().cloned().collect::<Vec<_>>() {
            if self.purged.contains(&key)
                || self
                    .known
                    .holders(&key)
                    .iter()
                    .any(|holder| self.purged.contains(holder))
            {
                state.remove(&key);
            }
        }
        self.leave(&mut state);
        settle_lost(&mut state);
        Ok(state)
    }

    fn stay(&self, state: &mut State, group: &[usize]) -> Option<Key> {
        let oldest = group.iter().min()?;
        let within = |act: &Act| group.iter().any(|at| self.acts[*at].own == act.own);
        let later = self.acts[oldest + 1..].iter().filter(|act| !within(act));
        let written = |key: &Key| {
            let mut acts = self.acts.iter().enumerate();
            let first = acts.find(|(_, act)| act.state.contains_key(key));
            first.is_none_or(|(at, act)| at <= *oldest || within(act))
        };
        let added: BTreeSet<&Key> = later
            .flat_map(|act| &act.delta)
            .filter(|(key, before, _)| {
                key.merges() && before.is_none() && self.state.contains_key(key)
            })
            .map(|(key, ..)| key)
            .filter(|key| !written(key))
            .collect();
        let lives = |held: Option<&Held>| held.is_some_and(|held| !held.gone);
        let mut found = None;
        let steps = group.iter().map(|at| &self.acts[*at]);
        let steps = steps.flat_map(|act| act.delta.iter().map(move |delta| (&act.state, delta)));
        for (then, (view, before, after)) in steps {
            let of = |key: &Key| key.merges() && self.known.holders(key).contains(view);
            let Some(word) = added.iter().find(|key| of(key)) else {
                continue;
            };
            let came = !lives(before.as_ref()) && lives(after.as_ref());
            if came && lives(self.state.get(view)) && !lives(state.get(view)) {
                state.insert(view.clone(), self.state[view].clone());
                state.retain(|key, _| !of(key) || added.contains(key) || !then.contains_key(key));
                found = Some((*word).clone());
            }
        }
        found
    }

    fn leave(&self, state: &mut State) {
        let lives = |state: &State, key: &Key| state.get(key).is_some_and(|held| !held.gone);
        loop {
            let left: BTreeSet<&Key> = self
                .state
                .keys()
                .filter(|key| lives(&self.state, key) && !lives(state, key))
                .collect();
            let mut under = Vec::new();
            for (key, held) in state.iter().filter(|(key, _)| lives(state, key)) {
                match key {
                    Key::Under(page) if left.contains(&Key::Page(held.value.clone())) => {
                        under.push(Key::Page(page.clone()));
                    }
                    Key::Placed(source) if left.contains(&Key::Page(held.value.clone())) => {
                        under.push(Key::Source(source.clone()));
                    }
                    Key::View(page, _) => {
                        let shown = shown_block(&held.value);
                        let page = left.contains(&Key::Page(page.clone()));
                        match shown {
                            Some(Key::App(app)) if page => {
                                let tables = self.known.owned[&app].iter().cloned();
                                under.extend(tables.map(Key::Table));
                                under.push(Key::App(app));
                            }
                            Some(shown) if !page && left.contains(&shown) => {
                                under.push(key.clone());
                            }
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
            under.retain(|key| lives(state, key));
            if under.is_empty() {
                return;
            }
            for key in under {
                state.get_mut(&key).unwrap().gone = true;
            }
        }
    }

    fn settle(&mut self, kind: Kind, state: State) {
        let action = self.newest();
        let seen = self.observe();
        let state = self.written_again(kind.reverted(), state, &seen);
        assert_same(&self.seen(&state), &seen);
        let delta = differences(&self.state, &state);
        self.record(&action, kind, delta, state);
        self.rewritten = false;
    }

    fn written_again(&self, group: &[usize], mut state: State, seen: &Seen) -> State {
        let Some(newest) = group.iter().max() else {
            return state;
        };
        let expected = self.seen(&state);
        for key in expected.keys().chain(seen.keys()) {
            let later = |act: &Act| act.delta.iter().any(|(touched, ..)| touched == key);
            if key.merges()
                && expected.contains_key(key) != seen.contains_key(key)
                && (self.rewritten || self.acts[newest + 1..].iter().any(later))
            {
                match self.state.get(key) {
                    Some(held) => state.insert(key.clone(), held.clone()),
                    None => state.remove(key),
                };
            }
        }
        state
    }

    fn types_since(&self, group: &[usize]) -> bool {
        let newest = *group.iter().max().unwrap();
        let text = |act: &Act| -> BTreeSet<Key> {
            let keys = act.delta.iter().map(|(key, ..)| key);
            let text = keys.filter(|key| key.merges());
            text.flat_map(|key| self.known.holders(key)).collect()
        };
        let own: BTreeSet<Key> = group.iter().flat_map(|at| text(&self.acts[*at])).collect();
        let mut later = self.acts[newest + 1..].iter();
        later.any(|act| !text(act).is_disjoint(&own))
    }

    fn refused(&mut self, group: &[usize], key: &Key) {
        self.unrecorded();
        let newest = *group.iter().max().unwrap();
        let reason = self.acts[newest + 1..]
            .iter()
            .filter(|act| !act.own || act.stripped)
            .flat_map(|act| &act.delta)
            .any(|(touched, ..)| touched == key || self.known.holders(key).contains(touched));
        assert!(reason, "undo is blocked at {key:?}");
        self.told.extend(group);
        *self.counts.entry("conflict").or_default() += 1;
    }

    fn next_undo(&self, passed: &BTreeSet<usize>) -> Vec<usize> {
        let undone = self.done_with();
        let mut group: Vec<usize> = Vec::new();
        let mut foreign: BTreeSet<&String> = BTreeSet::new();
        for (at, act) in self.acts.iter().enumerate().rev() {
            if !act.own {
                foreign.extend(&act.touched);
                continue;
            }
            let counts = !act.stripped
                && !undone.contains(&at)
                && !passed.contains(&at)
                && !matches!(act.kind, Kind::Undo(_) | Kind::Purge | Kind::Keep);
            let shared = group
                .iter()
                .flat_map(|at| &self.acts[*at].touched)
                .any(|document| foreign.contains(document));
            foreign.clear();
            match group.last() {
                None if counts => group.push(at),
                None => {}
                Some(newer) => {
                    let newer = &self.acts[*newer];
                    let joins = newer.typed.is_some()
                        && newer.typed == act.typed
                        && newer.at - act.at <= 3_000;
                    if !counts || shared || !joins {
                        break;
                    }
                    group.push(at);
                }
            }
        }
        group
    }

    fn undo(&mut self) {
        let group = self.next_undo(&BTreeSet::new());
        self.say("undo", format!("{group:?}"));
        let mut passed = BTreeSet::new();
        let mut group = group;
        let mut candidates = Vec::new();
        loop {
            match group.first() {
                Some(at) if self.acts[*at].kind == Kind::Setup => return,
                None if candidates.is_empty() => return,
                None => break,
                Some(_) => {}
            }
            let expected = self.taken_back(&group);
            passed.extend(group.iter().copied());
            let nothing = self.passes(&group, &expected);
            candidates.push((group, expected));
            if !nothing {
                break;
            }
            group = self.next_undo(&passed);
        }
        let last = candidates.last().unwrap();
        let ends = self.passes(&last.0, &last.1);
        match self.w.undo(&owner()) {
            Ok(Some(_)) => {
                let took = self.took();
                let mut candidates = candidates.into_iter();
                let mut passed = Vec::new();
                let state = loop {
                    let (group, state) = candidates
                        .next()
                        .unwrap_or_else(|| panic!("took {took:?}, not the next group"));
                    if group == took {
                        break state;
                    }
                    passed.extend(group);
                };
                let state = state.unwrap_or_else(|key| panic!("a conflict at {key:?}"));
                self.settle(Kind::Undo(took), state);
                self.acts.last_mut().unwrap().passed = passed;
            }
            Ok(None) => assert!(ends, "undo stopped before {:?}", last.0),
            Err(Error::Conflict) => {
                let (group, expected) = candidates.pop().unwrap();
                let key = expected.expect_err("no conflict");
                self.refused(&group, &key);
            }
            Err(error) => panic!("undo {error:?}, expected {:?}", last.1.as_ref().err()),
        }
    }

    fn took(&mut self) -> Vec<usize> {
        let Operation::Revert { reverted, .. } = self.newest().operation else {
            panic!("a revert")
        };
        reverted.iter().map(|id| self.position(id)).collect()
    }

    fn passes(&self, group: &[usize], expected: &Result<State, Key>) -> bool {
        match expected {
            Ok(state) => self.nothing(group, state),
            Err(_) => group.iter().all(|at| self.told.contains(at)),
        }
    }

    fn nothing(&self, group: &[usize], state: &State) -> bool {
        let seen = self.seen(&self.state);
        self.same(&self.written_again(group, state.clone(), &seen))
    }

    fn same(&self, state: &State) -> bool {
        self.seen(state) == self.seen(&self.state)
    }

    fn redo(&mut self) {
        let undone = self.done_with();
        let mut candidates = Vec::new();
        let mut ends = true;
        for (at, act) in self.acts.iter().enumerate().rev() {
            if !act.own || undone.contains(&at) || act.kind == Kind::Keep {
                continue;
            }
            match act.kind {
                _ if act.stripped => break,
                Kind::Redo(_) => {}
                Kind::Undo(_) => {
                    let expected = self.taken_back(&[at]);
                    ends = self.passes(&[at], &expected);
                    candidates.push((at, expected));
                    if !ends {
                        break;
                    }
                }
                _ => break,
            }
        }
        self.say("redo", format!("{:?}", candidates.last().map(|(at, _)| at)));
        match self.w.redo(&owner()) {
            Ok(Some(_)) => {
                let took = self.took();
                let found = candidates.iter().position(|(at, _)| took == [*at]);
                let (at, state) = candidates.remove(found.expect("one of the next undos"));
                let state = state.unwrap_or_else(|key| panic!("a conflict at {key:?}"));
                self.settle(Kind::Redo(vec![at]), state);
                let passed = candidates.into_iter().map(|(passed, _)| passed);
                self.acts.last_mut().unwrap().passed = passed.filter(|other| *other > at).collect();
            }
            Ok(None) => {
                assert!(ends, "redo stopped");
                self.unrecorded();
            }
            Err(Error::Conflict) => {
                let (at, expected) = candidates.pop().unwrap();
                let key = expected.expect_err("no conflict");
                self.refused(&[at], &key);
            }
            Err(error) => panic!("redo {error:?}"),
        }
    }

    fn carrier(&self, at: usize) -> usize {
        let reverter = |at: usize| {
            self.acts
                .iter()
                .rposition(|act| act.kind.reverted().contains(&at))
        };
        let mut current = at;
        while let Some(redo) = reverter(current).and_then(reverter) {
            current = redo;
        }
        current
    }

    fn revert(&mut self) {
        let query = EntryQuery {
            page: None,
            actor: None,
            origin: None,
            before: None,
            block: None,
            agents: false,
            to_review: false,
            limit: 1_000,
        };
        let undone = self.undone();
        let mut offered = Vec::new();
        for entry in self.w.entries(&query).unwrap().entries {
            let group: Vec<usize> = entry.actions.iter().map(|id| self.position(id)).collect();
            let first = &self.acts[group[0]];
            let carried = &self.acts[self.carrier(group[0])];
            let expected = !carried.stripped
                && !undone.contains(&group[0])
                && !carried.touched.is_empty()
                && !matches!(first.kind, Kind::Purge | Kind::Keep);
            if first.kind == Kind::Setup {
                continue;
            }
            assert_eq!(
                entry.revertable, expected,
                "{group:?} {:?}",
                first.operation
            );
            assert_eq!(entry.undone, undone.contains(&group[0]));
            if entry.revertable {
                offered.push(entry.actions);
            }
        }
        let Some(ids) = self.dice.pick(&offered) else {
            return;
        };
        let mut group: Vec<usize> = Vec::new();
        for id in &ids {
            let carrier = self.carrier(self.position(id));
            if !group.contains(&carrier) {
                group.push(carrier);
            }
        }
        group.sort_unstable_by(|a, b| b.cmp(a));
        self.say("revert", format!("{group:?}"));
        match (self.w.revert(&owner(), &ids), self.taken_back(&group)) {
            (Ok(done), Ok(state)) => {
                self.rewritten = done.left.texts > 0;
                self.settle(Kind::Revert(group), state);
            }
            (Err(Error::Conflict), Ok(_)) => {
                self.unrecorded();
                assert!(self.types_since(&group));
            }
            (Err(Error::NoChange), Ok(state)) => {
                self.unrecorded();
                assert!(self.nothing(&group, &state));
            }
            (Err(Error::Conflict), Err(_)) => {
                self.unrecorded();
                assert!(self.w.later_change(&ids).unwrap().is_some());
                *self.counts.entry("later change").or_default() += 1;
            }
            (result, expected) => panic!("revert {result:?}, expected {:?}", expected.err()),
        }
    }

    fn aged(&self, keys: impl Iterator<Item = Key>) -> Vec<Key> {
        let mut keys: Vec<Key> = keys.collect();
        keys.sort_by_key(|key| self.known.order.get(key));
        keys
    }

    fn living(&self, keys: impl Iterator<Item = Key>) -> Vec<Key> {
        self.aged(keys.filter(|key| self.visible(&self.state, key)))
    }

    fn pages(&self) -> Vec<PageId> {
        let shown = |page: &&PageId| self.visible(&self.state, &Key::Page(page.to_string()));
        self.known.pages.iter().filter(shown).cloned().collect()
    }

    fn written_row_pages(&self) -> Vec<PageId> {
        let shown = |(page, (table, row)): (&String, &(BlockId, RowId))| {
            let row = Key::Row(table.to_string(), row.to_string());
            let has_views = self
                .state
                .keys()
                .any(|key| matches!(key, Key::View(on, _) if on == page));
            (has_views && self.visible(&self.state, &row)).then(|| PageId::parse(page).unwrap())
        };
        self.known.row_pages.iter().filter_map(shown).collect()
    }

    fn any_pages(&self) -> Vec<PageId> {
        let mut pages = self.pages();
        pages.extend(self.written_row_pages());
        pages
    }

    fn tables(&self) -> Vec<BlockId> {
        let shown = |table: &&BlockId| self.visible(&self.state, &Key::Table(table.to_string()));
        self.known.tables.iter().filter(shown).cloned().collect()
    }

    fn rows(&self) -> Vec<(BlockId, RowId)> {
        self.living(
            self.state
                .keys()
                .filter(|key| matches!(key, Key::Row(..)))
                .cloned(),
        )
        .into_iter()
        .filter_map(|key| match key {
            Key::Row(table, row) => Some((BlockId::parse(&table)?, RowId::parse(&row)?)),
            _ => None,
        })
        .collect()
    }

    fn views(&self, of: impl Fn(&str) -> bool) -> Vec<(PageId, ViewId, String)> {
        let views = self.state.keys().filter(|key| matches!(key, Key::View(..)));
        self.living(views.cloned())
            .into_iter()
            .filter_map(|key| {
                let shown = self.state[&key].value.clone();
                match key {
                    Key::View(page, view) if of(&shown) => {
                        Some((PageId::parse(&page)?, ViewId::parse(&view)?, shown))
                    }
                    _ => None,
                }
            })
            .collect()
    }

    fn block_of(&mut self, page: &PageId, view: &ViewId) -> BlockId {
        self.w.view(page, view).unwrap().unwrap().block
    }

    fn writer(&mut self) -> Actor {
        if self.dice.below(4) == 0 {
            self.scribe.clone()
        } else {
            owner()
        }
    }

    fn write_text(&mut self) {
        let by = self.writer();
        let sections = self.views(|kind| kind == "Section");
        let pages: Vec<PageId> = self
            .any_pages()
            .into_iter()
            .filter(|page| !sections.iter().any(|(on, ..)| on == page))
            .collect();
        let choice = self.dice.below(6);
        if choice == 0 || sections.is_empty() {
            let rows = self.rows();
            let page = match self.dice.pick(&rows) {
                Some((table, row)) if self.dice.below(3) == 0 => {
                    let page = self.w.row_page(&table, &row).unwrap();
                    self.known.row_pages.insert(page.to_string(), (table, row));
                    if sections.iter().any(|(on, ..)| *on == page) {
                        return;
                    }
                    page
                }
                _ => match self.dice.pick(&pages) {
                    Some(page) => page,
                    None => return,
                },
            };
            let text = format!("{} ", self.token(page.as_str()));
            let add = Mutation::AddSection {
                id: None,
                page,
                after: None,
                text,
            };
            self.act("add section", &by, add);
            return;
        }
        let (page, view, _) = self.dice.pick(&sections).unwrap();
        let block = self.block_of(&page, &view);
        let (spots, words) = spots(&mut self.w, &page, &block);
        let at = self.dice.pick(&spots).unwrap();
        if choice == 1
            && let Some((at, length)) = self.dice.pick(&words)
        {
            self.act("delete word", &by, splice(&page, &block, at, length, ""));
            return;
        }
        if choice == 2
            && let Some(formula) = self.formula()
        {
            let key = Key::Value(page.to_string(), view.to_string(), formula.clone());
            if !self.state.contains_key(&key) {
                let spaces = SectionEdit::Splice {
                    at,
                    delete: 0,
                    insert: "  ".into(),
                };
                let at = at + 1;
                let edits = vec![spaces, SectionEdit::Value { at, formula }];
                let edit = Mutation::EditSection { page, block, edits };
                self.act("add value", &by, edit);
            }
            return;
        }
        let word = format!("{} ", self.token(page.as_str()));
        self.act("type word", &by, splice(&page, &block, at, 0, &word));
    }

    fn formula(&mut self) -> Option<String> {
        let charts = self.views(|kind| kind == "Chart");
        let (page, view, _) = self.dice.pick(&charts)?;
        let block = self.block_of(&page, &view);
        Some(format!("SUM({{{page}.{block}}})"))
    }

    fn write_page(&mut self) {
        let pages = self.pages();
        let choice = self.dice.below(8);
        let page = self.dice.pick(&pages);
        match (choice, page) {
            (0..=3, parent) => {
                let title = self.token("");
                let create = Mutation::CreatePage {
                    id: None,
                    area: self.area.clone(),
                    parent: parent.filter(|_| choice > 0),
                    title: title.clone(),
                    table: None,
                };
                let applied = self.act("create page", &owner(), create);
                let Some(Created::Page(page)) = applied.created else {
                    panic!("a Page")
                };
                self.tokens.last_mut().unwrap().1 = page.to_string();
            }
            (4, Some(page)) => {
                let title = self.token(page.as_str());
                self.act(
                    "rename page",
                    &owner(),
                    Mutation::RenamePage { page, title },
                );
            }
            (5, Some(page)) if self.known.moved.insert(page.to_string()) => {
                let under = &self.state[&Key::Under(page.to_string())].value;
                if !under.is_empty() {
                    let up = Mutation::MovePage {
                        page,
                        parent: None,
                        place: Place::Last,
                    };
                    self.act("move page", &owner(), up);
                }
            }
            (6.., Some(page)) if pages.len() > 1 => {
                self.act("delete page", &owner(), Mutation::DeletePage { page });
            }
            _ => {}
        }
    }

    fn write_table(&mut self) {
        let by = self.writer();
        let tables = self.tables();
        let choice = self.dice.below(14);
        let Some(table) = self.dice.pick(&tables).filter(|_| choice > 0) else {
            let name = self.token("");
            self.known.table_names.insert(name.clone());
            let create = Mutation::CreateTable {
                id: None,
                area: self.area.clone(),
                name,
            };
            let applied = self.act("create table", &owner(), create);
            let Some(Created::Table(table)) = applied.created else {
                panic!("a Table")
            };
            self.tokens.last_mut().unwrap().1 = table.to_string();
            return;
        };
        let owned = self
            .known
            .owned
            .values()
            .flatten()
            .any(|owned| *owned == table.as_str());
        let name = self.known.names[table.as_str()].clone();
        let rows: Vec<RowId> = self
            .rows()
            .into_iter()
            .filter(|(on, _)| *on == table)
            .map(|(_, row)| row)
            .collect();
        let row = self.dice.pick(&rows);
        match (choice, row) {
            (1, _) if !owned => {
                let name = self.token(table.as_str());
                self.known.table_names.insert(name.clone());
                let rename = Mutation::RenameDatabase { block: table, name };
                self.act("rename table", &owner(), rename);
            }
            (2, _) if !owned => {
                self.act(
                    "delete table",
                    &owner(),
                    Mutation::DeleteTable { block: table },
                );
            }
            (3, _) if !owned => {
                let fields = self
                    .state
                    .keys()
                    .filter(|key| matches!(key, Key::Field(on, _) if on == table.as_str()));
                if fields.count() > 3 {
                    return;
                }
                let name = self.token(table.as_str());
                let add = Mutation::AddField {
                    block: table.clone(),
                    place: Place::Last,
                    name,
                    kind: FieldKind::Formula,
                };
                let Some(Created::Field(field)) = self.act("add field", &owner(), add).created
                else {
                    panic!("a field")
                };
                if let Some(formula) = self.formula() {
                    let set = Mutation::SetFieldFormula {
                        block: table,
                        field,
                        formula,
                    };
                    self.act("set formula", &owner(), set);
                }
            }
            (4 | 5, _) => {
                let pages = self.any_pages();
                let Some(page) = self.dice.pick(&pages) else {
                    return;
                };
                let view = Mutation::AddTableView {
                    page,
                    after: None,
                    table,
                    title: String::new(),
                    tabs: Vec::new(),
                };
                self.act("add view", &by, view);
            }
            (6, Some(row)) => {
                let remove = Mutation::RemoveRow { block: table, row };
                self.act("remove row", &owner(), remove);
            }
            (7..=10, Some(row)) => {
                let text = self.token(table.as_str());
                let set = Mutation::SetCell {
                    block: table,
                    row,
                    field: name,
                    value: Cell::Text(text),
                };
                self.act("set cell", &by, set);
            }
            (11.., _) | (_, None) => {
                let text = self.token(table.as_str());
                let add = Mutation::AddRow {
                    block: table,
                    place: Place::Last,
                    cells: vec![(name, Cell::Text(text))],
                };
                self.act("add row", &by, add);
            }
            _ => {}
        }
    }

    fn write_block(&mut self) {
        let by = self.writer();
        let pages = self.any_pages();
        let Some(page) = self.dice.pick(&pages) else {
            return;
        };
        match self.dice.below(8) {
            0..=2 => {
                let add = Mutation::AddChartBlock {
                    id: None,
                    page: page.clone(),
                    after: None,
                };
                let Some(Created::Block { block, .. }) = self.act("add chart", &by, add).created
                else {
                    panic!("a Block")
                };
                let source = if self.dice.below(3) == 0 {
                    let shown =
                        |id: &&SourceId| self.visible(&self.state, &Key::Source(id.to_string()));
                    let sources: Vec<SourceId> =
                        self.known.sources.iter().filter(shown).cloned().collect();
                    self.dice.pick(&sources).map(ChartSource::Source)
                } else {
                    let tables = self.tables();
                    self.dice.pick(&tables).map(ChartSource::Table)
                };
                if let Some(source) = source {
                    let set = set_chart(&page, &block, source, ChartValue::Count);
                    self.act("set chart", &by, set);
                }
            }
            3 | 4 => {
                let Some(formula) = self.formula() else {
                    return;
                };
                let add = Mutation::AddCalculationBlock {
                    id: None,
                    page: page.clone(),
                    after: None,
                };
                let applied = self.act("add calculation", &by, add);
                let Some(Created::Block { block, .. }) = applied.created else {
                    panic!("a Block")
                };
                let lines = self.w.calculation(&page, &block).unwrap().unwrap().lines;
                let set = Mutation::SetLine {
                    page,
                    block,
                    line: lines[0].id.clone(),
                    setup: LineSetup {
                        label: "Sum".into(),
                        formula,
                        style: LineStyle::Plain,
                    },
                };
                self.act("set line", &by, set);
            }
            5 => {
                let charts = self.views(|kind| kind == "Chart");
                if let Some((source, view, _)) = self.dice.pick(&charts) {
                    let copy = Mutation::CopyBlock {
                        page,
                        after: None,
                        source,
                        view,
                    };
                    self.act("copy chart", &by, copy);
                }
            }
            _ => {
                let views = self.views(|_| true);
                if let Some((page, view, _)) = self.dice.pick(&views) {
                    let remove = Mutation::RemoveView { page, view };
                    self.act("remove view", &owner(), remove);
                }
            }
        }
    }

    fn write_source(&mut self) {
        let shown = |id: &&SourceId| self.visible(&self.state, &Key::Source(id.to_string()));
        let sources: Vec<SourceId> = self.known.sources.iter().filter(shown).cloned().collect();
        if self.dice.below(2) == 0
            && let Some(source) = self.dice.pick(&sources)
        {
            self.act("remove source", &owner(), Mutation::RemoveSource { source });
            return;
        }
        let name = self.token("");
        let path = self.folder.0.join(format!("{name}.csv"));
        std::fs::write(&path, "City,Cost\nLisbon,900\n").unwrap();
        let pages = self.pages();
        let parent = self.dice.pick(&pages);
        self.say("add source", format!("{name} under {parent:?}"));
        let path = path.to_str().unwrap();
        let area = self.area.clone();
        let applied = self
            .w
            .add_source(&owner(), &area, parent.as_ref(), path)
            .unwrap();
        self.absorb("add source", &applied, &BTreeSet::new());
        let source = self.known.sources.last().unwrap().to_string();
        self.tokens.last_mut().unwrap().1 = source;
    }

    fn write_app(&mut self) {
        let views = self.views(|kind| kind.starts_with("App "));
        if self.dice.below(3) > 0
            && let Some((page, _, app)) = self.dice.pick(&views)
        {
            let app = BlockId::parse(app.trim_start_matches("App ")).unwrap();
            let table = self.known.owned[app.as_str()][0].clone();
            if !self.visible(&self.state, &Key::Table(table.clone())) {
                return;
            }
            let name = self.token(&table);
            self.say("run app", format!("{app} {name}"));
            let call = AppCall {
                actor: owner(),
                permission: Permission::Owner,
                origin: Origin::Ui,
            };
            let run = self
                .w
                .run_action(&page, &app, &call, "add", json!({"name": name}));
            let applied = run.unwrap().applied.unwrap();
            self.absorb("run app", &applied, &BTreeSet::new());
            return;
        }
        let pages = self.pages();
        if self.known.apps.len() > 3 {
            return;
        }
        let Some(page) = self.dice.pick(&pages) else {
            return;
        };
        let known: Vec<BlockId> = self.w.tables().unwrap().into_iter().map(|t| t.id).collect();
        let create = Mutation::CreateApp {
            page,
            after: None,
            name: String::new(),
            entry: "app.ts".into(),
            files: BTreeMap::from([("app.ts".into(), APP.into())]),
        };
        let applied = self.act("create app", &owner(), create);
        let Some(Created::Block { block, .. }) = applied.created else {
            panic!("an App")
        };
        let tables: Vec<BlockId> = self.w.tables().unwrap().into_iter().map(|t| t.id).collect();
        let owned: Vec<BlockId> = tables
            .into_iter()
            .filter(|table| !known.contains(table))
            .collect();
        for table in &owned {
            self.table_made(table);
        }
        let owned = owned.iter().map(ToString::to_string).collect();
        self.known.owned.insert(block.to_string(), owned);
        self.known.apps.push(block);
    }

    fn write_comment(&mut self) {
        let by = self.writer();
        let comments = self.state.keys();
        let comments = comments.filter(|key| matches!(key, Key::Comment(..)));
        let comments = self.living(comments.cloned());
        let choice = self.dice.below(8);
        let Some(Key::Comment(on, id)) = self.dice.pick(&comments).filter(|_| choice > 2) else {
            let (pages, rows) = (self.pages(), self.rows());
            let page = match self.dice.pick(&rows) {
                Some((table, row)) if choice > 0 => {
                    let page = self.w.row_page(&table, &row).unwrap();
                    self.known.row_pages.insert(page.to_string(), (table, row));
                    Some(page)
                }
                _ => self.dice.pick(&pages),
            };
            if let Some(page) = page {
                self.comment(&by, page, None);
            }
            return;
        };
        let page = PageId::parse(&on).unwrap();
        let comment = CommentId::parse(&id).unwrap();
        let (author, top) = self.known.said[&id].clone();
        match choice {
            3 | 4 => self.comment(&by, page, Some(comment)),
            5 if author == owner() => {
                let text = self.token(page.as_str());
                let edit = Mutation::EditComment {
                    page,
                    comment,
                    text,
                };
                self.act("edit comment", &owner(), edit);
            }
            5 | 6 => {
                let closed = Key::Closed(on, top.unwrap_or(id));
                let resolved = !self.visible(&self.state, &closed);
                let (what, by) = match resolved {
                    true => ("resolve comment", by),
                    false => ("reopen comment", by),
                };
                let resolve = Mutation::ResolveComment {
                    page,
                    comment,
                    resolved,
                };
                self.act(what, &by, resolve);
            }
            _ => {
                let delete = Mutation::DeleteComment { page, comment };
                self.act("delete comment", &owner(), delete);
            }
        }
    }

    fn comment(&mut self, by: &Actor, page: PageId, answers: Option<CommentId>) {
        let text = self.token(page.as_str());
        let what = if answers.is_some() {
            "answer comment"
        } else {
            "add comment"
        };
        let add = Mutation::AddComment {
            page,
            text,
            answers,
            id: None,
        };
        self.act(what, by, add);
    }

    fn commented(&self) -> Vec<PageId> {
        let on = |key: &Key| match key {
            Key::Comment(page, _) if self.visible(&self.state, &self.known.page(page)) => {
                PageId::parse(page)
            }
            _ => None,
        };
        let pages: BTreeSet<PageId> = self.state.keys().filter_map(on).collect();
        pages.into_iter().collect()
    }

    fn keep(&mut self) {
        let pending: Vec<ActionId> = self
            .w
            .to_review()
            .unwrap()
            .iter()
            .map(|p| p.action.clone())
            .collect();
        let Some(id) = self.dice.pick(&pending) else {
            return;
        };
        self.say("keep", id.to_string());
        self.w.keep(&owner(), std::slice::from_ref(&id)).unwrap();
        let at = self.position(&id);
        self.acts[at].kept = true;
        let action = self.newest();
        let state = self.state.clone();
        self.record(&action, Kind::Keep, Vec::new(), state);
    }

    fn restored(&self, page: &PageId, to: usize) -> State {
        let then = &self.acts[to].state;
        let on_page = |key: &Key| matches!(key, Key::View(on, _) if on == page.as_str());
        let shown = |state: &State| -> Vec<String> {
            state
                .iter()
                .filter(|(key, held)| on_page(key) && !held.gone)
                .filter_map(|(_, held)| shown_block(&held.value))
                .flat_map(|shown| match shown {
                    Key::Table(table) => vec![table],
                    Key::App(app) => self.known.owned[&app].clone(),
                    _ => Vec::new(),
                })
                .collect()
        };
        let mut documents = BTreeSet::from([format!("page/{page}")]);
        if !self.known.row_pages.contains_key(page.as_str()) {
            for table in shown(&self.state).into_iter().chain(shown(then)) {
                let document = format!("table/{table}");
                let written = self.acts[..=to]
                    .iter()
                    .any(|act| act.touched.contains(&document));
                let rebuilt = self.rebuilt.get(&document).is_some_and(|at| *at > to);
                if written && !rebuilt && !self.purged.contains(&Key::Table(table)) {
                    documents.insert(document);
                }
            }
        }
        let mut state = self.state.clone();
        let keys: BTreeSet<&Key> = then.keys().chain(self.state.keys()).collect();
        for key in keys {
            if !documents.contains(&key.document()) {
                continue;
            }
            match then.get(key) {
                Some(held) => {
                    state.insert(key.clone(), held.clone());
                }
                None if key.lives() => state.get_mut(key).unwrap().gone = true,
                None => {
                    let holders = self.known.holders(key);
                    if holders.iter().all(|holder| then.contains_key(holder)) {
                        state.remove(key);
                    }
                }
            }
        }
        let apps: Vec<String> = state
            .iter()
            .filter(|(key, held)| on_page(key) && !held.gone)
            .filter_map(|(_, held)| match shown_block(&held.value) {
                Some(Key::App(app)) if !self.purged.contains(&Key::App(app.clone())) => Some(app),
                _ => None,
            })
            .collect();
        for app in apps {
            let tables = self.known.owned[&app].iter().cloned().map(Key::Table);
            for key in tables.chain([Key::App(app.clone())]) {
                if let Some(held) = state.get_mut(&key) {
                    held.gone = self.purged.contains(&key);
                }
            }
        }
        settle_lost(&mut state);
        state
    }

    fn restore(&mut self) {
        let pages = self.any_pages();
        let Some(page) = self.dice.pick(&pages) else {
            return;
        };
        let versions = self.w.versions(&page).unwrap();
        for version in &versions {
            self.w.version_marks(&page, &version.after).unwrap();
        }
        let Some(version) = self.dice.pick(&versions) else {
            return;
        };
        let to = self.position(&version.after);
        self.say("restore", format!("{page} to {to}"));
        let state = self.restored(&page, to);
        let mut shown = self.w.preview(&page, &version.after).unwrap();
        let on_page = |seen: Seen| -> Seen {
            let prefix = format!("page/{page}");
            seen.into_iter()
                .filter(|(key, _)| key.document() == prefix)
                .collect()
        };
        let preview = observe_page(&mut shown, &page);
        assert_same(&on_page(self.seen(&state)), &on_page(preview));
        match self.w.restore(&owner(), &page, &version.after) {
            Ok(_) => self.settle(Kind::Restore, state),
            Err(Error::NoChange) => {
                self.unrecorded();
                assert_same(&self.seen(&self.state.clone()), &self.seen(&state));
            }
            Err(error) => panic!("restore {error:?}"),
        }
    }

    fn beneath(&self, page: &str) -> Vec<String> {
        let gone = |key: &Key| self.state.get(key).is_some_and(|held| held.gone);
        let mut under = vec![page.to_string()];
        let mut at = 0;
        while let Some(parent) = under.get(at).cloned() {
            at += 1;
            for (key, held) in &self.state {
                if let Key::Under(child) = key
                    && held.value == parent
                    && gone(&Key::Page(child.clone()))
                {
                    under.push(child.clone());
                }
            }
        }
        self.state
            .iter()
            .filter_map(|(key, held)| match key {
                Key::Placed(source)
                    if under.contains(&held.value) && gone(&Key::Source(source.clone())) =>
                {
                    Some(source.clone())
                }
                _ => None,
            })
            .collect()
    }

    fn purge(&mut self) {
        let deleted: Vec<Key> = self
            .state
            .iter()
            .filter(|(key, held)| {
                held.gone
                    && matches!(
                        key,
                        Key::Page(_) | Key::Table(_) | Key::Source(_) | Key::App(_)
                    )
                    && !matches!(key, Key::Table(table) if self.known.owned.values().flatten().any(|owned| owned == table))
            })
            .map(|(key, _)| key.clone())
            .collect();
        let deleted = self.aged(deleted.into_iter());
        let target = if self.dice.below(3) == 0 {
            let mut pages = self.any_pages();
            let commented = self.commented().into_iter();
            let more: Vec<PageId> = commented.filter(|page| !pages.contains(page)).collect();
            pages.extend(more);
            let pages = pages.into_iter().map(Purge::Page);
            let tables = self.tables().into_iter().map(Purge::Table);
            let all: Vec<Purge> = pages.chain(tables).collect();
            self.dice.pick(&all)
        } else {
            self.dice.pick(&deleted).map(|key| match key {
                Key::Page(page) => Purge::Page(PageId::parse(&page).unwrap()),
                Key::Table(table) => Purge::Table(BlockId::parse(&table).unwrap()),
                Key::Source(source) => Purge::Source(SourceId::parse(&source).unwrap()),
                Key::App(app) => Purge::App(BlockId::parse(&app).unwrap()),
                _ => unreachable!(),
            })
        };
        let Some(target) = target else {
            return;
        };
        self.say("purge", format!("{target:?}"));
        let id = match &target {
            Purge::Page(page) => page.to_string(),
            Purge::Table(block) | Purge::App(block) => block.to_string(),
            Purge::Source(source) => source.to_string(),
        };
        let removed = match &target {
            Purge::Page(_) if self.known.row_pages.contains_key(&id) => false,
            Purge::Page(_) => !self.visible(&self.state, &Key::Page(id.clone())),
            Purge::Table(_) => !self.visible(&self.state, &Key::Table(id.clone())),
            Purge::Source(_) | Purge::App(_) => true,
        };
        let sources = match &target {
            Purge::Page(_) if removed => self.beneath(&id),
            Purge::Source(_) => vec![id.clone()],
            _ => Vec::new(),
        };
        let tables: Vec<String> = match &target {
            Purge::Table(_) => vec![id.clone()],
            Purge::App(_) => self.known.owned[&id].clone(),
            _ => Vec::new(),
        };
        let row_pages: Vec<String> = self
            .known
            .row_pages
            .iter()
            .filter(|(_, (table, row))| {
                let row = Key::Row(table.to_string(), row.to_string());
                tables.iter().any(|on| *on == table.as_str())
                    && (removed || self.state.get(&row).is_none_or(|held| held.gone))
            })
            .map(|(page, _)| page.clone())
            .collect();
        self.w.purge(&owner(), &target).unwrap();
        let at = self.acts.len();
        let mut gone: BTreeSet<String> = sources.iter().map(|id| format!("source/{id}")).collect();
        gone.extend(row_pages.iter().map(|page| format!("page/{page}")));
        gone.extend(row_pages.iter().map(|page| format!("comments/{page}")));
        gone.extend(tables.iter().map(|table| format!("table/{table}")));
        let mut anywhere: Vec<String> = sources.clone();
        let mut named: Vec<String> = row_pages.clone();
        match &target {
            Purge::Page(_) => {
                gone.insert(format!("page/{id}"));
                gone.insert(format!("comments/{id}"));
                named.push(id.clone());
            }
            Purge::Table(_) if removed => anywhere.push(id.clone()),
            Purge::App(_) => {
                gone.insert(format!("app/{id}"));
                anywhere.push(id.clone());
                anywhere.extend(tables.iter().cloned());
            }
            _ => {}
        }
        let creates = match &target {
            Purge::Page(_) => Some(Key::Page(id.clone())),
            _ => None,
        };
        for act in self.acts.iter_mut().filter(|act| !act.stripped) {
            let touches = act.touched.iter().any(|document| gone.contains(document));
            let changes = act.documents.iter().any(|document| gone.contains(document));
            let mutation = act.operation.starts_with("{\"Mutation\"");
            let ids = gone
                .iter()
                .filter_map(|document| document.split('/').nth(1));
            let mentions = ids.into_iter().any(|id| act.operation.contains(id));
            let on = named
                .iter()
                .any(|page| act.operation.contains(&format!("\"page\":\"{page}\"")));
            let created = act.operation.starts_with("{\"Mutation\":{\"CreatePage\"")
                && creates.as_ref().is_some_and(|page| {
                    act.delta
                        .iter()
                        .any(|(key, before, _)| key == page && before.is_none())
                });
            act.stripped = (touches && (changes || (mutation && mentions)))
                || (mutation
                    && (created || on || anywhere.iter().any(|id| act.operation.contains(id))));
            act.touched.retain(|document| !gone.contains(document));
        }
        for at in 0..self.acts.len() {
            let reverted = self.acts[at].kind.reverted();
            if reverted.iter().any(|at| self.acts[*at].stripped) {
                self.acts[at].stripped = true;
            }
        }
        let mut lost: BTreeSet<String> = row_pages.iter().cloned().collect();
        lost.extend(sources.iter().cloned());
        let mut documents: Vec<Document> = sources
            .iter()
            .map(|source| Document::Source(SourceId::parse(source).unwrap()))
            .collect();
        let row_page = |page: &String| Document::Page(PageId::parse(page).unwrap());
        documents.extend(row_pages.iter().map(row_page));
        let comments = |page: &String| Document::Comments(PageId::parse(page).unwrap());
        documents.extend(row_pages.iter().map(comments));
        self.purged.extend(sources.iter().cloned().map(Key::Source));
        if removed {
            lost.insert(id.clone());
            lost.extend(tables.iter().cloned());
            self.purged.extend(tables.iter().cloned().map(Key::Table));
            documents.extend(
                tables
                    .iter()
                    .map(|table| Document::Table(BlockId::parse(table).unwrap())),
            );
            match &target {
                Purge::Page(page) => {
                    self.purged.insert(Key::Page(id.clone()));
                    documents.push(Document::Page(page.clone()));
                    documents.push(Document::Comments(page.clone()));
                }
                Purge::App(app) => {
                    self.purged.insert(Key::App(id.clone()));
                    documents.push(Document::App(app.clone()));
                }
                _ => {}
            }
        } else {
            for document in &gone {
                self.rebuilt.insert(document.clone(), at);
            }
        }
        self.removed.extend(documents);
        let mut state = self.state.clone();
        for (key, held) in &self.state {
            let of = |id: &String| {
                matches!(
                    key,
                    Key::Page(on) | Key::Title(on) | Key::Under(on) | Key::Table(on)
                        | Key::Name(on) | Key::Source(on) | Key::Placed(on) | Key::App(on)
                        if on == id
                ) || key.document().ends_with(&format!("/{id}"))
            };
            let dropped = !removed && key.lives() && held.gone && gone.contains(&key.document());
            if lost.iter().any(of) || dropped {
                state.remove(key);
            }
        }
        loop {
            let orphans: Vec<Key> = state
                .keys()
                .filter(|key| {
                    let holders = self.known.holders(key);
                    holders.iter().any(|holder| !state.contains_key(holder))
                })
                .cloned()
                .collect();
            if orphans.is_empty() {
                break;
            }
            for key in orphans {
                state.remove(&key);
            }
        }
        let alive: String = state
            .values()
            .map(|held| held.value.as_str())
            .chain(state.keys().filter_map(|key| match key {
                Key::Word(_, _, word) => Some(word.as_str()),
                _ => None,
            }))
            .collect::<Vec<_>>()
            .join(" ");
        let owners: BTreeSet<&String> = lost.iter().chain([&id]).collect();
        let names = self.known.table_names.clone();
        for (token, owner) in &self.tokens {
            if !removed && names.contains(token) {
                continue;
            }
            if owners.contains(owner) && !alive.contains(token.as_str()) {
                self.dead.push(token.clone());
            }
        }
        self.settle(Kind::Purge, state);
        self.unreadable();
    }

    fn unreadable(&mut self) {
        let mut text = String::new();
        let history = self.w.history(None, 10_000).unwrap();
        for action in &history {
            text.push_str(&serde_json::to_string(action).unwrap());
            let ids = std::slice::from_ref(&action.id);
            text.push_str(&format!("{:?}", self.w.changes(ids).unwrap()));
        }
        for page in self.any_pages() {
            text.push_str(&format!("{:?}", self.w.versions(&page).unwrap()));
        }
        let query = EntryQuery {
            page: None,
            actor: None,
            origin: None,
            before: None,
            block: None,
            agents: false,
            to_review: false,
            limit: 10_000,
        };
        text.push_str(&format!("{:?}", self.w.entries(&query).unwrap()));
        for token in &self.dead {
            let found = text.split_once(token.as_str());
            let around = found.map(|(before, after)| {
                let before: Vec<char> = before.chars().rev().take(300).collect();
                let after: String = after.chars().take(100).collect();
                format!("{}{token}{after}", before.iter().rev().collect::<String>())
            });
            assert_eq!(around, None, "{token} is still readable");
        }
        for token in self.dead.iter().rev().take(5) {
            for found in [
                Found::Page,
                Found::Table,
                Found::Text,
                Found::Source,
                Found::Row,
                Found::Comment,
            ] {
                assert!(
                    self.w.search(token, found, 5).unwrap().is_empty(),
                    "{token} {:?}",
                    self.w.search(token, found, 5)
                );
            }
        }
    }

    fn tidy(&mut self) {
        self.say("tidy", String::new());
        let known = &self.known;
        let mut documents = vec![Document::Workspace, Document::Area(self.area.clone())];
        documents.extend(known.pages.iter().cloned().map(Document::Page));
        documents.extend(known.tables.iter().cloned().map(Document::Table));
        documents.extend(known.sources.iter().cloned().map(Document::Source));
        documents.extend(known.apps.iter().cloned().map(Document::App));
        for document in documents {
            match self.w.loose_document(&document) {
                Err(Error::NotFound) => {}
                loose => {
                    let packed = loose.unwrap().packed().unwrap();
                    self.w.replace_packed(packed).unwrap();
                }
            }
        }
    }

    fn reopen(&mut self) {
        self.say("reopen", String::new());
        let mut store = std::mem::replace(&mut self.w, workspace()).into_store();
        for document in &self.removed {
            assert!(store.chunks(document).unwrap().is_empty(), "{document:?}");
        }
        self.w = Workspace::open(store).unwrap();
        self.told.clear();
        self.w.set_app_runtime(Self::runtime());
        let seen = self.observe();
        assert_same(&self.seen(&self.state.clone()), &seen);
    }

    fn check(&mut self) {
        let undone = self.undone();
        let mut expected: Vec<ActionId> = self
            .acts
            .iter()
            .enumerate()
            .filter(|(at, act)| {
                !act.own
                    && act.kind == Kind::Made
                    && !act.documents.iter().any(|on| on.starts_with("comments/"))
                    && !act.stripped
                    && !act.kept
                    && !undone.contains(at)
            })
            .map(|(_, act)| act.id.clone())
            .collect();
        let mut pending: Vec<ActionId> = self
            .w
            .to_review()
            .unwrap()
            .into_iter()
            .map(|p| p.action)
            .collect();
        expected.sort();
        pending.sort();
        assert_eq!(pending, expected, "the review list");
        self.check_links();
    }

    fn check_links(&mut self) {
        let views = self.views(|kind| kind.starts_with("Table "));
        for table in self.tables() {
            let kind = format!("Table {table}");
            let expected: BTreeSet<(PageId, ViewId)> = views
                .iter()
                .filter(|(_, _, shown)| *shown == kind)
                .map(|(page, view, _)| (page.clone(), view.clone()))
                .collect();
            let known = self.w.table_views(&table).unwrap();
            let count = known.len();
            assert_eq!(known.into_iter().collect::<BTreeSet<_>>(), expected);
            assert_eq!(count, expected.len(), "Views of {table}");
        }
        let mut readers: BTreeMap<String, BTreeSet<Used>> = BTreeMap::new();
        for (page, view, _) in self.views(|kind| kind == "Calculation") {
            let line = &self.state[&Key::Line(page.to_string(), view.to_string())].value;
            if !line.is_empty() {
                let (line, block) = (line.clone(), self.block_of(&page, &view));
                readers
                    .entry(line)
                    .or_default()
                    .insert(Used::Block(page, block));
            }
        }
        for (key, held) in self.seen(&self.state.clone()) {
            if let (Key::Setup(table, _), Some(at)) = (key, held.find("SUM(")) {
                let table = BlockId::parse(&table).unwrap();
                readers
                    .entry(held[at..].to_string())
                    .or_default()
                    .insert(Used::Table(table));
            }
        }
        let sections: BTreeSet<BlockId> = self
            .views(|kind| kind == "Section")
            .into_iter()
            .map(|(page, view, _)| self.block_of(&page, &view))
            .collect();
        let mut users: BTreeMap<String, usize> = BTreeMap::new();
        for (page, view, _) in self.views(|kind| kind == "Chart") {
            let block = self.block_of(&page, &view);
            let chart = self.w.chart(&page, &block).unwrap().unwrap();
            let used: BTreeSet<Used> = chart
                .used_by
                .into_iter()
                .filter(|used| !matches!(used, Used::Block(_, block) if sections.contains(block)))
                .collect();
            let formula = format!("SUM({{{page}.{block}}})");
            assert_eq!(
                used,
                readers.remove(&formula).unwrap_or_default(),
                "{formula}"
            );
            let shown = match &chart.setup.source {
                Some(ChartSource::Table(table)) => {
                    let rows = self.rows().into_iter().filter(|(on, _)| on == table);
                    self.visible(&self.state, &Key::Table(table.to_string()))
                        .then(|| rows.count().to_string())
                }
                Some(ChartSource::Source(source)) => {
                    *users.entry(source.to_string()).or_default() += 1;
                    None
                }
                _ => None,
            };
            if let Some(shown) = shown {
                for (on, view, _) in self.views(|kind| kind == "Section") {
                    let key = Key::Value(on.to_string(), view.to_string(), formula.clone());
                    if self.visible(&self.state, &key) {
                        let text = self.block_of(&on, &view);
                        assert_eq!(values(&mut self.w, &on, &text)[&formula], shown, "{key:?}");
                    }
                }
            }
        }
        for source in self.known.sources.clone() {
            if self.visible(&self.state, &Key::Source(source.to_string())) {
                let used = self.w.source_users(&source).unwrap().len();
                assert_eq!(used, users.remove(source.as_str()).unwrap_or_default());
            }
        }
        let words: Vec<(String, String)> = self
            .seen(&self.state)
            .into_keys()
            .filter_map(|key| match key {
                Key::Word(page, _, word) => Some((page, word)),
                _ => None,
            })
            .collect();
        for (page, word) in words {
            let hits = self.w.search(&word, Found::Text, 5).unwrap();
            assert_eq!(hits.len(), 1, "{word} on {page}");
            assert_eq!(hits[0].page.as_ref().unwrap().as_str(), page);
        }
        for (key, said) in self.seen(&self.state) {
            if let Key::Said(page, _) = key {
                let word = said.split(' ').next().unwrap();
                let hits = self.w.search(word, Found::Comment, 5).unwrap();
                assert_eq!(hits.len(), 1, "{word} on {page}");
                assert_eq!(hits[0].page.as_ref().unwrap().as_str(), page);
            }
        }
    }

    fn step(&mut self) {
        match self.dice.below(100) {
            0..=8 => self.write_text(),
            9..=15 => self.write_comment(),
            16..=25 => self.write_page(),
            26..=40 => self.write_table(),
            41..=50 => self.write_block(),
            51..=53 => self.write_source(),
            54..=55 => self.write_app(),
            56..=57 => self.keep(),
            58..=70 => self.undo(),
            71..=78 => self.redo(),
            79..=85 => self.revert(),
            86..=90 => self.restore(),
            91..=96 => self.purge(),
            97..=98 => self.reopen(),
            _ => self.tidy(),
        }
        self.check();
    }
}

fn observe_page(w: &mut Workspace, page: &PageId) -> Seen {
    let mut seen = Seen::new();
    let on = page.to_string();
    for view in w.views(page, 0, usize::MAX).unwrap() {
        let id = view.id.to_string();
        let kind = match view.kind {
            BlockKind::Database => format!("Table {}", view.block),
            BlockKind::App => format!("App {}", view.block),
            kind => format!("{kind:?}"),
        };
        match kind.as_str() {
            "Section" => {
                for paragraph in w.section(page, &view.block).unwrap().unwrap() {
                    for run in paragraph.runs {
                        let value = run.marks.iter().find_map(|mark| match mark {
                            TextMark::Value { formula, .. } => Some(formula.clone()),
                            _ => None,
                        });
                        match value {
                            Some(formula) => {
                                let key = Key::Value(on.clone(), id.clone(), formula);
                                seen.insert(key, String::new());
                            }
                            None => seen.extend(run.text.split_whitespace().map(|word| {
                                let key = Key::Word(on.clone(), id.clone(), word.into());
                                (key, String::new())
                            })),
                        }
                    }
                }
            }
            "Chart" => {
                let setup = w.chart(page, &view.block).unwrap().unwrap().setup;
                let key = Key::Chart(on.clone(), id.clone());
                seen.insert(key, format!("{setup:?}"));
            }
            "Calculation" => {
                let lines = w.calculation(page, &view.block).unwrap().unwrap().lines;
                let formulas: Vec<String> = lines.into_iter().map(|line| line.formula).collect();
                seen.insert(Key::Line(on.clone(), id.clone()), formulas.join(";"));
            }
            _ => {}
        }
        seen.insert(Key::View(on.clone(), id), kind);
    }
    seen
}

fn spots(w: &mut Workspace, page: &PageId, block: &BlockId) -> (Vec<usize>, Vec<(usize, usize)>) {
    let mut at = 1;
    let (mut spots, mut words) = (vec![1], Vec::new());
    for run in &w.section(page, block).unwrap().unwrap()[0].runs {
        let value = run
            .marks
            .iter()
            .any(|mark| matches!(mark, TextMark::Value { .. }));
        if value {
            at += run.text.encode_utf16().count();
            continue;
        }
        for word in run.text.split_inclusive(' ') {
            if word != " " {
                words.push((at, word.len()));
            }
            at += word.len();
            spots.push(at);
        }
    }
    (spots, words)
}

fn values(w: &mut Workspace, page: &PageId, block: &BlockId) -> BTreeMap<String, String> {
    let paragraphs = w.section(page, block).unwrap().unwrap();
    let marks = paragraphs
        .into_iter()
        .flat_map(|paragraph| paragraph.runs)
        .flat_map(|run| run.marks);
    marks
        .filter_map(|mark| match mark {
            TextMark::Value { formula, shown } => Some((formula, shown)),
            _ => None,
        })
        .collect()
}

fn assert_same(expected: &Seen, seen: &Seen) {
    let missing: Vec<_> = expected
        .iter()
        .filter(|(key, value)| seen.get(*key) != Some(*value))
        .collect();
    let extra: Vec<_> = seen
        .iter()
        .filter(|(key, value)| expected.get(*key) != Some(*value))
        .collect();
    assert!(
        missing.is_empty() && extra.is_empty(),
        "missing {missing:#?}, unexpected {extra:#?}"
    );
}

fn number(name: &str, usual: u64) -> u64 {
    std::env::var(name).map_or(usual, |text| text.parse().unwrap())
}

#[test]
fn nothing_living_is_lost_and_nothing_purged_comes_back() {
    let (first, seeds) = (
        number("PURGE_MODEL_FIRST", 1),
        number("PURGE_MODEL_SEEDS", 4),
    );
    let steps = number("PURGE_MODEL_STEPS", 60);
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut failed = Vec::new();
    for seed in first..first + seeds {
        let mut model = Model::new(seed);
        for step in 0..steps {
            let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| model.step()));
            if ran.is_err() {
                let trail = model.trail.join("\n  ");
                println!("seed {seed} failed at step {step}:\n  {trail}");
                failed.push(seed);
                break;
            }
        }
        for (what, count) in &model.counts {
            *counts.entry(what).or_default() += count;
        }
    }
    println!("{} operations: {counts:?}", counts.values().sum::<usize>());
    assert!(failed.is_empty(), "failing seeds: {failed:?}");
}
