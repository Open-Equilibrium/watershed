use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;

use automerge::iter::MapRange;
use automerge::marks::Mark;
use automerge::{
    ActorId, AutoCommit, ChangeHash, ObjId, ObjType, ReadDoc, ScalarValue, ScalarValueRef, Value,
    ValueRef,
};

use crate::{CopiedRun, Document, Error, marks};

pub(crate) type Heads<'a> = Option<&'a [ChangeHash]>;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Held {
    Scalar(ScalarValue),
    Object(ObjType, ObjId),
}

impl Held {
    pub(crate) fn opens(&self) -> bool {
        matches!(self, Self::Object(..))
    }

    pub(crate) fn of(value: ValueRef, id: impl FnOnce() -> ObjId) -> Self {
        match value {
            ValueRef::Object(kind) => Self::Object(kind, id()),
            ValueRef::Scalar(value) => Self::Scalar(value.into()),
        }
    }

    pub(crate) fn read(value: Value, id: ObjId) -> Self {
        match value {
            Value::Object(kind) => Self::Object(kind, id),
            Value::Scalar(value) => Self::Scalar(value.into_owned()),
        }
    }
}

pub(crate) struct Unit {
    pub(crate) id: ObjId,
    pub(crate) start: usize,
    pub(crate) width: usize,
    pub(crate) value: Held,
}

impl Unit {
    pub(crate) fn is_blank(&self) -> bool {
        matches!(&self.value, Held::Scalar(ScalarValue::Str(text)) if text.trim().is_empty())
    }
}

#[derive(Default)]
pub(crate) struct Units {
    pub(crate) text: bool,
    pub(crate) items: Vec<Unit>,
    pub(crate) marks: Vec<Mark>,
}

impl Units {
    pub(crate) fn read(doc: &AutoCommit, sequence: &ObjId, heads: Heads) -> Result<Self, Error> {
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
        let mut marks = marks::of(doc, sequence, heads)?;
        marks.sort_by(|one, other| (one.start, one.name()).cmp(&(other.start, other.name())));
        Ok(Self { text, items, marks })
    }
}

pub(crate) fn fields(doc: &AutoCommit, map: &ObjId, heads: Heads) -> Vec<(String, Held)> {
    let read = range(doc, map, heads).map(|item| {
        let id = item.id();
        (item.key.to_string(), Held::of(item.value, || id))
    });
    read.collect()
}

pub(crate) struct First {
    pub(crate) key: String,
    pub(crate) stood: (Held, ObjId),
    pub(crate) single: bool,
}

pub(crate) fn first_fields(doc: &AutoCommit, map: &ObjId, heads: Heads, most: usize) -> Vec<First> {
    let read = range(doc, map, heads).map(|item| {
        let id = item.id();
        First {
            key: item.key.to_string(),
            single: !item.conflict,
            stood: (Held::of(item.value, || id.clone()), id),
        }
    });
    read.take(most).collect()
}

fn range<'a>(doc: &'a AutoCommit, map: &ObjId, heads: Heads) -> MapRange<'a> {
    match heads {
        Some(heads) => doc.map_range_at(map, .., heads),
        None => doc.map_range(map, ..),
    }
}

