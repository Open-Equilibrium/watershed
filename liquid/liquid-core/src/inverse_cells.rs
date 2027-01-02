use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use automerge::legacy::{Key, OpType};
use automerge::{AutoCommit, Change, ChangeHash, ChangeMetadata, ObjId, ReadDoc, ScalarValue};

use crate::ai_mark::{Choice, MARK, filled, not_sorted_key};
use crate::copies::{Heads, Held, Made, Open, alike};
use crate::database::{self, CELLS, FIELDS, ROWS};
use crate::inverse::{Cell, Gone, HIDDEN, Settled, Step, cell, held, is_open, touched};
use crate::inverse_moment::Moment;
use crate::inverse_sequence;
use crate::review_stand::{Order, is_later};
use crate::values::field_of;
use crate::{Error, FieldKind, OptionId, Outside, RowId, model, patch};

#[derive(Default)]
pub(crate) struct Undone {
    pub(crate) runs: HashSet<crate::ActionId>,
    pub(crate) after: HashSet<ChangeHash>,
    pub(crate) redirects: HashMap<ChangeHash, ChangeHash>,
    pub(crate) merge_edits: HashSet<ChangeHash>,
    pub(crate) merged: HashMap<String, HashSet<ChangeHash>>,
    pub(crate) turned: HashSet<ChangeHash>,
    pub(crate) reverts: HashSet<ChangeHash>,
    pub(crate) reach: HashSet<ChangeHash>,
    pub(crate) known: Option<HashSet<ChangeHash>>,
}

#[derive(Clone)]
struct Put {
    id: ObjId,
    by: ChangeHash,
    then: Vec<ChangeHash>,
    key: String,
    value: Held,
}

fn holds(doc: &AutoCommit, puts: &[Put], put: &Put) -> bool {
    let is_alike = |held: &Put| {
        let one = (Some(&held.value), Some(&held.then[..]));
        alike(doc, one, (Some(&put.value), Some(&put.then))).unwrap_or_default()
    };
    let mut held = puts.iter().filter(|held| held.key == put.key);
    held.any(|held| held.id == put.id || is_alike(held))
}

fn is_alike(doc: &AutoCommit, some: &[Put], others: &[Put]) -> bool {
    let within = |some: &[Put], others: &[Put]| some.iter().all(|put| holds(doc, others, put));
    within(some, others) && within(others, some)
}

fn stored(doc: &AutoCommit, cells: &ObjId, field: &str, heads: Heads) -> Vec<Put> {
    let within = field.to_owned()..format!("{field}0");
    let items = match heads {
        Some(heads) => doc.map_range_at(cells, within, heads),
        None => doc.map_range(cells, within),
    };
    let keys = items.map(|item| item.key.to_string());
    let mut found = Vec::new();
    for key in keys.filter(|key| field_of(key) == field) {
        let all = match heads {
            Some(heads) => doc.get_all_at(cells, &key, heads),
            None => doc.get_all(cells, &key),
        };
        found.extend(all.into_iter().flatten().filter_map(|(value, id)| {
            let by = doc.hash_for_opid(&id)?;
            Some(Put {
                by,
                then: heads.map_or_else(|| vec![by], <[_]>::to_vec),
                key: key.clone(),
                value: Held::read(value, id.clone()),
                id,
            })
        }));
    }
    found
}

#[derive(Default)]
struct Event {
    cuts: BTreeSet<String>,
    puts: Vec<Put>,
}

struct Spot {
    id: String,
    row: ObjId,
    cells: ObjId,
    entry: ObjId,
    field: String,
    is_single: bool,
    start: Vec<Put>,
    events: BTreeMap<usize, Event>,
}

impl Spot {
    fn note(&self, put: &Put) -> String {
        let choice = match (put.key.split_once('/'), &put.value) {
            (Some((_, option)), _) => option.to_owned(),
            (None, Held::Scalar(ScalarValue::Boolean(ticked))) => ticked.to_string(),
            _ => String::new(),
        };
        not_sorted_key(&self.field, &choice)
    }

