use serde::{Deserialize, Serialize};

use crate::ai_mark::MarkState;
use crate::assign::{fingerprint, known};
use crate::automation::{Course, Given, Told, encode};
use crate::fill::{Asked, Fill};
use crate::local_model::{Answer, Ask};
use crate::proposal::now_ms;
use crate::start::interrupted;
use crate::step_condition::reads;
use crate::store::{Store, Write};
use crate::{
    ActionId, Actor, Automation, AutomationId, BlockId, Changed, Document, Error, FieldId,
    Permission, Ran, RoleId, RowId, Step, Trigger, Workspace,
};

pub(crate) const PAUSED: &str = "paused ";
pub const MAX_FILLED_AT_ONCE: usize = 1_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AskState {
    Unconfirmed,
    Ready,
    Over,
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
pub enum Asking {
    Ask(Ask),
    Ran(Box<Ran>),
    Gone,
}

#[derive(Clone, Serialize, Deserialize)]
struct Paused {
    id: String,
    at: i64,
    run: ActionId,
    automation: AutomationId,
    role: RoleId,
    name: String,
    setup: String,
    test: bool,
    alone: bool,
    table: BlockId,
    row: RowId,
    cause: Option<ActionId>,
    next: usize,
    until: Option<usize>,
    needs: Vec<FieldId>,
    confirmed: bool,
    #[serde(default)]
    once: bool,
}

impl Paused {
    fn key(&self) -> String {
        key(&self.automation, (&self.table, &self.row))
    }

    fn write(&self) -> Result<Write, Error> {
        Ok(Write::Remember {
            key: self.key(),
            value: Some(encode(self)?),
        })
    }

    fn removal(&self) -> Write {
        Write::Remember {
            key: self.key(),
            value: None,
        }
    }

    fn course(&self) -> Course {
        Course {
            run: Some(self.run.clone()),
            from: self.next,
            until: self.until,
            cause: self.cause.clone(),
            test: self.test,
            alone: self.alone,
            once: self.once,
        }
    }

    fn place(&self) -> (&BlockId, &RowId) {
        (&self.table, &self.row)
    }
}

fn key(automation: &AutomationId, (table, row): (&BlockId, &RowId)) -> String {
    format!("{PAUSED}{table} {row} {automation}")
}

fn fill_at(automation: &Automation, at: usize) -> Option<&Fill> {
    match &automation.setup.steps.get(at)?.act {
        Step::Fill(fill) => Some(fill),
        _ => None,
    }
}

impl<S: Store> Workspace<S> {
    pub fn set_computer(&mut self, name: &str) {
        name.clone_into(&mut self.computer);
    }

    fn paused_under(&mut self, prefix: &str) -> Result<Vec<Paused>, Error> {
        let stored = self.store.remembered_under(prefix)?;
        Ok(stored
            .iter()
            .filter_map(|(_, stored)| serde_json::from_str(stored).ok())
            .collect())
    }

    fn paused(&mut self, id: &str) -> Result<Option<Paused>, Error> {
        let mut kept = self.paused_under(PAUSED)?.into_iter();
        Ok(kept.find(|paused| paused.id == id && paused.needs.is_empty()))
    }

    pub(crate) fn end_pause(&mut self, automation: &Automation, place: (&BlockId, &RowId)) {
        if automation.setup.fills() {
            self.pending.push(Write::Remember {
                key: key(&automation.id, place),
                value: None,
            });
        }
    }

    pub(crate) fn pause(
        &mut self,
        automation: &Automation,
        (table, row): (&BlockId, &RowId),
        course: &Course,
        run: &ActionId,
        needs: Vec<FieldId>,
    ) -> Result<(), Error> {
        let paused = Paused {
            id: ActionId::new()?.to_string(),
            at: now_ms(),
            run: run.clone(),
            automation: automation.id.clone(),
            role: automation.role.clone(),
            name: automation.setup.name.clone(),
            setup: fingerprint(automation)?,
            test: course.test,
            alone: course.alone,
            table: table.clone(),
            row: row.clone(),
            cause: course.cause.clone(),
            next: course.from,
            until: course.until,
            needs,
            confirmed: course.test || course.run.is_some(),
            once: course.once,
        };
        self.pending.push(paused.write()?);
        Ok(())
    }

    pub(crate) fn still_open(
        &mut self,
        automation: &Automation,
        (table, row): (&BlockId, &RowId),
        at: usize,
    ) -> Result<Vec<FieldId>, Error> {
        let step = &automation.setup.steps[at];
        let mut used = reads(&step.act);
        used.extend(step.only_if.iter().map(|condition| condition.field.clone()));
        let earlier = (0..at).filter_map(|at| fill_at(automation, at));
        let mut filled: Vec<FieldId> = earlier.flat_map(|fill| fill.fill.clone()).collect();
        filled.retain(|field| used.contains(field));
        filled.dedup();
        if filled.is_empty() {
            return Ok(filled);
        }
        let (_, index) = self.database_index(table)?;
        let marks = index.marks(row).ok_or(Error::NotFound)?;
        filled.retain(|field| {
            let mark = marks.get(field.as_str());
            mark.is_some_and(|mark| mark.open() && mark.automation == automation.id)
        });
        Ok(filled)
    }

    fn waiting_fields(
        &mut self,
        automation: &AutomationId,
        (table, row): (&BlockId, &RowId),
    ) -> Result<Vec<FieldId>, Error> {
        let found = known(self.table_index(table))?;
        let marks = found.and_then(|(_, index)| index.marks(row));
        let waits = marks.into_iter().flatten().filter(|(_, mark)| {
            mark.automation == *automation && matches!(mark.state, MarkState::Waits { .. })
        });
        Ok(waits.map(|(field, _)| FieldId::stored(field)).collect())
    }

    pub(crate) fn stop_waiting(
        &mut self,
        automation: &AutomationId,
        place: (&BlockId, &RowId),
        only: Option<&[FieldId]>,
    ) -> Result<bool, Error> {
        let mut fields = self.waiting_fields(automation, place)?;
        fields.retain(|field| only.is_none_or(|only| only.contains(field)));
        for field in &fields {
            let (doc, index) = self.database_index(place.0)?;
            crate::database::clear_mark(doc, index, place.0, place.1, field)?;
        }
        Ok(!fields.is_empty())
    }

    fn end(&mut self, paused: &Paused) -> Result<Vec<Changed>, Error> {
        self.pending.push(paused.removal());
        if !self.stop_waiting(&paused.automation, paused.place(), None)? {
            let writes = std::mem::take(&mut self.pending);
            self.store.migrate(&writes)?;
            return Ok(vec![Changed::Asks]);
        }
        let told = Told {
            cause: paused.cause.clone(),
            run: Some(paused.run.clone()),
            ..Told::default()
        };
        let role = Permission::Role(paused.role.clone());
        let touched = vec![Document::Table(paused.table.clone())];
        self.record_run(&paused.automation, role, touched, Vec::new(), told)?;
        Ok(vec![Changed::Table(paused.table.clone()), Changed::Asks])
    }

    fn ended(&mut self, paused: &Paused, outcome: Result<(), Error>) -> Result<Ran, Error> {
        let changed = self.end(paused).inspect_err(|_| self.rollback())?;
        Ok(Ran {
            automation: paused.automation.clone(),
            name: paused.name.clone(),
            notices: Vec::new(),
            changed,
            outcome: outcome.map(|()| None),
        })
    }

    fn row_exists(&mut self, (table, row): (&BlockId, &RowId)) -> Result<bool, Error> {
        let found = known(self.table_index(table))?;
        Ok(found.is_some_and(|(_, index)| index.cells(row).is_some()))
    }

    fn state_of(&mut self, paused: &Paused) -> Result<Option<AskState>, Error> {
        let Some(automation) = known(self.automation(&paused.automation))? else {
            return Ok(Some(AskState::Over));
        };
        let Some(fill) = fill_at(&automation, paused.next) else {
            return Ok(Some(AskState::Over));
        };
        if !self.row_exists(paused.place())? || self.withheld(&paused.table, &paused.row)? {
            return Ok(Some(AskState::Over));
        }
        let open = self.empty_fields(&paused.table, &paused.row, fill)?;
        let waits = self.waiting_fields(&automation.id, paused.place())?;
        if !open.is_empty() && !open.iter().any(|field| waits.contains(field)) {
            return Ok(Some(AskState::Over));
        }
        if !automation.on && !paused.test && !paused.once {
            return Ok(None);
        }
        Ok(Some(match paused.confirmed {
            true => AskState::Ready,
            false => AskState::Unconfirmed,
        }))
    }

    pub fn asks(&mut self) -> Result<Vec<Waiting>, Error> {
        let mut found = Vec::new();
        for paused in self.paused_under(PAUSED)? {
            if !paused.needs.is_empty() {
                continue;
            }
            let Some(state) = self.state_of(&paused)? else {
                continue;
            };
            let title = known(self.title_for(&paused.role, &paused.table, &paused.row))?;
            found.push(Waiting {
                id: paused.id,
                automation: paused.automation,
                name: paused.name,
                table: paused.table,
                row: paused.row,
                title: title.unwrap_or_default(),
                at: paused.at,
                state,
            });
        }
        found.sort_by_key(|waiting| waiting.at);
        Ok(found)
    }

    pub fn open_rows(&mut self) -> Result<Vec<OpenRow>, Error> {
        let mut found = Vec::new();
        for paused in self.paused_under(PAUSED)? {
            let marks = known(self.table_index(&paused.table))?
                .and_then(|(_, index)| index.marks(&paused.row));
            let mut needs = paused.needs;
            needs.retain(|field| {
                let mark = marks.and_then(|marks| marks.get(field.as_str()));
                mark.is_some_and(|mark| mark.state == MarkState::Unsure)
            });
            if !needs.is_empty() {
                found.push(OpenRow {
                    automation: paused.automation,
                    table: paused.table,
                    row: paused.row,
                    needs,
                });
            }
        }
        Ok(found)
    }

    pub fn confirm_asks(
        &mut self,
        confirmed: &[String],
        declined: &[String],
    ) -> Result<Vec<Changed>, Error> {
        let mut writes = Vec::new();
        let mut changed = Vec::new();
        for mut paused in self.paused_under(PAUSED)? {
            if !paused.needs.is_empty() {
                continue;
            }
            if declined.contains(&paused.id) {
                changed.extend(self.end(&paused).inspect_err(|_| self.rollback())?);
            } else if !paused.confirmed && confirmed.contains(&paused.id) {
                paused.confirmed = true;
                writes.push(paused.write()?);
            }
        }
        self.store.migrate(&writes)?;
        changed.dedup();
        Ok(changed)
    }

    fn question(
        &mut self,
        automation: &Automation,
        paused: &Paused,
    ) -> Result<Option<Asked>, Error> {
        let step = &automation.setup.steps[paused.next];
        let Step::Fill(fill) = &step.act else {
            return Ok(None);
        };
        if self
            .unmet(&paused.table, &paused.row, &step.only_if)?
            .is_some()
        {
            return Ok(None);
        }
        self.asked(&paused.table, &paused.row, fill)
    }

    pub fn ask(&mut self, id: &str) -> Result<Asking, Error> {
        self.asking.remove(id);
        let Some(paused) = self.paused(id)? else {
            return Ok(Asking::Gone);
        };
        match self.state_of(&paused)? {
            Some(AskState::Ready) => {}
            Some(AskState::Over) => {
                return Ok(Asking::Ran(Box::new(self.ended(&paused, Ok(()))?)));
            }
            Some(AskState::Unconfirmed) | None => return Ok(Asking::Gone),
        }
        let automation = self.automation(&paused.automation)?;
        if let Some(stopped) = self.unusable(&automation, &paused)? {
            return Ok(Asking::Ran(Box::new(stopped)));
        }
        let Some(asked) = self.question(&automation, &paused)? else {
            let ran = self.resume(&automation, &paused, Given::Nothing)?;
            return Ok(Asking::Ran(Box::new(ran)));
        };
        let ask = asked.ask.clone();
        self.asking.insert(id.to_owned(), asked);
        Ok(Asking::Ask(ask))
    }

    fn unusable(&mut self, automation: &Automation, paused: &Paused) -> Result<Option<Ran>, Error> {
        if let Some(broken) = self.broken_step(automation)? {
            let mut changed = self.end(paused).inspect_err(|_| self.rollback())?;
            let mut stopped = self.stop(automation, paused.cause.as_ref(), &broken);
            changed.append(&mut stopped.changed);
            stopped.changed = changed;
            return Ok(Some(stopped));
        }
        match self.permitted(automation, &paused.table) {
            Ok(()) => Ok(None),
            Err(error) if interrupted(&error) => Err(error),
            Err(error) => Ok(Some(self.ended(paused, Err(error))?)),
        }
    }

    pub fn answer(&mut self, id: &str, answers: &[Answer]) -> Result<Asking, Error> {
        let Some(before) = self.asking.remove(id) else {
            return Ok(Asking::Gone);
        };
        if !before.fits(answers) {
            return Err(Error::Refused("the model gave no usable answer".into()));
        }
        let asked = match self.ask(id)? {
            Asking::Ask(_) => self.asking.get(id).cloned(),
            other => return Ok(other),
        };
        let Some(asked) = asked.filter(|asked| asked.same_question(&before)) else {
            return Ok(match self.asking.get(id) {
                Some(asked) => Asking::Ask(asked.ask.clone()),
                None => Asking::Gone,
            });
        };
        self.asking.remove(id);
        let paused = self.paused(id)?.ok_or(Error::NotFound)?;
        let automation = self.automation(&paused.automation)?;
        let ran = self.resume(&automation, &paused, Given::Answers(&asked, answers))?;
        Ok(Asking::Ran(Box::new(ran)))
    }

    fn resume(
        &mut self,
        automation: &Automation,
        paused: &Paused,
        given: Given,
    ) -> Result<Ran, Error> {
        let mut course = paused.course();
        let mut ran = self.run_steps(automation, &paused.row, &course, given);
        let Err(error) = &ran.outcome else {
            ran.changed.push(Changed::Asks);
            return Ok(ran);
        };
        if interrupted(error) {
            return Err(error.clone());
        }
        if ran.changed.is_empty() {
            course.until = Some(paused.next + 1);
            let only = self.run_steps(automation, &paused.row, &course, given);
            ran.changed = match only.outcome {
                Ok(_) => only.changed,
                Err(_) => self.end(paused).inspect_err(|_| self.rollback())?,
            };
        }
        ran.changed.push(Changed::Asks);
        Ok(ran)
    }

    pub(crate) fn go_on(&mut self, fired: &[(Trigger, RowId)]) -> Vec<Ran> {
        let mut rows: Vec<(&BlockId, &RowId)> = Vec::new();
        for (trigger, row) in fired {
            if matches!(trigger, Trigger::FieldChanged(..))
                && !rows.contains(&(trigger.table(), row))
            {
                rows.push((trigger.table(), row));
            }
        }
        let mut ran = Vec::new();
        for (table, row) in rows {
            let prefix = format!("{PAUSED}{table} {row} ");
            for paused in self.paused_under(&prefix).unwrap_or_default() {
                match self.go_on_with(&paused) {
                    Ok(more) => ran.extend(more),
                    Err(error) => {
                        self.rollback();
                        ran.push(Ran {
                            automation: paused.automation,
                            name: paused.name,
                            notices: Vec::new(),
                            changed: Vec::new(),
                            outcome: Err(error),
                        });
                    }
                }
            }
        }
        ran
    }

    fn go_on_with(&mut self, paused: &Paused) -> Result<Option<Ran>, Error> {
        let automation = known(self.automation(&paused.automation))?;
        let Some(automation) = automation else {
            return Ok(None);
        };
        let open = match (paused.needs.is_empty(), fill_at(&automation, paused.next)) {
            (true, None) => return Ok(None),
            (true, Some(fill)) => {
                !(self.empty_fields(&paused.table, &paused.row, fill)?).is_empty()
            }
            (false, _) => {
                let (_, index) = self.table_index(&paused.table)?;
                let cells = index.cells(&paused.row).ok_or(Error::NotFound)?;
                (paused.needs.iter()).any(|field| !cells.contains_key(field.as_str()))
            }
        };
        if open {
            return Ok(None);
        }
        let off = !automation.on && !paused.test;
        let changed = !paused.needs.is_empty() && fingerprint(&automation)? != paused.setup;
        if off || changed || self.reverted(&paused.run)? {
            return Ok(Some(self.ended(paused, Ok(()))?));
        }
        if let Some(stopped) = self.unusable(&automation, paused)? {
            return Ok(Some(stopped));
        }
        self.resume(&automation, paused, Given::Nothing).map(Some)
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

    fn empty_rows(
        &mut self,
        automation: &Automation,
    ) -> Result<Vec<(RowId, usize, Vec<FieldId>)>, Error> {
        let trigger = automation.setup.trigger.as_ref();
        let table = trigger.ok_or(Error::NotFound)?.table().clone();
        let mut fills =
            (0..automation.setup.steps.len()).filter_map(|at| Some((at, fill_at(automation, at)?)));
        let (at, fill) = fills.next().ok_or(Error::NotFound)?;
        self.permitted(automation, &table)?;
        let mut found = Vec::new();
        for row in self.table_index(&table)?.1.row_ids() {
            if found.len() == MAX_FILLED_AT_ONCE {
                break;
            }
            let open = self.empty_fields(&table, &row, fill)?;
            let only_if = &automation.setup.steps[at].only_if;
            if !open.is_empty()
                && self.meets(&automation.setup, &row)?
                && self.unmet(&table, &row, only_if)?.is_none()
                && self
                    .waiting_fields(&automation.id, (&table, &row))?
                    .is_empty()
            {
                found.push((row, at, open));
            }
        }
        Ok(found)
    }

    fn start_filling(
        &mut self,
        automation: &Automation,
        rows: &[(RowId, usize, Vec<FieldId>)],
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
                once: !automation.on,
                ..Course::default()
            };
            self.pause(automation, (&table, row), &course, &id, Vec::new())?;
        }
        let told = Told {
            id: Some(id),
            ..Told::default()
        };
        let role = Permission::Role(automation.role.clone());
        let touched = vec![Document::Table(table.clone())];
        self.record_run(&automation.id, role, touched, Vec::new(), told)?;
        Ok(vec![Changed::Table(table), Changed::Asks])
    }
}
