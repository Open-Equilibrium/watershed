use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::RangeInclusive;

use automerge::legacy::{Key, ObjectId, OpId, OpType};
use automerge::marks::Mark;
use automerge::transaction::Transactable;
use automerge::{
    ActorId, AutoCommit, Change, ChangeHash, ObjId, ObjType, Prop, ROOT, ReadDoc, ScalarValue,
    ScalarValueRef, ValueRef,
};

use crate::patch::object;
use crate::{Error, section, section_value};

type Heads<'a> = Option<&'a [ChangeHash]>;

enum Step {
    Key(String),
    Item(ObjId, ObjId),
}

#[derive(Default)]
struct Touched {
    path: Vec<Step>,
    made: bool,
    items: bool,
    keys: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq)]
enum Held {
    Scalar(ScalarValue),
    Object(ObjType, ObjId),
}

impl Held {
    fn opens(&self) -> bool {
        matches!(self, Self::Object(..))
    }

    fn of(value: ValueRef, id: impl FnOnce() -> ObjId) -> Self {
        match value {
            ValueRef::Object(kind) => Self::Object(kind, id()),
            ValueRef::Scalar(value) => Self::Scalar(value.into()),
        }
    }

    fn alike(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Object(one, _), Self::Object(other, _)) => one == other,
            (one, other) => one == other,
        }
    }
}

struct Unit {
    id: ObjId,
    start: usize,
    width: usize,
    value: Held,
}

#[derive(Default)]
struct Units {
    items: Vec<Unit>,
    marks: Vec<Mark>,
}

impl Units {
    fn read(doc: &AutoCommit, sequence: &ObjId, heads: Heads) -> Result<Self, Error> {
        let text = doc.object_type(sequence)? == ObjType::Text;
        let read = match heads {
            Some(heads) => doc.list_range_at(sequence, .., heads),
            None => doc.list_range(sequence, ..),
        };
        let mut items: Vec<Unit> = Vec::new();
        let mut push = |id: ObjId, value: Held, width: usize| {
            let start = items.last().map_or(0, |unit| unit.start + unit.width);
            items.push(Unit {
                id,
                start,
                width,
                value,
            });
        };
        if text {
            let shown = match heads {
                Some(heads) => doc.text_at(sequence, heads)?,
                None => doc.text(sequence)?,
            };
            let mut left = shown.chars().peekable();
            let mut mistakable = false;
            for item in read {
                let next = match &item.value {
                    ValueRef::Object(_) => left.next(),
                    ValueRef::Scalar(ScalarValueRef::Str(unit)) => {
                        let found = left.next_if(|next| unit.chars().eq([*next]));
                        mistakable |= found.is_none() && unit.chars().count() == 1;
                        found
                    }
                    ValueRef::Scalar(_) => None,
                };
                if let Some(unit) = next {
                    let id = item.id();
                    push(id.clone(), Held::of(item.value, || id), unit.len_utf16());
                }
            }
            if mistakable || left.peek().is_some() {
                name_each(doc, sequence, heads, &mut items)?;
            }
        } else {
            for item in read {
                let id = item.id();
                push(id.clone(), Held::of(item.value, || id), 1);
            }
        }
        let mut marks = match heads {
            _ if !text => Vec::new(),
            Some(heads) => doc.marks_at(sequence, heads)?,
            None => doc.marks(sequence)?,
        };
        marks.sort_by_key(|mark| mark.start);
        Ok(Self { items, marks })
    }

    fn places(&self) -> HashMap<&ObjId, usize> {
        let ids = self.items.iter().map(|unit| &unit.id);
        ids.enumerate().map(|(at, id)| (id, at)).collect()
    }

    fn alike(&self, other: &Self) -> bool {
        all_alike(&self.items, &other.items)
    }
}

fn name_each(
    doc: &AutoCommit,
    text: &ObjId,
    heads: Heads,
    items: &mut [Unit],
) -> Result<(), Error> {
    for unit in items {
        let found = match heads {
            Some(heads) => doc.get_at(text, unit.start, heads)?,
            None => doc.get(text, unit.start)?,
        };
        unit.id = found.ok_or(Error::OutOfRange)?.1;
    }
    Ok(())
}

