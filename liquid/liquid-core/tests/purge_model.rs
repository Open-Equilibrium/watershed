use crate::common;

use std::collections::{BTreeMap, BTreeSet, HashSet};

use common::*;
use liquid_core::{
    Action, ActionId, Actor, AppCall, AppRuntime, Applied, AreaId, BlockId, BlockKind, Cell,
    ChartSource, ChartValue, CommentId, Created, Document, Error, FieldId, FieldKind, Found, Left,
    LineSetup, LineStyle, MemoryStore, Mutation, Operation, Origin, PageId, Permission, Place,
    Purge, RowId, SectionEdit, SourceId, Store, Template, TextMark, Used, ViewId,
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

const DAMAGED: &[u8] = b"damaged";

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
    Area(String),
    Page(String),
    Title(String),
    Under(String),
    View(String, String),
    Word(String, String, String),
    Value(String, String, String),
    Chart(String, String),
    Line(String, String, String),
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
            Self::Area(_)
                | Self::Page(_)
                | Self::View(..)
                | Self::Line(..)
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

    fn comments(&self) -> bool {
        matches!(self, Self::Comment(..) | Self::Said(..) | Self::Closed(..))
    }

    fn named(&self) -> Vec<&String> {
        match self {
            Self::Area(id)
            | Self::Page(id)
            | Self::Title(id)
            | Self::Under(id)
            | Self::Table(id)
            | Self::Name(id)
            | Self::Source(id)
            | Self::Placed(id)
            | Self::App(id)
            | Self::View(id, _)
            | Self::Word(id, ..)
            | Self::Value(id, ..)
            | Self::Chart(id, _) => vec![id],
            Self::Field(table, id) | Self::Setup(table, id) | Self::Row(table, id) => {
                vec![table, id]
            }
            Self::Cell(table, row, field) => vec![table, row, field],
            Self::Line(page, _, line) => vec![page, line],
            Self::Comment(page, id) | Self::Said(page, id) | Self::Closed(page, id) => {
                vec![page, id]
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
    deletes: Option<Key>,
}

impl Act {
    fn adds_app(&self) -> bool {
        self.operation.starts_with("{\"Mutation\":{\"AddAppView\"")
    }
}

struct Trash {
    last: usize,
    by: usize,
    names: BTreeSet<usize>,
    root: Key,
    below: BTreeSet<Key>,
}

#[derive(Default)]
struct Known {
    pages: Vec<PageId>,
    tables: Vec<BlockId>,
    sources: Vec<SourceId>,
    apps: Vec<BlockId>,
    row_pages: BTreeMap<String, (BlockId, RowId)>,
    owned: BTreeMap<String, Vec<String>>,
    homes: BTreeMap<String, String>,
    names: BTreeMap<String, FieldId>,
    areas: Vec<AreaId>,
    within: BTreeMap<String, String>,
    table_names: BTreeSet<String>,
    order: BTreeMap<Key, usize>,
    said: BTreeMap<String, (Actor, Option<String>)>,
    placed: BTreeMap<String, Vec<String>>,
}

struct Beside {
    area: AreaId,
    pages: BTreeSet<String>,
    store: MemoryStore,
    found: Result<Option<Left>, Error>,
    expected: Result<Option<Left>, Error>,
    values: BTreeMap<Key, String>,
    at: usize,
}

struct Model {
    w: Workspace,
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
    unread: Option<AreaId>,
    beside: Option<Beside>,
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
            Key::Page(id) | Key::Table(id) | Key::Source(id) => {
                vec![Key::Area(self.within[id].clone())]
            }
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
            | Key::Line(page, view, _) => vec![Key::View(page.clone(), view.clone())],
            Key::Name(table) | Key::Field(table, _) | Key::Row(table, _) => {
                vec![Key::Table(table.clone())]
            }
            Key::Setup(table, field) => vec![Key::Field(table.clone(), field.clone())],
            Key::Cell(table, row, field) => vec![
                Key::Row(table.clone(), row.clone()),
                Key::Field(table.clone(), field.clone()),
            ],
            Key::Placed(source) => vec![Key::Source(source.clone())],
            Key::Area(_) | Key::App(_) => Vec::new(),
        }
    }

    fn places(&self, key: &Key) -> Vec<Key> {
        match key {
            Key::Title(page) | Key::Under(page) => vec![Key::Page(page.clone())],
            Key::View(page, _)
            | Key::Word(page, ..)
            | Key::Value(page, ..)
            | Key::Chart(page, _)
            | Key::Line(page, ..) => vec![self.page(page)],
            Key::Name(table) => vec![Key::Table(table.clone())],
            Key::Setup(table, field) => vec![Key::Field(table.clone(), field.clone())],
            Key::Cell(table, row, _) => {
                vec![key.clone(), Key::Row(table.clone(), row.clone())]
            }
            Key::Placed(source) => vec![Key::Source(source.clone())],
            Key::Said(page, comment) | Key::Closed(page, comment) => {
                vec![Key::Comment(page.clone(), comment.clone())]
            }
            _ => vec![key.clone()],
        }
    }

    fn document(&self, key: &Key) -> String {
        match key {
            Key::Page(id) | Key::Title(id) | Key::Under(id) | Key::Source(id) | Key::Placed(id) => {
                format!("area/{}", self.within[id])
            }
            Key::View(page, _)
            | Key::Word(page, ..)
            | Key::Value(page, ..)
            | Key::Chart(page, _)
            | Key::Line(page, ..) => format!("page/{page}"),
            Key::Area(_) | Key::Table(_) | Key::Name(_) | Key::App(_) => "workspace".into(),
            Key::Field(table, _)
            | Key::Setup(table, _)
            | Key::Row(table, _)
            | Key::Cell(table, ..) => format!("table/{table}"),
            Key::Comment(page, _) | Key::Said(page, _) | Key::Closed(page, _) => {
                format!("comments/{page}")
            }
        }
    }
}

type Staying<'a> = BTreeMap<Key, (Key, &'a State)>;

#[derive(Debug)]
struct Taken {
    state: State,
    left: Left,
}

fn target(mutation: &Mutation) -> Option<Key> {
    Some(match mutation {
        Mutation::DeletePage { page } => Key::Page(page.to_string()),
        Mutation::DeleteTable { block } => Key::Table(block.to_string()),
        Mutation::RemoveSource { source } => Key::Source(source.to_string()),
        Mutation::RemoveView { page, view } => Key::View(page.to_string(), view.to_string()),
        Mutation::RemoveRow { block, row } => Key::Row(block.to_string(), row.to_string()),
        _ => return None,
    })
}

fn may_change(what: &str, key: &Key) -> bool {
    match key {
        Key::Title(_) => what == "rename page",
        Key::Under(_) => what == "move page",
        Key::Placed(_) => what == "move source",
        Key::Name(_) => what == "rename table",
        Key::Cell(..) => what == "set cell",
        Key::Setup(..) => what == "set formula",
        Key::Chart(..) => what == "set chart",
        Key::Line(..) => ["set line", "remove line"].contains(&what),
        Key::Word(..) => what == "delete word",
        Key::Said(..) => what == "edit comment",
        Key::Closed(..) => what == "resolve comment",
        _ => false,
    }
}

fn lives(state: &State, key: &Key) -> bool {
    state.get(key).is_some_and(|held| !held.gone)
}

fn lives_not(state: &State, key: &Key) -> bool {
    state.get(key).is_some_and(|held| held.gone)
}

