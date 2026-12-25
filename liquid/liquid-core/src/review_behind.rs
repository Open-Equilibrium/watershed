use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use automerge::legacy::OpType;
use automerge::{ActorId, AutoCommit, ChangeHash, ObjId, ScalarValue};

use crate::copies::{Copies, Units};
use crate::model::{BLOCKS, DELETED, TEXT};
use crate::review_lines::thread_of;
use crate::review_moves::{Moved, Moves, moves_of, text_in};
use crate::review_work::is_work;
use crate::revision::batch_after;
use crate::revision_changes::written_by;
use crate::store::Store;
use crate::workspace::Workspace;
use crate::{Action, ActionId, Actor, Document, Error, Operation};

pub(crate) type Mark = (String, String);
pub(crate) type Marks = Rc<BTreeSet<Mark>>;
type On = (String, Option<ChangeHash>);

#[derive(Default)]
pub(crate) struct Behind {
    pub(crate) people: HashMap<On, Vec<(ActionId, Actor)>>,
    pub(crate) theirs: HashMap<String, Theirs>,
}

pub(crate) type Theirs = HashMap<ObjId, Marks>;

#[derive(Default)]
pub(crate) struct Sought {
    pub(crate) blocks: BTreeSet<String>,
    pub(crate) cut: Vec<(String, ChangeHash)>,
    pub(crate) put: Vec<(String, ChangeHash)>,
    pub(crate) returned: HashSet<ChangeHash>,
    pub(crate) going: Vec<(String, ChangeHash)>,
    pub(crate) back: HashSet<ObjId>,
}

struct Trace {
    block: Rc<str>,
    marks: Marks,
    is_moved: bool,
}

#[derive(Default)]
struct Past {
    hashes: Vec<ChangeHash>,
    made: HashMap<ActorId, Vec<(u64, u64, usize)>>,
}

impl Past {
    fn of(doc: &mut AutoCommit) -> Self {
        let mut hashes = Vec::new();
        let mut made: HashMap<ActorId, Vec<(u64, u64, usize)>> = HashMap::new();
        for (at, change) in doc.get_changes_meta(&[]).into_iter().enumerate() {
            hashes.push(change.hash);
            let known = made.entry((*change.actor).clone()).or_default();
            known.push((change.start_op, change.max_op, at));
        }
        Self { hashes, made }
    }

    fn change_of(&self, id: &ObjId) -> Option<usize> {
        let ObjId::Id(counter, by, _) = id else {
            return None;
        };
        let known = self.made.get(by)?;
        let next = known.partition_point(|(first, ..)| first <= counter);
        let (_, last, at) = known[next.checked_sub(1)?];
        (*counter <= last).then_some(at)
    }
}

pub(crate) enum Writer {
    Person,
    Agent,
    Copy(Box<Copies>),
}

pub(crate) type Written = Rc<(ActionId, Actor, Writer)>;

pub(crate) struct Writers<'a> {
    page: &'a Document,
    known: HashMap<ChangeHash, Written>,
    last: Option<ActionId>,
    count: usize,
    is_whole: bool,
}

impl<'a> Writers<'a> {
    pub(crate) fn on(page: &'a Document) -> Self {
        Self {
            page,
            known: HashMap::new(),
            last: None,
            count: 0,
            is_whole: false,
        }
    }

    fn add(&mut self, action: Action) {
        let writer = match &action.operation {
            Operation::Revert { copied, .. } | Operation::Restore { copied, .. } => {
                let mut copies = Copies::none();
                let copied = copied.iter().filter(|run| run.document == *self.page);
                copied.for_each(|run| copies.follow(run));
                Some(Writer::Copy(Box::new(copies)))
            }
            _ => None,
        };
        let by = action.approver.unwrap_or(action.actor);
        let writer = writer.unwrap_or_else(|| match thread_of(&by) {
            Actor::Agent { .. } => Writer::Agent,
            _ => Writer::Person,
        });
        let known = Rc::new((action.id, by, writer));
        let changes = action.changes.into_iter();
        let changes = changes.filter(|(document, _)| document == self.page);
        self.known
            .extend(changes.map(|(_, hash)| (hash, known.clone())));
    }

    pub(crate) fn of<S: Store>(
        &mut self,
        store: &mut S,
        hash: &ChangeHash,
    ) -> Result<Option<Written>, Error> {
        while !self.is_whole && !self.known.contains_key(hash) {
            let page = std::slice::from_ref(self.page);
            let actions = store.history_of(page, self.last.as_ref(), batch_after(self.count))?;
            self.is_whole = actions.is_empty();
            self.count += actions.len();
            self.last = actions.last().map(|action| action.id.clone());
            actions.into_iter().for_each(|action| self.add(action));
        }
        Ok(self.known.get(hash).cloned())
    }
}