fn all_alike<'a>(
    one: impl IntoIterator<Item = &'a Unit, IntoIter: ExactSizeIterator>,
    other: impl IntoIterator<Item = &'a Unit, IntoIter: ExactSizeIterator>,
) -> bool {
    let (one, other) = (one.into_iter(), other.into_iter());
    one.len() == other.len()
        && one
            .zip(other)
            .all(|(one, other)| one.value.alike(&other.value))
}

struct Paint<'a>(Vec<&'a Mark>);

impl<'a> Paint<'a> {
    fn of(marks: &'a [Mark], name: &str) -> Self {
        Self(marks.iter().filter(|mark| mark.name() == name).collect())
    }

    fn at(&self, unit: &Unit) -> Option<&'a ScalarValue> {
        let after = self.0.partition_point(|mark| mark.start <= unit.start);
        let mark = self.0.get(after.checked_sub(1)?)?;
        (unit.start < mark.end).then_some(mark.value())
    }

    fn already(&self, painted: &Painted) -> bool {
        let mut covered = painted.start;
        for mark in &self.0 {
            if mark.end <= covered || mark.start >= painted.end {
                continue;
            }
            if mark.start > covered || Some(mark.value()) != painted.value.as_ref() {
                return false;
            }
            covered = mark.end;
        }
        painted.value.is_none() || covered >= painted.end
    }
}

pub(crate) struct Copies {
    from: Vec<ChangeHash>,
    gone: Vec<ChangeHash>,
    base: Vec<ChangeHash>,
    made: Vec<ChangeHash>,
    by: Vec<(ActorId, RangeInclusive<u64>)>,
}

impl Copies {
    pub(crate) fn of_revert(reverted: &[Change], revert: &[Change]) -> Option<Self> {
        let from = reverted.first()?.deps().to_vec();
        let gone = vec![reverted.last()?.hash()];
        Self::new(from, Some(gone), revert)
    }

    pub(crate) fn of_restore(from: Vec<ChangeHash>, restore: &[Change]) -> Option<Self> {
        Self::new(from, None, restore)
    }

    fn new(from: Vec<ChangeHash>, gone: Option<Vec<ChangeHash>>, by: &[Change]) -> Option<Self> {
        let inserts = |change: &Change| change.decode().operations.iter().any(|op| op.insert);
        if !by.iter().any(inserts) {
            return None;
        }
        let base = by.first()?.deps().to_vec();
        Some(Self {
            from,
            gone: gone.unwrap_or_else(|| base.clone()),
            base,
            made: vec![by.last()?.hash()],
            by: by
                .iter()
                .map(|change| {
                    let made = change.start_op().get()..=change.max_op();
                    (change.actor_id().clone(), made)
                })
                .collect(),
        })
    }

    fn made(&self, id: &ObjId) -> bool {
        matches!(id, ObjId::Id(counter, actor, _) if self
            .by
            .iter()
            .any(|(by, made)| by == actor && made.contains(counter)))
    }

    fn follow(
        &self,
        doc: &AutoCommit,
        path: &[Step],
        copied: &mut HashMap<ObjId, ObjId>,
    ) -> Result<(), Error> {
        let read = |heads: &[ChangeHash]| match by_keys(doc, path, Some(heads)) {
            Some(found) => Units::read(doc, &found, Some(heads)),
            None => Ok(Units::default()),
        };
        let mut made = read(&self.made)?.items;
        made.retain(|unit| self.made(&unit.id));
        if made.is_empty() {
            return Ok(());
        }
        let (gone, base, kept) = (read(&self.gone)?, read(&self.base)?, read(&self.made)?);
        let (gone, base, kept) = (gone.places(), base.places(), kept.places());
        let mut from = read(&self.from)?.items;
        let lost = |unit: &Unit| !gone.contains_key(&unit.id);
        let moved = |unit: &Unit| {
            newest(&unit.id, copied, &base).is_some() && newest(&unit.id, copied, &kept).is_none()
        };
        from.retain(|unit| lost(unit) || moved(unit));
        if from.len() != made.len() {
            from.retain(|unit| moved(unit) || newest(&unit.id, copied, &base).is_none());
        }
        if all_alike(&from, &made) {
            let pairs = from.into_iter().zip(made);
            copied.extend(pairs.map(|(from, made)| (from.id, made.id)));
        }
        Ok(())
    }
}

