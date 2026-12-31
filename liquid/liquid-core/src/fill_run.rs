use std::collections::{HashMap, HashSet};

use crate::assign::known;
use crate::automation::{Course, Given, Told, failed};
use crate::clock::now_ms;
use crate::fill::Asked;
use crate::local_model::{Answer, Ask};
use crate::start::interrupted;
use crate::step_condition::reads;
use crate::store::Store;
use crate::told_name::quoted;
use crate::waiting_run::{Stage, WaitingRun, fill_at};
use crate::{
    ActionId, Actor, Automation, AutomationId, AutomationStep, BlockId, Changed, Document, Error,
    FieldId, Permission, Ran, RowId, Step, Trigger, Workspace,
};

pub const MAX_FILLED_AT_ONCE: usize = 1_000;
pub const MAX_FAILURES: u32 = 3;
const MAX_REASON: usize = 500;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Asking {
    Ask(u64, Ask),
    Ran(Box<Ran>),
    Gone,
}

type EmptyRow = (RowId, usize, Vec<FieldId>);

fn first_fill(automation: &Automation) -> Option<(&BlockId, usize)> {
    let table = automation.setup.trigger.as_ref()?.table();
    let at = (0..automation.setup.steps.len()).find(|at| fill_at(automation, *at).is_some())?;
    Some((table, at))
}

enum Way {
    Free(Option<Box<Ran>>),
    Assigning,
    Waiting,
}

impl<S: Store> Workspace<S> {
    pub(crate) fn still_open(
        &mut self,
        step: &AutomationStep,
        (table, row): (&BlockId, &RowId),
        open: &[FieldId],
    ) -> Result<Vec<FieldId>, Error> {
        if open.is_empty() {
            return Ok(Vec::new());
        }
        let mut used = reads(&step.act);
        let own = match &step.act {
            Step::ChangeRows(change) if change.table == *table => change.filters.as_slice(),
            _ => &[],
        };
        used.extend(
            step.only_if
                .iter()
                .chain(own)
                .map(|asked| asked.field.clone()),
        );
        let (_, index) = self.database_index(table)?;
        index.cells(row).ok_or(Error::NotFound)?;
        let mut needs = open.to_vec();
        needs.retain(|field| used.contains(field) && !index.chosen_by_person(row, field));
        Ok(needs)
    }

    fn ended(&mut self, run: &WaitingRun, outcome: Result<(), Error>) -> Result<Ran, Error> {
        self.ended_all(std::slice::from_ref(run), outcome)
    }

    fn ended_all(&mut self, runs: &[WaitingRun], outcome: Result<(), Error>) -> Result<Ran, Error> {
        Ok(Ran {
            automation: runs[0].automation.clone(),
            name: runs[0].name.clone(),
            notices: Vec::new(),
            changed: self.end_runs(runs)?,
            outcome: outcome.map(|()| None),
        })
    }

    fn end_changed(&mut self, run: &WaitingRun) -> Result<Ran, Error> {
        let mut same = self.waiting_runs("")?;
        same.retain(|known| known.automation == run.automation && known.setup == run.setup);
        let name = quoted(&run.name);
        let told = match same.len() {
            1 => {
                let title = known(self.title_for(&run.role, &run.table, &run.row))?;
                let title = title.filter(|title| !title.is_empty());
                let row = title.map_or("a row".into(), |title| quoted(&title));
                format!("{name} was changed while {row} waited for AI, so AI left it as it was")
            }
            rows => format!(
                "{name} was changed while {rows} rows waited for AI, so AI left them as they were"
            ),
        };
        self.ended_all(&same, Err(Error::Refused(told)))
    }

    pub fn ask(&mut self, id: &str) -> Result<Asking, Error> {
        match self.waiting_run(id)? {
            Some(run) => self.take_up(&run),
            None => Ok(Asking::Gone),
        }
    }