pub(crate) fn marked(units: &Units) -> HashMap<&ObjId, Marks> {
    let mut found: HashMap<&ObjId, BTreeSet<Mark>> = HashMap::new();
    for mark in &units.marks {
        let ScalarValue::Str(value) = mark.value() else {
            continue;
        };
        let first = units.items.partition_point(|unit| unit.start < mark.start);
        let inside = units.items[first..].iter();
        for unit in inside.take_while(|unit| unit.start < mark.end) {
            let known = found.entry(&unit.id).or_default();
            known.insert((mark.name().to_owned(), value.to_string()));
        }
    }
    let found = found.into_iter();
    found.map(|(id, marks)| (id, Rc::new(marks))).collect()
}

#[derive(Default)]
struct Letters {
    past: Past,
    traced: HashMap<ObjId, Trace>,
    open: BTreeMap<usize, Vec<ObjId>>,
    owners: HashMap<ObjId, usize>,
    moved: Vec<Moved>,
    moved_from: HashSet<Rc<str>>,
}

impl Letters {
    fn trace(&mut self, id: &ObjId, trace: Trace, until: usize) {
        let Some(at) = self.past.change_of(id).filter(|at| *at < until) else {
            return;
        };
        if trace.is_moved && !self.moved_from.contains(&trace.block) {
            self.moved_from.insert(trace.block.clone());
        }
        if let Some(known) = self.traced.get_mut(id) {
            known.is_moved |= trace.is_moved;
            if !trace.marks.is_subset(&known.marks) {
                known.marks = Rc::new(known.marks.union(&trace.marks).cloned().collect());
            }
            return;
        }
        self.traced.insert(id.clone(), trace);
        self.open.entry(at).or_default().push(id.clone());
    }

    fn stand(
        &mut self,
        block: &str,
        units: &Units,
        of: Option<usize>,
        is_of: impl Fn(&ObjId) -> bool,
    ) -> Vec<ObjId> {
        let marks = marked(units);
        let block: Rc<str> = block.into();
        let units = units.items.iter().map(|unit| &unit.id);
        let units: Vec<ObjId> = units
            .filter(|id| is_of(id) && (of.is_none() || self.past.change_of(id) == of))
            .cloned()
            .collect();
        for id in &units {
            let trace = Trace {
                block: block.clone(),
                marks: marks.get(id).cloned().unwrap_or_default(),
                is_moved: false,
            };
            self.trace(id, trace, usize::MAX);
        }
        units
    }

    fn own(&mut self, id: ObjId, by: usize) {
        let known = self.owners.entry(id).or_insert(by);
        *known = by.max(*known);
    }

    fn shape(&mut self, doc: &mut AutoCommit, at: usize) {
        let within = &self.moved_from;
        let (mut shaped, mut marked_in) = (HashSet::new(), HashSet::new());
        let mut made = HashSet::new();
        let hash = self.past.hashes[at];
        written_by(doc, &hash, |map, key, action| {
            let path: Vec<&str> = map.iter().map(String::as_str).chain(key).collect();
            match path.as_slice() {
                [blocks, block] if *blocks == BLOCKS => {
                    made.insert((*block).to_owned());
                }
                [blocks, block, text] if *blocks == BLOCKS && *text == TEXT => {
                    if within.contains(*block) && matches!(action, OpType::MarkBegin(_)) {
                        marked_in.insert((*block).to_owned());
                    }
                }
                [blocks, block, .., last] if *blocks == BLOCKS => {
                    let path = path.iter().map(ToString::to_string).collect::<Vec<_>>();
                    if within.contains(*block) && *last != DELETED && is_work(&path, &path[..2]) {
                        shaped.insert((*block).to_owned());
                    }
                }
                _ => {}
            }
        });
        shaped.retain(|block| !made.contains(block));
        let mut owned: Vec<ObjId> = Vec::new();
        if !shaped.is_empty() {
            let of = |trace: &Trace| trace.is_moved && shaped.contains(&*trace.block);
            let traced = self.traced.iter().filter(|(_, trace)| of(trace));
            owned.extend(traced.map(|(id, _)| id.clone()));
        }
        for block in marked_in {
            let before = doc.get_change_meta_by_hash(&hash);
            let before = before.map_or_else(Vec::new, |change| change.deps.to_vec());
            let then = text_in(doc, &block, Some(&before));
            let now = text_in(doc, &block, Some(&[hash]));
            let then = marked(&then);
            let new = marked(&now).into_iter().filter(|(id, marks)| {
                let sought = self.traced.get(*id).filter(|trace| trace.is_moved);
                let known = then.get(id);
                sought.is_some_and(|trace| {
                    let mut new = marks.intersection(&trace.marks);
                    new.any(|mark| known.is_none_or(|known| !known.contains(mark)))
                })
            });
            owned.extend(new.map(|(id, _)| id.clone()));
        }
        for id in owned {
            self.own(id, at);
        }
    }