    fn mark(&self, doc: &AutoCommit, put: &Put) -> Option<Held> {
        let key = format!("{MARK}{}", self.field);
        let mark = held(doc, &self.row, &key, Some(&put.then))?;
        let choice = match (put.key.split_once('/'), &put.value) {
            (Some((_, option)), _) => Choice::Option(OptionId::stored(option)),
            (None, Held::Scalar(ScalarValue::Boolean(ticked))) => Choice::Checked(*ticked),
            _ => return None,
        };
        let is_own = matches!(&mark, Held::Scalar(mark) if filled(mark.as_str()?) == Some(choice));
        is_own.then_some(mark)
    }
}

fn spots(
    doc: &AutoCommit,
    gone: &Gone,
    changes: &[Change],
    from: &[ChangeHash],
) -> (BTreeMap<Cell, Spot>, HashSet<Cell>) {
    let now = Moment::of(doc, None);
    let (mut spots, mut away) = (BTreeMap::new(), HashSet::new());
    for (cells, found) in &touched(doc, changes) {
        let is_cells = matches!(&found.path[..], [.., Step::Key(last)] if last == CELLS);
        if !is_cells || found.made || now.at(&found.path).as_ref() != Some(cells) {
            continue;
        }
        for (row, key) in found.keys.iter().filter_map(|key| cell(&found.path, key)) {
            let field = field_of(&key).to_owned();
            let place = (row.clone(), field.clone());
            if gone.contains(&(ROWS, row)) {
                away.insert(place);
                continue;
            }
            let mut path = found.path[..2].to_vec();
            path.extend([FIELDS, &field].map(|key| Step::Key(key.to_owned())));
            if !spots.contains_key(&place)
                && let Some((entry, row)) = now.at(&path).zip(now.at(&found.path[..4]))
            {
                let spot = Spot {
                    id: place.0.clone(),
                    row,
                    cells: cells.clone(),
                    is_single: database::is_single(doc, &entry),
                    entry,
                    start: stored(doc, cells, &field, Some(from)),
                    field,
                    events: BTreeMap::new(),
                };
                spots.insert(place, spot);
            }
        }
    }
    (spots, away)
}

struct Changes<'a> {
    doc: &'a AutoCommit,
    all: Vec<Change>,
    order: Option<Order>,
    undone: &'a Undone,
    turns: Heads<'a>,
    is_newest: bool,
}

