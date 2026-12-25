use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap};
use std::mem::size_of;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use automerge::legacy::{Key, ObjectId, OpId, OpType};
use automerge::{ActorId, AutoCommit, Change, ChangeHash, ScalarValue};

use crate::database::{CELLS, FIELDS, OPTIONS, ROWS};
use crate::model::{self, BLOCKS, DELETED, KIND, NAME};
use crate::values::field_of;

pub(crate) const STILL: i64 = i64::MAX;

pub(crate) type Wanted = BTreeSet<String>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Held {
    Nothing,
    Bool(bool),
    Int(i64),
    Number(f64),
    Text(u32),
    Object(u32),
}

type Id = (u64, u32);

#[derive(Clone, Debug)]
pub(crate) struct Entry {
    id: Id,
    pub(crate) from: i64,
    pub(crate) until: i64,
    pub(crate) held: Held,
}

impl Entry {
    pub(crate) fn stands(&self, end: i64) -> bool {
        self.from < end && self.until >= end
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Role {
    Root,
    Blocks,
    Table,
    Fields,
    Field,
    Options,
    Choice,
    Rows,
    Row,
    Cells,
    List,
    Item,
}

impl Role {
    fn under(self, key: &str, wanted: &Wanted) -> Option<Self> {
        match self {
            Self::Root => (key == BLOCKS).then_some(Self::Blocks),
            Self::Blocks => Some(Self::Table),
            Self::Table if key == FIELDS => Some(Self::Fields),
            Self::Table if key == ROWS => Some(Self::Rows),
            Self::Fields => wanted.contains(key).then_some(Self::Field),
            Self::Field if key == KIND => Some(Self::Item),
            Self::Field if key == OPTIONS => Some(Self::Options),
            Self::Options => Some(Self::Choice),
            Self::Choice => (key == NAME).then_some(Self::Item),
            Self::Rows => Some(Self::Row),
            Self::Row if key == DELETED => Some(Self::Item),
            Self::Row if key == CELLS => Some(Self::Cells),
            Self::Cells => wanted.contains(field_of(key)).then_some(Self::List),
            Self::List => Some(Self::Item),
            Self::Table | Self::Field | Self::Row | Self::Item => None,
        }
    }
}

struct Object {
    role: Role,
    keys: Vec<(u32, Vec<Entry>)>,
}

impl Object {
    fn at(&self, key: u32) -> Result<usize, usize> {
        self.keys.binary_search_by_key(&key, |(known, _)| *known)
    }
}

#[derive(Default)]
struct Texts {
    known: HashMap<Arc<str>, u32>,
    all: Vec<Arc<str>>,
    bytes: usize,
}

impl Texts {
    fn keep(&mut self, text: &str) -> u32 {
        if let Some(known) = self.known.get(text) {
            return *known;
        }
        let at = self.all.len() as u32;
        let text: Arc<str> = text.into();
        self.bytes += text.len() + 4 * size_of::<Arc<str>>();
        self.all.push(text.clone());
        self.known.insert(text, at);
        at
    }
}

#[derive(Clone, Copy, Default)]
struct View {
    ahead: Option<i64>,
    latest: i64,
}

impl View {
    fn is_as_of(&self, now: i64) -> bool {
        self.latest <= now && self.ahead.is_none_or(|ahead| ahead > now)
    }
}

pub(crate) struct Past {
    wanted: Wanted,
    objects: Vec<Object>,
    made: HashMap<Id, u32>,
    keys: Texts,
    cells: BTreeSet<u32>,
    texts: Texts,
    actors: Vec<ActorId>,
    numbered: HashMap<ActorId, u32>,
    times: HashMap<ChangeHash, i64>,
    begins: Option<i64>,
    view: View,
    kept: usize,
}

fn order(actors: &[ActorId], a: Id, b: Id) -> Ordering {
    let actor = |id: Id| &actors[id.1 as usize];
    (a.0.cmp(&b.0)).then_with(|| actor(a).cmp(actor(b)))
}

impl Past {
    pub(crate) fn of(wanted: Wanted) -> Self {
        Self {
            wanted,
            objects: vec![Object {
                role: Role::Root,
                keys: Vec::new(),
            }],
            made: HashMap::new(),
            keys: Texts::default(),
            cells: BTreeSet::new(),
            texts: Texts::default(),
            actors: Vec::new(),
            numbered: HashMap::new(),
            times: HashMap::new(),
            begins: None,
            view: View::default(),
            kept: 0,
        }
    }

    pub(crate) fn begins(&self) -> Option<i64> {
        self.begins
    }

    pub(crate) fn latest(&self) -> i64 {
        self.view.latest
    }

    pub(crate) fn text(&self, at: u32) -> &str {
        &self.texts.all[at as usize]
    }

    pub(crate) fn key(&self, at: u32) -> &str {
        &self.keys.all[at as usize]
    }

    pub(crate) fn keys(&self) -> usize {
        self.keys.all.len()
    }

    pub(crate) fn cells(&self) -> impl Iterator<Item = (u32, &str)> {
        let cells = self.cells.iter();
        cells.map(|key| (*key, &*self.keys.all[*key as usize]))
    }

    pub(crate) fn key_of(&self, key: &str) -> Option<u32> {
        self.keys.known.get(key).copied()
    }

    pub(crate) fn entries(&self, object: u32, key: Option<u32>) -> &[Entry] {
        let object = &self.objects[object as usize];
        key.and_then(|key| object.at(key).ok())
            .map_or(&[], |at| &object.keys[at].1)
    }

    pub(crate) fn all(&self, object: u32) -> impl Iterator<Item = (u32, &[Entry])> {
        let keys = self.objects[object as usize].keys.iter();
        keys.map(|(key, entries)| (*key, &entries[..]))
    }

    pub(crate) fn shown(entries: &[Entry], end: i64) -> Option<&Entry> {
        entries.iter().rev().find(|entry| entry.stands(end))
    }

    pub(crate) fn object(&self, entries: &[Entry], end: i64) -> Option<u32> {
        match Self::shown(entries, end)?.held {
            Held::Object(object) => Some(object),
            _ => None,
        }
    }

    pub(crate) fn within(&self, path: &[&str]) -> Option<u32> {
        path.iter().try_fold(0, |object, key| {
            self.object(self.entries(object, self.key_of(key)), STILL)
        })
    }

    fn bytes(&self) -> usize {
        let each = 2 * size_of::<(Id, u32)>() + size_of::<Object>();
        let time = 2 * size_of::<(ChangeHash, i64)>();
        self.kept
            + self.keys.bytes
            + self.texts.bytes
            + self.objects.len() * each
            + self.times.len() * time
    }

    fn actor(&mut self, actor: &ActorId) -> u32 {
        if let Some(known) = self.numbered.get(actor) {
            return *known;
        }
        let at = self.actors.len() as u32;
        self.actors.push(actor.clone());
        self.numbered.insert(actor.clone(), at);
        at
    }

    fn id(&mut self, id: &OpId) -> Id {
        (id.0, self.actor(&id.1))
    }

    fn time(&mut self, change: &Change, now: i64) -> i64 {
        let before = change.deps().iter().filter_map(|dep| self.times.get(dep));
        let before = before.copied().max().unwrap_or(0);
        let stamp = change.timestamp();
        if stamp > now {
            let ahead = &mut self.view.ahead;
            *ahead = Some(ahead.map_or(stamp, |ahead| ahead.min(stamp)));
            return before;
        }
        let time = before.max(stamp);
        self.view.latest = self.view.latest.max(time);
        if stamp > 0 {
            self.begins = Some(self.begins.map_or(time, |begins| begins.min(time)));
        }
        time
    }

    pub(crate) fn follow(&mut self, change: &Change, now: i64) {
        let hash = change.hash();
        if self.times.contains_key(&hash) {
            return;
        }
        let time = self.time(change, now);
        self.times.insert(hash, time);
        let actor = self.actor(change.actor_id());
        let start = change.start_op().get();
        for (at, op) in change.decode().operations.iter().enumerate() {
            let id = (start + at as u64, actor);
            let object = match &op.obj {
                ObjectId::Root => Some(0),
                ObjectId::Id(object) => {
                    let object = self.id(object);
                    self.made.get(&object).copied()
                }
            };
            let Some(object) = object else {
                continue;
            };
            let element;
            let key = match &op.key {
                Key::Map(key) => key.as_str(),
                Key::Seq(of) => {
                    let (counter, actor) = match of.as_opid() {
                        Some(of) if !op.insert => (of.0, &of.1),
                        _ => (id.0, change.actor_id()),
                    };
                    element = format!("{counter}@{}", actor.to_hex_string());
                    &element
                }
            };
            let role = self.objects[object as usize].role.under(key, &self.wanted);
            let Some(role) = role else {
                continue;
            };
            let first = op.pred.is_empty() && role == Role::Item;
            let held = match &op.action {
                OpType::Increment(_) | OpType::MarkBegin(_) | OpType::MarkEnd(_) => continue,
                OpType::Put(ScalarValue::Boolean(false)) if first => continue,
                OpType::Delete => None,
                OpType::Make(_) => {
                    let made = self.objects.len() as u32;
                    self.objects.push(Object {
                        role,
                        keys: Vec::new(),
                    });
                    self.made.insert(id, made);
                    Some(Held::Object(made))
                }
                OpType::Put(value) => Some(match value {
                    ScalarValue::Str(text) => Held::Text(self.texts.keep(text)),
                    ScalarValue::Boolean(value) => Held::Bool(*value),
                    ScalarValue::F64(value) => Held::Number(*value),
                    ScalarValue::Int(value) => Held::Int(*value),
                    ScalarValue::Uint(value) => Held::Int(*value as i64),
                    _ => Held::Nothing,
                }),
            };
            let key = self.keys.keep(key);
            if role == Role::List {
                self.cells.insert(key);
            }
            let over: Vec<Id> = op.pred.iter().map(|pred| self.id(pred)).collect();
            let object = &mut self.objects[object as usize];
            let at = object.at(key).unwrap_or_else(|at| {
                object.keys.insert(at, (key, Vec::with_capacity(1)));
                self.kept += size_of::<(u32, Vec<Entry>)>();
                at
            });
            let entries = &mut object.keys[at].1;
            let actors = &self.actors;
            let place = |entries: &[Entry], id| {
                entries.binary_search_by(|entry| order(actors, entry.id, id))
            };
            for over in over {
                if let Ok(at) = place(entries, over) {
                    entries[at].until = entries[at].until.min(time);
                }
            }
            if let Some(held) = held {
                self.kept += size_of::<Entry>();
                let entry = Entry {
                    id,
                    from: time,
                    until: STILL,
                    held,
                };
                let at = place(entries, id).unwrap_or_else(|at| at);
                entries.insert(at, entry);
            }
        }
    }
}

enum Step {
    Whole(Box<AutoCommit>, Wanted),
    Changes(Vec<Change>),
}

#[derive(Default)]
struct Waiting {
    heads: Vec<ChangeHash>,
    wanted: Wanted,
    steps: Vec<Step>,
    now: i64,
    view: View,
}

#[derive(Default)]
struct Shared {
    waiting: Mutex<Waiting>,
    past: Mutex<Option<Past>>,
    bytes: AtomicUsize,
    gone: AtomicBool,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Default)]
pub(crate) struct Followed {
    shared: Arc<Shared>,
    used: u64,
}

impl Drop for Followed {
    fn drop(&mut self) {
        self.shared.gone.store(true, Relaxed);
    }
}

impl Followed {
    pub(crate) fn catch_up(&mut self, doc: &mut AutoCommit, wanted: &Wanted, now: i64) -> Follower {
        self.used = crate::database::stamp();
        let mut waiting = locked(&self.shared.waiting);
        let heads = doc.get_heads();
        let grows = !wanted.is_subset(&waiting.wanted);
        let known = |head| doc.get_change_meta_by_hash(head).is_some();
        let replaced = !waiting.heads.iter().all(known);
        if waiting.heads.is_empty() || grows || replaced || !waiting.view.is_as_of(now) {
            waiting.wanted.extend(wanted.iter().cloned());
            waiting.view = View::default();
            let whole = Step::Whole(Box::new(doc.clone()), waiting.wanted.clone());
            waiting.steps = vec![whole];
        } else if waiting.heads != heads {
            let changes = doc.get_changes(&waiting.heads);
            waiting.steps.push(Step::Changes(changes));
        }
        waiting.heads = heads;
        waiting.now = now;
        Follower {
            shared: self.shared.clone(),
            now,
            missed: AtomicBool::new(false),
        }
    }