pub(crate) fn alike(
    doc: &AutoCommit,
    (one, then): (Option<&Held>, Heads),
    (other, now): (Option<&Held>, Heads),
) -> Result<bool, Error> {
    let (Some(Held::Object(kind, one)), Some(Held::Object(other_kind, other))) = (one, other)
    else {
        return Ok(one == other);
    };
    if kind != other_kind {
        return Ok(false);
    }
    if matches!(kind, ObjType::Map | ObjType::Table) {
        let (one, other) = (fields(doc, one, then), fields(doc, other, now));
        let mut same = one.len() == other.len();
        for ((key, one), (other_key, other)) in one.iter().zip(&other) {
            same = same && key == other_key && alike(doc, (Some(one), then), (Some(other), now))?;
        }
        return Ok(same);
    }
    let (one, other) = (Units::read(doc, one, then)?, Units::read(doc, other, now)?);
    let mut same = one.items.len() == other.items.len() && one.marks == other.marks;
    for (one, other) in one.items.iter().zip(&other.items) {
        same = same && alike(doc, (Some(&one.value), then), (Some(&other.value), now))?;
    }
    Ok(same)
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

#[derive(Clone)]
struct Copy {
    count: u64,
    by: ActorId,
    from: u64,
}

impl Copy {
    fn of(run: &CopiedRun) -> Option<(ActorId, u64, Self)> {
        let by = ActorId::try_from(run.from.1.as_str()).ok()?;
        let made = ActorId::try_from(run.made.1.as_str()).ok()?;
        run.made.0.checked_add(run.count)?;
        if run.from.0 >= run.made.0 {
            return None;
        }
        let copy = Self {
            count: run.count,
            by,
            from: run.from.0,
        };
        Some((made, run.made.0, copy))
    }

    fn part(&self, from: u64, until: u64) -> Self {
        Self {
            count: until - from,
            by: self.by.clone(),
            from: self.from + from,
        }
    }
}

type Runs = BTreeMap<u64, Copy>;

fn overlapping(runs: &Runs, made: Range<u64>) -> Vec<(u64, Copy)> {
    let before = runs.range(..made.start).next_back();
    before
        .into_iter()
        .chain(runs.range(made.clone()))
        .filter(|(start, copy)| *start + copy.count > made.start)
        .map(|(start, copy)| (*start, copy.clone()))
        .collect()
}

fn fill(runs: &mut Runs, first: u64, copy: &Copy) {
    let end = first + copy.count;
    let mut at = first;
    let known = overlapping(runs, first..end).into_iter();
    let known = known.map(|(start, copy)| (start, start + copy.count));
    for (start, next) in known.chain([(end, end)]) {
        if at < start {
            runs.insert(at, copy.part(at - first, start - first));
        }
        at = at.max(next);
    }
}

#[derive(Clone, Default)]
pub(crate) struct Copies {
    made: HashMap<ActorId, Runs>,
    read: HashSet<ChangeHash>,
    whole: bool,
}

impl Copies {
    pub(crate) fn none() -> Self {
        Self {
            whole: true,
            ..Self::default()
        }
    }

    pub(crate) fn read(&mut self, change: ChangeHash) {
        self.read.insert(change);
    }

    pub(crate) fn end(&mut self) {
        self.whole = true;
    }

    fn has_read(&self, change: &ChangeHash) -> bool {
        self.whole || self.read.contains(change)
    }

    fn unread(&self, doc: &AutoCommit, ids: impl Iterator<Item = ObjId>) -> Unread {
        let mut unread = Unread::new();
        for id in ids.filter(|_| !self.whole) {
            let origin = self.origin(&id);
            let made = doc.hash_for_opid(&origin);
            if let Some(made) = made.filter(|made| !self.has_read(made)) {
                unread.entry(made).or_default().push(origin);
            }
        }
        unread
    }

    pub(crate) fn follow(&mut self, run: &CopiedRun) {
        if let Some((made, first, copy)) = Copy::of(run) {
            fill(self.made.entry(made).or_default(), first, &copy);
        }
    }

    pub(crate) fn follow_newer(&mut self, run: &CopiedRun) {
        let Some((made, first, copy)) = Copy::of(run) else {
            return;
        };
        let runs = self.made.entry(made).or_default();
        let older = overlapping(runs, first..first + copy.count);
        for (start, _) in &older {
            runs.remove(start);
        }
        runs.insert(first, copy);
        for (start, copy) in &older {
            fill(runs, *start, copy);
        }
    }

    fn from(&self, id: &ObjId) -> Option<ObjId> {
        let ObjId::Id(counter, actor, _) = id else {
            return None;
        };
        let (first, copy) = self.made.get(actor)?.range(..=counter).next_back()?;
        let at = counter - first;
        (at < copy.count).then(|| ObjId::Id(copy.from + at, copy.by.clone(), 0))
    }

    pub(crate) fn line(&self, id: ObjId) -> impl Iterator<Item = ObjId> {
        std::iter::successors(Some(id), |id| self.from(id))
    }

    pub(crate) fn stands_for(&self, id: &ObjId, older: &ObjId) -> bool {
        self.line(id.clone()).any(|id| id == *older)
    }

    pub(crate) fn origin(&self, id: &ObjId) -> ObjId {
        self.line(id.clone()).last().unwrap_or_else(|| id.clone())
    }

    pub(crate) fn same(&self, doc: &AutoCommit, one: &ObjId, other: &ObjId) -> Result<bool, Open> {
        if one == other || self.origin(one) == self.origin(other) {
            return Ok(true);
        }
        let [one, other] = [one, other].map(|id| std::iter::once(id.clone()));
        Open::of(doc, self, one, other).map_or(Ok(false), Err)
    }
}

type Unread = HashMap<ChangeHash, Vec<ObjId>>;

pub(crate) struct Open([Unread; 2]);

impl Open {
    pub(crate) fn until(unread: Vec<ChangeHash>) -> Self {
        let unread = unread.into_iter().map(|made| (made, Vec::new()));
        Self([unread.collect(), [(ChangeHash([0; 32]), Vec::new())].into()])
    }

    fn of(
        doc: &AutoCommit,
        copies: &Copies,
        ones: impl Iterator<Item = ObjId>,
        others: impl Iterator<Item = ObjId>,
    ) -> Option<Self> {
        let ones = copies.unread(doc, ones);
        if ones.is_empty() {
            return None;
        }
        let others = copies.unread(doc, others);
        (!others.is_empty()).then_some(Self([ones, others]))
    }

    pub(crate) fn settled(&mut self, doc: &AutoCommit, copies: &Copies) -> bool {
        self.0.iter_mut().any(|side| {
            let read: Vec<ObjId> = side
                .extract_if(|made, _| copies.has_read(made))
                .flat_map(|(_, ids)| ids)
                .collect();
            for (made, ids) in copies.unread(doc, read.into_iter()) {
                side.entry(made).or_default().extend(ids);
            }
            side.is_empty()
        })
    }
}

#[derive(Default)]
pub(crate) struct Made(pub(crate) Vec<(ObjId, ObjId)>);

impl Made {
    pub(crate) fn noted(self, document: &Document) -> Vec<CopiedRun> {
        let mut runs: Vec<CopiedRun> = Vec::new();
        let mut last: Option<(ActorId, ActorId)> = None;
        for (from, made) in self.0 {
            let (ObjId::Id(from, by, _), ObjId::Id(made, now_by, _)) = (from, made) else {
                continue;
            };
            let same = last
                .as_ref()
                .is_some_and(|last| last.0 == by && last.1 == now_by);
            match runs.last_mut() {
                Some(run)
                    if same && run.from.0 + run.count == from && run.made.0 + run.count == made =>
                {
                    run.count += 1;
                }
                _ => runs.push(CopiedRun {
                    document: document.clone(),
                    from: (from, by.to_hex_string()),
                    made: (made, now_by.to_hex_string()),
                    count: 1,
                }),
            }
            last = Some((by, now_by));
        }
        runs
    }
}

pub(crate) fn places(units: &[Unit], among: &[Unit]) -> Vec<Option<usize>> {
    let alike = |(one, other): &(&Unit, &Unit)| one.id == other.id;
    let head = units.iter().zip(among).take_while(alike).count();
    let ends = units[head..].iter().rev().zip(among[head..].iter().rev());
    let tail = ends.take_while(alike).count();
    let (end, among_end) = (units.len() - tail, among.len() - tail);
    let ids = among[head..among_end].iter().map(|unit| &unit.id);
    let changed: HashMap<&ObjId, usize> = ids.zip(head..).collect();
    let found = |unit: &Unit| changed.get(&unit.id).copied();
    (0..head)
        .map(Some)
        .chain(units[head..end].iter().map(found))
        .chain((among_end..among.len()).map(Some))
        .collect()
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Was {
    pub(crate) before: Option<usize>,
    pub(crate) after: Option<usize>,
}

impl Was {
    pub(crate) const NOTHING: Self = Self {
        before: None,
        after: None,
    };
}

pub(crate) fn pair_copies(
    doc: &AutoCommit,
    (before, then): (&[Unit], &[ChangeHash]),
    (after, since): (&[Unit], &[ChangeHash]),
    kept: &mut [Option<usize>],
    copies: &Copies,
) -> Result<Option<Open>, Error> {
    if copies.made.is_empty() {
        return Ok(None);
    }
    let mut made = 0;
    let mut first = 0;
    while first < before.len() {
        if let Some(at) = kept[first] {
            (first, made) = (first + 1, at + 1);
            continue;
        }
        let lost = kept[first..].iter().take_while(|kept| kept.is_none());
        let end = first + lost.count();
        let until = kept.get(end).copied().flatten().unwrap_or(after.len());
        if made < until {
            let origins = (made..until).map(|at| (copies.origin(&after[at].id), at));
            let origins: HashMap<ObjId, usize> = origins.collect();
            let ids = |units: &[Unit]| -> Vec<ObjId> {
                units.iter().map(|unit| unit.id.clone()).collect()
            };
            let brought = ids(&after[made..until]).into_iter();
            let brought = brought.filter(|id| copies.from(id).is_some());
            let lost = ids(&before[first..end]).into_iter();
            if let Some(open) = Open::of(doc, copies, brought, lost) {
                return Ok(Some(open));
            }
            for at in first..end {
                let Some(&twin) = origins.get(&copies.origin(&before[at].id)) else {
                    continue;
                };
                let (was, now) = (&before[at].value, &after[twin].value);
                if twin >= made && alike(doc, (Some(was), Some(then)), (Some(now), Some(since)))? {
                    kept[at] = Some(twin);
                    made = twin + 1;
                }
            }
        }
        first = end;
    }
    Ok(None)
}

pub(crate) fn was(
    doc: &AutoCommit,
    (before, after): (&[Unit], &[Unit]),
    kept: &[Option<usize>],
    now: &[Unit],
    copies: &Copies,
) -> (Vec<Was>, Option<Open>) {
    let (mut was, open) = matched(doc, (before, after), now, copies);
    let mut came = vec![None; after.len()];
    for (at, kept) in kept.iter().enumerate() {
        if let Some(kept) = kept {
            came[*kept] = Some(at);
        }
    }
    for was in &mut was {
        let (before, after) = (was.before, was.after);
        was.before = before.or_else(|| came[after?]);
        was.after = after.or_else(|| kept[before?]);
    }
    (was, open)
}

fn matched(
    doc: &AutoCommit,
    (before, after): (&[Unit], &[Unit]),
    now: &[Unit],
    copies: &Copies,
) -> (Vec<Was>, Option<Open>) {
    let found = places(now, before).into_iter().zip(places(now, after));
    let mut was: Vec<Was> = found.map(|(before, after)| Was { before, after }).collect();
    let copied: Vec<(usize, ObjId)> = (0..now.len())
        .filter(|at| was[*at] == Was::NOTHING)
        .filter_map(|at| Some((at, copies.from(&now[at].id)?)))
        .collect();
    if copied.is_empty() {
        return (was, None);
    }
    let absent = |units: &[Unit], shown: &dyn Fn(&Was) -> Option<usize>| {
        let mut absent = vec![true; units.len()];
        for at in was.iter().filter_map(shown) {
            absent[at] = false;
        }
        absent
    };
    let (gone_before, gone_after) = (
        absent(before, &|was| was.before),
        absent(after, &|was| was.after),
    );
    let ids = |units: &[Unit], absent: &[bool]| -> HashMap<ObjId, usize> {
        let units = units.iter().zip(absent).enumerate();
        let units = units.filter(|(_, (_, absent))| **absent);
        units.map(|(at, (unit, _))| (unit.id.clone(), at)).collect()
    };
    let (befores, afters) = (ids(before, &gone_before), ids(after, &gone_after));
    let at = |id: &ObjId| Was {
        before: befores.get(id).copied(),
        after: afters.get(id).copied(),
    };
    let mut others = Vec::new();
    for (place, id) in copied {
        let mut line = copies.line(id.clone()).map(|id| at(&id));
        match line.find(|was| *was != Was::NOTHING) {
            Some(found) => was[place] = found,
            None => others.push((place, id)),
        }
    }
    if others.is_empty() {
        return (was, None);
    }
    let origins = |ids: &HashMap<ObjId, usize>| -> HashMap<ObjId, ObjId> {
        let mut ids: Vec<(&ObjId, &usize)> = ids.iter().collect();
        ids.sort_by_key(|(_, at)| **at);
        let origins = ids
            .into_iter()
            .map(|(id, _)| (copies.origin(id), id.clone()));
        origins.collect()
    };
    let (from_before, from_after) = (origins(&befores), origins(&afters));
    let placed = others.iter().map(|(_, id)| id.clone());
    let found = befores.keys().chain(afters.keys()).cloned();
    let open = Open::of(doc, copies, placed, found);
    for (place, id) in others {
        let origin = copies.origin(&id);
        let twin = from_after.get(&origin).or_else(|| from_before.get(&origin));
        if let Some(twin) = twin {
            was[place] = at(twin);
        }
    }
    (was, open)
}