impl Changes<'_> {
    fn saw(&self, later: ChangeHash, earlier: ChangeHash) -> bool {
        let order = self.order.as_ref();
        order.is_none_or(|order| order.saw(&later, &earlier))
    }

    fn read(&self, spots: &mut BTreeMap<Cell, Spot>) {
        let mut among: HashMap<ObjId, Vec<&mut Spot>> = HashMap::new();
        for spot in spots.values_mut() {
            among.entry(spot.cells.clone()).or_default().push(spot);
        }
        for (at, change) in self.all.iter().enumerate() {
            let by = change.hash();
            for (id, operation) in (change.start_op().get()..).zip(change.decode().operations) {
                let Key::Map(key) = &operation.key else {
                    continue;
                };
                let spots = among.get_mut(&patch::object(&operation.obj));
                let mut spots = spots.into_iter().flatten();
                let Some(spot) = spots.find(|spot| spot.field == field_of(key)) else {
                    continue;
                };
                let event = spot.events.entry(at).or_default();
                event.cuts.insert(key.to_string());
                event.puts.retain(|put| put.key != **key);
                let id = ObjId::Id(id, change.actor_id().clone(), 0);
                let value = match operation.action {
                    OpType::Put(value) => Held::Scalar(value),
                    OpType::Make(kind) => Held::Object(kind, id.clone()),
                    _ => continue,
                };
                event.puts.push(Put {
                    id,
                    by,
                    then: vec![by],
                    key: key.to_string(),
                    value,
                });
            }
        }
    }

    fn left(&self, spot: &Spot) -> Vec<Put> {
        let mut left = spot.start.clone();
        let mut covered: Vec<(ObjId, &Put)> = Vec::new();
        for (&at, event) in &spot.events {
            let by = self.all[at].hash();
            let is_kept = |put: &Put| {
                let then = stored(self.doc, &spot.cells, &spot.field, Some(&[by]));
                holds(self.doc, &then, put)
            };
            let replaces = |put: &Put| {
                self.saw(by, put.by)
                    && (event.cuts.contains(&put.key) || spot.is_single && !is_kept(put))
            };
            if self.undone.after.contains(&by) {
                for put in left.iter().filter(|put| spot.is_single && replaces(put)) {
                    covered.extend(event.puts.iter().map(|over| (put.id.clone(), over)));
                }
                continue;
            }
            left.retain(|put| !replaces(put));
            left.extend(event.puts.iter().cloned());
        }
        let stands_in = |put: &Put, over: &Put| {
            holds(self.doc, std::slice::from_ref(put), over)
                && !self.saw(put.by, over.by)
                && !self.saw(over.by, put.by)
        };
        covered.retain(|(_, over)| left.iter().any(|put| stands_in(put, over)));
        let is_covered = |put: &&Put| covered.iter().any(|(id, _)| *id == put.id);
        let own: Vec<Put> = left
            .iter()
            .filter(|put| !is_covered(put))
            .cloned()
            .collect();
        covered.retain(|(_, over)| own.iter().any(|put| stands_in(put, over)));
        left.retain(|put| !covered.iter().any(|(id, _)| *id == put.id));
        left
    }

    fn settle(&self, chosen: &[Change], (place, spot): (Cell, &Spot), plan: &mut Plan) {
        let doc = self.doc;
        let turned = |at: &usize| self.undone.turned.contains(&self.all[*at].hash());
        let first = spot.events.keys().find(|at| turned(at));
        let Some(then) = chosen.first().map(Change::deps) else {
            return;
        };
        let puts = |heads| stored(doc, &spot.cells, &spot.field, heads);
        let (before, now) = (puts(Some(then)), puts(None));
        let after = match self.is_newest {
            true => before.clone(),
            false => self.left(spot),
        };
        let is_later = spot
            .events
            .keys()
            .filter(|at| !turned(at))
            .map(|at| (at, self.all[*at].hash()))
            .filter(|(_, by)| !self.undone.after.contains(by))
            .any(|(at, by)| {
                let mut own = spot.events.range(..at).filter(|(at, _)| turned(at));
                own.any(|(own, _)| self.saw(by, self.all[*own].hash()))
            });
        let kinds = |heads: Heads| match held(doc, &spot.entry, model::KIND, heads)? {
            Held::Scalar(kind) => kind.as_str().and_then(FieldKind::of),
            Held::Object(..) => None,
        };
        let kind = kinds(self.turns);
        let fits = |put: &Put| match (kinds(Some(&put.then)), kind) {
            (Some(FieldKind::Text), Some(FieldKind::Number | FieldKind::Date)) => true,
            (then, kind) => then == kind,
        };
        let ended = |heads: Heads| held(doc, &spot.row, model::DELETED, heads) == Some(HIDDEN);
        let deletion = doc.get(&spot.row, model::DELETED).ok().flatten();
        let deletion = deletion.and_then(|(_, id)| doc.hash_for_opid(&id));
        let merged = |by| {
            self.undone
                .merged
                .get(&spot.id)
                .is_some_and(|changes| changes.contains(&by))
                && spot
                    .events
                    .keys()
                    .any(|at| self.undone.merge_edits.contains(&self.all[*at].hash()))
        };
        let is_gone = ended(None)
            && chosen.iter().take(1).all(|by| !ended(Some(by.deps())))
            && !deletion.is_some_and(|by| self.undone.after.contains(&by) || merged(by));
        if first.is_some()
            && !is_gone
            && after.iter().all(fits)
            && (self.is_newest || !is_later || !is_alike(doc, &now, &after))
        {
            return spot.write(doc, (&now, &after), plan);
        }
        let is_left = is_gone || !is_alike(doc, &before, &now);
        if is_left && !is_gone && !now.is_empty() {
            plan.filled.push(place.clone());
        }
        plan.refused.push((place, is_left));
    }
}

