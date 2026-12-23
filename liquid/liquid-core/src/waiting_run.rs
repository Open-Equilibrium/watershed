use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::{Deserialize, Serialize};

use crate::ai_mark::MarkState;
use crate::assign::{fingerprint, known};
use crate::automation::{Course, Told, encode};
use crate::fill::Fill;
use crate::proposal::now_ms;
use crate::store::{KeptKind, Store, Write};
use crate::{
    ActionId, Automation, AutomationId, BlockId, Changed, Document, Error, FieldId, Permission,
    RoleId, RowId, Step, Trigger, Workspace,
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
        })
    }

    pub(crate) fn place(&self) -> (&BlockId, &RowId) {
        (&self.table, &self.row)
    }

    fn keep(&self, value: Option<String>) -> Write {
        Write::Keep {
            kind: KeptKind::Run,
            id: format!("{} {} {}", self.table, self.row, self.automation),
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
        Ok(stored
            .iter()
            .filter_map(|(_, stored)| serde_json::from_str(stored).ok())
            .collect())
    }

    pub(crate) fn anything_waits(&mut self, fired: &[(Trigger, RowId)]) -> Result<bool, Error> {
        Ok(!fired.is_empty() && !self.store.kept_under(KeptKind::Run, "")?.is_empty())
    }

    pub(crate) fn run_on(
        &mut self,
        automation: &AutomationId,
        (table, row): (&BlockId, &RowId),
    ) -> Result<Option<WaitingRun>, Error> {
        let id = format!("{table} {row} {automation}");
        let stored = self.store.kept(KeptKind::Run, &id)?;
        Ok(stored.and_then(|stored| serde_json::from_str(&stored).ok()))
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
                let busy = format!("“{title}” already waits for AI in this Automation");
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
        self.store.migrate(&writes)?;
        changed.extend(self.end_runs(&stopped)?);
        Ok(changed)
    }

    pub(crate) fn stop_reverted(&mut self, runs: &[&ActionId]) -> Result<Vec<Changed>, Error> {
        if runs.is_empty() {
            return Ok(Vec::new());
        }
        let mut changed = Vec::new();
        let starts = self.stopped_starts(|_, run| run.is_some_and(|run| runs.contains(&run)))?;
        if !starts.is_empty() {
            self.store.migrate(&starts)?;
            changed.push(Changed::Starts);
        }
        let mut reverted = self.waiting_runs("")?;
        reverted.retain(|run| runs.contains(&&run.first));
        if !reverted.is_empty() {
            changed.extend(self.end_runs(&reverted)?);
        }
        Ok(changed)
    }

    pub(crate) fn clear_waits(
        &mut self,
        automation: &AutomationId,
        (table, row): (&BlockId, &RowId),
        only: Option<&[FieldId]>,
    ) -> Result<bool, Error> {
        let found = known(self.table_index(table))?;
        let marks = found.and_then(|(_, index)| index.marks(row));
        let waits = marks.into_iter().flatten().filter(|(_, mark)| {
            mark.automation == *automation && matches!(mark.state, MarkState::Waits { .. })
        });
        let mut fields: Vec<_> = waits.map(|(field, _)| FieldId::stored(field)).collect();
        fields.retain(|field| only.is_none_or(|only| only.contains(field)));
        for field in &fields {
            let (doc, index) = self.database_index(table)?;
            crate::database::clear_mark(doc, index, table, row, field)?;
        }
        if !fields.is_empty() {
            self.mark_others(automation, (table, row), &fields)?;
        }
        Ok(!fields.is_empty())
    }

    fn mark_others(
        &mut self,
        ended: &AutomationId,
        (table, row): (&BlockId, &RowId),
        cleared: &[FieldId],
    ) -> Result<(), Error> {
        for run in self.waiting_runs(&format!("{table} {row} "))? {
            if run.automation == *ended || !run.needs.is_empty() {
                continue;
            }
            let Some(Approved { automation, .. }) = self.approved(&run.automation)? else {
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
        let Some(table) = table else {
            let writes = std::mem::take(&mut self.pending);
            self.store.migrate(&writes)?;
            return Ok(Vec::new());
        };
        let run = runs[0];
        let told = Told {
            cause: run.cause.clone(),
            run: Some(run.first.clone()),
            ..Told::default()
        };
        let role = Permission::Role(run.role.clone());
        let touched = vec![Document::Table(table.clone())];
        self.record_run(&run.automation, role, touched, Vec::new(), told)?;
        Ok(vec![Changed::Table(table)])
    }
}
