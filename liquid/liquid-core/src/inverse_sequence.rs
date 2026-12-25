use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use automerge::marks::{ExpandMark, Mark};
use automerge::transaction::Transactable;
use automerge::{AutoCommit, ChangeHash, ObjId, ObjType, ReadDoc, ScalarValue, ValueRef};

use crate::chart::READERS;
use crate::copies::{Copies, Held, Made, Open, Units, Was, fields, was};
use crate::value_link::mark_kept;
use crate::{Error, model, section};

fn by_name(marks: &[Mark]) -> BTreeMap<&str, Vec<&Mark>> {
    let mut named: BTreeMap<&str, Vec<&Mark>> = BTreeMap::new();
    for mark in marks {
        named.entry(mark.name()).or_default().push(mark);
    }
    named
}

fn value_at<'a>(
    marks: &BTreeMap<&str, Vec<&'a Mark>>,
    name: &str,
    units: &Units,
    at: usize,
) -> Option<&'a ScalarValue> {
    let (marks, unit) = (marks.get(name)?, &units.items[at]);
    let after = marks.partition_point(|mark| mark.start <= unit.start);
    let mark = marks.get(after.checked_sub(1)?)?;
    (unit.start < mark.end).then_some(mark.value())
}

fn around([left, right]: [Option<&ScalarValue>; 2], grows: bool) -> Option<&ScalarValue> {
    left.filter(|_| left == right || grows)
}

fn already(marks: &[&Mark], paint: &Paint) -> bool {
    let mut covered = paint.start;
    let first = marks.partition_point(|mark| mark.end <= paint.start);
    for mark in marks[first..]
        .iter()
        .take_while(|mark| mark.start < paint.end)
    {
        if mark.start > covered || Some(mark.value()) != paint.value.as_ref() {
            return false;
        }
        covered = mark.end;
    }
    paint.value.is_none() || covered >= paint.end
}

pub(crate) struct Aligned {
    pub(crate) here: Option<ObjId>,
    pub(crate) open: Option<Open>,
    before: Units,
    after: Units,
    now: Units,
    kept: Vec<Option<usize>>,
    was: Vec<Was>,
    stands: Vec<(ObjId, ObjId)>,
    before_now: Vec<Option<usize>>,
    after_now: Vec<Option<usize>>,
}

struct Spot {
    start: usize,
    width: usize,
    now: Option<usize>,
    was: Was,
    stays: bool,
}

#[derive(Clone, Copy, Default)]
struct Beside {
    before: [Option<usize>; 2],
    after: [Option<usize>; 2],
}

impl Aligned {
    pub(crate) fn new(
        doc: &AutoCommit,
        (before, after): (Units, Units),
        (kept, unpaired): (Vec<Option<usize>>, Option<Open>),
        (here, now): (Option<ObjId>, Units),
        copies: &Copies,
    ) -> Self {
        let (was, open) = was(
            doc,
            (&before.items, &after.items),
            &kept,
            &now.items,
            copies,
        );
        let shown = |count: usize, found: &dyn Fn(&Was) -> Option<usize>| {
            let mut shown = vec![None; count];
            for (at, was) in was.iter().enumerate() {
                if let Some(then) = found(was) {
                    shown[then].get_or_insert(at);
                }
            }
            shown
        };
        let stands = was.iter().zip(&now.items).filter_map(|(was, unit)| {
            let older = &before.items[was.before?].id;
            let twin = *older != after.items[was.after?].id;
            let known = !twin || copies.stands_for(&unit.id, older);
            (!known).then(|| (older.clone(), unit.id.clone()))
        });
        let stands = stands.collect();
        Self {
            here,
            stands,
            open: unpaired.or(open),
            kept,
            before_now: shown(before.items.len(), &|was| was.before),
            after_now: shown(after.items.len(), &|was| was.after),
            was,
            before,
            after,
            now,
        }
    }

    pub(crate) fn standing(&self, item: &ObjId) -> Option<&ObjId> {
        let at = self.after.items.iter().position(|unit| unit.id == *item)?;
        Some(&self.now.items[self.after_now[at]?].id)
    }

    pub(crate) fn made(&self, item: &ObjId) -> bool {
        self.after.items.iter().any(|unit| unit.id == *item)
    }

