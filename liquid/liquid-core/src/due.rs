use crate::chart_axis::{date_of, day_of};
use crate::{
    BlockId, Cell, Error, FieldId, KeptKind, Ran, RowId, Store, Trigger, Workspace, Write,
    database,
    history::{DateWriter, Header},
    model,
};
use automerge::{AutoCommit, ChangeHash, ObjId, ReadDoc, transaction::Transactable};
use serde::{Deserialize, Serialize};

pub(crate) fn carried_key(field: &FieldId) -> String {
    format!("carried-date:{field}")
}

pub(crate) fn carry(
    doc: &mut AutoCommit,
    entry: &ObjId,
    field: &FieldId,
    by_person: bool,
) -> Result<(), Error> {
    let key = carried_key(field);
    database::drop_key(doc, entry, &key)?;
    Ok(doc.put(entry, key, by_person)?)
}

fn stayed(doc: &AutoCommit, entry: &ObjId, then: &ObjId, mut live: ObjId) -> Option<bool> {
    while live != *then {
        let by = doc.get_change_by_hash(&doc.hash_for_opid(&live)?)?;
        let (was, before) = doc.get_at(entry, model::DELETED, by.deps()).ok()??;
        if was.as_bool() != Some(false) {
            return Some(false);
        }
        live = before;
    }
    Some(true)
}

pub(crate) fn direct(
    doc: &AutoCommit,
    table: &BlockId,
    row: &RowId,
    field: &FieldId,
) -> Option<(i64, ObjId, ObjId)> {
    let entry = database::any_row(doc, table, row)?;
    let cells = model::child(doc, &entry, database::CELLS)?;
    let (_, id) = doc.get(&cells, field.as_str()).ok()??;
    let hash = doc.hash_for_opid(&id)?;
    let (_, live) = doc.get(&entry, model::DELETED).ok()??;
    let then = doc.get_at(&entry, model::DELETED, [hash]).ok()??.1;
    if !stayed(doc, &entry, &then, live)? {
        return None;
    }
    let at = written_by_person(doc, &entry, field, hash)?;
    Some((at, cells, id))
}

pub(crate) fn written_by_person(
    doc: &AutoCommit,
    entry: &ObjId,
    field: &FieldId,
    hash: ChangeHash,
) -> Option<i64> {
    let change = doc.get_change_by_hash(&hash)?;
    let header: Header = serde_json::from_str(change.message()?).ok()?;
    let written = header.date_writer?;
    let carried = doc.get_at(entry, carried_key(field), [hash]).ok()?;
    let by_person = match carried.filter(|(_, id)| doc.hash_for_opid(id) == Some(hash)) {
        Some((by_person, _)) => by_person.as_bool()?,
        None => {
            written == DateWriter::Person
                && matches!(
                    crate::review_lines::thread_of(&header.actor),
                    crate::Actor::Person(_)
                )
        }
    };
    by_person.then(|| change.timestamp())
}

