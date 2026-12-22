use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use automerge::legacy::{Key, ObjectId, OpId, OpType};
use automerge::marks::Mark;
use automerge::transaction::Transactable;
use automerge::{
    ActorId, AutoCommit, Change, ChangeHash, ObjId, ObjType, Prop, ROOT, ReadDoc, ScalarValue,
    ScalarValueRef, ValueRef,
};

use crate::patch::object;
use crate::{Copied, Document, Error, section, section_value};

type Heads<'a> = Option<&'a [ChangeHash]>;

#[derive(Clone)]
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

pub(crate) type Copies = HashMap<ObjId, ObjId>;

#[derive(Default)]
pub(crate) struct Made(Vec<(ObjId, ObjId)>);

impl Made {
    pub(crate) fn noted(self, document: &Document) -> Vec<Copied> {
        let mut runs: Vec<Copied> = Vec::new();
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
                _ => runs.push(Copied {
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

    pub(crate) fn restored(
        &mut self,
        doc: &AutoCommit,
        (from, here): (&ObjId, &ObjId),
        then: &[ChangeHash],
    ) -> Result<(), Error> {
        let (then, now) = (
            Units::read(doc, from, Some(then))?,
            Units::read(doc, here, None)?,
        );
        let none = Copies::new();
        let (kept, stayed) = (
            places(&then.items, &now.items, &none),
            places(&now.items, &then.items, &none),
        );
        let pairs = without(&then.items, &kept).zip(without(&now.items, &stayed));
        self.0
            .extend(pairs.map(|(from, made)| (from.id.clone(), made.id.clone())));
        Ok(())
    }
}

pub(crate) fn follow(copied: &[Copied], document: &Document, copies: &mut Copies) {
    for run in copied.iter().filter(|run| run.document == *document) {
        let (Ok(by), Ok(now_by)) = (
            ActorId::try_from(run.from.1.as_str()),
            ActorId::try_from(run.made.1.as_str()),
        ) else {
            continue;
        };
        copies.extend((0..run.count).map(|at| {
            (
                ObjId::Id(run.from.0 + at, by.clone(), 0),
                ObjId::Id(run.made.0 + at, now_by.clone(), 0),
            )
        }));
    }
}

fn places(units: &[Unit], among: &[Unit], copies: &Copies) -> Vec<Option<usize>> {
    let alike = |(one, other): &(&Unit, &Unit)| one.id == other.id;
    let head = units.iter().zip(among).take_while(alike).count();
    let ends = units[head..].iter().rev().zip(among[head..].iter().rev());
    let tail = ends.take_while(alike).count();
    let (end, among_end) = (units.len() - tail, among.len() - tail);
    let ids = among[head..among_end].iter().map(|unit| &unit.id);
    let changed: HashMap<&ObjId, usize> = ids.zip(head..).collect();
    let newest = |unit: &Unit| {
        let mut id = &unit.id;
        loop {
            if let Some(at) = changed.get(id) {
                return Some(*at);
            }
            id = copies.get(id)?;
        }
    };
    (0..head)
        .map(Some)
        .chain(units[head..end].iter().map(newest))
        .chain((among_end..among.len()).map(Some))
        .collect()
}

fn without<'a>(units: &'a [Unit], places: &'a [Option<usize>]) -> impl Iterator<Item = &'a Unit> {
    let missing = units.iter().zip(places).filter(|(_, at)| at.is_none());
    missing.map(|(unit, _)| unit)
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
    kept: Vec<Option<usize>>,
    before_now: Vec<Option<usize>>,
    after_now: Vec<Option<usize>>,
}

impl Aligned {
    fn new(
        doc: &AutoCommit,
        path: &[Step],
        sequence: &ObjId,
        (before, after): (&[ChangeHash], &[ChangeHash]),
        copies: &Copies,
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
        Ok(Self {
            here,
            kept: places(&before.items, &after.items, &Copies::new()),
            before_now: places(&before.items, &now.items, copies),
            after_now: places(&after.items, &now.items, copies),
            before,
            after,
            now,
        })
    }

    fn gaps(&self) -> BTreeMap<usize, Vec<usize>> {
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
        for (at, (shown, kept)) in self.before_now.iter().zip(&self.kept).enumerate() {
            match shown {
                Some(shown) => {
                    place(&mut lost, left, Some((at, *shown)));
                    left = Some((at, *shown));
                }
                None if kept.is_none() => lost.push(at),
                None => {}
            }
        }
        place(&mut lost, left, None);
        gaps
    }

    fn rewrite(&self) -> Rewrite {
        let mut was: Vec<(Option<usize>, Option<usize>)> = vec![(None, None); self.now.items.len()];
        for (then, shown) in self.before_now.iter().enumerate() {
            if let Some(shown) = shown {
                was[*shown].0 = Some(then);
            }
        }
        for (then, shown) in self.after_now.iter().enumerate() {
            if let Some(shown) = shown {
                was[*shown].1 = Some(then);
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
                        .map(|&at| &self.before.items[at])
                        .map(|unit| (unit.id.clone(), unit.value.clone()))
                        .collect(),
                });
                for at in lost {
                    let width = self.before.items[at].width;
                    kept.push((end, width, Source::Back(at)));
                    end += width;
                }
            }
            let Some((unit, was)) = self.now.items.get(at).zip(was.get(at)) else {
                break;
            };
            match *was {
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
            let Some((unit, was)) = items.get(at).zip(was.get(at)) else {
                break;
            };
            match (*was, unit.value.opens()) {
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
    insert: Vec<(ObjId, Held)>,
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
                insert: units
                    .items
                    .into_iter()
                    .map(|unit| (unit.id, unit.value))
                    .collect(),
            }],
        }
    }

    fn write(
        self,
        doc: &mut AutoCommit,
        sequence: &ObjId,
        heads: &[ChangeHash],
        copies: &mut Made,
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
            let mut typed = Typed::default();
            for (id, held) in splice.insert {
                if let Held::Scalar(ScalarValue::Str(unit)) = &held
                    && text
                {
                    typed.text.push_str(unit);
                    typed.from.push(id);
                    continue;
                }
                at = typed.write(doc, sequence, at, copies)?;
                match held {
                    Held::Scalar(value) => doc.insert(sequence, at, value)?,
                    Held::Object(kind, from) => {
                        let made = doc.insert_object(sequence, at, kind)?;
                        revive(doc, (kind, &from), heads, &made, copies)?;
                    }
                }
                copies.0.push((id, id_at(doc, sequence, at)?));
                at += 1;
            }
            typed.write(doc, sequence, at, copies)?;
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
            copies.0.push((from, made));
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

fn id_at(doc: &AutoCommit, sequence: &ObjId, at: usize) -> Result<ObjId, Error> {
    Ok(doc.get(sequence, at)?.ok_or(Error::OutOfRange)?.1)
}

#[derive(Default)]
struct Typed {
    text: String,
    from: Vec<ObjId>,
}

impl Typed {
    fn write(
        &mut self,
        doc: &mut AutoCommit,
        sequence: &ObjId,
        at: usize,
        copies: &mut Made,
    ) -> Result<usize, Error> {
        if self.from.is_empty() {
            return Ok(at);
        }
        doc.splice_text(sequence, at, 0, &self.text)?;
        if let ObjId::Id(first, actor, _) = id_at(doc, sequence, at)? {
            let made = (first..).map(|counter| ObjId::Id(counter, actor.clone(), 0));
            copies.0.extend(self.from.drain(..).zip(made));
        }
        let end = at + self.text.encode_utf16().count();
        self.text.clear();
        Ok(end)
    }
}

fn put(
    doc: &mut AutoCommit,
    map: &ObjId,
    key: &str,
    value: Held,
    heads: &[ChangeHash],
    copies: &mut Made,
) -> Result<(), Error> {
    match value {
        Held::Scalar(value) => doc.put(map, key, value)?,
        Held::Object(kind, from) => {
            let made = doc.put_object(map, key, kind)?;
            revive(doc, (kind, &from), heads, &made, copies)?;
        }
    }
    Ok(())
}

fn revive(
    doc: &mut AutoCommit,
    (kind, from): (ObjType, &ObjId),
    heads: &[ChangeHash],
    made: &ObjId,
    copies: &mut Made,
) -> Result<(), Error> {
    if matches!(kind, ObjType::Text | ObjType::List) {
        let units = Units::read(doc, from, Some(heads))?;
        return Rewrite::whole(units).write(doc, made, heads, copies);
    }
    let fields: Vec<(String, Held)> = doc
        .map_range_at(from, .., heads)
        .map(|item| {
            let id = item.id();
            (item.key.to_string(), Held::of(item.value, || id))
        })
        .collect();
    for (key, value) in fields {
        put(doc, made, &key, value, heads, copies)?;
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
                let mut path = entry.path.clone();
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

pub(crate) fn unbroken(changes: &[Change]) -> bool {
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
    pub(crate) fn of(doc: &AutoCommit, changes: &[Change], copies: &Copies) -> Result<Self, Error> {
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
                    let found = Aligned::new(doc, path, sequence, (&before, &after), copies)?;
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

    pub(crate) fn write(self, doc: &mut AutoCommit) -> Result<Made, Error> {
        let mut copies = Made::default();
        for (map, key, value) in self.maps {
            match value {
                Some(value) => put(doc, &map, &key, value, &self.before, &mut copies)?,
                None => {
                    if doc.get(&map, key.as_str())?.is_some() {
                        doc.delete(&map, key.as_str())?;
                    }
                }
            }
        }
        for (sequence, rewrite) in self.sequences {
            rewrite.write(doc, &sequence, &self.before, &mut copies)?;
        }
        Ok(copies)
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
            let then = &aligned.after.items;
            let at = then.iter().position(|unit| unit.id == *item)?;
            if heads.is_some() {
                return Some(item.clone());
            }
            Some(aligned.now.items[aligned.after_now[at]?].id.clone())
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