    fn gaps(&self) -> BTreeMap<usize, Vec<usize>> {
        let mut gaps = Gaps::default();
        let (mut first, mut made) = (0, 0);
        for end in 0..=self.kept.len() {
            let kept = self.kept.get(end).copied();
            if kept == Some(None) {
                continue;
            }
            let until = kept.flatten().unwrap_or(self.after.items.len());
            let lost = &self.before_now[first..end];
            let standing = self.after_now.get(made..until);
            let standing = standing.into_iter().flatten().flatten().next();
            let replaced = standing.filter(|_| lost.iter().all(Option::is_none));
            for (at, shown) in (first..).zip(lost) {
                match (shown, replaced) {
                    (Some(shown), _) => gaps.pass(at, *shown, shown + 1),
                    (None, Some(standing)) => {
                        gaps.pass(at, *standing, *standing);
                        gaps.found.entry(*standing).or_default().push(at);
                    }
                    (None, None) => gaps.lost.push(at),
                }
            }
            if let Some(Some(shown)) = self.before_now.get(end) {
                gaps.pass(end, *shown, shown + 1);
            }
            (first, made) = (end + 1, until + 1);
        }
        gaps.close(None);
        gaps.found
    }

    pub(crate) fn rewrite(&self) -> (Rewrite, usize) {
        let mut was = self.was.clone();
        let mut gaps = self.gaps();
        let left = self.leave(&mut was, &mut gaps);
        let moved = self.opened(&mut was, &mut gaps);
        let mut opening = None;
        let mut splices: Vec<Splice> = Vec::new();
        let mut spots: Vec<Spot> = Vec::new();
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
                    spots.push(Spot {
                        start: end,
                        width,
                        now: None,
                        was: Was {
                            before: Some(at),
                            after: None,
                        },
                        stays: true,
                    });
                    end += width;
                }
            }
            let Some((unit, was)) = self.now.items.get(at).zip(was.get(at)) else {
                break;
            };
            let stays = was.before.is_some() || was.after.is_none();
            spots.push(Spot {
                start: end,
                width: unit.width,
                now: Some(at),
                was: *was,
                stays,
            });
            if stays {
                if moved == Some(at) {
                    opening = Some(end);
                }
                end += unit.width;
                continue;
            }
            match splices.last_mut() {
                Some(last) if last.at == end && last.insert.is_empty() => {
                    last.delete += unit.width;
                }
                _ => splices.push(Splice {
                    at: end,
                    delete: unit.width,
                    insert: Vec::new(),
                }),
            }
        }
        let mut returned: Vec<(usize, usize)> = Vec::new();
        for spot in spots.iter().filter(|spot| spot.now.is_none()) {
            match returned.last_mut() {
                Some(last) if last.1 == spot.start => last.1 += spot.width,
                _ => returned.push((spot.start, spot.start + spot.width)),
            }
        }
        let rewrite = Rewrite {
            splices,
            marks: self.painted(&spots),
            returned,
            opening,
            stands: self.stands.clone(),
        };
        (rewrite, left)
    }

    fn leave(&self, was: &mut [Was], gaps: &mut BTreeMap<usize, Vec<usize>>) -> usize {
        if !self.now.text || self.after_now.iter().all(Option::is_some) {
            return 0;
        }
        let mut left = 0;
        let mut stays_out: Vec<Range<usize>> = Vec::new();
        let (mut first, mut made) = (0, 0);
        for end in 0..=self.kept.len() {
            let kept = self.kept.get(end).copied();
            if kept == Some(None) {
                continue;
            }
            let until = kept.flatten().unwrap_or(self.after.items.len());
            let rewritten = self.rewritten(made..until);
            if !rewritten.is_empty() {
                let lost = &self.before_now[first..end];
                if lost.iter().any(Option::is_none) {
                    for at in self.after_now[made..until].iter().flatten() {
                        was[*at] = Was::NOTHING;
                    }
                    stays_out.push(first..end);
                    left += 1;
                } else {
                    let own = |was: &Was| was.after.is_some_and(|at| (made..until).contains(&at));
                    left += usize::from(self.leave_words(&rewritten, &own, was));
                }
            }
            (first, made) = (end + 1, until + 1);
        }
        let returns = |at: &usize| {
            let next = stays_out.partition_point(|out| out.end <= *at);
            stays_out.get(next).is_none_or(|out| !out.contains(at))
        };
        if !stays_out.is_empty() {
            gaps.values_mut().for_each(|lost| lost.retain(returns));
        }
        left
    }

    fn rewritten(&self, made: Range<usize>) -> Vec<usize> {
        let mut found = Vec::new();
        let mut at = made.start;
        while at < made.end {
            if self.after_now[at].is_some() {
                at += 1;
                continue;
            }
            let from = self.after_now[..at].iter().rev().flatten().next();
            let from = from.map_or(0, |shown| shown + 1);
            let gone = self.after_now[at..].iter().take_while(|now| now.is_none());
            at += gone.count();
            let until = self.after_now.get(at).copied().flatten();
            let until = until.unwrap_or(self.now.items.len());
            let later = (from..until).filter(|at| self.was[*at] == Was::NOTHING);
            found.extend(later.filter(|at| self.in_word(*at)));
        }
        found
    }

    fn in_word(&self, at: usize) -> bool {
        matches!(&self.now.items[at].value, Held::Scalar(ScalarValue::Str(unit))
            if unit.chars().all(char::is_alphanumeric))
    }

    fn leave_words(
        &self,
        rewritten: &[usize],
        own: &dyn Fn(&Was) -> bool,
        was: &mut [Was],
    ) -> bool {
        let count = self.now.items.len();
        let mut kept = false;
        let mut leave = |at: usize| {
            kept |= was[at] != Was::NOTHING;
            was[at] = Was::NOTHING;
        };
        let mut end = 0;
        for &later in rewritten {
            if later < end {
                continue;
            }
            let joined = |at: &usize| {
                let was = &self.was[*at];
                self.in_word(*at) && (*was == Was::NOTHING || own(was))
            };
            let start = (0..later).rev().take_while(joined).last().unwrap_or(later);
            end = (later..count)
                .take_while(joined)
                .last()
                .map_or(later, |at| at + 1);
            (start..end).for_each(&mut leave);
            let stays = |at: &usize| !own(&self.was[*at]);
            let before = (0..start).rev().find(stays);
            let after = (end..count).find(stays);
            if before.is_some_and(|at| at + 1 < start && self.in_word(at)) {
                leave(start - 1);
            }
            if after.is_some_and(|at| at > end && self.in_word(at)) {
                leave(end);
            }
        }
        kept
    }

    fn opened(&self, was: &mut [Was], gaps: &mut BTreeMap<usize, Vec<usize>>) -> Option<usize> {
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
                (
                    Was {
                        before: None,
                        after: Some(_),
                    },
                    _,
                ) => {}
                (_, false) => headless = true,
                (_, true) => return headless.then_some(at),
            }
        }
        if headless {
            was[0] = Was::NOTHING;
        }
        None
    }

    fn painted(&self, spots: &[Spot]) -> Vec<Paint> {
        let then = by_name(&self.before.marks);
        let made = by_name(&self.after.marks);
        let now = by_name(&self.now.marks);
        let names: BTreeSet<&str> = [&then, &made, &now]
            .into_iter()
            .flat_map(BTreeMap::keys)
            .copied()
            .collect();
        let beside = beside(spots);
        let mut painted: Vec<Paint> = Vec::new();
        for name in names {
            let of = |marks, units, at: Option<usize>| value_at(marks, name, units, at?);
            let grows = matches!(section::expand(name), ExpandMark::After);
            let mut later = beside.iter();
            for spot in spots.iter().filter(|spot| spot.stays) {
                let shown = of(&now, &self.now, spot.now);
                let kept;
                let value = match (spot.was.before, spot.was.after, spot.now) {
                    (Some(before), _, None) => {
                        let value = of(&then, &self.before, Some(before));
                        let element = &self.before.items[before].id;
                        kept = value.and_then(|value| mark_kept(name, value, element));
                        kept.as_ref().or(value)
                    }
                    (Some(before), Some(after), Some(_)) => {
                        let value = of(&then, &self.before, Some(before));
                        let made = of(&made, &self.after, Some(after));
                        if value == made || shown != made {
                            continue;
                        }
                        value
                    }
                    (Some(_), None, Some(_)) => continue,
                    (None, ..) => {
                        let Some(beside) = later.next() else {
                            continue;
                        };
                        let was = beside.before.map(|at| of(&then, &self.before, at));
                        let inside = was[0] == was[1];
                        let value = around(was, grows);
                        let made = around(beside.after.map(|at| of(&made, &self.after, at)), grows);
                        if value == made || shown != made || value.is_some() && !inside {
                            continue;
                        }
                        value
                    }
                };
                let end = spot.start + spot.width;
                match painted.last_mut() {
                    Some(last)
                        if last.name == name
                            && last.end == spot.start
                            && last.value.as_ref() == value =>
                    {
                        last.end = end;
                    }
                    _ => painted.push(Paint {
                        name: name.to_owned(),
                        start: spot.start,
                        end,
                        value: value.cloned(),
                    }),
                }
            }
        }
        painted
    }
}