fn without_lost_tables(mut seen: Seen) -> Seen {
    let lost = |shown: &String| {
        shown_block(shown)
            .is_some_and(|shown| matches!(shown, Key::Table(_)) && !seen.contains_key(&shown))
    };
    let lost: Vec<Key> = (seen.iter())
        .filter(|(key, shown)| matches!(key, Key::View(..)) && lost(shown))
        .map(|(key, _)| key.clone())
        .collect();
    for key in lost {
        seen.remove(&key);
    }
    seen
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
            scribe,
            folder: Folder::new(&format!("purge-model-{seed}")),
            dice: Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1),
            known: Known {
                pages: vec![first],
                areas: vec![area],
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
            unread: None,
            beside: None,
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
            confinement: liquid_app_runtime::Confinement::SYSTEM,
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
            && shown_block(&held.value).is_some_and(|shown| !self.visible(state, &shown))
        {
            return false;
        }
        let holders = self.known.holders(key);
        holders.iter().all(|holder| self.visible(state, holder))
    }

    fn settle_lost(&self, state: &mut State) {
        let dead = |shown: &Key| !self.visible(state, shown);
        let mut turned = Vec::new();
        for (key, held) in state.iter().filter(|(key, _)| matches!(key, Key::View(..))) {
            let holders = self.known.holders(key);
            let lost = shown_block(&held.value).is_some_and(|shown| dead(&shown));
            if (if lost { !held.gone } else { held.lost })
                && holders.iter().all(|holder| self.visible(state, holder))
            {
                turned.push((key.clone(), lost));
            }
        }
        for (key, lost) in turned {
            let held = state.get_mut(&key).unwrap();
            (held.gone, held.lost) = (lost, lost);
        }
    }

    fn seen(&self, state: &State) -> Seen {
        state
            .iter()
            .filter(|(key, _)| self.visible(state, key))
            .map(|(key, held)| match key {
                Key::Under(_) | Key::Placed(_)
                    if !held.value.is_empty()
                        && !self.visible(state, &Key::Page(held.value.clone())) =>
                {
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
            let with_its_page = matches!(key, Key::View(..))
                && matches!(shown_block(&before[key]), Some(Key::App(app)) if !seen.contains_key(&Key::App(app.clone())));
            if !with_its_page && !holders.iter().all(|holder| seen.contains_key(holder)) {
                continue;
            }
            if key.lives() {
                state.get_mut(key).unwrap().gone = true;
            } else {
                state.remove(key);
            }
        }
        state
    }

    fn observe(&mut self) -> Seen {
        let mut seen = Seen::new();
        let mut pages = Vec::new();
        for area in self.w.areas().unwrap() {
            seen.insert(Key::Area(area.id.to_string()), String::new());
            for page in self.w.pages(&area.id).unwrap() {
                let id = page.id.to_string();
                self.known.within.insert(id.clone(), area.id.to_string());
                seen.insert(Key::Page(id.clone()), String::new());
                seen.insert(Key::Title(id.clone()), page.title);
                let parent = page.parent.map(|parent| parent.to_string());
                seen.insert(Key::Under(id), parent.unwrap_or_default());
                pages.push(page.id);
            }
            for source in self.w.sources(&area.id).unwrap() {
                let id = source.id.to_string();
                self.known.within.insert(id.clone(), area.id.to_string());
                seen.insert(Key::Source(id.clone()), String::new());
                let parent = source.parent.map(|parent| parent.to_string());
                seen.insert(Key::Placed(id), parent.unwrap_or_default());
            }
        }
        for table in self.w.tables().unwrap() {
            let id = table.id.to_string();
            self.known.within.insert(id.clone(), table.area.to_string());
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
                seen.insert(Key::Row(id.clone(), key.clone()), String::new());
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
        for app in self.w.apps().unwrap() {
            seen.insert(Key::App(app.id.to_string()), String::new());
            self.known
                .homes
                .insert(app.id.to_string(), app.page.to_string());
        }
        self.known.placed.clear();
        for page in pages {
            let views = self.w.views(&page, 0, usize::MAX).unwrap().into_iter();
            let views = views.map(|view| view.id.to_string()).collect();
            self.known.placed.insert(page.to_string(), views);
            seen.extend(observe_page(&mut self.w, &page));
            seen.extend(self.observe_comments(&page));
        }
        without_lost_tables(seen)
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

    fn standing(&self, group: &[usize], key: &Key) -> Option<&Held> {
        let undone = self.undone_with(group);
        let acts = self.acts.iter().enumerate().rev();
        let mut acts =
            acts.filter(|(at, act)| !undone.contains(at) && act.kind.reverted().is_empty());
        let wrote = acts.find_map(|(_, act)| act.delta.iter().find(|(on, ..)| on == key));
        wrote.and_then(|(.., after)| after.as_ref())
    }

    fn undone(&self) -> HashSet<usize> {
        self.undone_with(&[])
    }

    fn undone_with(&self, group: &[usize]) -> HashSet<usize> {
        let mut undone: HashSet<usize> = group.iter().copied().collect();
        for (at, act) in self.acts.iter().enumerate().rev() {
            if !undone.contains(&at) {
                undone.extend(act.kind.reverted().iter().copied());
            }
        }
        undone
    }

    fn done_with(&self) -> HashSet<usize> {
        let mut done = self.undone();
        let standing = self.acts.iter().enumerate();
        let standing = standing.filter(|(at, _)| !done.contains(at));
        let passed: Vec<usize> = standing.flat_map(|(_, act)| act.passed.clone()).collect();
        done.extend(passed);
        done
    }

    fn position(&self, id: &ActionId) -> usize {
        self.acts.iter().position(|act| act.id == *id).unwrap()
    }

    fn shows_purged(&self, key: &Key, held: &Held) -> bool {
        matches!(key, Key::View(..))
            && shown_block(&held.value).is_some_and(|shown| self.purged.contains(&shown))
    }

    fn keep_placeholders(&self, state: &mut State) {
        for (key, held) in state {
            if let Key::View(page, view) = key
                && (self.known.placed.get(page)).is_some_and(|placed| placed.contains(view))
                && !self.shows_purged(key, held)
            {
                (held.gone, held.lost) = (false, false);
            }
        }
    }

    fn record(&mut self, action: &Action, kind: Kind, delta: Delta, state: State) {
        let mut documents: BTreeSet<String> = delta
            .iter()
            .map(|(key, ..)| self.known.document(key))
            .collect();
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
        let dead = state
            .iter()
            .filter(|(key, held)| self.shows_purged(key, held));
        let dead: BTreeSet<String> = dead.map(|(key, _)| self.known.document(key)).collect();
        for at in kind.reverted() {
            let changes = action.changes.iter().map(|(document, _)| document.key());
            documents.extend(changes.filter(|document| dead.contains(document)));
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
        let deletes = match &action.operation {
            Operation::Mutation(mutation) => target(mutation),
            Operation::Restore { .. } => delta
                .iter()
                .find(|(key, ..)| matches!(key, Key::App(_)) && lives_not(&state, key))
                .map(|(key, ..)| key.clone()),
            _ => None,
        };
        let deletes = deletes.and_then(|key| match key {
            Key::View(..) => shown_block(&state[&key].value),
            key => Some(key),
        });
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
            deletes,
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
        let request = request_by(by, if agent { Origin::Cli } else { Origin::Ui }, mutation);
        let ended = self.ended(&request.mutation);
        let keeps = self.keeps_tabs(&request.mutation);
        let (named, target) = (format!("{:?}", request.mutation), target(&request.mutation));
        let applied = self.w.apply(request).unwrap();
        let gone = target.map(|target| self.without(&target));
        self.absorb(what, (&named, gone, ended), &applied);
        self.acts.last_mut().unwrap().documents.extend(keeps);
        applied
    }

    fn keeps_tabs(&self, mutation: &Mutation) -> Option<String> {
        let Mutation::RemoveView { page, view } = mutation else {
            return None;
        };
        let value = |view: &String| &self.state[&Key::View(page.to_string(), view.clone())].value;
        let shown = value(&view.to_string());
        let first = self.known.placed[page.as_str()]
            .iter()
            .find(|view| value(view) == shown);
        let table = shown.strip_prefix("Table ")?;
        let owns = |(_, tables): &(&String, &Vec<String>)| tables.iter().any(|on| on == table);
        let (app, _) = self.known.owned.iter().find(owns)?;
        (first == Some(&view.to_string()) && self.known.homes[app] == page.as_str())
            .then(|| format!("table/{table}"))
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

    fn join(&self, state: &mut State, (upper, lower): (&str, &Key)) {
        let words = state.clone();
        for (key, held) in &words {
            let joined = match key {
                _ if !self.known.holders(key).contains(lower) => continue,
                Key::Word(page, _, word) => Key::Word(page.clone(), upper.into(), word.clone()),
                Key::Value(page, _, value) => Key::Value(page.clone(), upper.into(), value.clone()),
                _ => continue,
            };
            state.insert(joined, held.clone());
        }
        state.get_mut(lower).unwrap().gone = true;
    }

    fn close_gaps(&self, state: &mut State, start: &State, removed: Option<&Key>) {
        for (page, views) in &self.known.placed {
            if !self.visible(state, &self.known.page(page)) {
                continue;
            }
            let (mut upper, mut gap) = (None, false);
            for view in views {
                let key = Key::View(page.clone(), view.clone());
                let kind = &self.state[&key].value;
                let table = shown_block(kind).filter(|shown| matches!(shown, Key::Table(_)));
                let app = matches!(shown_block(kind), Some(Key::App(_)));
                let stays = app || table.is_some() && matches!(removed, Some(Key::Table(_)));
                if lives(state, &key) || stays && lives(start, &key) && removed != Some(&key) {
                    match upper {
                        Some(upper) if gap && kind == "Section" => {
                            self.join(state, (upper, &key));
                        }
                        _ => upper = (kind == "Section").then_some(view.as_str()),
                    }
                    gap = false;
                } else {
                    gap |= removed == Some(&key) && kind != "Section"
                        || table.is_some_and(|table| {
                            lives(start, &key)
                                && lives(&self.state, &table)
                                && !lives(state, &table)
                        });
                }
            }
        }
    }

    fn without(&self, target: &Key) -> State {
        let mut state = self.state.clone();
        let mut gone = vec![target.clone()];
        if let Key::View(..) = target
            && let Some(shown @ Key::App(_)) = shown_block(&self.state[target].value)
            && !self.is_shown_beside(&state, &shown, target)
            && let Key::App(app) = shown
        {
            gone.extend(self.known.owned[&app].iter().cloned().map(Key::Table));
            gone.push(Key::App(app));
        }
        for key in gone {
            state.get_mut(&key).unwrap().gone = true;
        }
        self.leave(&mut state, Some(target));
        state
    }

    fn absorb(
        &mut self,
        what: &'static str,
        on: (&str, Option<State>, BTreeSet<Key>),
        applied: &Applied,
    ) {
        match &applied.created {
            Some(Created::Area(area)) => self.known.areas.push(area.clone()),
            Some(Created::Page(page)) => self.known.pages.push(page.clone()),
            Some(Created::Table(table)) => self.table_made(table),
            Some(Created::Source(source)) => self.known.sources.push(source.clone()),
            _ => {}
        }
        let seen = self.observe();
        let mut state = self.absorbed(&seen);
        self.keep_placeholders(&mut state);
        let (named, gone, ended) = on;
        for key in ended.iter().filter(|key| matches!(key, Key::Comment(..))) {
            if let Some(held) = state.get_mut(key) {
                held.gone = true;
            }
        }
        let delta = differences(&self.state, &state);
        if let Some(gone) = &gone {
            assert_same(&self.seen(gone), &seen);
        }
        for (key, before, after) in delta.iter().filter(|_| gone.is_none()) {
            let named = key
                .named()
                .into_iter()
                .all(|id| named.contains(id.as_str()));
            let lost = after.as_ref().is_none_or(|held| held.gone);
            let meant = match lost && key.comments() {
                true => ended.contains(key),
                false => may_change(what, key) && named,
            };
            assert!(before.is_none() || meant, "{what} changed {key:?}");
        }
        assert_eq!(applied.left, Left::default());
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
                Key::Row(table, row) => self.row_has_page(table, row),
                Key::Area(_) | Key::Page(_) | Key::Table(_) | Key::Source(_) | Key::App(_) => true,
                _ => false,
            };
            made.contains(holder) && placed || self.goes_with(made, holder)
        })
    }

    fn row_has_page(&self, table: &str, row: &str) -> bool {
        let of = |(_, (on, held)): &(&String, &(BlockId, RowId))| {
            on.as_str() == table && held.as_str() == row
        };
        let page = self.known.row_pages.iter().find(of);
        page.is_some_and(|(page, _)| self.holds_content(page))
    }

    fn holds_content(&self, page: &str) -> bool {
        self.state.iter().any(|(key, held)| match key {
            Key::View(on, _) => on == page && !held.gone && held.value != "Section",
            Key::Word(on, view, _) | Key::Value(on, view, _) => {
                on == page && lives(&self.state, &Key::View(on.clone(), view.clone()))
            }
            _ => false,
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

    fn buried(&self, key: &Key) -> bool {
        let holders = self.known.holders(key);
        let gone = |on: &Key| !self.state.contains_key(on) || self.buried(on);
        self.purged.contains(key) || holders.iter().any(gone)
    }

    fn invert(
        &self,
        state: &mut State,
        at: usize,
        (staying, cells): (&Staying, &mut BTreeSet<Key>),
        group: &[usize],
    ) -> Result<(), Key> {
        let delta = &self.acts[at].delta;
        let start = state.clone();
        let made: BTreeSet<&Key> = delta
            .iter()
            .filter(|(_, before, _)| before.is_none())
            .map(|(key, ..)| key)
            .collect();
        for (key, before, after) in delta {
            let holders = self.known.holders(key);
            let rebuilt = self.rebuilt.get(&self.known.document(key));
            if self.buried(key) || rebuilt.is_some_and(|purged| *purged > at) {
                continue;
            }
            let held = |view: &Key| staying.contains_key(view);
            if held(key) || holders.iter().any(held) {
                continue;
            }
            let left = matches!(key, Key::Cell(..)).then(|| self.standing(group, key));
            let left = left
                .flatten()
                .filter(|_| !holders.iter().any(|on| differs(delta, on)));
            if self.stays(&start, delta, key)
                || left.is_some() && left == start.get(key) && left != before.as_ref()
            {
                let row = |state: &State| {
                    holders
                        .iter()
                        .any(|on| matches!(on, Key::Row(..)) && lives(state, on))
                };
                if let Some(left) = left
                    .filter(|_| row(&start))
                    .filter(|left| start.get(key) != Some(*left))
                {
                    state.insert(key.clone(), left.clone());
                } else if row(&start) || at > 0 && row(&self.acts[at - 1].state) {
                    cells.insert(key.clone());
                }
                continue;
            }
            let there = |held: &Option<Held>| held.as_ref().is_some_and(|held| !held.gone);
            if matches!(key, Key::Line(..))
                && there(before)
                && there(after)
                && state.get(key).is_some_and(|held| held.gone)
            {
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
                && state
                    .get(key)
                    .is_some_and(|held| held.gone || !there(after))
                && state.get(key) != after.as_ref();
            let taken = after.as_ref().is_some_and(|held| held.lost)
                && there(before)
                && state.get(key).is_some_and(|held| held.gone && !held.lost);
            if away || taken {
                continue;
            }
            let back = before.as_ref().is_some_and(|held| held.gone && !held.lost)
                && after.as_ref().is_some_and(|held| held.lost)
                && state.get(key).is_some_and(|held| !held.gone);
            if !hidden && !missing && !key.merges() && !known && !back {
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
                        held.lost = false;
                    }
                }
                None => {
                    state.remove(key);
                }
            }
        }
        Ok(())
    }

    fn taken_back(&self, group: &[usize]) -> Result<Taken, Key> {
        let mut state = self.state.clone();
        let staying = self.staying(group);
        let mut cells = BTreeSet::new();
        for at in group {
            self.invert(&mut state, *at, (&staying, &mut cells), group)?;
        }
        for (view, (_, then)) in &staying {
            let of = |key: &Key| self.known.holders(key).contains(view);
            let added = |key: &Key| !then.contains_key(key) || self.added(group, key);
            state.retain(|key, _| !key.merges() || !of(key) || added(key));
            for (key, held) in state.iter_mut().filter(|(key, _)| of(key)) {
                if matches!(key, Key::Line(..)) && then.get(key) == Some(held) {
                    held.gone = true;
                }
            }
        }
        if state == self.state
            && let Some(kept) = (staying.values().map(|(added, _)| added))
                .chain(&cells)
                .next()
        {
            return Err(kept.clone());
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
        self.leave(&mut state, None);
        self.settle_lost(&mut state);
        let mut left = self.waiting(&state, |key| {
            let document = self.known.document(key);
            let mut steps = group.iter().map(|at| &self.acts[*at]);
            steps.any(|act| act.touched.contains(&document))
                && self
                    .state
                    .get(key)
                    .is_none_or(|held| held.gone && !held.lost)
        });
        left.cells = cells.len();
        left.blocks = staying.len();
        left.hidden = self.hides(group, &state);
        left.purged = self.stays_purged(group);
        Ok(Taken { state, left })
    }

    fn waiting(&self, state: &State, counts: impl Fn(&Key) -> bool) -> Left {
        let mut left = Left::default();
        let views = state.iter().filter(|(key, _)| matches!(key, Key::View(..)));
        let told = |key: &Key| {
            let holders = self.known.holders(key);
            counts(key) && holders.iter().all(|holder| self.visible(state, holder))
        };
        for (_, held) in views.filter(|(key, held)| held.lost && told(key)) {
            match shown_block(&held.value) {
                Some(shown) if self.purged.contains(&shown) => {}
                Some(Key::App(_)) => left.app_views += 1,
                _ => left.views += 1,
            }
        }
        left
    }

    fn hides(&self, group: &[usize], state: &State) -> usize {
        let undone = self.undone();
        let later = self.acts.iter().enumerate();
        let later = later.skip(group.iter().min().unwrap() + 1);
        let hidden = |key: &Key| {
            let mut places = self.known.places(key).into_iter();
            places.any(|place| self.visible(&self.state, &place) && !self.visible(state, &place))
        };
        later
            .filter(|(at, act)| !act.own && !undone.contains(at))
            .filter(|(_, act)| {
                let mut kept = act.delta.iter().map(|(key, ..)| key);
                kept.any(|key| act.touched.contains(&self.known.document(key)) && hidden(key))
            })
            .count()
    }

    fn stays_purged(&self, group: &[usize]) -> usize {
        let deltas = group.iter().flat_map(|at| &self.acts[*at].delta);
        let lived = |held: &Option<Held>| held.as_ref().is_some_and(|held| !held.gone);
        let purged: BTreeSet<&Key> = deltas
            .filter(|(key, before, after)| {
                let shown = before.as_ref().and_then(|held| match key {
                    Key::View(page, _) if self.purged.contains(&Key::Page(page.clone())) => None,
                    Key::View(..) => shown_block(&held.value),
                    _ => Some(key.clone()),
                });
                lived(before)
                    && !lived(after)
                    && shown.is_some_and(|shown| self.purged.contains(&shown))
            })
            .map(|(key, ..)| key)
            .collect();
        purged.len()
    }

    fn added(&self, group: &[usize], key: &Key) -> bool {
        let oldest = *group.iter().min().unwrap();
        let within = |act: &Act| group.iter().any(|at| self.acts[*at].own == act.own);
        let came =
            |(on, before, _): &(Key, Option<Held>, Option<Held>)| on == key && before.is_none();
        let later = self.acts[oldest + 1..].iter();
        let made = self.acts.iter().rposition(|act| {
            !matches!(
                act.kind,
                Kind::Undo(_) | Kind::Redo(_) | Kind::Revert(_) | Kind::Restore
            ) && act.delta.iter().any(came)
        });
        lives(&self.state, key)
            && later
                .filter(|act| !within(act))
                .any(|act| act.delta.iter().any(came))
            && made.is_some_and(|at| at > oldest && !within(&self.acts[at]))
    }

    fn staying(&self, group: &[usize]) -> Staying<'_> {
        let mut staying = Staying::new();
        for act in group.iter().map(|at| &self.acts[*at]) {
            for (view, before, after) in &act.delta {
                let lived = |held: &Option<Held>| held.as_ref().is_some_and(|held| !held.gone);
                let came = !lived(before) && lived(after) && lives(&self.state, view);
                if !came || !matches!(view, Key::View(..)) {
                    continue;
                }
                let of = |key: &&Key| {
                    (key.merges() || matches!(key, Key::Line(..)))
                        && self.known.holders(key).contains(view)
                };
                let mut held = self.state.keys().filter(of);
                if let Some(added) = held.find(|key| self.added(group, key)) {
                    staying.insert(view.clone(), (added.clone(), &act.state));
                }
            }
        }
        staying
    }

    fn is_shown_beside(&self, state: &State, app: &Key, but: &Key) -> bool {
        state.iter().any(|(key, held)| {
            key != but
                && !held.gone
                && matches!(key, Key::View(page, _) if self.visible(state, &self.known.page(page)))
                && shown_block(&held.value).as_ref() == Some(app)
        })
    }

    fn leave(&self, state: &mut State, removed: Option<&Key>) {
        let start = state.clone();
        loop {
            let left: BTreeSet<&Key> = self
                .state
                .keys()
                .filter(|key| lives(&self.state, key) && !lives(state, key))
                .collect();
            let mut under = Vec::new();
            for (key, held) in state.iter().filter(|(key, _)| lives(state, key)) {
                match key {
                    Key::Page(id) | Key::Table(id) | Key::Source(id)
                        if left.contains(&Key::Area(self.known.within[id].clone())) =>
                    {
                        under.push(key.clone());
                    }
                    Key::Under(page) if left.contains(&Key::Page(held.value.clone())) => {
                        under.push(Key::Page(page.clone()));
                    }
                    Key::Placed(source) if left.contains(&Key::Page(held.value.clone())) => {
                        under.push(Key::Source(source.clone()));
                    }
                    Key::View(page, _) => {
                        let shown = shown_block(&held.value);
                        let shows = self.visible(state, &self.known.page(page));
                        let page = left.contains(&Key::Page(page.clone()));
                        match shown {
                            Some(Key::App(app)) if page => {
                                under.push(key.clone());
                                let shown = Key::App(app.clone());
                                if !self.is_shown_beside(state, &shown, key) {
                                    let tables = self.known.owned[&app].iter().cloned();
                                    under.extend(tables.map(Key::Table));
                                    under.push(shown);
                                }
                            }
                            Some(shown) if shows && left.contains(&shown) => {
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
                break;
            }
            for key in under {
                state.get_mut(&key).unwrap().gone = true;
            }
        }
        self.close_gaps(state, &start, removed);
    }

    fn settle_left(&mut self, kind: Kind, taken: Taken, left: &Left) {
        let (texts, unnamed) = (left.texts, left.unnamed);
        assert_eq!(
            *left,
            Left {
                texts,
                unnamed,
                ..taken.left
            }
        );
        assert!(!unnamed || self.acts.iter().any(|act| !act.kind.reverted().is_empty()));
        assert!(texts == 0 || self.types_since(kind.reverted()));
        self.rewritten = texts > 0;
        self.settle(kind, taken.state);
    }

    fn settle(&mut self, kind: Kind, state: State) {
        let action = self.newest();
        let seen = self.observe();
        let mut state = self.written_again(kind.reverted(), state, &seen);
        self.show_apps_again(&mut state, &seen);
        self.keep_placeholders(&mut state);
        assert_same(&self.seen(&state), &seen);
        let delta = differences(&self.state, &state);
        self.record(&action, kind, delta, state);
        self.rewritten = false;
    }

    fn show_apps_again(&self, state: &mut State, seen: &Seen) {
        for (app, home) in &self.known.homes {
            let (key, shown) = (Key::App(app.clone()), format!("App {app}"));
            let on_view = |(key, value): &(&Key, &String)| {
                matches!(key, Key::View(page, _) if page == home) && **value == shown
            };
            let is_shown = state
                .iter()
                .any(|(key, held)| !held.gone && on_view(&(key, &held.value)));
            if lives_not(&self.state, &key)
                && self.visible(state, &key)
                && !is_shown
                && self.visible(state, &self.known.page(home))
            {
                let (view, value) = seen.iter().find(on_view).expect("a View of the App");
                let held = Held {
                    value: value.clone(),
                    gone: false,
                    lost: false,
                };
                state.insert(view.clone(), held);
            }
        }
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

    fn moves_since(&self, group: &[usize]) -> bool {
        let newest = *group.iter().max().unwrap();
        let moved = |act: &Act| -> BTreeSet<Key> {
            let keys = act.delta.iter().map(|(key, ..)| key);
            let moved = keys.filter(|key| matches!(key, Key::Under(_) | Key::Placed(_)));
            moved.cloned().collect()
        };
        let own: BTreeSet<Key> = group.iter().flat_map(|at| moved(&self.acts[*at])).collect();
        let mut later = self.acts[newest + 1..].iter();
        later.any(|act| !moved(act).is_disjoint(&own))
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
                        && newer.at - act.at <= 1_000;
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
            passed.extend(self.with_again(&group));
            let nothing = self.passes(&group, &expected);
            candidates.push((group, expected));
            if !nothing {
                break;
            }
            group = self.next_undo(&passed);
        }
        let last = candidates.last().unwrap();
        let ends = self.passes(&last.0, &last.1);
        let undone = self.done_with();
        let acts = self.acts.iter().enumerate();
        let gone = acts.filter(|(at, act)| {
            act.own && act.stripped && matches!(act.kind, Kind::Revert(_)) && !undone.contains(at)
        });
        let gone: Vec<usize> = gone.map(|(at, _)| at).collect();
        match self.stepped(&[], |w| w.undo(&owner())) {
            Ok(Some(done)) => {
                let took = self.took();
                let newer = gone.iter().filter(|at| **at > took[0]).count();
                let mut candidates = candidates.into_iter();
                let mut passed = Vec::new();
                let state = loop {
                    let (group, state) = candidates
                        .next()
                        .unwrap_or_else(|| panic!("took {took:?}, not the next group"));
                    if group == took {
                        break state;
                    }
                    passed.extend(self.with_again(&group));
                };
                let mut state = state.unwrap_or_else(|key| panic!("a conflict at {key:?}"));
                assert_eq!(done.left.notices.len(), newer);
                state.left.notices.clone_from(&done.left.notices);
                self.settle_left(Kind::Undo(took), state, &done.left);
                self.acts.last_mut().unwrap().passed = passed;
            }
            Ok(None) => assert!(ends, "undo stopped before {:?}", last.0),
            Err(Error::Conflict) => {
                let (group, expected) = candidates.pop().unwrap();
                match expected {
                    Err(key) => self.refused(&group, &key),
                    Ok(_) => {
                        assert!(self.types_since(&group), "no conflict");
                        self.unrecorded();
                        self.told.extend(group);
                    }
                }
            }
            Err(error) => {
                panic!("undo {error:?}, expected {:?}", last.1.as_ref().err())
            }
        }
    }

    fn with_again(&self, group: &[usize]) -> Vec<usize> {
        let again = group.iter().flat_map(|at| match &self.acts[*at].kind {
            Kind::Redo(undos) => undos.as_slice(),
            _ => &[],
        });
        let again = again.flat_map(|undo| self.acts[*undo].kind.reverted());
        group.iter().chain(again).copied().collect()
    }

    fn took(&mut self) -> Vec<usize> {
        let Operation::Revert { reverted, .. } = self.newest().operation else {
            panic!("a revert")
        };
        reverted.iter().map(|id| self.position(id)).collect()
    }

    fn passes(&self, group: &[usize], expected: &Result<Taken, Key>) -> bool {
        let told = group.iter().all(|at| self.told.contains(at));
        match expected {
            Ok(taken) => self.nothing(group, &taken.state) || told && self.types_since(group),
            Err(_) => told,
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
        match self.stepped(&[], |w| w.redo(&owner())) {
            Ok(Some(done)) => {
                let took = self.took();
                let found = candidates.iter().position(|(at, _)| took == [*at]);
                let (at, state) = candidates.remove(found.expect("one of the next undos"));
                let state = state.unwrap_or_else(|key| panic!("a conflict at {key:?}"));
                self.settle_left(Kind::Redo(vec![at]), state, &done.left);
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
        let query = newest(1_000);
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
        if let Some(ids) = self.dice.pick(&offered) {
            self.take_back(&ids);
        }
    }

    fn take_back(&mut self, ids: &[ActionId]) {
        let mut group: Vec<usize> = Vec::new();
        for id in ids {
            let carrier = self.carrier(self.position(id));
            if !group.contains(&carrier) {
                group.push(carrier);
            }
        }
        group.sort_unstable_by(|a, b| b.cmp(a));
        self.say("revert", format!("{group:?}"));
        let done = self.stepped(&[], |w| w.revert(&owner(), ids).map(Some));
        match (done.map(Option::unwrap), self.taken_back(&group)) {
            (Ok(done), Ok(taken)) => {
                self.settle_left(Kind::Revert(group), taken, &done.left);
            }
            (Err(Error::Conflict), Ok(_)) => {
                self.unrecorded();
                assert!(self.types_since(&group) || self.moves_since(&group));
            }
            (Err(Error::NoChange), Ok(taken)) => {
                self.unrecorded();
                let mut state = taken.state;
                if self.types_since(&group) {
                    let values = self.state.iter();
                    let values = values.filter(|(key, _)| matches!(key, Key::Value(..)));
                    state.extend(values.map(|(key, held)| (key.clone(), held.clone())));
                }
                assert!(self.nothing(&group, &state));
            }
            (Err(Error::Conflict), Err(_)) => {
                self.unrecorded();
                assert!(self.w.later_change(ids).unwrap().is_some());
                *self.counts.entry("later change").or_default() += 1;
            }
            (result, expected) => panic!("revert {result:?}, expected {:?}", expected.err()),
        }
    }

    fn wait_for_table(&mut self) {
        self.unread = None;
        let views = self.views(|kind| kind.starts_with("Table "));
        let Some((page, view, shown)) = self.dice.pick(&views) else {
            return;
        };
        let Some(Key::Table(table)) = shown_block(&shown) else {
            return;
        };
        let owned = self.known.owned.values().flatten();
        let versions = versions(&mut self.w, &page);
        let on = Key::View(page.to_string(), view.to_string());
        let there = |after: &ActionId| lives(&self.acts[self.position(after)].state, &on);
        let version = versions.into_iter().find(there);
        let Some(after) = version.filter(|_| owned.clone().all(|owned| *owned != table)) else {
            return;
        };
        let block = BlockId::parse(&table).unwrap();
        let delete = Mutation::DeleteTable { block };
        let deleted = self.act("delete table", &owner(), delete).action;
        if !self.any_pages().contains(&page) {
            return;
        }
        self.restore_to(&page, &after);
        self.take_back(&[deleted]);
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
            let mut deltas = self.acts.iter().flat_map(|act| &act.delta);
            if !deltas.any(|(known, ..)| *known == key) {
                let spaces = letters(at, 0, "  ");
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

    fn area(&mut self) -> AreaId {
        let shown = |area: &&AreaId| self.visible(&self.state, &Key::Area(area.to_string()));
        let areas: Vec<AreaId> = self.known.areas.iter().filter(shown).cloned().collect();
        self.dice.pick(&areas).unwrap()
    }

    fn pages_in(&self, area: &AreaId) -> Vec<PageId> {
        let within = |page: &PageId| self.known.within[page.as_str()] == area.as_str();
        self.pages().into_iter().filter(within).collect()
    }

    fn write_area(&mut self) {
        if self.known.areas.len() > 3 {
            return;
        }
        let name = self.token("");
        let create = Mutation::CreateArea { id: None, name };
        self.act("create area", &owner(), create);
    }

    fn write_page(&mut self) {
        let by = self.writer();
        let area = self.area();
        let pages = self.pages_in(&area);
        let choice = self.dice.below(8);
        let page = self.dice.pick(&pages);
        match (choice, page) {
            (0..=3, parent) => {
                let title = self.token("");
                let create = Mutation::CreatePage {
                    id: None,
                    area,
                    parent: parent.filter(|_| choice > 0),
                    title,
                    table: None,
                };
                let applied = self.act("create page", &by, create);
                let page = id_of!(Page, applied.created.unwrap());
                self.tokens.last_mut().unwrap().1 = page.to_string();
            }
            (4, Some(page)) => {
                let title = self.token(page.as_str());
                self.act("rename page", &by, Mutation::RenamePage { page, title });
            }
            (5, Some(page)) => {
                let shown = self.seen(&self.state);
                if !shown[&Key::Under(page.to_string())].is_empty() {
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
                area: self.area(),
                name,
            };
            let applied = self.act("create table", &owner(), create);
            let table = id_of!(Table, applied.created.unwrap());
            self.tokens.last_mut().unwrap().1 = table.to_string();
            return;
        };
        let owned = self
            .known
            .owned
            .values()
            .flatten()
            .any(|owned| *owned == table.as_str());
        let mut names = vec![self.known.names[table.as_str()].clone()];
        for (key, held) in &self.state {
            if let Key::Field(on, field) = key
                && on == table.as_str()
                && !held.gone
                && self.state[&Key::Setup(on.clone(), field.clone())]
                    .value
                    .contains(" Text ")
                && field != names[0].as_str()
            {
                names.push(FieldId::parse(field).unwrap());
            }
        }
        let field = self.dice.pick(&names).unwrap();
        let name = names[0].clone();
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
                let texts = self.dice.below(2) == 0;
                let kind = if texts {
                    FieldKind::Text
                } else {
                    FieldKind::Formula
                };
                let add = Mutation::AddField {
                    block: table.clone(),
                    place: Place::Last,
                    name,
                    kind,
                };
                let field = id_of!(Field, self.act("add field", &owner(), add).created.unwrap());
                if !texts && let Some(formula) = self.formula() {
                    let set = formula_change(&table, &field, &formula);
                    self.act("set formula", &owner(), set);
                }
            }
            (4 | 5, _) => {
                let pages = self.any_pages();
                let Some(page) = self.dice.pick(&pages) else {
                    return;
                };
                let view = show_table(&page, &table);
                self.act("add view", &by, view);
            }
            (6, Some(row)) => {
                let remove = Mutation::RemoveRow { block: table, row };
                self.act("remove row", &owner(), remove);
            }
            (7..=10, Some(row)) => {
                let text = self.token(table.as_str());
                let set = cell_change(&table, &row, &field, Cell::Text(text));
                self.act("set cell", &by, set);
            }
            (11.., _) | (_, None) => {
                let text = self.token(table.as_str());
                let add = new_row(&table, vec![(name, Cell::Text(text))]);
                self.act("add row", &by, add);
            }
            _ => {}
        }
    }

    fn came_back(&self) -> Vec<(PageId, ViewId, String)> {
        let lost = |held: &Option<Held>| held.as_ref().is_some_and(|held| held.lost);
        let deltas = self.acts.iter().flat_map(|act| &act.delta);
        let waited: BTreeSet<&Key> = deltas
            .filter(|(_, before, after)| lost(before) || lost(after))
            .map(|(key, ..)| key)
            .collect();
        let mut views = self.views(|_| true);
        views.retain(|(page, view, _)| {
            waited.contains(&Key::View(page.to_string(), view.to_string()))
        });
        views
    }

    fn write_block(&mut self) {
        let back = self.came_back();
        if !back.is_empty() && self.dice.below(3) == 0 {
            let (page, view, _) = self.dice.pick(&back).unwrap();
            let remove = Mutation::RemoveView { page, view };
            self.act("remove view", &owner(), remove);
            return;
        }
        let by = self.writer();
        let pages = self.any_pages();
        let Some(page) = self.dice.pick(&pages) else {
            return;
        };
        match self.dice.below(10) {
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
                let set = line_change(&page, &block, &lines[0].id, plain_line("Sum", &formula));
                self.act("set line", &by, set);
            }
            5 => self.write_line(&by),
            6 => {
                let charts = self.views(|kind| kind == "Chart");
                if let Some((source, view, _)) = self.dice.pick(&charts) {
                    let copy = copy_block(&page, &source, &view);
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

    fn write_line(&mut self, by: &Actor) {
        let calculations = self.views(|kind| kind == "Calculation");
        let Some((page, view, _)) = self.dice.pick(&calculations) else {
            return;
        };
        let block = self.block_of(&page, &view);
        let lines = self.w.calculation(&page, &block).unwrap().unwrap().lines;
        let line = self.dice.pick(&lines).map(|line| line.id);
        let setup = LineSetup {
            label: "Sum".into(),
            formula: self.formula().unwrap_or_default(),
            style: LineStyle::Plain,
        };
        match (self.dice.below(4), line) {
            (0, Some(line)) if lines.len() > 1 => {
                let remove = Mutation::RemoveLine { page, block, line };
                self.act("remove line", &owner(), remove);
            }
            (1, Some(line)) if lines.iter().all(|known| known.formula != setup.formula) => {
                let set = line_change(&page, &block, &line, setup);
                self.act("set line", by, set);
            }
            (2.., after) if lines.len() < 4 => {
                let add = Mutation::AddLine {
                    page,
                    block,
                    after,
                    line: setup,
                };
                self.act("add line", by, add);
            }
            _ => {}
        }
    }

    fn write_source(&mut self) {
        let shown = |id: &&SourceId| self.visible(&self.state, &Key::Source(id.to_string()));
        let sources: Vec<SourceId> = self.known.sources.iter().filter(shown).cloned().collect();
        let choice = self.dice.below(5);
        if choice > 1
            && let Some(source) = self.dice.pick(&sources)
        {
            if choice == 2 {
                self.act("remove source", &owner(), Mutation::RemoveSource { source });
                return;
            }
            let area = AreaId::parse(&self.known.within[source.as_str()]).unwrap();
            let mut parents: Vec<_> = self.pages_in(&area).into_iter().map(Some).collect();
            parents.push(None);
            let parent = self.dice.pick(&parents).unwrap();
            let on = parent.as_ref().map(ToString::to_string).unwrap_or_default();
            if self.seen(&self.state)[&Key::Placed(source.to_string())] != on {
                let by = self.writer();
                let step = Mutation::MoveSource {
                    source,
                    parent,
                    place: Place::Last,
                };
                self.act("move source", &by, step);
            }
            return;
        }
        let name = self.token("");
        let path = self.folder.0.join(format!("{name}.csv"));
        std::fs::write(&path, "City,Cost\nLisbon,900\n").unwrap();
        let area = self.area();
        let pages = self.pages_in(&area);
        let parent = self.dice.pick(&pages);
        self.say("add source", format!("{name} under {parent:?}"));
        let path = path.to_str().unwrap();
        let applied = self
            .w
            .add_source(&owner(), &area, parent.as_ref(), path)
            .unwrap();
        self.absorb("add source", ("", None, BTreeSet::new()), &applied);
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
            self.absorb("run app", ("", None, BTreeSet::new()), &applied);
            return;
        }
        let mut pages = self.pages();
        if self.dice.below(2) == 0
            && let Some((_, _, app)) = self.dice.pick(&views)
        {
            pages.retain(|page| {
                !views
                    .iter()
                    .any(|(on, _, shown)| on == page && *shown == app)
            });
            if let Some(page) = self.dice.pick(&pages) {
                let add = Mutation::AddAppView {
                    page,
                    after: None,
                    app: BlockId::parse(app.trim_start_matches("App ")).unwrap(),
                    title: String::new(),
                };
                self.act("add app view", &owner(), add);
            }
            return;
        }
        if self.known.apps.len() > 3 {
            return;
        }
        let Some(page) = self.dice.pick(&pages) else {
            return;
        };
        let known: Vec<BlockId> = self.w.tables().unwrap().into_iter().map(|t| t.id).collect();
        let home = page.to_string();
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
        self.known.homes.insert(block.to_string(), home);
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
            if !documents.contains(&self.known.document(key)) {
                continue;
            }
            let holders = self.known.holders(key);
            match then.get(key) {
                Some(held) => {
                    state.insert(key.clone(), held.clone());
                }
                None if !holders.iter().all(|holder| then.contains_key(holder)) => {}
                None if key.lives() => {
                    let held = state.get_mut(key).unwrap();
                    (held.gone, held.lost) = (true, false);
                }
                None => {
                    state.remove(key);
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
        for app in self.left_apps(page, &state) {
            state.get_mut(&app).unwrap().gone = true;
            let Key::App(app) = app else { continue };
            for table in &self.known.owned[&app] {
                state.get_mut(&Key::Table(table.clone())).unwrap().gone = true;
            }
        }
        self.settle_lost(&mut state);
        state
    }

    fn left_apps(&self, page: &PageId, state: &State) -> Vec<Key> {
        let on_page = |key: &Key| matches!(key, Key::View(on, _) if on == page.as_str());
        let views = self
            .state
            .iter()
            .filter(|(key, held)| on_page(key) && !held.gone);
        let apps = views.filter(|(key, _)| !lives(state, key));
        let apps = apps.filter_map(|(_, held)| shown_block(&held.value));
        apps.filter(|shown| matches!(shown, Key::App(_)) && lives(state, shown))
            .filter(|shown| !self.is_shown_beside(state, shown, shown))
            .collect()
    }

    fn taken_away(&self, before: usize, key: &Key) -> bool {
        let of = |act: &'_ Act| act.delta.iter().position(|(on, ..)| on == key);
        let gone = |held: &Option<Held>| held.as_ref().is_some_and(|held| held.gone);
        let came = |on: &usize| {
            of(&self.acts[*on]).is_some_and(|at| {
                let (_, before, after) = &self.acts[*on].delta[at];
                !gone(after) && (before.is_none() || gone(before) && self.taken_away(*on, key))
            })
        };
        for act in self.acts[..before].iter().rev() {
            let reverted = act.kind.reverted();
            let deletes = act.kind == Kind::Restore && matches!(key, Key::App(_));
            let turned = of(act).is_some_and(|at| gone(&act.delta[at].2));
            if turned && act.kind == Kind::Restore && !deletes {
                let to = self.version_of(act);
                return !self.acts[to].state.contains_key(key) || self.taken_away(to + 1, key);
            }
            if turned || reverted.iter().any(came) {
                return reverted.iter().any(came);
            }
            for on in reverted.iter().filter(|on| self.concerns(**on, key)) {
                let was = self.taken_away(*on, key);
                if was != self.taken_away(on + 1, key) {
                    return was;
                }
            }
        }
        false
    }

    fn concerns(&self, at: usize, key: &Key) -> bool {
        let act = &self.acts[at];
        act.delta.iter().any(|(on, ..)| on == key)
            || act.kind.reverted().iter().any(|on| self.concerns(*on, key))
    }

    fn version_of(&self, restore: &Act) -> usize {
        let named = |act: &Act| restore.operation.contains(act.id.as_str());
        self.acts.iter().position(named).unwrap()
    }

    fn marks(&self, at: usize, documents: &BTreeSet<String>) -> bool {
        let to = self.version_of(&self.acts[at]);
        let then = &self.acts[to].state;
        let now = &self.acts[at].state;
        let touched = &self.acts[at].touched;
        then.iter().any(|(key, held)| {
            let document = self.known.document(key);
            held.gone
                && now.get(key).is_some_and(|held| held.gone)
                && touched.contains(&document)
                && documents.contains(&document)
                && self.taken_away(to + 1, key) != self.taken_away(at, key)
        })
    }

    fn restore_alone(&mut self) -> bool {
        let took = |act: &Act, view: &Key| {
            let gone = |after: &Option<Held>| after.as_ref().is_some_and(|after| after.gone);
            (act.delta.iter()).any(|(on, _, after)| on == view && gone(after))
        };
        for entry in self.trashed() {
            let Key::App(app) = &entry.root else { continue };
            let home = &self.known.homes[app];
            let views: Vec<Key> = (self.state.iter())
                .filter(|(key, held)| {
                    matches!(key, Key::View(page, _) if page == home)
                        && held.value == format!("App {app}")
                        && took(&self.acts[entry.last], key)
                })
                .map(|(key, _)| key.clone())
                .collect();
            if self.acts[entry.by].kind != Kind::Restore
                || views.is_empty()
                || !self.visible(&self.state, &self.known.page(home))
            {
                continue;
            }
            self.say("restore alone", format!("{app} by {}", entry.by));
            let whole = self.taken_back(&[self.carrier(entry.by)]).unwrap().state;
            let mut state = self.state.clone();
            for app in entry.below.iter().chain([&entry.root]) {
                let Key::App(app) = app else { continue };
                state.get_mut(&Key::App(app.clone())).unwrap().gone = false;
                for table in &self.known.owned[app] {
                    let own = |key: &Key| {
                        matches!(key, Key::Table(on) | Key::Name(on) if on == table)
                            || self.known.document(key) == format!("table/{table}")
                    };
                    state.retain(|key, _| !own(key));
                    let back = whole.iter().filter(|(key, _)| own(key));
                    state.extend(back.map(|(key, held)| (key.clone(), held.clone())));
                }
                for (key, held) in &mut state {
                    if matches!(key, Key::View(..))
                        && held.value == format!("App {app}")
                        && took(&self.acts[entry.last], key)
                    {
                        (held.gone, held.lost) = (false, false);
                    }
                }
            }
            self.settle_lost(&mut state);
            let action = self.acts[entry.last].id.clone();
            self.w.restore_trash(&owner(), &action).unwrap();
            self.settle(Kind::Made, state);
            return true;
        }
        false
    }

    fn restore(&mut self) {
        if self.dice.below(2) == 0 && self.restore_alone() {
            return;
        }
        let apps = self.views(|kind| kind.starts_with("App "));
        if self.dice.below(2) == 0
            && let Some((page, _, app)) = self.dice.pick(&apps)
        {
            let mut older = versions(&mut self.w, &page);
            older.retain(|at| {
                !self.acts[self.position(at)]
                    .state
                    .contains_key(&shown_block(&app).unwrap())
            });
            if let Some(version) = self.dice.pick(&older) {
                self.restore_to(&page, &version);
                return;
            }
        }
        let pages = self.any_pages();
        let Some(page) = self.dice.pick(&pages) else {
            return;
        };
        let versions = versions(&mut self.w, &page);
        if let Some(version) = self.dice.pick(&versions) {
            self.restore_to(&page, &version);
        }
    }

    fn restore_to(&mut self, page: &PageId, after: &ActionId) {
        let to = self.position(after);
        self.say("restore", format!("{page} to {to}"));
        let state = self.restored(page, to);
        let mut shown = self.w.preview(page, after).unwrap();
        let on_page = |seen: Seen| -> Seen {
            let prefix = format!("page/{page}");
            seen.into_iter()
                .filter(|(key, _)| self.known.document(key) == prefix)
                .collect()
        };
        let preview = observe_page(&mut shown, page);
        assert_same(&on_page(self.seen(&state)), &on_page(preview));
        let done = self.stepped(&[&page.to_string()], |w| {
            w.restore(&owner(), page, after).map(Some)
        });
        match done.map(Option::unwrap) {
            Ok(done) => {
                let then = self.acts[to].state.clone();
                let on_page = |key: &Key| matches!(key, Key::View(on, _) if on == page.as_str());
                let touched = self.newest().changes;
                let touched = touched
                    .iter()
                    .any(|(on, _)| *on == Document::Page(page.clone()));
                let left = self.waiting(&state, |key| touched && on_page(key) && lives(&then, key));
                assert_eq!(done.left, left);
                self.settle(Kind::Restore, state);
            }
            Err(Error::NoChange) => {
                self.unrecorded();
                assert_same(&self.seen(&self.state.clone()), &self.seen(&state));
            }
            Err(error) => panic!("restore {error:?}"),
        }
    }

    fn trashed(&self) -> Vec<Trash> {
        let mut groups: BTreeMap<usize, BTreeSet<Key>> = BTreeMap::new();
        let took = |act: &Act, key: &Key| {
            let gone = |after: &Option<Held>| after.as_ref().is_some_and(|after| after.gone);
            (act.delta.iter()).any(|(on, _, after)| on == key && gone(after))
        };
        for (key, held) in &self.state {
            let listed = matches!(
                key,
                Key::Page(_) | Key::Table(_) | Key::Source(_) | Key::App(_)
            );
            let owned = matches!(key, Key::Table(table) if self.known.owned.values().flatten().any(|owned| owned == table));
            let hidden = !matches!(key, Key::App(_))
                && !(self.known.holders(key).iter()).all(|area| self.visible(&self.state, area));
            if !listed || owned || hidden || !held.gone || self.purged.contains(key) {
                continue;
            }
            if !self.taken_away(self.acts.len(), key)
                && let Some(last) = self.acts.iter().rposition(|act| took(act, key))
            {
                groups.entry(last).or_default().insert(key.clone());
            }
        }
        let mut found = Vec::new();
        for (last, mut below) in groups {
            let mut names = BTreeSet::new();
            let mut pending = vec![last];
            while let Some(at) = pending.pop() {
                if !names.insert(at) {
                    continue;
                }
                match &self.acts[at].deletes {
                    Some(root) if below.remove(root) => {
                        let root = root.clone();
                        found.push(Trash {
                            last,
                            by: at,
                            names,
                            root,
                            below,
                        });
                        break;
                    }
                    _ if self.acts[at].kind == Kind::Restore || self.acts[at].adds_app() => {
                        let earlier = |key: &Key| {
                            let took = |act: &Act| took(act, key);
                            self.acts[..at].iter().rposition(took)
                        };
                        let app = below.iter().find(|key| matches!(key, Key::App(_)));
                        pending.extend(app.and_then(earlier));
                    }
                    _ => pending.extend(self.acts[at].kind.reverted()),
                }
            }
        }
        found
    }

    fn taken(&self, root: &Key, trash: &[Trash]) -> BTreeSet<Key> {
        let gone = |key: &Key| lives_not(&self.state, key) && !self.purged.contains(key);
        let mut pending = vec![root.clone()];
        let mut separate = BTreeSet::new();
        let listed = trash.iter().any(|entry| entry.root == *root);
        for entry in trash {
            match entry.root == *root {
                true => pending.extend(entry.below.iter().cloned()),
                false => separate.extend(entry.below.iter().chain([&entry.root]).cloned()),
            }
        }
        let (mut taken, mut seen) = (BTreeSet::new(), BTreeSet::new());
        while let Some(key) = pending.pop() {
            let apart = key != *root && separate.contains(&key);
            if apart && listed || !seen.insert(key.clone()) {
                continue;
            }
            match &key {
                Key::Page(page) => {
                    let under = self.state.iter().filter_map(|(key, held)| match key {
                        Key::Under(child) if held.value == *page => Some(Key::Page(child.clone())),
                        Key::Placed(child) if held.value == *page => {
                            Some(Key::Source(child.clone()))
                        }
                        Key::View(on, _) if on == page => {
                            shown_block(&held.value).filter(|shown| matches!(shown, Key::App(_)))
                        }
                        _ => None,
                    });
                    pending.extend(under.filter(gone));
                    if apart {
                        continue;
                    }
                }
                Key::App(app) => {
                    pending.extend(self.known.owned[app].iter().cloned().map(Key::Table));
                }
                _ => {}
            }
            taken.insert(key);
        }
        taken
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
        let root = match &target {
            Purge::Page(_) => Key::Page(id.clone()),
            Purge::Table(_) => Key::Table(id.clone()),
            Purge::Source(_) => Key::Source(id.clone()),
            Purge::App(_) => Key::App(id.clone()),
        };
        let trash = self.trashed();
        let listed = trash.iter().find(|entry| entry.root == root);
        let listed = listed.map(|entry| self.acts[entry.last].id.clone());
        let (mut sources, mut apps, mut tables) = (Vec::new(), BTreeSet::new(), Vec::new());
        let mut pages = Vec::new();
        for key in match removed {
            true => self.taken(&root, &trash),
            false => BTreeSet::from([root.clone()]),
        } {
            match key {
                Key::Page(page) => pages.push(page),
                Key::Table(table) => tables.push(table),
                Key::Source(source) => sources.push(source),
                Key::App(app) => _ = apps.insert(app),
                _ => unreachable!(),
            }
        }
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
        let shows = |held: &Held| {
            matches!(
                shown_block(&held.value),
                Some(Key::Table(shown) | Key::App(shown))
                    if shown == id || apps.contains(&shown) || tables.contains(&shown)
            )
        };
        let on: Vec<String> = self
            .state
            .iter()
            .filter_map(|(key, held)| match key {
                Key::View(page, _) if shows(held) => Some(page.clone()),
                _ => None,
            })
            .chain([id.clone()])
            .chain(apps.iter().map(|app| self.known.homes[app].clone()))
            .collect();
        self.stepped(&on.iter().collect::<Vec<_>>(), |w| {
            match &listed {
                Some(deletion) => w.purge_trash(&owner(), deletion),
                None => w.purge(&owner(), &target),
            }
            .map(Some)
        })
        .unwrap();
        let at = self.acts.len();
        let mut gone: BTreeSet<String> = sources.iter().map(|id| format!("source/{id}")).collect();
        gone.extend(row_pages.iter().map(|page| format!("page/{page}")));
        gone.extend(row_pages.iter().map(|page| format!("comments/{page}")));
        gone.extend(tables.iter().map(|table| format!("table/{table}")));
        let mut anywhere: Vec<String> = sources.clone();
        let named: Vec<String> = row_pages.iter().chain(&pages).cloned().collect();
        gone.extend(pages.iter().map(|page| format!("page/{page}")));
        gone.extend(pages.iter().map(|page| format!("comments/{page}")));
        gone.extend(apps.iter().map(|app| format!("app/{app}")));
        if removed {
            anywhere.extend(apps.iter().chain(&tables).cloned());
        }
        let keep: BTreeSet<usize> = trash
            .into_iter()
            .filter(|entry| entry.root != root)
            .filter(|entry| match &entry.root {
                Key::Page(page) => !pages.contains(page),
                Key::Source(source) => !sources.contains(source),
                Key::App(app) => !apps.contains(app),
                _ => true,
            })
            .flat_map(|entry| entry.names)
            .collect();
        let newest = self.w.entries(&newest(1_000)).unwrap().entries;
        let revertable: BTreeSet<ActionId> = (newest.into_iter())
            .filter(|entry| entry.revertable)
            .flat_map(|entry| entry.actions)
            .collect();
        let marked: BTreeSet<ActionId> = (self.acts.iter().enumerate())
            .filter(|(at, act)| act.kind == Kind::Restore && self.marks(*at, &gone))
            .map(|(_, act)| act.id.clone())
            .collect();
        for (at, act) in self.acts.iter_mut().enumerate() {
            if act.stripped || keep.contains(&at) {
                act.touched.retain(|document| !gone.contains(document));
                continue;
            }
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
                && act.delta.iter().any(|(key, before, _)| {
                    before.is_none() && matches!(key, Key::Page(page) if pages.contains(page))
                });
            let names = mutation || act.kind == Kind::Restore && !revertable.contains(&act.id);
            act.stripped = (touches
                && (changes || marked.contains(&act.id) || (names && mentions)))
                || (mutation
                    && (created || on || anywhere.iter().any(|id| act.operation.contains(id))));
            act.touched.retain(|document| !gone.contains(document));
        }
        for at in 0..self.acts.len() {
            let reverted = self.acts[at].kind.reverted();
            if !keep.contains(&at) && reverted.iter().any(|at| self.acts[*at].stripped) {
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
            lost.extend(pages.iter().cloned());
            self.purged.extend(pages.iter().cloned().map(Key::Page));
            documents.extend(pages.iter().map(row_page));
            documents.extend(pages.iter().map(comments));
            for app in &apps {
                self.purged.insert(Key::App(app.clone()));
                documents.push(Document::App(BlockId::parse(app).unwrap()));
            }
            lost.extend(apps.iter().cloned());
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
                ) || self.known.document(key).ends_with(&format!("/{id}"))
            };
            let dropped =
                !removed && key.lives() && held.gone && gone.contains(&self.known.document(key));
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
        for (key, held) in &mut state {
            held.gone |= self.shows_purged(key, held);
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
            text.push_str(&format!("{:?}", versions(&mut self.w, &page)));
        }
        text.push_str(&format!("{:?}", self.w.entries(&newest(10_000)).unwrap()));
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
        let mut documents = vec![Document::Workspace];
        documents.extend(known.areas.iter().cloned().map(Document::Area));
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
        self.check_trash();
        self.check_row_pages();
        self.check_links();
        self.check_search();
    }

    fn check_trash(&mut self) {
        let expected: BTreeSet<_> = (self.trashed().into_iter())
            .map(|entry| (self.acts[entry.last].id.clone(), entry.root, entry.below))
            .collect();
        let key = |target: &Purge| match target {
            Purge::Page(page) => Key::Page(page.to_string()),
            Purge::Table(table) => Key::Table(table.to_string()),
            Purge::Source(source) => Key::Source(source.to_string()),
            Purge::App(app) => Key::App(app.to_string()),
        };
        let listed: BTreeSet<_> = (self.w.trash().unwrap().into_iter())
            .map(|entry| {
                let below = entry.below.iter().map(|item| key(&item.target));
                (entry.action, key(&entry.item.target), below.collect())
            })
            .collect();
        assert_eq!(listed, expected, "Trash");
    }

    fn check_search(&mut self) {
        let shown = shown_words(&self.seen(&self.state));
        let gone = |(token, _): &&(String, String)| !shown.contains(token);
        let gone: Vec<String> = self
            .tokens
            .iter()
            .filter(gone)
            .map(|(token, _)| token.clone())
            .collect();
        for token in gone.iter().rev().take(5) {
            for found in [Found::Page, Found::Table, Found::Text, Found::Row] {
                let hits = self.w.search(token, found, 5).unwrap();
                assert!(hits.is_empty(), "hidden {token} {hits:?}");
            }
        }
    }

    fn check_row_pages(&mut self) {
        for table in self.tables() {
            for row in self.w.rows(&table, &all()).unwrap().rows {
                let page = self.w.row_page(&table, &row.id).unwrap();
                let holds = self.holds_content(page.as_str());
                assert_eq!(row.page, holds, "the Page of {} in {table}", row.id);
            }
        }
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
        for (key, formula) in self.seen(&self.state) {
            if let Key::Line(page, view, _) = key
                && !formula.is_empty()
            {
                let (page, view) = (PageId::parse(&page).unwrap(), ViewId::parse(&view).unwrap());
                let block = self.block_of(&page, &view);
                let read = readers.entry(formula).or_default();
                read.insert(Used::Block(page, block));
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

    fn stepped(
        &mut self,
        pages: &[&String],
        step: impl Fn(&mut Workspace) -> Result<Option<Applied>, Error>,
    ) -> Result<Option<Applied>, Error> {
        let left = |done: Option<Applied>| done.map(|done| done.left);
        let Some(area) = self.unread.take() else {
            return step(&mut self.w);
        };
        let mut store = self.w.replace_store(MemoryStore::default());
        self.w.replace_store(store.clone());
        let values = self.shown_values();
        let result = step(&mut self.w);
        let document = Document::Area(area.clone());
        let whole = store.chunks(&document).unwrap();
        assert_eq!(
            store.replace(&document, &whole, DAMAGED.into()),
            Ok(Some(0))
        );
        let mut w = Workspace::open(store).unwrap();
        w.set_app_runtime(Self::runtime());
        let found = step(&mut w).map(left);
        let mut store = w.into_store();
        let untouched = store.replace(&document, &[DAMAGED.into()], whole.concat());
        assert_eq!(
            untouched,
            Ok(Some(0)),
            "wrote into an Area it could not read"
        );
        self.beside = Some(Beside {
            area,
            pages: pages.iter().map(|page| (*page).clone()).collect(),
            store,
            found,
            expected: result.clone().map(left),
            values,
            at: self.acts.len(),
        });
        result
    }

    fn check_beside(&mut self) {
        let Some(mut beside) = self.beside.take() else {
            return;
        };
        self.say("beside", format!("{} {:?}", beside.area, beside.found));
        let mut w = Workspace::open(std::mem::take(&mut beside.store)).unwrap();
        if let Err(Error::Storage(_) | Error::Document(_) | Error::NotFound) = &beside.found
            && beside.found != beside.expected
        {
            assert!(
                self.needs(&beside),
                "{:?} for {:?}",
                beside.found,
                self.acts[beside.at].touched
            );
            let newest = w.history(None, 1).unwrap();
            assert_eq!(newest[0].id, self.acts[beside.at - 1].id);
            *self.counts.entry("refused beside").or_default() += 1;
            return;
        }
        if let (Ok(Some(found)), Ok(Some(expected))) = (&mut beside.found, &beside.expected) {
            assert!(found.unnamed || !expected.unnamed, "{found:?}");
            found.unnamed = expected.unnamed;
        }
        assert_eq!(beside.found, beside.expected);
        w.set_app_runtime(Self::runtime());
        let mut values = self.shown_values();
        values.retain(|key, shown| beside.values.get(key) == Some(shown));
        let healthy = std::mem::replace(&mut self.w, w);
        let placed = self.known.placed.clone();
        let seen = self.observe();
        self.known.placed = placed;
        let beside = self.shown_values();
        self.w = healthy;
        for (key, shown) in values {
            assert_eq!(beside.get(&key), Some(&shown), "{key:?}");
        }
        let expected = self.seen(&self.state);
        let same_app = |(key, value): (Key, String)| {
            let on = |(other, shown): &(&Key, &String)| {
                matches!((&key, other), (Key::View(page, _), Key::View(on, _)) if page == on)
                    && value.starts_with("App ")
                    && **shown == value
            };
            let known = expected.iter().find(on).map(|(known, _)| known.clone());
            (known.unwrap_or(key), value)
        };
        assert_same(&expected, &seen.into_iter().map(same_app).collect());
    }

    fn shown_values(&mut self) -> BTreeMap<Key, String> {
        let mut found = BTreeMap::new();
        for (page, view, _) in self.views(|kind| kind == "Section") {
            let block = self.block_of(&page, &view);
            for (formula, shown) in values(&mut self.w, &page, &block) {
                let key = Key::Value(page.to_string(), view.to_string(), formula);
                found.insert(key, shown);
            }
        }
        found
    }

    fn needs(&self, beside: &Beside) -> bool {
        let area = &beside.area;
        let Some(act) = self.acts.get(beside.at) else {
            return true;
        };
        let held = |id: &str| self.known.within.get(id).map(String::as_str) == Some(area.as_str());
        let within = |document: &String| {
            document.split_once('/').is_some_and(|(kind, id)| {
                kind == "area" && id == area.as_str() || kind != "table" && held(id)
            })
        };
        let steps = act.kind.reverted().iter().chain(&act.passed);
        let undone = self.done_with();
        let passed = steps.clone().min().map_or(beside.at, |oldest| oldest + 1);
        let newer = self.acts[passed..beside.at].iter().enumerate();
        let newer = newer.filter(|(at, newer)| {
            matches!(act.kind, Kind::Undo(_) | Kind::Redo(_))
                && newer.own
                && newer.stripped
                && !undone.contains(&(passed + at))
        });
        let acts = steps.map(|at| &self.acts[*at]).chain([act]);
        let acts = acts.chain(newer.map(|(_, newer)| newer));
        let before = &self.acts[beside.at - 1].state;
        let turned = |shown| self.visible(before, &shown) != self.visible(&act.state, &shown);
        let views = act.state.iter();
        let mut views = views.filter(|(key, _)| matches!(key, Key::View(page, _) if held(page)));
        let shows = Key::Area(area.to_string());
        acts.flat_map(|act| act.touched.iter().chain(&act.documents))
            .any(within)
            || differs(&act.delta, &shows)
            || beside.pages.iter().any(|page| held(page))
            || views.any(|(_, view)| shown_block(&view.value).is_some_and(turned))
    }

    fn step(&mut self) {
        let mut spare = Dice(self.dice.0.rotate_left(17) | 1);
        self.unread = (self.told.is_empty() && spare.below(3) == 0)
            .then(|| spare.pick(&self.known.areas))
            .flatten();
        match self.dice.below(100) {
            0..=8 => self.write_text(),
            9..=15 => self.write_comment(),
            16..=25 => self.write_page(),
            26 => self.write_area(),
            27..=40 => self.write_table(),
            41..=50 => self.write_block(),
            51..=52 => self.write_source(),
            53..=55 => self.write_app(),
            56..=57 => self.keep(),
            58..=70 => self.undo(),
            71..=78 => self.redo(),
            79..=85 => self.revert(),
            86..=90 => self.restore(),
            91..=96 => self.purge(),
            97..=98 => self.reopen(),
            _ if self.dice.below(2) == 0 => self.tidy(),
            _ => self.wait_for_table(),
        }
        self.check_beside();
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
                seen.extend(lines.into_iter().map(|line| {
                    let key = Key::Line(on.clone(), id.clone(), line.id.to_string());
                    (key, line.formula)
                }));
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
            TextMark::Value { formula, shown, .. } => Some((formula, shown)),
            _ => None,
        })
        .collect()
}

fn differs(delta: &Delta, key: &Key) -> bool {
    delta.iter().any(|(changed, ..)| changed == key)
}

fn shown_words(seen: &Seen) -> String {
    let words = seen.keys().filter_map(|key| match key {
        Key::Word(_, _, word) => Some(word.as_str()),
        _ => None,
    });
    let values = seen.values().map(String::as_str);
    values.chain(words).collect::<Vec<_>>().join(" ")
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
        number("PURGE_MODEL_SEEDS", 10),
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