fn newest(
    id: &ObjId,
    copied: &HashMap<ObjId, ObjId>,
    shown: &HashMap<&ObjId, usize>,
) -> Option<usize> {
    let mut id = id;
    loop {
        if let Some(at) = shown.get(id) {
            return Some(*at);
        }
        id = copied.get(id)?;
    }
}

#[derive(Default)]
pub(crate) struct Since {
    pub(crate) all_taken_back: bool,
    pub(crate) copies: Vec<Copies>,
}

fn held(doc: &AutoCommit, map: &ObjId, key: &str, heads: Heads) -> Option<Held> {
    let found = match heads {
        Some(heads) => doc.get_at(map, key, heads),
        None => doc.get(map, key),
    };
    let (value, id) = found.ok().flatten()?;
    Some(match value {
        automerge::Value::Object(kind) => Held::Object(kind, id),
        automerge::Value::Scalar(value) => Held::Scalar(value.into_owned()),
    })
}

fn by_key(doc: &AutoCommit, map: &ObjId, key: &str, heads: Heads) -> Option<ObjId> {
    match held(doc, map, key, heads)? {
        Held::Object(_, id) => Some(id),
        Held::Scalar(_) => None,
    }
}

fn by_keys(doc: &AutoCommit, path: &[Step], heads: Heads) -> Option<ObjId> {
    path.iter().try_fold(ROOT, |map, step| match step {
        Step::Key(key) => by_key(doc, &map, key, heads),
        Step::Item(..) => None,
    })
}

struct Aligned {
    here: Option<ObjId>,
    before: Units,
    after: Units,
    now: Units,
    live: HashMap<ObjId, usize>,
}

impl Aligned {
    fn new(
        doc: &AutoCommit,
        path: &[Step],
        sequence: &ObjId,
        (before, after): (&[ChangeHash], &[ChangeHash]),
        since: &Since,
    ) -> Result<Self, Error> {
        let then = |heads: &[ChangeHash]| {
            if by_keys(doc, path, Some(heads)).as_ref() == Some(sequence) {
                Units::read(doc, sequence, Some(heads))
            } else {
                Ok(Units::default())
            }
        };
        let (before, after) = (then(before)?, then(after)?);
        let here = by_keys(doc, path, None);
        let now = match &here {
            Some(here) => Units::read(doc, here, None)?,
            None => Units::default(),
        };
        let live = if since.all_taken_back && after.alike(&now) {
            let ids = after.items.iter().map(|unit| unit.id.clone());
            ids.enumerate().map(|(at, id)| (id, at)).collect()
        } else {
            let mut copied = HashMap::new();
            for copies in &since.copies {
                copies.follow(doc, path, &mut copied)?;
            }
            let shown = now.places();
            before
                .items
                .iter()
                .chain(&after.items)
                .filter_map(|unit| Some((unit.id.clone(), newest(&unit.id, &copied, &shown)?)))
                .collect()
        };
        Ok(Self {
            here,
            before,
            after,
            now,
            live,
        })
    }

    fn gaps(&self) -> BTreeMap<usize, Vec<usize>> {
        let after = self.after.places();
        let mut gaps: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        let mut left: Option<(usize, usize)> = None;
        let mut lost: Vec<usize> = Vec::new();
        let mut place = |lost: &mut Vec<usize>, left: Option<(usize, usize)>, right| {
            let (Some(first), Some(last)) = (lost.first(), lost.last()) else {
                return;
            };
            let gap = match (left, right) {
                (Some((from, _)), Some((to, next))) if first - from > to - last => next,
                (Some((_, at)), _) => at + 1,
                (None, Some((_, next))) => next,
                (None, None) => 0,
            };
            gaps.entry(gap).or_default().append(lost);
        };
        for (at, unit) in self.before.items.iter().enumerate() {
            match self.live.get(&unit.id) {
                Some(&shown) => {
                    place(&mut lost, left, Some((at, shown)));
                    left = Some((at, shown));
                }
                None if !after.contains_key(&unit.id) => lost.push(at),
                None => {}
            }
        }
        place(&mut lost, left, None);
        gaps
    }