fn beside(spots: &[Spot]) -> Vec<Beside> {
    let mut found: Vec<Beside> = Vec::new();
    let mut last = Beside::default();
    for spot in spots {
        if spot.was == Was::NOTHING {
            found.push(last);
        }
        last.before[0] = spot.was.before.or(last.before[0]);
        last.after[0] = spot.was.after.or(last.after[0]);
    }
    let mut at = found.len();
    for spot in spots.iter().rev() {
        if spot.was == Was::NOTHING {
            at -= 1;
            found[at].before[1] = last.before[1];
            found[at].after[1] = last.after[1];
        }
        last.before[1] = spot.was.before.or(last.before[1]);
        last.after[1] = spot.was.after.or(last.after[1]);
    }
    found
}

#[derive(Default)]
struct Gaps {
    found: BTreeMap<usize, Vec<usize>>,
    left: Option<(usize, usize)>,
    lost: Vec<usize>,
}

impl Gaps {
    fn close(&mut self, right: Option<(usize, usize)>) {
        let (Some(first), Some(last)) = (self.lost.first(), self.lost.last()) else {
            return;
        };
        let gap = match (self.left, right) {
            (Some((from, _)), Some((to, next))) if first - from > to - last => next,
            (Some((_, gap)), _) => gap,
            (None, Some((_, next))) => next,
            (None, None) => 0,
        };
        self.found.entry(gap).or_default().append(&mut self.lost);
    }