    pub(crate) fn take_up(&mut self, run: &WaitingRun) -> Result<Asking, Error> {
        let ran = |ran| Ok(Asking::Ran(Box::new(ran)));
        let approved = self.approved(&run.automation)?;
        match self.stage(run, approved.as_ref())? {
            Stage::Changed => return ran(self.end_changed(run)?),
            Stage::Over => return ran(self.ended(run, Ok(()))?),
            Stage::GoesOn | Stage::Asks => {}
            _ => return Ok(Asking::Gone),
        }
        let automation = approved.ok_or(Error::NotFound)?.automation;
        if let Some(stopped) = self.unusable(&automation, run)? {
            return ran(stopped);
        }
        let Some(asked) = self.question(&automation, run)? else {
            return ran(self.resume(&automation, run, Given::Nothing)?);
        };
        let print = asked.print()?;
        let mut number = run.question;
        if run.asked.as_ref() != Some(&print) {
            let mut run = run.clone();
            number += 1;
            run.question = number;
            run.asked = Some(print);
            self.store.migrate(&[run.write()?])?;
        }
        Ok(Asking::Ask(number, asked.ask))
    }

    fn question(
        &mut self,
        automation: &Automation,
        run: &WaitingRun,
    ) -> Result<Option<Asked>, Error> {
        let fill = fill_at(automation, run.next).filter(|_| run.needs.is_empty());
        let Some(fill) = fill else {
            return Ok(None);
        };
        let open = self.empty_fields(&run.table, &run.row, fill)?;
        let only_if = &automation.setup.steps[run.next].only_if;
        if open.is_empty()
            || self
                .unmet(&automation.role, &run.table, &run.row, only_if)?
                .is_some()
        {
            return Ok(None);
        }
        self.asked(&run.table, &run.row, fill, &open).map(Some)
    }

    fn same_question(
        &mut self,
        automation: &Automation,
        run: &WaitingRun,
    ) -> Result<Option<Asked>, Error> {
        let Some(asked) = self.question(automation, run)? else {
            return Ok(None);
        };
        Ok((run.asked == Some(asked.print()?)).then_some(asked))
    }

    fn unusable(
        &mut self,
        automation: &Automation,
        run: &WaitingRun,
    ) -> Result<Option<Ran>, Error> {
        if !self.undone(std::slice::from_ref(&run.first))?.is_empty() {
            return Ok(Some(self.ended(run, Ok(()))?));
        }
        if let Some(broken) = self.broken_step(automation)? {
            let mut changed = self.end_runs(std::slice::from_ref(run))?;
            let mut stopped = self.stop(automation, run.cause.as_ref(), &broken);
            changed.append(&mut stopped.changed);
            stopped.changed = changed;
            return Ok(Some(stopped));
        }
        match self.permitted(automation, &run.table) {
            Ok(()) => Ok(None),
            Err(error) if interrupted(&error) => Err(error),
            Err(error) => {
                let mut ended = self.ended(run, Err(error))?;
                self.keep_failure(automation, &mut ended);
                Ok(Some(ended))
            }
        }
    }

    pub fn answer(
        &mut self,
        id: &str,
        question: u64,
        answers: &[Answer],
    ) -> Result<Option<Ran>, Error> {
        let Some(run) = self.waiting_run(id)?.filter(|run| run.question == question) else {
            return Ok(None);
        };
        let approved = self.approved(&run.automation)?;
        if !matches!(self.stage(&run, approved.as_ref())?, Stage::Asks) {
            return Ok(None);
        }
        let automation = approved.ok_or(Error::NotFound)?.automation;
        if let Some(stopped) = self.unusable(&automation, &run)? {
            return Ok(Some(stopped));
        }
        let Some(asked) = self.same_question(&automation, &run)? else {
            return Ok(None);
        };
        asked.ask.check(answers)?;
        self.resume(&automation, &run, Given::Answers(&asked, answers))
            .map(Some)
    }

    pub fn unanswered(&mut self, id: &str, question: u64, reason: &str) -> Result<bool, Error> {
        let Some(mut run) = self.waiting_run(id)?.filter(|run| run.question == question) else {
            return Ok(false);
        };
        let approved = self.approved(&run.automation)?;
        if !matches!(self.stage(&run, approved.as_ref())?, Stage::Asks) {
            return Ok(false);
        }
        let automation = approved.ok_or(Error::NotFound)?.automation;
        if self.same_question(&automation, &run)?.is_none() {
            return Ok(false);
        }
        run.asked = None;
        run.failures += 1;
        run.at = now_ms();
        if run.failures >= MAX_FAILURES {
            run.failed = Some(reason.chars().take(MAX_REASON).collect());
        }
        self.store.migrate(&[run.write()?])?;
        Ok(true)
    }