    fn rewrite(&self) -> Rewrite {
        let (before, after) = (self.before.places(), self.after.places());
        let mut was: Vec<(Option<usize>, Option<usize>)> = vec![(None, None); self.now.items.len()];
        for unit in &self.before.items {
            if let Some(&at) = self.live.get(&unit.id) {
                was[at].0 = before.get(&unit.id).copied();
            }
        }
        for unit in &self.after.items {
            if let Some(&at) = self.live.get(&unit.id) {
                was[at].1 = after.get(&unit.id).copied();
                if !before.contains_key(&unit.id) {
                    was[at].0 = None;
                }
            }
        }
        let mut gaps = self.gaps();
        let moved = self.opened(&mut was, &mut gaps);
        let mut opening = None;
        let mut splices: Vec<Splice> = Vec::new();
        let mut kept: Vec<(usize, usize, Source)> = Vec::new();
        let mut end = 0;
        for at in 0..=self.now.items.len() {
            if let Some(lost) = gaps.remove(&at) {
                splices.push(Splice {
                    at: end,
                    delete: 0,
                    insert: lost
                        .iter()
                        .map(|&at| self.before.items[at].value.clone())
                        .collect(),
                });
                for at in lost {
                    let width = self.before.items[at].width;
                    kept.push((end, width, Source::Back(at)));
                    end += width;
                }
            }
            let Some(unit) = self.now.items.get(at) else {
                break;
            };
            match was[at] {
                (None, Some(_)) => match splices.last_mut() {
                    Some(last) if last.at == end && last.insert.is_empty() => {
                        last.delete += unit.width;
                    }
                    _ => splices.push(Splice {
                        at: end,
                        delete: unit.width,
                        insert: Vec::new(),
                    }),
                },
                (before, after) => {
                    if moved == Some(at) {
                        opening = Some(end);
                    }
                    if let (Some(before), Some(after)) = (before, after) {
                        kept.push((end, unit.width, Source::Kept { before, after, at }));
                    }
                    end += unit.width;
                }
            }
        }
        let mut returned: Vec<(usize, usize)> = Vec::new();
        for (start, width, source) in &kept {
            match returned.last_mut() {
                _ if !matches!(source, Source::Back(_)) => {}
                Some(last) if last.1 == *start => last.1 += width,
                _ => returned.push((*start, start + width)),
            }
        }
        Rewrite {
            splices,
            marks: self.painted(&kept),
            returned,
            opening,
        }
    }

    fn opened(
        &self,
        was: &mut [(Option<usize>, Option<usize>)],
        gaps: &mut BTreeMap<usize, Vec<usize>>,
    ) -> Option<usize> {
        let items = &self.now.items;
        let opened = |units: &Units| units.items.first().is_some_and(|unit| unit.value.opens());
        if !opened(&self.before) || !opened(&self.now) {
            return None;
        }
        let mut headless = false;
        for at in 0..=items.len() {
            for (place, lost) in gaps.get(&at).into_iter().flatten().enumerate() {
                if !self.before.items[*lost].value.opens() {
                    headless = true;
                } else if headless {
                    let opening = gaps.get_mut(&at)?.remove(place);
                    gaps.entry(0).or_default().insert(0, opening);
                    return None;
                } else {
                    return None;
                }
            }
            let Some(unit) = items.get(at) else {
                break;
            };
            match (was[at], unit.value.opens()) {
                ((None, Some(_)), _) => {}
                (_, false) => headless = true,
                (_, true) => return headless.then_some(at),
            }
        }
        if headless {
            was[0] = (None, None);
        }
        None
    }

    fn painted(&self, kept: &[(usize, usize, Source)]) -> Vec<Painted> {
        let mut names: BTreeSet<&str> = BTreeSet::new();
        for units in [&self.before, &self.after, &self.now] {
            names.extend(units.marks.iter().map(Mark::name));
        }
        let mut painted: Vec<Painted> = Vec::new();
        for name in names {
            let then = Paint::of(&self.before.marks, name);
            let made = Paint::of(&self.after.marks, name);
            let now = Paint::of(&self.now.marks, name);
            for (start, width, source) in kept {
                let value = match source {
                    Source::Back(at) => then.at(&self.before.items[*at]),
                    Source::Kept { before, after, at } => {
                        let value = then.at(&self.before.items[*before]);
                        let made = made.at(&self.after.items[*after]);
                        if value == made || now.at(&self.now.items[*at]) != made {
                            continue;
                        }
                        value
                    }
                };
                let end = start + width;
                match painted.last_mut() {
                    Some(last)
                        if last.name == name
                            && last.end == *start
                            && last.value.as_ref() == value =>
                    {
                        last.end = end;
                    }
                    _ => painted.push(Painted {
                        name: name.to_owned(),
                        start: *start,
                        end,
                        value: value.cloned(),
                    }),
                }
            }
        }
        painted
    }
}

