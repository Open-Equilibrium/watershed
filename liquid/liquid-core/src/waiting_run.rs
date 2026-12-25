use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use automerge::ChangeHash;
use serde::{Deserialize, Serialize};

use crate::ai_mark::MarkState;
use crate::assign::{digest, fingerprint, known};
use crate::automation::{AUTOMATIONS, Course, LAST, Told, encode};
use crate::clock::now_ms;
use crate::database::{FIELDS, ROWS, SEVERAL};
use crate::fill::Fill;
use crate::model::{BLOCKS, DELETED, KIND, TABLES};
use crate::revision_changes::written_paths;
use crate::store::{KeptKind, Store, Write};
use crate::told_name::quoted;
use crate::{
    ActionId, Automation, AutomationId, BlockId, Cell, Changed, Document, Error, FieldId,
    Permission, RoleId, RowId, Step, Workspace,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AskState {
    Unconfirmed,
    Ready,
    Due,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Waiting {
    pub id: String,
    pub automation: AutomationId,
    pub name: String,
    pub table: BlockId,
    pub row: RowId,
    pub title: String,
    pub at: i64,
    pub state: AskState,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenRow {
    pub automation: AutomationId,
    pub table: BlockId,
    pub row: RowId,
    pub needs: Vec<FieldId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowsWaiting {
    pub computer: String,
    pub rows: usize,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct WaitingRun {
    pub(crate) id: String,
    pub(crate) at: i64,
    pub(crate) first: ActionId,
    pub(crate) automation: AutomationId,
    pub(crate) role: RoleId,
    pub(crate) name: String,
    pub(crate) setup: String,
    pub(crate) test: bool,
    pub(crate) alone: bool,
    pub(crate) once: bool,
    pub(crate) table: BlockId,
    pub(crate) row: RowId,
    pub(crate) cause: Option<ActionId>,
    pub(crate) next: usize,
    pub(crate) until: Option<usize>,
    pub(crate) needs: Vec<FieldId>,
    pub(crate) open: Vec<FieldId>,
    pub(crate) filled: Vec<FieldId>,
    pub(crate) confirmed: bool,
    pub(crate) question: u64,
    pub(crate) asked: Option<String>,
    pub(crate) failures: u32,
    pub(crate) failed: Option<String>,
    #[serde(default)]
    pub(crate) tried: Option<String>,
}

type Place = (BlockId, RowId, AutomationId);

fn run_key((table, row): (&BlockId, &RowId), automation: &AutomationId) -> String {
    format!("{table} {row} {automation}")
}

fn place_of(key: &str) -> Option<Place> {
    let mut parts = key.split(' ');
    let (table, row, automation) = (parts.next()?, parts.next()?, parts.next()?);
    Some((
        BlockId::stored(table),
        RowId::stored(row),
        AutomationId::stored(automation),
    ))
}

fn reached(path: &[String]) -> Option<String> {
    let path: Vec<&str> = path.iter().map(String::as_str).collect();
    match path[..] {
        [BLOCKS, table, ROWS, row, ..] => Some(format!("{table} {row} ")),
        [BLOCKS, table, FIELDS, .., KIND | SEVERAL | DELETED] | [TABLES, table, DELETED] => {
            Some(format!("{table} "))
        }
        [AUTOMATIONS, _, key] if key != LAST => Some(String::new()),
        _ => None,
    }
}

fn is_under(key: &str, reached: &HashSet<String>) -> bool {
    let mut prefixes = key.match_indices(' ').map(|(at, _)| &key[..=at]);
    reached.contains("") || prefixes.any(|prefix| reached.contains(prefix))
}

pub(crate) enum Stage {
    Changed,
    Over,
    Rests,
    NeedsPerson(Vec<FieldId>),
    GoesOn,
    Failed(String),
    Unconfirmed,
    Asks,
}

type Staged = (WaitingRun, Result<Stage, Error>);

pub(crate) struct Approved {
    pub(crate) automation: Automation,
    print: String,
}

impl WaitingRun {
    pub(crate) fn new(
        automation: &Automation,
        (table, row): (&BlockId, &RowId),
        course: &Course,
        first: &ActionId,
    ) -> Result<Self, Error> {
        Ok(Self {
            id: match &course.id {
                Some(id) => id.clone(),
                None => ActionId::new()?.to_string(),
            },
            at: now_ms(),
            first: first.clone(),
            automation: automation.id.clone(),
            role: automation.role.clone(),
            name: automation.setup.name.clone(),
            setup: fingerprint(automation)?,
            test: course.test,
            alone: course.alone,
            once: false,
            table: table.clone(),
            row: row.clone(),
            cause: course.cause.clone(),
            next: course.from,
            until: course.until,
            needs: Vec::new(),
            open: course.open.clone(),
            filled: course.filled.clone(),
            confirmed: course.test || course.run.is_some(),
            question: course.question,
            asked: None,
            failures: 0,
            failed: None,
            tried: None,
        })
    }

    pub(crate) fn place(&self) -> (&BlockId, &RowId) {
        (&self.table, &self.row)
    }

    fn keep(&self, value: Option<String>) -> Write {
        Write::Keep {
            kind: KeptKind::Run,
            id: run_key(self.place(), &self.automation),
            value,
        }
    }

    pub(crate) fn write(&self) -> Result<Write, Error> {
        Ok(self.keep(Some(encode(self)?)))
    }

    pub(crate) fn removal(&self) -> Write {
        self.keep(None)
    }

    pub(crate) fn course(&self) -> Course {
        Course {
            id: Some(self.id.clone()),
            run: Some(self.first.clone()),
            from: self.next,
            until: self.until,
            cause: self.cause.clone(),
            test: self.test,
            alone: self.alone,
            question: self.question,
            open: self.open.clone(),
            filled: self.filled.clone(),
            waited: Some(Box::new(self.clone())),
        }
    }

    pub(crate) fn tries_again(&mut self) -> bool {
        self.failures = 0;
        self.failed.take().is_some()
    }
}

pub(crate) fn fill_at(automation: &Automation, at: usize) -> Option<&Fill> {
    match &automation.setup.steps.get(at)?.act {
        Step::Fill(fill) => Some(fill),
        _ => None,
    }
}

const UNREADABLE: &str = "Liquid cannot read what this row waits for";

impl<S: Store> Workspace<S> {
    pub fn set_computer(&mut self, name: &str) {
        name.clone_into(&mut self.computer);
    }

    pub(crate) fn known_replica(&mut self) -> Result<Option<String>, Error> {
        if self.replica.is_none() {
            self.replica = self.store.kept(KeptKind::Replica, "")?;
        }
        Ok(self.replica.clone())
    }

    pub(crate) fn replica(&mut self) -> Result<String, Error> {
        if let Some(known) = self.known_replica()? {
            return Ok(known);
        }
        let own = ActionId::new()?.to_string();
        self.store.migrate(&[Write::Keep {
            kind: KeptKind::Replica,
            id: String::new(),
            value: Some(own.clone()),
        }])?;
        self.replica = Some(own.clone());
        Ok(own)
    }

    pub fn rows_waiting(&mut self, table: &BlockId) -> Result<Vec<RowsWaiting>, Error> {
        let own = self.known_replica()?;
        let mut found: BTreeMap<String, usize> = BTreeMap::new();
        for row in &self.table_index(table)?.1.rows {
            let marks = row.marks.values();
            let computers: BTreeSet<&str> = marks
                .filter_map(|mark| mark.waits_elsewhere(own.as_deref()))
                .collect();
            for computer in computers {
                *found.entry(computer.to_owned()).or_default() += 1;
            }
        }
        let waiting = found.into_iter();
        Ok(waiting
            .map(|(computer, rows)| RowsWaiting { computer, rows })
            .collect())
    }

    pub(crate) fn tell_own_waits(&mut self, rows: &mut [crate::Row]) -> Result<(), Error> {
        let waits = rows.iter_mut().flat_map(|row| &mut row.marks);
        let mut waits = waits
            .filter_map(|(_, mark)| match &mut mark.state {
                MarkState::Waits { replica, here, .. } => Some((replica, here)),
                _ => None,
            })
            .peekable();
        if waits.peek().is_some() {
            let own = self.known_replica()?;
            waits.for_each(|(replica, here)| *here = own.as_ref() == Some(replica));
        }
        Ok(())
    }

    pub(crate) fn waiting_runs(&mut self, prefix: &str) -> Result<Vec<WaitingRun>, Error> {
        let stored = self.store.kept_under(KeptKind::Run, prefix)?;
        let read = stored
            .iter()
            .filter_map(|(_, stored)| serde_json::from_str(stored).ok());
        Ok(read.map(|run| self.with_tries(run)).collect())
    }

    pub(crate) fn values_print(
        &mut self,
        (table, row): (&BlockId, &RowId),
    ) -> Result<String, Error> {
        let (_, index) = self.table_index(table)?;
        let cells = index.cells(row).ok_or(Error::NotFound)?;
        let filled = cells
            .iter()
            .filter(|(_, cell)| !matches!(cell, Cell::Empty));
        Ok(digest(&encode(&filled.collect::<BTreeMap<_, _>>())?))
    }

    fn with_tries(&mut self, mut run: WaitingRun) -> WaitingRun {
        if run.failures > 0
            && let Ok(now) = self.values_print(run.place())
            && run.tried != Some(now)
        {
            run.tries_again();
        }
        run
    }

    pub(crate) fn rows_kept(
        &mut self,
        automation: &AutomationId,
        table: &BlockId,
    ) -> Result<Vec<RowId>, Error> {
        let stored = self.store.kept_under(KeptKind::Run, &format!("{table} "))?;
        let places = stored.iter().filter_map(|(key, _)| place_of(key));
        Ok(places
            .filter(|(_, _, of)| of == automation)
            .map(|(_, row, _)| row)
            .collect())
    }

    pub(crate) fn unreadable_runs(&mut self, prefix: &str) -> Result<Vec<String>, Error> {
        let stored = self.store.kept_under(KeptKind::Run, prefix)?.into_iter();
        Ok(stored
            .filter(|(_, stored)| serde_json::from_str::<WaitingRun>(stored).is_err())
            .map(|(key, _)| key)
            .collect())
    }

    pub(crate) fn reaches_runs(
        &mut self,
        changes: &[(Document, ChangeHash)],
    ) -> Result<bool, Error> {
        for (document, hash) in changes {
            let whole = match document {
                Document::Table(table) => format!("{table} "),
                Document::Workspace => String::new(),
                _ => continue,
            };
            if !self.store.keeps_under(KeptKind::Run, &whole)? {
                continue;
            }
            let paths = written_paths(self.doc(document)?, hash);
            let reached: HashSet<String> = paths.iter().filter_map(|path| reached(path)).collect();
            let within = match reached.iter().next() {
                None => continue,
                Some(only) if reached.len() == 1 => only,
                Some(_) => &whole,
            };
            let kept = self.store.kept_under(KeptKind::Run, within)?;
            if kept.iter().any(|(key, _)| is_under(key, &reached)) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(crate) fn run_on(
        &mut self,
        automation: &AutomationId,
        place: (&BlockId, &RowId),
    ) -> Result<Option<WaitingRun>, Error> {
        let stored = (self.store).kept(KeptKind::Run, &run_key(place, automation))?;
        let read = stored.map(|stored| serde_json::from_str(&stored));
        let read = read.transpose();
        let read = read.map_err(|_| Error::Refused(UNREADABLE.into()))?;
        Ok(read.map(|run| self.with_tries(run)))
    }

    pub(crate) fn waiting_run(&mut self, id: &str) -> Result<Option<WaitingRun>, Error> {
        let mut kept = self.waiting_runs("")?.into_iter();
        Ok(kept.find(|run| run.id == id))
    }

    pub(crate) fn wait(
        &mut self,
        automation: &Automation,
        place: (&BlockId, &RowId),
        course: &Course,
        first: &ActionId,
        needs: Vec<FieldId>,
    ) -> Result<(), Error> {
        let mut run = match &course.waited {
            Some(run) => run.as_ref().clone(),
            None if self.run_on(&automation.id, place)?.is_some() => {
                let title = self.title_for(&automation.role, place.0, place.1)?;
                let busy = format!("{} already waits for AI in this Automation", quoted(&title));
                return Err(Error::Refused(busy));
            }
            None => WaitingRun::new(automation, place, course, first)?,
        };
        run.next = course.from;
        run.open.clone_from(&course.open);
        run.filled.clone_from(&course.filled);
        run.needs = needs;
        run.asked = None;
        run.tries_again();
        self.pending.push(run.write()?);
        Ok(())
    }

    pub(crate) fn approved(&mut self, id: &AutomationId) -> Result<Option<Approved>, Error> {
        let automation = known(self.automation(id))?;
        automation
            .map(|automation| {
                Ok(Approved {
                    print: fingerprint(&automation)?,
                    automation,
                })
            })
            .transpose()
    }

    pub(crate) fn stage(
        &mut self,
        run: &WaitingRun,
        approved: Option<&Approved>,
    ) -> Result<Stage, Error> {
        let Some(Approved { automation, print }) = approved else {
            return Ok(Stage::Over);
        };
        if *print != run.setup {
            return Ok(Stage::Changed);
        }
        let found = known(self.table_index(&run.table))?;
        let row = found.filter(|(_, index)| index.cells(&run.row).is_some());
        let Some((_, index)) = row else {
            return Ok(Stage::Over);
        };
        if (index.outside(&run.row)).is_some_and(crate::OutsideState::withheld) {
            return Ok(Stage::Over);
        }
        if !automation.on && !run.test && !run.once {
            return Ok(Stage::Rests);
        }
        if !run.needs.is_empty() {
            let mut needs = run.needs.clone();
            needs.retain(|field| !index.chosen_by_person(&run.row, field));
            return Ok(match needs.is_empty() {
                true => Stage::GoesOn,
                false => Stage::NeedsPerson(needs),
            });
        }
        let Some(fill) = fill_at(automation, run.next) else {
            return Ok(Stage::Over);
        };
        if self.empty_fields(&run.table, &run.row, fill)?.is_empty() {
            return Ok(Stage::GoesOn);
        }
        Ok(match (&run.failed, run.confirmed) {
            (Some(reason), _) => Stage::Failed(reason.clone()),
            (None, false) => Stage::Unconfirmed,
            (None, true) => Stage::Asks,
        })
    }

    pub(crate) fn staged_runs(&mut self) -> Result<Vec<Staged>, Error> {
        let mut approved = HashMap::new();
        let mut found = Vec::new();
        for run in self.waiting_runs("")? {
            if !approved.contains_key(&run.automation) {
                let known = self.approved(&run.automation)?;
                approved.insert(run.automation.clone(), known);
            }
            let known = approved.get(&run.automation).and_then(Option::as_ref);
            let stage = self.stage(&run, known);
            found.push((run, stage));
        }
        found.sort_by_key(|(run, _)| (run.failures, run.at));
        Ok(found)
    }

    pub fn asks(&mut self) -> Result<Vec<Waiting>, Error> {
        let mut found = Vec::new();
        for (run, stage) in self.staged_runs()? {
            let state = match stage {
                Ok(Stage::Rests | Stage::NeedsPerson(_)) => continue,
                Ok(Stage::Changed | Stage::Over | Stage::GoesOn) => AskState::Due,
                Ok(Stage::Failed(reason)) => AskState::Failed(reason),
                Ok(Stage::Unconfirmed) => AskState::Unconfirmed,
                Ok(Stage::Asks) => AskState::Ready,
                Err(_) => AskState::Failed("Liquid cannot read this row now".into()),
            };
            let title = self.title_for(&run.role, &run.table, &run.row).ok();
            found.push(Waiting {
                id: run.id,
                automation: run.automation,
                name: run.name,
                table: run.table,
                row: run.row,
                title: title.unwrap_or_default(),
                at: run.at,
                state,
            });
        }
        for id in self.unreadable_runs("")? {
            let Some((table, row, automation)) = place_of(&id) else {
                continue;
            };
            let setup = known(self.automation(&automation))?;
            let title = setup
                .as_ref()
                .and_then(|setup| self.title_for(&setup.role, &table, &row).ok());
            found.push(Waiting {
                id,
                automation,
                name: setup.map(|known| known.setup.name).unwrap_or_default(),
                table,
                row,
                title: title.unwrap_or_default(),
                at: 0,
                state: AskState::Failed(UNREADABLE.into()),
            });
        }
        Ok(found)
    }

    pub fn open_rows(&mut self) -> Result<Vec<OpenRow>, Error> {
        let staged = self.staged_runs()?.into_iter();
        Ok(staged
            .filter_map(|(run, stage)| match stage {
                Ok(Stage::NeedsPerson(needs)) => Some(OpenRow {
                    automation: run.automation,
                    table: run.table,
                    row: run.row,
                    needs,
                }),
                _ => None,
            })
            .collect())
    }

    pub fn confirm_asks(
        &mut self,
        confirmed: &[String],
        declined: &[String],
    ) -> Result<Vec<Changed>, Error> {
        let mut writes = self.stopped_starts(|id, _| id.is_some_and(|id| declined.contains(id)))?;
        let mut changed = Vec::new();
        if !writes.is_empty() {
            changed.push(Changed::Starts);
        }
        let mut stopped = Vec::new();
        for mut run in self.waiting_runs("")? {
            if declined.contains(&run.id) {
                stopped.push(run);
            } else if confirmed.contains(&run.id) && (run.tries_again() || !run.confirmed) {
                run.confirmed = true;
                writes.push(run.write()?);
            }
        }
        let mut unreadable = self.unreadable_runs("")?;
        unreadable.retain(|id| confirmed.contains(id) || declined.contains(id));
        changed.extend(self.end_runs(&stopped)?);
        for id in unreadable {
            let ended = self.end_unreadable(&id, !declined.contains(&id));
            changed.extend(ended.inspect_err(|_| self.rollback())?);
        }
        self.store.migrate(&writes)?;
        Ok(changed)
    }

    fn end_unreadable(&mut self, id: &str, again: bool) -> Result<Vec<Changed>, Error> {
        let (table, row, automation) = place_of(id).ok_or(Error::NotFound)?;
        self.pending.push(Write::Keep {
            kind: KeptKind::Run,
            id: id.to_owned(),
            value: None,
        });
        if again
            && let Some(automation) = known(self.automation(&automation))?
            && let Some(changed) = self.fill_again(&automation, &row)?
        {
            return Ok(changed);
        }
        let cleared = self.clear_waits(&automation, (&table, &row), None)?;
        self.end_waits(
            &automation,
            Permission::Owner,
            cleared.then_some(table),
            Told::default(),
        )
    }

    pub(crate) fn still_goes(&mut self, runs: &[&ActionId]) -> Result<bool, Error> {
        if runs.is_empty() {
            return Ok(false);
        }
        let mut waiting = self.waiting_runs("")?.into_iter();
        let starts = self.stopped_starts(|_, run| run.is_some_and(|run| runs.contains(&run)))?;
        Ok(!starts.is_empty() || waiting.any(|run| runs.contains(&&run.first)))
    }

    pub(crate) fn stop_reverted(
        &mut self,
        runs: &[&ActionId],
        touched: &mut Vec<Document>,
    ) -> Result<Vec<Changed>, Error> {
        if runs.is_empty() {
            return Ok(Vec::new());
        }
        let mut changed = Vec::new();
        let starts = self.stopped_starts(|_, run| run.is_some_and(|run| runs.contains(&run)))?;
        if !starts.is_empty() {
            self.pending.extend(starts);
            changed.push(Changed::Starts);
        }
        let mut ended = self.waiting_runs("")?;
        ended.retain(|run| runs.contains(&&run.first));
        let gone: HashSet<&str> = ended.iter().map(|run| run.id.as_str()).collect();
        for run in &ended {
            self.pending.push(run.removal());
            let fields = self.drop_waits(&run.automation, run.place(), None)?;
            if fields.is_empty() {
                continue;
            }
            self.mark_others((&run.automation, &gone), run.place(), &fields)?;
            let table = Changed::Table(run.table.clone());
            if !changed.contains(&table) {
                touched.push(Document::Table(run.table.clone()));
                changed.push(table);
            }
        }
        Ok(changed)
    }

    pub(crate) fn clear_waits(
        &mut self,
        automation: &AutomationId,
        (table, row): (&BlockId, &RowId),
        only: Option<&[FieldId]>,
    ) -> Result<bool, Error> {
        let fields = self.drop_waits(automation, (table, row), only)?;
        if !fields.is_empty() {
            self.mark_others((automation, &HashSet::new()), (table, row), &fields)?;
        }
        Ok(!fields.is_empty())
    }

    fn drop_waits(
        &mut self,
        automation: &AutomationId,
        (table, row): (&BlockId, &RowId),
        only: Option<&[FieldId]>,
    ) -> Result<Vec<FieldId>, Error> {
        let own = self.known_replica()?;
        let found = known(self.table_index(table))?;
        let marks = found.and_then(|(_, index)| index.marks(row));
        let waits = marks.into_iter().flatten().filter(|(_, mark)| {
            mark.automation == *automation
                && matches!(mark.state, MarkState::Waits { .. })
                && mark.waits_elsewhere(own.as_deref()).is_none()
        });
        let mut fields: Vec<_> = waits.map(|(field, _)| FieldId::stored(field)).collect();
        fields.retain(|field| only.is_none_or(|only| only.contains(field)));
        for field in &fields {
            let (doc, index) = self.database_index(table)?;
            crate::database::clear_mark(doc, index, table, row, field)?;
        }
        Ok(fields)
    }

    fn mark_others(
        &mut self,
        (ended, gone): (&AutomationId, &HashSet<&str>),
        (table, row): (&BlockId, &RowId),
        cleared: &[FieldId],
    ) -> Result<(), Error> {
        for run in self.waiting_runs(&format!("{table} {row} "))? {
            if run.automation == *ended || gone.contains(run.id.as_str()) || !run.needs.is_empty() {
                continue;
            }
            let approved = self.approved(&run.automation)?;
            let Some(Approved { automation, .. }) = approved.filter(|now| now.print == run.setup)
            else {
                continue;
            };
            if let Some(fill) = fill_at(&automation, run.next) {
                let mut open = self.empty_fields(table, row, fill)?;
                open.retain(|field| cleared.contains(field));
                self.mark_waiting(&automation, table, row, &open)?;
            }
        }
        Ok(())
    }

    pub(crate) fn end_runs(&mut self, runs: &[WaitingRun]) -> Result<Vec<Changed>, Error> {
        let mut parts: HashMap<(&ActionId, &AutomationId), Vec<&WaitingRun>> = HashMap::new();
        for run in runs {
            let part = parts.entry((&run.first, &run.automation)).or_default();
            part.push(run);
        }
        let mut changed = vec![Changed::Asks];
        for part in parts.values() {
            let touched = self.end_part(part).inspect_err(|_| self.rollback())?;
            for table in touched {
                if !changed.contains(&table) {
                    changed.push(table);
                }
            }
        }
        Ok(changed)
    }

    fn end_part(&mut self, runs: &[&WaitingRun]) -> Result<Vec<Changed>, Error> {
        let mut table = None;
        for run in runs {
            self.pending.push(run.removal());
            if self.clear_waits(&run.automation, run.place(), None)? {
                table = Some(run.table.clone());
            }
        }
        let run = runs[0];
        let told = Told {
            cause: run.cause.clone(),
            run: Some(run.first.clone()),
            ..Told::default()
        };
        let role = Permission::Role(run.role.clone());
        self.end_waits(&run.automation, role, table, told)
    }

    fn end_waits(
        &mut self,
        automation: &AutomationId,
        role: Permission,
        cleared: Option<BlockId>,
        told: Told,
    ) -> Result<Vec<Changed>, Error> {
        let Some(table) = cleared else {
            let writes = std::mem::take(&mut self.pending);
            self.store.migrate(&writes)?;
            return Ok(Vec::new());
        };
        let touched = vec![Document::Table(table.clone())];
        let mut changed = vec![Changed::Table(table)];
        self.record_run(automation, role, touched, Vec::new(), told, &mut changed)?;
        Ok(changed)
    }
}