impl Spot {
    fn write(&self, doc: &AutoCommit, (now, after): (&[Put], &[Put]), plan: &mut Plan) {
        let rank = |put: &Put| self.mark(doc, put).is_none();
        let first = after.iter().reduce(|one, other| {
            let is_first = match rank(one) == rank(other) {
                true => is_later(&one.id, &other.id),
                false => rank(one),
            };
            if is_first { one } else { other }
        });
        let shown = match after.iter().any(|put| put.key.contains('/')) {
            true => after,
            false => first.map_or(&[][..], std::slice::from_ref),
        };
        let mut cells: BTreeMap<String, Option<&Put>> = BTreeMap::new();
        for put in now.iter().filter(|put| !holds(doc, after, put)) {
            cells.insert(put.key.clone(), None);
        }
        for put in shown {
            if cells.contains_key(&put.key) || !holds(doc, now, put) {
                cells.insert(put.key.clone(), Some(put));
            }
        }
        let mut aside: BTreeMap<String, Option<Held>> = BTreeMap::new();
        aside.extend(now.iter().map(|put| (self.note(put), None)));
        let mut mark = None;
        for put in after.iter().filter(|put| holds(doc, shown, put)) {
            let key = self.note(put);
            let note = held(doc, &self.row, &key, Some(&put.then));
            let known = aside.entry(key).or_default();
            *known = known.take().or(note);
            mark = mark.or_else(|| self.mark(doc, put));
        }
        let key = format!("{MARK}{}", self.field);
        let waits = |mark: Held| is_open(&key, &mark);
        if mark.is_some() || !held(doc, &self.row, &key, None).is_some_and(waits) {
            aside.insert(key, mark);
        }
        aside.retain(|key, value| held(doc, &self.row, key, None) != *value);
        if plan.restores && !(aside.is_empty() && cells.is_empty()) {
            cells.extend(shown.iter().map(|put| (put.key.clone(), Some(put))));
        }
        if !plan.restores
            && let Some(put) = first
            && model::string(doc, &self.entry, model::KIND).as_deref()
                == Some(FieldKind::Date.word())
        {
            let field = crate::FieldId::stored(&self.field);
            let person = |by| crate::due::written_by_person(doc, &self.row, &field, by).is_some();
            let restored = person(put.by);
            let current = doc.get(&self.cells, &self.field).ok().flatten();
            let by = current.and_then(|(_, id)| doc.hash_for_opid(&id));
            if cells.contains_key(&self.field) || by.is_some_and(person) != restored {
                cells.insert(self.field.clone(), Some(put));
                aside.insert(
                    crate::due::carried_key(&field),
                    Some(Held::Scalar(restored.into())),
                );
            }
        }
        match cells.is_empty() && aside.is_empty() {
            true => plan.recorded = true,
            false => drop(plan.edited.insert(RowId::stored(&self.id))),
        }
        for put in cells.values().flatten() {
            if let Held::Object(..) | Held::Scalar(ScalarValue::Str(_)) = put.value {
                let by = doc.hash_for_opid(&put.id);
                plan.texts.entry(self.row.clone()).or_default().insert(by);
            }
        }
        plan.writes.extend(cells.into_iter().map(|(key, put)| {
            let value = put.map(|put| (put.value.clone(), put.then.clone()));
            (self.cells.clone(), key, value)
        }));
        plan.writes.extend(aside.into_iter().map(|(key, value)| {
            let value = value.map(|value| (value, Vec::new()));
            (self.row.clone(), key, value)
        }));
    }
}

type Then = (Held, Vec<ChangeHash>);

#[derive(Default)]
pub(crate) struct Plan {
    handled: HashSet<Cell>,
    pub(crate) refused: Vec<(Cell, bool)>,
    pub(crate) filled: Vec<Cell>,
    writes: Vec<(ObjId, String, Option<Then>)>,
    texts: HashMap<ObjId, HashSet<Option<ChangeHash>>>,
    pub(crate) recorded: bool,
    pub(crate) edited: BTreeSet<RowId>,
    restores: bool,
}

impl Plan {
    pub(crate) fn handles(&self, path: &[Step], key: &str) -> bool {
        !self.handled.is_empty()
            && cell(path, key)
                .is_some_and(|(row, key)| self.handled.contains(&(row, field_of(&key).to_owned())))
    }