enum Source {
    Back(usize),
    Kept {
        before: usize,
        after: usize,
        at: usize,
    },
}

struct Splice {
    at: usize,
    delete: usize,
    insert: Vec<Held>,
}

struct Painted {
    name: String,
    start: usize,
    end: usize,
    value: Option<ScalarValue>,
}

#[derive(Default)]
struct Rewrite {
    splices: Vec<Splice>,
    marks: Vec<Painted>,
    returned: Vec<(usize, usize)>,
    opening: Option<usize>,
}

impl Rewrite {
    fn whole(units: Units) -> Self {
        let marks = units.marks.into_iter().map(|mark| Painted {
            start: mark.start,
            end: mark.end,
            value: Some(mark.value().clone()),
            name: mark.name().to_owned(),
        });
        Self {
            marks: marks.collect(),
            returned: Vec::new(),
            opening: None,
            splices: vec![Splice {
                at: 0,
                delete: 0,
                insert: units.items.into_iter().map(|unit| unit.value).collect(),
            }],
        }
    }

    fn write(
        self,
        doc: &mut AutoCommit,
        sequence: &ObjId,
        heads: &[ChangeHash],
    ) -> Result<(), Error> {
        let text = doc.object_type(sequence)? == ObjType::Text;
        for splice in self.splices {
            if text {
                let delete = isize::try_from(splice.delete).map_err(|_| Error::OutOfRange)?;
                doc.splice_text(sequence, splice.at, delete, "")?;
            } else {
                for _ in 0..splice.delete {
                    doc.delete(sequence, splice.at)?;
                }
            }
            let mut at = splice.at;
            let mut typed = String::new();
            for held in splice.insert {
                if let Held::Scalar(ScalarValue::Str(unit)) = &held
                    && text
                {
                    typed.push_str(unit);
                    continue;
                }
                at = type_in(doc, sequence, at, &mut typed)?;
                match held {
                    Held::Scalar(value) => doc.insert(sequence, at, value)?,
                    Held::Object(kind, from) => {
                        let made = doc.insert_object(sequence, at, kind)?;
                        revive(doc, (kind, &from), heads, &made)?;
                    }
                }
                at += 1;
            }
            type_in(doc, sequence, at, &mut typed)?;
        }
        if !text {
            return Ok(());
        }
        if !self.marks.is_empty() || !self.returned.is_empty() {
            paint(doc, sequence, self.marks, &self.returned)?;
        }
        if let Some(at) = self.opening
            && let Some((automerge::Value::Object(kind), from)) = doc.get(sequence, at)?
        {
            let made = doc.insert_object(sequence, 0, kind)?;
            let fields: Vec<(String, ScalarValue)> = doc
                .map_range(&from, ..)
                .filter_map(|item| match item.value {
                    ValueRef::Scalar(value) => Some((item.key.to_string(), value.into())),
                    ValueRef::Object(_) => None,
                })
                .collect();
            for (key, value) in fields {
                doc.put(&made, key, value)?;
            }
            doc.splice_text(sequence, at + 1, 1, "")?;
        }
        Ok(())
    }
}

fn paint(
    doc: &mut AutoCommit,
    sequence: &ObjId,
    mut marks: Vec<Painted>,
    returned: &[(usize, usize)],
) -> Result<(), Error> {
    let mut now = doc.marks(sequence)?;
    now.sort_by_key(|mark| mark.start);
    let asked: BTreeSet<String> = marks.iter().map(|mark| mark.name.clone()).collect();
    let caught: BTreeSet<&str> = now.iter().map(Mark::name).collect();
    for name in caught.into_iter().filter(|name| !asked.contains(*name)) {
        marks.extend(returned.iter().map(|(start, end)| Painted {
            name: name.to_owned(),
            start: *start,
            end: *end,
            value: None,
        }));
    }
    for painted in marks {
        if Paint::of(&now, &painted.name).already(&painted) {
            continue;
        }
        let Painted {
            name,
            start,
            end,
            value,
        } = painted;
        let expand = section::expand(&name);
        match value {
            Some(value) => doc.mark(sequence, Mark::new(name, value, start, end), expand)?,
            None => doc.unmark(sequence, &name, start, end, expand)?,
        }
    }
    Ok(())
}