    fn resume(
        &mut self,
        automation: &Automation,
        run: &WaitingRun,
        given: Given,
    ) -> Result<Ran, Error> {
        let mut course = run.course();
        let mut ran = self.run_steps(automation, &run.row, &course, given);
        if let Err(error) = &ran.outcome
            && ran.changed.is_empty()
        {
            if interrupted(error) {
                return Err(error.clone());
            }
            course.until = Some(run.next + 1);
            let only = self.run_steps(automation, &run.row, &course, given);
            ran.changed = match only.outcome {
                Ok(_) => only.changed,
                Err(error) if interrupted(&error) => return Err(error),
                Err(_) => self.end_runs(std::slice::from_ref(run))?,
            };
        }
        if !ran.changed.contains(&Changed::Asks) {
            ran.changed.push(Changed::Asks);
        }
        self.keep_failure(automation, &mut ran);
        Ok(ran)
    }

    fn fired_runs(&mut self, fired: &[(Trigger, RowId)]) -> Result<Vec<WaitingRun>, Error> {
        let mut rows: HashMap<&BlockId, HashSet<&RowId>> = HashMap::new();
        for (trigger, row) in fired {
            if matches!(trigger, Trigger::FieldChanged(..)) {
                rows.entry(trigger.table()).or_default().insert(row);
            }
        }
        let mut found = Vec::new();
        for (table, rows) in rows {
            let prefix = match rows.iter().next() {
                Some(row) if rows.len() == 1 => format!("{table} {row} "),
                _ => format!("{table} "),
            };
            let known = self.waiting_runs(&prefix)?.into_iter();
            found.extend(known.filter(|run| rows.contains(&run.row)));
        }
        Ok(found)
    }

    pub(crate) fn go_on(
        &mut self,
        fired: &[(Trigger, RowId)],
        ran: &mut Vec<Ran>,
    ) -> Result<(), Error> {
        for known in self.fired_runs(fired)? {
            let now = self.run_on(&known.automation, known.place())?;
            let Some(mut run) = now else {
                continue;
            };
            if run.tries_again() {
                self.store.migrate(&[run.write()?])?;
            }
            let approved = self.approved(&run.automation)?;
            if matches!(self.stage(&run, approved.as_ref())?, Stage::GoesOn)
                && let Asking::Ran(more) = self.take_up(&run)?
            {
                ran.push(*more);
            }
        }
        Ok(())
    }

    fn way(&mut self, automation: &Automation, row: &RowId) -> Result<Way, Error> {
        let table = automation.setup.trigger.as_ref().map(Trigger::table);
        let table = table.ok_or(Error::NotFound)?;
        let starts = self.starts_of(&automation.id, table, Some(row))?;
        if starts.iter().any(|(_, again)| !again) {
            return Ok(Way::Assigning);
        }
        let Some(run) = self.run_on(&automation.id, (table, row))? else {
            return Ok(Way::Free(None));
        };
        let approved = self.approved(&automation.id)?;
        let ended = match self.stage(&run, approved.as_ref())? {
            Stage::Changed => self.end_changed(&run)?,
            Stage::Over => self.ended(&run, Ok(()))?,
            _ => return Ok(Way::Waiting),
        };
        Ok(Way::Free(Some(Box::new(ended))))
    }

    pub(crate) fn begin_run(
        &mut self,
        automation: &Automation,
        row: &RowId,
        course: &Course,
    ) -> Vec<Ran> {
        let refused = |this: &mut Self, told: &str| {
            let table = automation.setup.trigger.as_ref().map(Trigger::table);
            let title = table.and_then(|table| this.row_title(table, row).ok());
            let title = title.unwrap_or_default();
            vec![failed(
                automation,
                Error::Refused(format!("{} {told}", quoted(&title))),
            )]
        };
        let mut ran = Vec::new();
        match self.way(automation, row) {
            Ok(Way::Free(ended)) => ran.extend(ended.map(|ended| *ended)),
            Ok(Way::Assigning) => return refused(self, "is already being assigned"),
            Ok(Way::Waiting) if course.cause.is_some() => return ran,
            Ok(Way::Waiting) => return refused(self, "already waits for AI in this Automation"),
            Err(error) => return vec![failed(automation, error)],
        }
        let mut now = self.run_steps(automation, row, course, Given::Nothing);
        self.keep_failure(automation, &mut now);
        ran.push(now);
        ran
    }