#[derive(Serialize, Deserialize)]
struct Scan {
    at: i64,
    day: i64,
    heads: Vec<ChangeHash>,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Clock {
    start: i64,
    scans: Vec<Scan>,
    partial: Option<(i64, RowId)>,
}

impl Clock {
    pub(crate) fn start(start: i64) -> String {
        serde_json::json!(Self {
            start,
            scans: Vec::new(),
            partial: None,
        })
        .to_string()
    }
}

impl Trigger {
    pub(crate) fn scheduled(&self) -> bool {
        matches!(self, Self::DateComes(..) | Self::TimeComes(..))
    }
}

impl<S: Store> Workspace<S> {
    pub fn run_due(&mut self) -> Result<Vec<Ran>, Error> {
        self.few_due(usize::MAX).map(|(runs, ..)| runs)
    }
    pub fn few_due(&mut self, limit: usize) -> Result<(Vec<Ran>, bool, Option<i64>), Error> {
        self.due_at(self.moment().at, limit)
    }
    #[cfg(feature = "test-clock")]
    pub fn due_after(&mut self, minutes: i64) -> Result<Vec<Ran>, Error> {
        self.due_at(self.moment().at + 60 * minutes, usize::MAX)
            .map(|(runs, ..)| runs)
    }
    fn due_at(&mut self, now: i64, limit: usize) -> Result<(Vec<Ran>, bool, Option<i64>), Error> {
        let mut ran = Vec::new();
        let stamp = self.changes;
        let zone = self.zone().0;
        let place = zone.iana_name().unwrap_or_default();
        let cached = self
            .next_date
            .as_ref()
            .filter(|(version, name, next)| *version == stamp && name == place && *next > now);
        let waiting = cached.is_some();
        let mut next = cached.map_or(i64::MAX, |entry| entry.2);
        for mut automation in self.automations()? {
            let Some(trigger) = automation.setup.trigger.as_ref().filter(|t| t.scheduled()) else {
                continue;
            };
            if !automation.on || automation.attention.is_some() || automation.template.is_some() {
                continue;
            }
            let key = automation.id.to_string();
            let Some(value) = self.store.kept(KeptKind::Clock, &key)? else {
                continue;
            };
            let Ok(mut clock) = serde_json::from_str::<Clock>(&value) else {
                let reset = Write::Keep {
                    kind: KeptKind::Clock,
                    id: key,
                    value: Some(Clock::start(now)),
                };
                self.store.write_indexed(&[reset], &[])?;
                self.next_date = None;
                let error = Error::Storage("Unreadable Automation clock".into());
                ran.push(crate::automation::failed(&automation, error));
                continue;
            };
            let last = clock.scans.last();
            let after = last.map_or(clock.start, |scan| scan.at);
            let mut day = last.map_or(0, |scan| scan.day);
            let backwards = after > now;
            if backwards {
                self.next_date = None;
                clock.start = clock.start.min(now);
                day = 0;
            }
            let mut heads = Vec::new();
            let local = |date: &str, minute: u16| {
                let date = date.parse::<jiff::civil::Date>().ok()?;
                let at = date.at((minute / 60) as i8, (minute % 60) as i8, 0, 0);
                Some(
                    at.to_zoned_datetime(zone.clone())
                        .ok()?
                        .timestamp()
                        .as_second(),
                )
            };
            let mut due = Vec::new();
            match trigger {
                Trigger::DateComes(table, field, minute) => {
                    if waiting && !backwards {
                        continue;
                    }
                    let (doc, index) = match self.table_index(table) {
                        Ok(held) => held,
                        Err(error) => {
                            ran.push(crate::automation::failed(&automation, error));
                            continue;
                        }
                    };
                    heads = doc.base_heads();
                    for row in &index.rows {
                        let Some(Cell::Date(value)) = row.cells.get(field.as_str()) else {
                            continue;
                        };
                        let (time, written) = if value.len() == 10 {
                            (local(value, *minute), day_of(value))
                        } else {
                            (crate::zone::instant(value).map(|t| t.as_second()), 0)
                        };
                        let Some(time) = time.filter(|t| *t > clock.start) else {
                            continue;
                        };
                        if time > now {
                            next = next.min(time);
                            continue;
                        }
                        if clock
                            .partial
                            .as_ref()
                            .is_some_and(|(at, id)| (time, &row.id) <= (*at, id))
                        {
                            continue;
                        }
                        let passed =
                            |scan: &Scan| time <= scan.at || (written != 0 && written <= scan.day);
                        if clock
                            .scans
                            .iter()
                            .any(|scan| passed(scan) && scan.heads == heads)
                        {
                            continue;
                        }
                        let Some((at, cells, id)) = direct(doc, table, &row.id, field) else {
                            continue;
                        };
                        let local = matches!(&id,ObjId::Id(_,actor,_) if actor == doc.get_actor());
                        if at < time
                            && clock.scans.iter().all(|scan| {
                                !passed(scan)
                                    || ((!local || scan.at > after)
                                        && model::has_all(doc, &scan.heads)
                                        && doc
                                            .get_at(&cells, field.as_str(), &scan.heads)
                                            .is_ok_and(|was| was.is_none_or(|(_, old)| old != id)))
                            })
                        {
                            due.push((time, row.id.clone(), written));
                        }
                    }
                    due.sort_unstable();
                }
                Trigger::TimeComes(_, minute, repeat) => {
                    let today = self.zone().day(now);
                    let occurrence = |current: i64| {
                        let date = date_of(current);
                        let week = (current + 3).rem_euclid(7) + 1;
                        let matches = match repeat {
                            crate::Repeat::Daily => true,
                            crate::Repeat::Weekdays => week <= 5,
                            crate::Repeat::Weekly(n) => week == i64::from(*n),
                            crate::Repeat::Monthly(n) => date[8..].parse::<u8>() == Ok(*n),
                        };
                        matches.then(|| local(&date, *minute)).flatten()
                    };
                    if let Some(time) = (today..=today + 62)
                        .filter_map(occurrence)
                        .find(|at| *at > now)
                    {
                        next = next.min(time);
                    }
                    for current in (today - 62..=today).rev() {
                        if let Some(time) = occurrence(current)
                            && time <= now
                        {
                            if time > after
                                && current > day
                                && clock.scans.iter().all(|scan| scan.day != current)
                            {
                                due.push((time, RowId::new()?, current));
                            }
                            break;
                        }
                    }
                }
                _ => continue,
            }
            if !due.is_empty() && due.len().saturating_add(ran.len()) >= limit {
                return Ok((ran, true, Some(now)));
            }
            let mark = |clock: &Clock| Write::Keep {
                kind: KeptKind::Clock,
                id: key.clone(),
                value: Some(serde_json::json!(clock).to_string()),
            };
            let mut course = crate::automation::Course::default();
            let mut stopped = Default::default();
            for (time, row, written) in due {
                day = day.max(written);
                if matches!(trigger, Trigger::TimeComes(..)) {
                    clock.scans.retain(|scan| scan.at > now);
                    clock.scans.push(Scan {
                        at: now,
                        day,
                        heads: vec![],
                    });
                } else {
                    clock.partial = Some((time, row.clone()));
                }
                let passed = mark(&clock);
                if course.scheduled.is_some() {
                    automation.last = self.stored_automation(&automation.id)?.and_then(|a| a.last);
                }
                self.pending.push(passed.clone());
                let mut results = self.run_triggered(
                    std::slice::from_ref(&automation),
                    &row,
                    &course,
                    &mut stopped,
                );
                if course.scheduled.is_none()
                    && let Some(Ok(Some(id))) = results.last().map(|run| &run.outcome)
                {
                    course.scheduled = Some(id.clone());
                }
                if results.last().is_none_or(|run| run.outcome.is_err()) {
                    self.pending.retain(|w| {
                        !matches!(
                            w,
                            Write::Keep {
                                kind: KeptKind::Clock,
                                ..
                            }
                        )
                    });
                    self.store.write_indexed(&[passed], &[])?;
                }
                if let Some(result) = results.last_mut()
                    && now - time >= 60
                {
                    result.notices.push(format!(
                        "This run was due at {}.",
                        crate::zone::local_time(time)
                    ));
                }
                ran.extend(results);
            }
            if clock.partial.take().is_some() || backwards {
                clock.scans.retain(|scan| scan.at > now);
                clock.scans.push(Scan {
                    at: now,
                    day,
                    heads,
                });
                self.store.write_indexed(&[mark(&clock)], &[])?;
            }
        }
        if !waiting && ran.is_empty() && stamp == self.changes {
            self.next_date = Some((stamp, place.to_owned(), next));
        }
        Ok((ran, false, (next != i64::MAX).then_some(next)))
    }
}