    fn put(&mut self, at: usize, made: &HashMap<ObjId, Trace>, moves: Moves) {
        let is_marked = made.values().any(|trace| !trace.marks.is_empty());
        let mut held: HashMap<&ObjId, (Rc<str>, Marks)> = HashMap::new();
        for (block, units) in &moves.before {
            let block: Rc<str> = block.as_str().into();
            let marks = if is_marked {
                marked(units)
            } else {
                HashMap::new()
            };
            held.extend(units.items.iter().map(|unit| {
                let marks = marks.get(&unit.id).cloned().unwrap_or_default();
                (&unit.id, (block.clone(), marks))
            }));
        }
        for moved in &moves.moved {
            let count = if moved.in_doubt {
                1
            } else {
                moved.cuts[0].len()
            };
            let mut sought: Vec<BTreeSet<&Mark>> = vec![BTreeSet::new(); count];
            for put in moved.puts.iter().filter(|_| is_marked) {
                for (at, id) in put.iter().enumerate() {
                    let marks = made
                        .get(id)
                        .into_iter()
                        .flat_map(|trace| trace.marks.iter());
                    sought[at % count].extend(marks);
                }
            }
            for (letter, id) in moved.cuts.iter().flat_map(|cut| cut.iter().enumerate()) {
                let Some((block, marks)) = held.get(id) else {
                    continue;
                };
                let kept = marks
                    .iter()
                    .filter(|mark| sought[letter % count].contains(mark));
                let trace = Trace {
                    block: block.clone(),
                    marks: Rc::new(kept.cloned().collect()),
                    is_moved: true,
                };
                self.trace(id, trace, at);
            }
        }
        self.moved.extend(moves.moved);
    }

    fn brought_back(&mut self, at: usize, made: HashMap<ObjId, Trace>, copies: &Copies) {
        let (mut cut, mut put) = (Vec::new(), Vec::new());
        for (id, trace) in made {
            let older = copies.line(id.clone()).last();
            if let Some(older) = older.filter(|older| *older != id) {
                self.trace(&older, trace, at);
                cut.push(older);
                put.push(id);
            }
        }
        if !cut.is_empty() {
            self.moved.push(Moved {
                cuts: vec![cut],
                puts: vec![put],
                in_doubt: false,
            });
        }
    }

    fn hand_on<T: Copy + Ord>(&self, known: &mut HashMap<ObjId, T>) {
        for moved in self.moved.iter().rev() {
            let of = |cut: &[ObjId]| cut.iter().filter_map(|id| known.get(id)).max().copied();
            let found: Vec<Option<T>> = if moved.in_doubt {
                let every = moved.cuts.iter().filter_map(|cut| of(cut)).max();
                vec![every; moved.puts.iter().map(Vec::len).max().unwrap_or_default()]
            } else {
                let count = moved.cuts[0].len();
                let at = |at: usize| moved.cuts.iter().filter_map(move |cut| of(&cut[at..=at]));
                (0..count).map(|letter| at(letter).max()).collect()
            };
            for put in &moved.puts {
                for (id, found) in put.iter().zip(&found) {
                    if let Some(found) = found {
                        let known = known.entry(id.clone()).or_insert(*found);
                        *known = (*found).max(*known);
                    }
                }
            }
        }
    }
}