    pub fn fill_empty_rows(
        &mut self,
        actor: &Actor,
        automation: &AutomationId,
    ) -> Result<(usize, Vec<Changed>), Error> {
        self.permit(actor)?;
        let automation = self.automation(automation)?;
        if let Some(broken) = self.broken(&automation)? {
            return Err(Error::Refused(self.broken_text(&broken)?));
        }
        let rows = self.empty_rows(&automation)?;
        if rows.is_empty() {
            return Ok((0, Vec::new()));
        }
        let outcome = self.start_filling(&automation, &rows);
        let changed = outcome.inspect_err(|_| self.rollback())?;
        Ok((rows.len(), changed))
    }

    pub fn rows_to_fill(&mut self, automation: &AutomationId) -> Result<usize, Error> {
        let automation = self.automation(automation)?;
        Ok(self.empty_rows(&automation)?.len())
    }

    fn empty_rows(&mut self, automation: &Automation) -> Result<Vec<EmptyRow>, Error> {
        let (table, at) = first_fill(automation).ok_or(Error::NotFound)?;
        self.permitted(automation, table)?;
        let starts = self.starts_of(&automation.id, table, None)?.into_iter();
        let mut busy: HashSet<RowId> = starts.map(|(row, _)| row).collect();
        busy.extend(self.rows_kept(&automation.id, table)?);
        let mut found = Vec::new();
        for row in self.table_index(table)?.1.row_ids() {
            if found.len() == MAX_FILLED_AT_ONCE {
                break;
            }
            if !busy.contains(&row) {
                found.extend(self.empty_row(automation, table, row, at)?);
            }
        }
        Ok(found)
    }

    fn empty_row(
        &mut self,
        automation: &Automation,
        table: &BlockId,
        row: RowId,
        at: usize,
    ) -> Result<Option<EmptyRow>, Error> {
        let fill = fill_at(automation, at).ok_or(Error::NotFound)?;
        let open = self.empty_fields(table, &row, fill)?;
        let only_if = &automation.setup.steps[at].only_if;
        let fits = !open.is_empty()
            && !self.waits_on_another_computer(&automation.id, (table, &row), &open)?
            && self.meets(automation, &row)?
            && self
                .unmet(&automation.role, table, &row, only_if)?
                .is_none();
        Ok(fits.then_some((row, at, open)))
    }

    pub(crate) fn fill_again(
        &mut self,
        automation: &Automation,
        row: &RowId,
    ) -> Result<Option<Vec<Changed>>, Error> {
        let Some((table, at)) = first_fill(automation) else {
            return Ok(None);
        };
        if self.broken(automation)?.is_some() {
            return Ok(None);
        }
        self.permitted(automation, table)?;
        let empty = known(self.empty_row(automation, table, row.clone(), at))?.flatten();
        empty
            .map(|empty| self.start_filling(automation, &[empty]))
            .transpose()
    }

    fn waits_on_another_computer(
        &mut self,
        automation: &AutomationId,
        (table, row): (&BlockId, &RowId),
        fields: &[FieldId],
    ) -> Result<bool, Error> {
        let own = self.known_replica()?;
        let marks = self.database_index(table)?.1.marks(row);
        let waits = |field: &FieldId| {
            let mark = marks.and_then(|marks| marks.get(field.as_str()));
            mark.is_some_and(|mark| {
                mark.automation == *automation && mark.waits_elsewhere(own.as_deref()).is_some()
            })
        };
        Ok(fields.iter().any(waits))
    }

    fn start_filling(
        &mut self,
        automation: &Automation,
        rows: &[EmptyRow],
    ) -> Result<Vec<Changed>, Error> {
        let trigger = automation.setup.trigger.as_ref();
        let table = trigger.ok_or(Error::NotFound)?.table().clone();
        let id = ActionId::new()?;
        for (row, at, open) in rows {
            self.mark_waiting(automation, &table, row, open)?;
            let course = Course {
                run: Some(id.clone()),
                from: *at,
                until: Some(at + 1),
                ..Course::default()
            };
            let mut run = WaitingRun::new(automation, (&table, row), &course, &id)?;
            run.once = !automation.on;
            self.pending.push(run.write()?);
        }
        let told = Told {
            id: Some(id),
            ..Told::default()
        };
        let role = Permission::Role(automation.role.clone());
        let touched = vec![Document::Table(table.clone())];
        let mut changed = vec![Changed::Table(table)];
        self.record_run(
            &automation.id,
            role,
            touched,
            Vec::new(),
            told,
            &mut changed,
        )?;
        Ok(changed)
    }
}