fn type_in(
    doc: &mut AutoCommit,
    text: &ObjId,
    at: usize,
    typed: &mut String,
) -> Result<usize, Error> {
    if typed.is_empty() {
        return Ok(at);
    }
    doc.splice_text(text, at, 0, typed)?;
    let end = at + typed.encode_utf16().count();
    typed.clear();
    Ok(end)
}

fn put(
    doc: &mut AutoCommit,
    map: &ObjId,
    key: &str,
    value: Held,
    heads: &[ChangeHash],
) -> Result<(), Error> {
    match value {
        Held::Scalar(value) => doc.put(map, key, value)?,
        Held::Object(kind, from) => {
            let made = doc.put_object(map, key, kind)?;
            revive(doc, (kind, &from), heads, &made)?;
        }
    }
    Ok(())
}

fn revive(
    doc: &mut AutoCommit,
    (kind, from): (ObjType, &ObjId),
    heads: &[ChangeHash],
    made: &ObjId,
) -> Result<(), Error> {
    if matches!(kind, ObjType::Text | ObjType::List) {
        let units = Units::read(doc, from, Some(heads))?;
        return Rewrite::whole(units).write(doc, made, heads);
    }
    let fields: Vec<(String, Held)> = doc
        .map_range_at(from, .., heads)
        .map(|item| {
            let id = item.id();
            (item.key.to_string(), Held::of(item.value, || id))
        })
        .collect();
    for (key, value) in fields {
        put(doc, made, &key, value, heads)?;
    }
    Ok(())
}

fn touched(doc: &AutoCommit, changes: &[Change]) -> BTreeMap<ObjId, Touched> {
    let mut all: BTreeMap<ObjId, Touched> = BTreeMap::new();
    for change in changes {
        for (id, operation) in (change.start_op().get()..).zip(change.decode().operations) {
            let container = object(&operation.obj);
            let entry = all
                .entry(container.clone())
                .or_insert_with_key(|container| {
                    let mut child = container.clone();
                    let mut path = Vec::new();
                    let parents = doc.parents_at(container, change.deps());
                    for parent in parents.into_iter().flatten() {
                        path.push(match parent.prop {
                            Prop::Map(key) => Step::Key(key),
                            Prop::Seq(_) => Step::Item(parent.obj.clone(), child),
                        });
                        child = parent.obj;
                    }
                    path.reverse();
                    Touched {
                        path,
                        ..Touched::default()
                    }
                });
            let made = ObjId::Id(id, change.actor_id().clone(), 0);
            let step = match operation.key {
                Key::Map(key) => {
                    entry.keys.insert(key.to_string());
                    Step::Key(key.to_string())
                }
                Key::Seq(_) => {
                    entry.items = true;
                    Step::Item(container, made.clone())
                }
            };
            if matches!(operation.action, OpType::Make(_)) {
                let mut path: Vec<Step> = Vec::new();
                for above in &entry.path {
                    path.push(match above {
                        Step::Key(key) => Step::Key(key.clone()),
                        Step::Item(sequence, item) => Step::Item(sequence.clone(), item.clone()),
                    });
                }
                path.push(step);
                let made = all.entry(object(&ObjectId::Id(OpId(id, change.actor_id().clone()))));
                made.or_default().path = path;
            }
        }
    }
    let ranges: Vec<_> = changes
        .iter()
        .map(|change| (change.actor_id(), change.start_op().get()..=change.max_op()))
        .collect();
    for (id, touched) in &mut all {
        touched.made = matches!(id, ObjId::Id(counter, actor, _) if ranges
            .iter()
            .any(|(by, made)| *by == actor && made.contains(counter)));
    }
    all
}

fn unbroken(changes: &[Change]) -> bool {
    let Some(oldest) = changes.first() else {
        return false;
    };
    let hashes: HashSet<ChangeHash> = changes.iter().map(Change::hash).collect();
    changes[1..].iter().all(|change| {
        let mut deps = change.deps().iter();
        deps.all(|dep| hashes.contains(dep) || oldest.deps().contains(dep))
    })
}

pub(crate) struct Inverse {
    maps: Vec<(ObjId, String, Option<Held>)>,
    sequences: Vec<(ObjId, Rewrite)>,
    before: Vec<ChangeHash>,
}