    pub(crate) fn is_read(&self) -> bool {
        Arc::strong_count(&self.shared) > 1
    }

    pub(crate) fn used(&self) -> u64 {
        self.used
    }

    pub(crate) fn bytes(&self) -> usize {
        self.shared.bytes.load(Relaxed)
    }

    pub(crate) fn leads(&self, follower: &Follower) -> bool {
        Arc::ptr_eq(&self.shared, &follower.shared) && !follower.missed.load(Relaxed)
    }
}

pub(crate) struct Follower {
    shared: Arc<Shared>,
    now: i64,
    missed: AtomicBool,
}

pub(crate) struct Reading<'a>(MutexGuard<'a, Option<Past>>);

impl Reading<'_> {
    pub(crate) fn past(&self) -> Option<&Past> {
        self.0.as_ref()
    }
}

impl Follower {
    pub(crate) fn read(&self) -> Reading<'_> {
        let shared = &*self.shared;
        let mut past = locked(&shared.past);
        let (steps, now) = {
            let mut waiting = locked(&shared.waiting);
            (std::mem::take(&mut waiting.steps), waiting.now)
        };
        for step in steps {
            let changes = match step {
                Step::Whole(mut doc, wanted) => {
                    *past = Some(Past::of(wanted));
                    model::shown_changes(&mut doc)
                }
                Step::Changes(changes) => changes,
            };
            for change in &changes {
                if shared.gone.load(Relaxed) {
                    break;
                }
                if let Some(past) = past.as_mut() {
                    past.follow(change, now);
                }
            }
        }
        if shared.gone.load(Relaxed) {
            *past = None;
        }
        if let Some(past) = past.as_ref() {
            shared.bytes.store(past.bytes(), Relaxed);
            locked(&shared.waiting).view = past.view;
            self.missed.store(!past.view.is_as_of(self.now), Relaxed);
        }
        Reading(past)
    }
}