    pub(crate) fn write(self, doc: &mut AutoCommit, copies: &mut Made) -> Result<(), Error> {
        for (row, writers) in self.texts {
            let is_marked = |by: Option<ChangeHash>| {
                by.is_none_or(|by| doc.keys_at(&row, [by]).any(|key| database::is_origin(&key)))
            };
            if writers.into_iter().any(is_marked) {
                database::put_origin(doc, &row, &Outside::shown())?;
            }
        }
        for (map, key, value) in self.writes {
            patch::remove(doc, &map, &key)?;
            if let Some((value, then)) = value {
                inverse_sequence::put(doc, &map, &key, value, &then, copies)?;
            }
        }
        Ok(())
    }

    pub(crate) fn restoring(
        doc: &AutoCommit,
        gone: &Gone,
        since: &[Change],
        then: &[ChangeHash],
    ) -> Self {
        let mut plan = Self {
            restores: true,
            ..Self::default()
        };
        for (place, spot) in spots(doc, gone, since, then).0 {
            let now = stored(doc, &spot.cells, &spot.field, None);
            spot.write(doc, (&now, &spot.start), &mut plan);
            plan.handled.insert(place);
        }
        plan
    }

    pub(crate) fn of(
        doc: &mut AutoCommit,
        gone: &Gone,
        chosen: &[Change],
        undone: &Undone,
    ) -> Settled<Self> {
        let mut plan = Self::default();
        let first = undone.reach.iter().filter_map(|hash| {
            let change = doc.get_change_meta_by_hash(hash)?;
            Some((
                change.start_op,
                change.actor.into_owned(),
                change.deps.to_vec(),
            ))
        });
        let Some((_, _, from)) = first.min() else {
            return Ok(Ok(plan));
        };
        let metas = doc.get_changes_meta(&from);
        let since: Vec<ChangeHash> = metas.iter().map(|change| change.hash).collect();
        let is_line = metas.first().is_some_and(|change| change.deps == from)
            && metas.windows(2).all(|pair| pair[1].deps == [pair[0].hash]);
        let known = undone.known.as_ref();
        let is_unread = |by: &&ChangeMetadata| {
            by.message.is_some() && known.is_some_and(|known| !known.contains(&by.hash))
        };
        let unread = metas
            .iter()
            .filter(is_unread)
            .map(|by| by.hash)
            .collect::<Vec<_>>();
        let is_read = |by: &ChangeHash| {
            undone.turned.contains(by)
                || !undone.reverts.contains(by) && !(is_line && undone.after.contains(by))
        };
        let read = since.iter().filter(|by| is_read(by));
        let all: Vec<Change> = if read.clone().count() * 3 > since.len() {
            let all = doc.get_changes(&from).into_iter();
            all.filter(|by| is_read(&by.hash())).collect()
        } else {
            read.filter_map(|by| doc.get_change_by_hash(by)).collect()
        };
        let is_newest = matches!(chosen, [last] if doc.get_heads() == [last.hash()]);
        let ours = |by: &&Change| undone.turned.contains(&by.hash());
        let ours: Vec<Change> = all.iter().filter(ours).chain(chosen).cloned().collect();
        let order = (!is_line).then(|| Order::of(doc, &[]));
        let (mut spots, away) = spots(doc, gone, &ours, &from);
        if !spots.is_empty() && !unread.is_empty() {
            return Ok(Err(Open::until(unread)));
        }
        let is_kind = |key: &Key| matches!(key, Key::Map(key) if **key == *model::KIND);
        let turns = |by: &&Change| by.decode().operations.iter().any(|of| is_kind(&of.key));
        let changes = Changes {
            turns: chosen.iter().find(turns).map(Change::deps),
            is_newest,
            doc,
            all,
            order,
            undone,
        };
        changes.read(&mut spots);
        plan.handled = spots.keys().chain(&away).cloned().collect();
        plan.refused = away.into_iter().map(|place| (place, true)).collect();
        for (place, spot) in spots {
            changes.settle(chosen, (place, &spot), &mut plan);
        }
        Ok(Ok(plan))
    }
}