impl Inverse {
    pub(crate) fn of(doc: &AutoCommit, changes: &[Change], since: &Since) -> Result<Self, Error> {
        if !unbroken(changes) {
            return Err(Error::Conflict);
        }
        let before = changes[0].deps().to_vec();
        let after = vec![changes[changes.len() - 1].hash()];
        let mut touched = touched(doc, changes);
        touched.retain(|_, found| {
            found.keys.remove(section_value::REGISTRY);
            !matches!(found.path.first(), Some(Step::Key(key)) if key == section_value::REGISTRY)
        });
        let mut aligned: HashMap<&ObjId, Aligned> = HashMap::new();
        for (id, found) in &touched {
            let mut sequences = Vec::new();
            if found.items && !found.made {
                sequences.push((&found.path[..], id));
            }
            for (at, step) in found.path.iter().enumerate() {
                if let Step::Item(sequence, _) = step {
                    sequences.push((&found.path[..at], sequence));
                }
            }
            for (path, sequence) in sequences {
                if !aligned.contains_key(sequence) {
                    let found = Aligned::new(doc, path, sequence, (&before, &after), since)?;
                    aligned.insert(sequence, found);
                }
            }
        }
        let mut maps = Vec::new();
        for (id, found) in touched.iter().filter(|(_, found)| !found.keys.is_empty()) {
            let then = |heads| walk(doc, &found.path, Some(heads), &aligned).as_ref() == Some(id);
            if !then(&after) {
                continue;
            }
            let Some(here) = walk(doc, &found.path, None, &aligned) else {
                continue;
            };
            for key in &found.keys {
                let made = held(doc, id, key, Some(&after));
                let was = held(doc, id, key, Some(&before));
                if !found.made && was == made {
                    continue;
                }
                let now = held(doc, &here, key, None);
                if !unchanged(doc, made.as_ref(), &after, now.as_ref())? {
                    return Err(Error::Conflict);
                }
                if !found.made {
                    maps.push((here.clone(), key.clone(), was));
                }
            }
        }
        let mut sequences = Vec::new();
        for (id, found) in &touched {
            if found.items
                && !found.made
                && let Some(aligned) = aligned.get(id)
                && let Some(here) = &aligned.here
                && by_keys(doc, &found.path, Some(&before)).as_ref() == Some(id)
                && by_keys(doc, &found.path, Some(&after)).as_ref() == Some(id)
            {
                sequences.push((here.clone(), aligned.rewrite()));
            }
        }
        Ok(Self {
            maps,
            sequences,
            before,
        })
    }

    pub(crate) fn write(self, doc: &mut AutoCommit) -> Result<(), Error> {
        for (map, key, value) in self.maps {
            match value {
                Some(value) => put(doc, &map, &key, value, &self.before)?,
                None => {
                    if doc.get(&map, key.as_str())?.is_some() {
                        doc.delete(&map, key.as_str())?;
                    }
                }
            }
        }
        for (sequence, rewrite) in self.sequences {
            rewrite.write(doc, &sequence, &self.before)?;
        }
        Ok(())
    }
}

fn walk(
    doc: &AutoCommit,
    path: &[Step],
    heads: Heads,
    aligned: &HashMap<&ObjId, Aligned>,
) -> Option<ObjId> {
    path.iter().try_fold(ROOT, |map, step| match step {
        Step::Key(key) => by_key(doc, &map, key, heads),
        Step::Item(sequence, item) => {
            let aligned = aligned.get(sequence)?;
            if heads.is_some() {
                let mut then = aligned.after.items.iter();
                return then
                    .find(|unit| unit.id == *item)
                    .map(|unit| unit.id.clone());
            }
            let at = aligned.live.get(item)?;
            Some(aligned.now.items[*at].id.clone())
        }
    })
}

fn unchanged(
    doc: &AutoCommit,
    made: Option<&Held>,
    after: &[ChangeHash],
    now: Option<&Held>,
) -> Result<bool, Error> {
    Ok(match (made, now) {
        (Some(Held::Object(ObjType::List, then)), Some(Held::Object(ObjType::List, now))) => {
            then == now || doc.hydrate(then, Some(after))? == doc.hydrate(now, None)?
        }
        (Some(made), Some(now)) => made.alike(now),
        (made, now) => made == now,
    })
}