    fn pass(&mut self, at: usize, shown: usize, gap: usize) {
        self.close(Some((at, shown)));
        self.left = Some((at, gap));
    }
}

struct Splice {
    at: usize,
    delete: usize,
    insert: Vec<(ObjId, Held)>,
}

struct Paint {
    name: String,
    start: usize,
    end: usize,
    value: Option<ScalarValue>,
}

#[derive(Default)]
pub(crate) struct Rewrite {
    splices: Vec<Splice>,
    marks: Vec<Paint>,
    returned: Vec<(usize, usize)>,
    opening: Option<usize>,
    stands: Vec<(ObjId, ObjId)>,
}

impl Rewrite {
    fn whole(units: Units) -> Self {
        let mut marks = Vec::new();
        for mark in &units.marks {
            let painted = |start, end, value| Paint {
                start,
                end,
                value: Some(value),
                name: mark.name().to_owned(),
            };
            let first = units.items.partition_point(|unit| unit.start < mark.start);
            let inside = units.items[first..].iter();
            let inside = inside.take_while(|unit| unit.start < mark.end);
            let named = inside.filter_map(|unit| {
                let value = mark_kept(mark.name(), mark.value(), &unit.id)?;
                Some(painted(unit.start, unit.start + unit.width, value))
            });
            let known = marks.len();
            marks.extend(named);
            if marks.len() == known {
                marks.push(painted(mark.start, mark.end, mark.value().clone()));
            }
        }
        Self {
            marks,
            returned: Vec::new(),
            opening: None,
            stands: Vec::new(),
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

    pub(crate) fn write(
        self,
        doc: &mut AutoCommit,
        sequence: &ObjId,
        heads: &[ChangeHash],
        copies: &mut Made,
    ) -> Result<(), Error> {
        let text = doc.object_type(sequence)? == ObjType::Text;
        copies.0.extend(self.stands);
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
    mut marks: Vec<Paint>,
    returned: &[(usize, usize)],
) -> Result<(), Error> {
    let mut now = doc.marks(sequence)?;
    now.sort_by_key(|mark| mark.start);
    let now = by_name(&now);
    let asked: BTreeSet<String> = marks.iter().map(|mark| mark.name.clone()).collect();
    for name in now.keys().filter(|name| !asked.contains(**name)) {
        marks.extend(returned.iter().map(|(start, end)| Paint {
            name: (*name).to_owned(),
            start: *start,
            end: *end,
            value: None,
        }));
    }
    for painted in marks {
        let there = now
            .get(painted.name.as_str())
            .map_or(&[][..], Vec::as_slice);
        if already(there, &painted) {
            continue;
        }
        let Paint {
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

pub(crate) fn put(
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
            let known = model::child(doc, map, key).filter(|_| kind == ObjType::Map);
            let mut readers = known.map_or_else(Vec::new, |known| doc.keys(known).collect());
            readers.retain(|key| key.starts_with(READERS));
            let made = doc.put_object(map, key, kind)?;
            revive(doc, (kind, &from), heads, &made, copies)?;
            for reader in readers {
                doc.put(&made, reader, "")?;
            }
            copies.0.push((from, made));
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
    for (key, value) in fields(doc, from, Some(heads)) {
        put(doc, made, &key, value, heads, copies)?;
    }
    Ok(())
}