impl<S: Store> Workspace<S> {
    pub(crate) fn people_behind(
        &mut self,
        page: &Document,
        sought: &Sought,
    ) -> Result<Behind, Error> {
        let doc = self.doc(page)?;
        let mut letters = Letters {
            past: Past::of(doc),
            ..Letters::default()
        };
        let mut standing: Vec<(On, Vec<ObjId>)> = Vec::new();
        for block in &sought.blocks {
            let now = text_in(doc, block, None);
            let on = (block.clone(), None);
            standing.push((on, letters.stand(block, &now, None, |_| true)));
        }
        let mut put_into: HashMap<&String, Vec<usize>> = HashMap::new();
        for (block, hash) in sought.put.iter().chain(&sought.going) {
            let at = letters.past.hashes.iter().rposition(|known| known == hash);
            put_into.entry(block).or_default().extend(at);
        }
        for (block, puts) in &put_into {
            let now = text_in(doc, block, None);
            for at in puts {
                let on = ((*block).clone(), Some(letters.past.hashes[*at]));
                let stand = letters.stand(block, &now, Some(*at), |_| true);
                standing.push((on, stand));
            }
        }
        let mut cut_out: Vec<(&String, Vec<(ObjId, Marks)>)> = Vec::new();
        for (block, hash) in &sought.cut {
            let before = doc.get_change_meta_by_hash(hash);
            let before = before.map_or_else(Vec::new, |change| change.deps.to_vec());
            let then = text_in(doc, block, Some(&before));
            let after = text_in(doc, block, Some(&[*hash]));
            let after: HashSet<ObjId> = after.items.into_iter().map(|unit| unit.id).collect();
            let made = sought.blocks.contains(block).then_some(None);
            if made.is_some() {
                let marks = marked(&then);
                let cut = then.items.iter().map(|unit| &unit.id);
                let cut = cut.filter(|id| {
                    let made = letters.past.change_of(id).map(|at| letters.past.hashes[at]);
                    !after.contains(id) && made.is_none_or(|made| !sought.returned.contains(&made))
                });
                let cut = cut.map(|id| (id.clone(), marks.get(id).cloned().unwrap_or_default()));
                cut_out.push((block, cut.collect()));
            }
            let puts = put_into.get(block).into_iter().flatten().copied();
            for of in made.into_iter().chain(puts.map(Some)) {
                let on = (block.clone(), of.map(|at| letters.past.hashes[at]));
                let stand = letters.stand(block, &then, of, |id| !after.contains(id));
                standing.push((on, stand));
            }
        }
        let mut writers = Writers::on(page);
        let mut until = letters.past.hashes.len();
        while let Some(at) = letters.open.last_key_value().map(|(at, _)| *at) {
            for between in (at..until).rev() {
                if letters.moved_from.is_empty() {
                    break;
                }
                let writer = writers.of(&mut self.store, &letters.past.hashes[between])?;
                if writer.is_some_and(|writer| matches!(writer.2, Writer::Person)) {
                    letters.shape(self.doc(page)?, between);
                }
            }
            until = at;
            let ids = letters.open.remove(&at).unwrap_or_default().into_iter();
            let made = ids.filter_map(|id| Some((id.clone(), letters.traced.remove(&id)?)));
            let made: HashMap<ObjId, Trace> = made.collect();
            let hash = letters.past.hashes[at];
            let writer = writers.of(&mut self.store, &hash)?;
            match writer.as_ref().map(|writer| &writer.2) {
                None => {}
                Some(_) if sought.returned.contains(&hash) => {}
                Some(Writer::Person) => made.into_keys().for_each(|id| letters.own(id, at)),
                Some(Writer::Copy(copies)) => letters.brought_back(at, made, copies),
                Some(Writer::Agent) => {
                    let moves = moves_of(self.doc(page)?, &hash, |id| made.contains_key(id));
                    letters.put(at, &made, moves);
                }
            }
        }
        let mut owners = std::mem::take(&mut letters.owners);
        letters.hand_on(&mut owners);
        let mut back = sought.back.iter().map(|id| (id.clone(), ())).collect();
        letters.hand_on(&mut back);
        let mut found = Behind::default();
        let now = standing.iter().take(sought.blocks.len());
        for ((block, _), ids) in now {
            let owned = ids.iter().filter(|id| owners.contains_key(id));
            let theirs = found.theirs.entry(block.clone()).or_default();
            theirs.extend(owned.map(|id| (id.clone(), Marks::default())));
        }
        for (block, cut) in cut_out {
            let theirs = found.theirs.entry(block.clone()).or_default();
            let owned = cut.into_iter().filter(|(id, _)| owners.contains_key(id));
            theirs.extend(owned);
        }
        for (on, ids) in standing {
            let ids = ids.iter().filter(|id| !back.contains_key(*id));
            let owners = ids.filter_map(|id| owners.get(id));
            for owner in owners.collect::<BTreeSet<_>>() {
                let writer = writers.of(&mut self.store, &letters.past.hashes[*owner])?;
                let known = found.people.entry(on.clone()).or_default();
                known.extend(writer.map(|writer| (writer.0.clone(), writer.1.clone())));
            }
        }
        Ok(found)
    }
}
