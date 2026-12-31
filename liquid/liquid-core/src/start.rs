use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::agent::OTHER_AGENTS;
use crate::assign::{agent_field, fingerprint, known};
use crate::automation::{Assigned, Course, Given, Told, encode};
use crate::row_message::RowTold;
use crate::shared_start::{LeftRow, OrderRow, OtherRow, common_run, joined};
use crate::skipped_step::{SkipReason, StepKind};
use crate::step_condition::SHORT;
use crate::store::{KeptKind, Store, Write};
use crate::told_name::quoted;
use crate::{
    ActionId, Actor, AgentProfileId, Assign, Assignee, Automation, AutomationId, BlockId, Broken,
    Cell, Changed, ChosenPairing, CommentId, Document, Error, FieldId, NamedStart, PageId,
    Permission, Ran, RoleId, RowId, Worker, Workspace,
};

const THREAD: &str = "thread row ";
const HELD_BACK: &str =
    "A row from outside is held back. Let it through before you move or merge it.";
const MAX_REASON: usize = 500;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StartState {
    Asked,
    Ready,
    Sending,
    Canceled,
    Refused(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartFor {
    Row {
        automation: AutomationId,
        name: String,
        table: BlockId,
        row: RowId,
    },
    Comment {
        page: PageId,
        comment: CommentId,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Start {
    pub id: String,
    pub what: StartFor,
    pub title: String,
    pub to: Assign,
    pub thread: Option<String>,
    pub over: Option<String>,
    pub held: bool,
    pub state: StartState,
    pub outside: bool,
    pub shows: Option<String>,
    pub unread: bool,
    pub together: Option<String>,
    pub gathers: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Order {
    pub title: String,
    pub message: String,
    pub previous: Option<Worker>,
    pub calls: bool,
    pub fresh: bool,
    pub stale: Option<String>,
    pub rows: Vec<OrderRow>,
    pub left: Vec<LeftRow>,
    pub apart: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssignedRow {
    pub table: BlockId,
    pub row: RowId,
    pub automation: String,
    pub at: i64,
    #[serde(skip)]
    pub title: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub others: Vec<OtherRow>,
}

pub(crate) struct AskedRow {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) to: Assign,
    pub(crate) table: BlockId,
    pub(crate) row: RowId,
    pub(crate) named: NamedStart,
    pub(crate) outside: bool,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct ForRow {
    pub(crate) automation: AutomationId,
    pub(crate) role: RoleId,
    pub(crate) name: String,
    pub(crate) setup: String,
    test: bool,
    pub(crate) table: BlockId,
    pub(crate) row: RowId,
    pub(crate) cause: Option<ActionId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) press: Option<ActionId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) together: Option<String>,
    pub(crate) run: Option<ActionId>,
    pub(crate) from: usize,
    waited: Option<String>,
    question: u64,
    pub(crate) open: Vec<FieldId>,
    filled: Vec<FieldId>,
    outside: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    shows: Option<FieldId>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    unread: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    shared: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(crate) title: String,
}

impl ForRow {
    pub(crate) fn brought(&self) -> Option<&ActionId> {
        self.press.as_ref().or(self.cause.as_ref())
    }

    pub(crate) fn course(&self) -> Course {
        Course {
            id: self.waited.clone(),
            question: self.question,
            open: self.open.clone(),
            filled: self.filled.clone(),
            run: self.run.clone(),
            from: self.from,
            cause: self.cause.clone(),
            press: self.press.clone(),
            test: self.test,
            ..Course::default()
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub(crate) enum What {
    Row(Box<ForRow>),
    Comment { page: PageId, comment: CommentId },
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Kept {
    pub(crate) id: String,
    pub(crate) to: Assign,
    pub(crate) thread: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) link: Option<String>,
    pub(crate) calls: bool,
    pub(crate) state: StartState,
    #[serde(flatten)]
    pub(crate) what: What,
}

impl Kept {
    pub(crate) fn write(&self) -> Result<Write, Error> {
        Ok(self.keep(KeptKind::Start, Some(encode(self)?)))
    }

    pub(crate) fn removal(&self) -> Write {
        self.keep(KeptKind::Start, None)
    }

    fn keep(&self, kind: KeptKind, value: Option<String>) -> Write {
        let id = match &self.what {
            What::Row(row) => place(&row.table, &row.row),
            What::Comment { page, comment } => crate::mention::place(page, comment, &self.to),
        };
        Write::Keep { kind, id, value }
    }

    pub(crate) fn row(&self) -> Option<&ForRow> {
        match &self.what {
            What::Row(row) => Some(row),
            What::Comment { .. } => None,
        }
    }

    pub(crate) fn goes_on(&mut self, first: &ForRow, run: &ActionId) -> bool {
        let What::Row(row) = &mut self.what else {
            return false;
        };
        let goes_on = row.run.is_none()
            && (row.press.is_some() || row.together.is_some())
            && row.brought().is_some_and(|by| Some(by) == first.brought())
            && (&row.automation, &row.setup) == (&first.automation, &first.setup);
        if goes_on {
            row.run = Some(run.clone());
        }
        goes_on
    }

    fn outside(&self) -> bool {
        self.row().is_some_and(|row| row.outside)
    }

    pub(crate) fn worker(&self) -> Result<Worker, Error> {
        Ok(Worker {
            host: self.to.host.clone(),
            host_name: self.to.host_name.clone(),
            thread: self.thread.clone().ok_or(Error::NotFound)?,
            agent: match &self.to.to {
                Assignee::Agent(agent) => Some(agent.clone()),
                Assignee::Thread(_) => None,
            },
            message: self.id.clone(),
            shared: self.row().is_some_and(|row| row.shared),
            rows: 0,
        })
    }

    fn goes_apart(&mut self, foreign: Foreign) -> bool {
        let What::Row(row) = &mut self.what else {
            return false;
        };
        let leaves = foreign != Foreign::No && row.together.take().is_some();
        if leaves {
            (self.thread, self.link, self.calls) = (None, None, false);
        }
        row.unread = matches!(foreign, Foreign::Unread(_));
        let waits = match foreign {
            Foreign::Unread(field) => {
                (row.outside, row.shows) = (true, Some(field));
                true
            }
            Foreign::Waits(shows) if !row.outside => {
                (row.outside, row.shows) = (true, shows);
                true
            }
            _ => false,
        };
        if waits {
            self.state = StartState::Asked;
        }
        leaves || waits
    }

    fn given_up(mut self) -> Result<Write, Error> {
        match self.thread {
            None => Ok(self.removal()),
            Some(_) => {
                self.state = StartState::Canceled;
                self.write()
            }
        }
    }

    pub(crate) fn settled(&self, worker: &Worker) -> Result<[Write; 2], Error> {
        Ok([
            self.keep(KeptKind::Assigned, Some(encode(worker)?)),
            self.removal(),
        ])
    }
}

#[derive(Clone, PartialEq, Eq)]
enum Foreign {
    No,
    Allowed,
    Waits(Option<FieldId>),
    Unread(FieldId),
}

pub(crate) fn place(table: &BlockId, row: &RowId) -> String {
    format!("{table} {row}")
}

pub(crate) fn thread_key(host: &str, thread: &str) -> String {
    format!("{THREAD}{}", crate::agent_grant::key(host, thread))
}

pub(crate) fn interrupted(error: &Error) -> bool {
    matches!(
        error,
        Error::Storage(_) | Error::Unopened(_) | Error::Document(_) | Error::Random
    )
}

fn told(leaves: Result<bool, Error>) -> Result<Option<bool>, Error> {
    match leaves {
        Err(error) if !interrupted(&error) => Ok(None),
        leaves => leaves.map(Some),
    }
}

const UNREADABLE: &str = "Liquid cannot read the start it kept for this row, so an agent may \
    already work on it. Look for its thread first. To start again, use a new row.";

fn sent_elsewhere() -> Error {
    Error::Refused("the start is on its way over another pairing".into())
}

impl<S: Store> Workspace<S> {
    pub(crate) fn kept_starts(&mut self) -> Result<Vec<Kept>, Error> {
        let stored = self.store.kept_under(KeptKind::Start, "")?;
        Ok(stored
            .iter()
            .filter_map(|(_, stored)| serde_json::from_str(stored).ok())
            .collect())
    }

    fn start_at(&mut self, table: &BlockId, row: &RowId) -> Result<Option<Kept>, Error> {
        let start = self.store.kept(KeptKind::Start, &place(table, row))?;
        start
            .map(|value| {
                serde_json::from_str::<Kept>(&value)
                    .ok()
                    .filter(|start| {
                        start
                            .row()
                            .is_some_and(|of| of.table == *table && of.row == *row)
                    })
                    .ok_or_else(|| Error::Refused(UNREADABLE.into()))
            })
            .transpose()
    }

    fn current(&mut self, id: &str) -> Result<Option<Kept>, Error> {
        Ok(self.kept_starts()?.into_iter().find(|kept| kept.id == id))
    }

    fn foreign(
        &mut self,
        automation: Option<&Automation>,
        (table, row): (&BlockId, &RowId),
        from: usize,
    ) -> Result<Foreign, Error> {
        let state = self.outside_state(table, row)?;
        if state.is_some_and(crate::OutsideState::withheld) {
            return Err(Error::Refused("its row is held back".into()));
        }
        let marked = state.is_some();
        let shows = match automation {
            Some(automation) => {
                let origins = self.tells_outside(automation, (table, row), from)?;
                if let Some(field) = origins.unread {
                    return Ok(Foreign::Unread(field));
                }
                origins
                    .shown
                    .get(row)
                    .and_then(|fields| fields.first())
                    .cloned()
            }
            _ => None,
        };
        let allowed = automation.is_some_and(|automation| automation.setup.outside);
        Ok(match marked || shows.is_some() {
            false => Foreign::No,
            true if allowed => Foreign::Allowed,
            true if marked => Foreign::Waits(None),
            true => Foreign::Waits(shows),
        })
    }

    fn tells_outside(
        &mut self,
        automation: &Automation,
        (table, row): (&BlockId, &RowId),
        from: usize,
    ) -> Result<crate::calculation::Origins, Error> {
        let (at, _) = automation.setup.assign_step().ok_or(Error::NotFound)?;
        match from < at {
            true => self.rehearse(automation, table, row, from..at, |this| {
                this.shows_outside(automation, table, row)
            }),
            false => self.shows_outside(automation, table, row),
        }
    }

    fn leaves_group(&mut self, kept: &mut Kept) -> Result<bool, Error> {
        let Some(row) = kept.row() else {
            return Ok(false);
        };
        let automation = known(self.automation(&row.automation))?;
        let place = (&row.table, &row.row);
        let foreign = self.foreign(automation.as_ref(), place, row.from)?;
        Ok(kept.goes_apart(foreign))
    }

    fn advance(
        &mut self,
        id: &str,
        next: impl Fn(&Kept) -> Option<StartState>,
    ) -> Result<bool, Error> {
        let known = self.kept_starts()?;
        let Some(kept) = known.iter().find(|kept| kept.id == id) else {
            return Ok(false);
        };
        let mut writes = Vec::new();
        for mut kept in known.iter().filter(|other| kept.goes_with(other)).cloned() {
            let manual = kept.state == StartState::Asked && kept.outside();
            let Some(state) = next(&kept) else {
                return Ok(false);
            };
            kept.state = state;
            if kept.state == StartState::Ready {
                told(self.leaves_group(&mut kept))?;
                if manual && kept.state == StartState::Asked {
                    return Err(Error::Refused(
                        "a Source this row uses cannot be read".into(),
                    ));
                }
            }
            writes.push(kept.write()?);
        }
        self.store.migrate(&writes)?;
        Ok(true)
    }

    pub(crate) fn asked_rows(&mut self) -> Result<Vec<AskedRow>, Error> {
        let mut kept = self.kept_starts()?;
        kept.retain(|kept| kept.state == StartState::Asked);
        let asked = kept.into_iter().filter_map(|kept| {
            let What::Row(row) = kept.what else {
                return None;
            };
            Some(AskedRow {
                id: kept.id,
                name: row.name,
                to: kept.to,
                table: row.table,
                row: row.row.clone(),
                named: NamedStart {
                    automation: row.automation,
                    setup: row.setup,
                    row: row.row,
                    title: None,
                },
                outside: row.outside,
            })
        });
        Ok(asked.collect())
    }

    pub fn starts(&mut self) -> Result<Vec<Start>, Error> {
        let mut found = Vec::new();
        let kept = self.kept_starts()?;
        let gathering = self.gathering(&kept)?;
        for (kept, gathers) in kept.into_iter().zip(gathering) {
            let outside = kept.outside();
            let unread = kept.row().is_some_and(|row| row.unread);
            let together = kept.row().and_then(|row| row.together.clone());
            let shows = match kept.row() {
                Some(row) => self.shown_name(row)?,
                None => None,
            };
            let over = kept.link.filter(|_| kept.thread.is_some());
            let held = match &over {
                Some(link) => self.holds(&kept.to.host, link)?,
                None => false,
            };
            let (title, what) = match kept.what {
                What::Row(row) => (
                    Some(self.title_or_last(&row)?),
                    StartFor::Row {
                        automation: row.automation,
                        name: row.name,
                        table: row.table,
                        row: row.row,
                    },
                ),
                What::Comment { page, comment } => (
                    self.mentioned_title(&page)?,
                    StartFor::Comment { page, comment },
                ),
            };
            found.push(Start {
                id: kept.id,
                title: title.unwrap_or_default(),
                what,
                to: kept.to,
                thread: kept.thread,
                over,
                held,
                state: kept.state,
                outside,
                shows,
                unread,
                together,
                gathers,
            });
        }
        Ok(found)
    }

    fn shown_name(&mut self, row: &ForRow) -> Result<Option<String>, Error> {
        let Some(shows) = &row.shows else {
            return Ok(None);
        };
        let database = known(self.database(&row.table))?.flatten();
        let mut fields = database.into_iter().flat_map(|database| database.fields);
        Ok(fields
            .find(|field| field.id == *shows)
            .map(|field| field.name))
    }

    pub(crate) fn start_write(
        &mut self,
        automation: &Automation,
        (table, row): (&BlockId, &RowId),
        course: &Course,
    ) -> Result<Write, Error> {
        let assign = automation.setup.assigns().ok_or(Error::NotFound)?;
        if assign.task.trim().is_empty() {
            return Err(Error::Refused(
                "the step has no task yet; say what the agent should do".into(),
            ));
        }
        let setup = fingerprint(automation)?;
        let title = known(self.title_for(&automation.role, table, row))?;
        let earlier = self.start_at(table, row)?;
        let foreign = self.foreign(Some(automation), (table, row), course.from)?;
        let (sent, id, before) = match earlier {
            Some(kept) if !matches!(kept.state, StartState::Refused(_)) => {
                let title = self.shown_title(&Permission::Owner, table, row)?;
                let busy = format!("{} is already being assigned", quoted(&title));
                return Err(Error::Refused(busy));
            }
            Some(mut kept) if kept.row().is_some_and(|row| row.setup == setup) => {
                kept.goes_apart(foreign.clone());
                let before = kept.row().and_then(|row| row.together.clone());
                let before = before.filter(|_| kept.thread.is_some());
                let shared = kept.row().is_some_and(|row| row.shared);
                let sent = (kept.thread, kept.link, kept.calls, shared);
                (sent, kept.id, before)
            }
            _ => (
                (None, None, false, false),
                ActionId::new()?.to_string(),
                None,
            ),
        };
        let (thread, link, calls, shared) = sent;
        let brought = course.press.as_ref().or(course.cause.as_ref());
        let together = match assign.shares() && foreign == Foreign::No {
            true if before.is_some() => before,
            true => Some(match &course.groups {
                Some(groups) => groups.next(&automation.id, &setup)?,
                None if brought.is_none() => ActionId::new()?.to_string(),
                None => joined(&self.kept_starts()?, (&automation.id, &setup), brought)?,
            }),
            false => None,
        };
        let unread = matches!(foreign, Foreign::Unread(_));
        let (outside, shows) = match foreign {
            Foreign::Waits(shows) => (true, shows),
            Foreign::Unread(field) => (true, Some(field)),
            _ => (false, None),
        };
        let kept = Kept {
            id,
            to: Assign {
                task: String::new(),
                ..assign.clone()
            },
            thread,
            link,
            calls,
            state: StartState::Asked,
            what: What::Row(Box::new(ForRow {
                automation: automation.id.clone(),
                role: automation.role.clone(),
                name: automation.setup.name.clone(),
                setup,
                test: course.test,
                table: table.clone(),
                row: row.clone(),
                cause: course.cause.clone(),
                press: course.press.clone(),
                together,
                run: course.run.clone(),
                from: course.from,
                waited: course.id.clone(),
                question: course.question,
                open: course.open.clone(),
                filled: course.filled.clone(),
                outside,
                shows,
                unread,
                shared,
                title: title.unwrap_or_default(),
            })),
        };
        kept.write()
    }

    pub fn confirm_starts(
        &mut self,
        confirmed: &[String],
        declined: &[String],
    ) -> Result<(), Error> {
        let confirmed: HashSet<_> = confirmed.iter().collect();
        let declined: HashSet<_> = declined.iter().collect();
        let mut writes = Vec::new();
        for mut kept in self.kept_starts()? {
            if kept.state != StartState::Asked {
                continue;
            }
            if declined.contains(&kept.id) {
                writes.push(kept.given_up()?);
            } else if confirmed.contains(&kept.id) && !kept.outside() {
                kept.state = StartState::Ready;
                writes.push(kept.write()?);
            }
        }
        self.store.migrate(&writes)
    }

    pub(crate) fn stopped_starts(
        &mut self,
        stops: impl Fn(Option<&String>, Option<&ActionId>) -> bool,
    ) -> Result<Vec<Write>, Error> {
        let mut stopped = self.kept_starts()?;
        stopped.retain(|kept| {
            let stops = |row: &ForRow| stops(row.waited.as_ref(), row.run.as_ref());
            kept.state != StartState::Canceled && kept.row().is_some_and(stops)
        });
        stopped.into_iter().map(Kept::given_up).collect()
    }

    pub(crate) fn starts_of(
        &mut self,
        automation: &AutomationId,
        table: &BlockId,
        row: Option<&RowId>,
    ) -> Result<Vec<(RowId, bool)>, Error> {
        let starts = match row {
            Some(row) => self.start_at(table, row)?.into_iter().collect(),
            None => self.kept_starts()?,
        };
        Ok(starts
            .into_iter()
            .filter(|kept| kept.state != StartState::Canceled)
            .filter_map(|kept| {
                Some((
                    matches!(kept.state, StartState::Refused(_)),
                    kept.row()?.clone(),
                ))
            })
            .filter(|(_, of)| {
                of.automation == *automation
                    && of.table == *table
                    && row.is_none_or(|row| of.row == *row)
            })
            .map(|(refused, of)| (of.row, refused && of.waited.is_none()))
            .collect())
    }

    pub fn start_outside(&mut self, actor: &Actor, id: &str) -> Result<bool, Error> {
        self.permit(actor)?;
        self.advance(id, |kept| {
            (kept.outside() && kept.state == StartState::Asked).then_some(StartState::Ready)
        })
    }

    fn other_pairing(&mut self, kept: &Kept, over: Option<&str>) -> Result<bool, Error> {
        Ok(match kept.link.as_deref() {
            link if over == link => false,
            Some(link) => self.holds(&kept.to.host, link)?,
            None => kept.thread.is_some() && self.is_here(&kept.to.host)?,
        })
    }

    fn order_liq(&mut self, kept: &Kept, over: Option<&str>) -> Result<Option<String>, Error> {
        Ok(match (over, &kept.what) {
            (Some(link), What::Row(row)) if kept.to.access().is_some() => {
                let automation = known(self.automation(&row.automation))?;
                let chosen = automation.is_some_and(|known| known.pairing == ChosenPairing::Same);
                match chosen {
                    true => self.liq_over(&kept.to.host, link)?,
                    false => None,
                }
            }
            _ => None,
        })
    }

    pub fn start_order(&mut self, id: &str, over: Option<&str>) -> Result<Option<Order>, Error> {
        let Some(mut kept) = self.current(id)? else {
            return Ok(None);
        };
        if kept.state == StartState::Canceled {
            return Ok(None);
        }
        let liq = self.order_liq(&kept, over)?;
        let open = matches!(kept.state, StartState::Asked | StartState::Ready);
        let elsewhere = kept.link.as_deref() != over;
        let bound = !open || kept.thread.is_some() && self.other_pairing(&kept, over)?;
        if elsewhere && bound {
            return Err(sent_elsewhere());
        }
        let mut group = Vec::new();
        let mut apart = Vec::new();
        for mut other in self.group_of(&kept)? {
            match told(self.leaves_group(&mut other))? {
                Some(true) => apart.push(other),
                _ => group.push(other),
            }
        }
        if open && !apart.is_empty() {
            let writes: Result<Vec<Write>, Error> = apart.iter().map(Kept::write).collect();
            self.store.migrate(&writes?)?;
        }
        if apart.iter().any(|other| other.id == kept.id) {
            return Ok(None);
        }
        let mut changed = false;
        if open {
            changed = elsewhere || kept.calls != liq.is_some();
            for kept in group.iter_mut().chain([&mut kept]) {
                kept.calls = liq.is_some();
                if elsewhere {
                    (kept.link, kept.thread) = (over.map(str::to_owned), None);
                }
            }
        }
        let liq = liq.filter(|_| kept.calls);
        let mut order = match &kept.what {
            What::Row(_) => self.rows_order(&group, liq.as_deref())?,
            What::Comment { page, comment } => {
                self.mention_order(&kept.id, &kept.to, page, comment)?
            }
        };
        order.calls = kept.calls;
        order.apart = open && !apart.is_empty();
        if let (Some(link), Some(previous)) = (over.filter(|_| order.calls), &order.previous) {
            order.fresh = !self.granted_over(&kept.to.host, &previous.thread, link)?;
        }
        if changed && order.stale.is_none() {
            let writes: Result<Vec<Write>, Error> = group.iter().map(Kept::write).collect();
            self.store.migrate(&writes?)?;
        }
        Ok(Some(order))
    }

    pub(crate) fn row_stale(&mut self, row: &ForRow) -> Result<Option<String>, Error> {
        let automation = known(self.automation(&row.automation))?;
        Ok(match &automation {
            None => Some("the Automation was deleted".to_owned()),
            Some(automation) if fingerprint(automation)? != row.setup => {
                Some("the Automation was changed".to_owned())
            }
            Some(automation) if !row.test && !automation.on => {
                Some("the Automation was turned off".to_owned())
            }
            Some(automation) => match self.denial(automation, row)? {
                Some(denied) => Some(denied),
                None => self.unfit(automation, row)?,
            },
        })
    }

    fn unfit(&mut self, automation: &Automation, kept: &ForRow) -> Result<Option<String>, Error> {
        if self.withheld(&kept.table, &kept.row)? {
            return Ok(Some("its row is held back".into()));
        }
        if let Some(broken) = known(self.broken(automation))?.flatten() {
            return Ok(Some(self.broken_text(&broken)?));
        }
        let mut automation = automation.clone();
        let index = known(self.table_index(&kept.table))?.map(|(_, index)| index);
        let marks = index.and_then(|index| index.marks(&kept.row));
        let filled = |field: &FieldId| {
            let mark = marks.and_then(|marks| marks.get(field.as_str()));
            mark.is_some_and(|mark| !mark.open() && mark.automation == kept.automation)
        };
        let own = |field: &FieldId| kept.test || kept.filled.contains(field) && filled(field);
        let conditions = &mut automation.setup.conditions;
        conditions.retain(|condition| !own(&condition.field));
        Ok(match known(self.meets(&automation, &kept.row))? {
            Some(true) => None,
            _ => Some("the row no longer meets the conditions".to_owned()),
        })
    }

    pub(crate) fn rehearsed(
        &mut self,
        automation: &Automation,
        kept: &ForRow,
        id: &str,
    ) -> Result<(String, RowTold), Error> {
        let (table, row) = (&kept.table, &kept.row);
        let (at, step) = automation.setup.assign_step().ok_or(Error::NotFound)?;
        self.rehearse(automation, table, row, kept.from..at, |this| {
            if let Some(reason) = this.unmet(&automation.role, table, row, &step.only_if)? {
                let fields = this.fields_of(table)?;
                let what = this.step_text(&fields, &StepKind::of(&step.act), SHORT)?;
                let does = match reason {
                    SkipReason::NotMet(_) => "runs",
                    SkipReason::FormulaError(_) => "was skipped:",
                };
                let reason = crate::told(&reason.said(&fields));
                return Err(Error::Refused(format!("{} {does} {reason}", quoted(&what))));
            }
            let title = this.title_for(&automation.role, table, row)?;
            Ok((title, this.row_told(automation, table, row, id)?))
        })
    }

    fn denial(&mut self, automation: &Automation, kept: &ForRow) -> Result<Option<String>, Error> {
        match self.permitted(automation, &kept.table) {
            Ok(()) => Ok(None),
            Err(Error::Denied { capability, table }) => Ok(Some(format!(
                "its Role no longer allows {capability} on {}",
                quoted(&table)
            ))),
            Err(Error::NotFound) => Ok(Some(
                "its Role, or something it uses, was deleted".to_owned(),
            )),
            Err(error) => Err(error),
        }
    }

    pub(crate) fn worker_in_cell(
        &mut self,
        table: &BlockId,
        row: &RowId,
    ) -> Result<Option<Worker>, Error> {
        let database = known(self.database(table))?.flatten();
        let index = known(self.database_index(table))?.map(|(_, index)| index);
        let cells = index.and_then(|index| index.cells(row));
        let (Some(database), Some(cells)) = (database, cells) else {
            return Ok(None);
        };
        let fields = database.fields.iter();
        let mut held = fields.map(|field| cells.get(field.id.as_str()));
        Ok(held.find_map(|cell| match cell {
            Some(Cell::Agent(worker)) => Some(worker.as_ref().clone()),
            _ => None,
        }))
    }

    pub(crate) fn worker_at(
        &mut self,
        table: &BlockId,
        row: &RowId,
    ) -> Result<Option<Worker>, Error> {
        if let Some(worker) = self.worker_in_cell(table, row)? {
            return Ok(Some(worker));
        }
        for (table, row) in self.places_of(table, row)? {
            let stored = self.store.kept(KeptKind::Assigned, &place(&table, &row))?;
            let worker = stored.and_then(|stored| serde_json::from_str(&stored).ok());
            if worker.is_some() {
                return Ok(worker);
            }
        }
        Ok(None)
    }

    pub fn send_order(
        &mut self,
        ids: &[String],
        thread: &str,
        over: Option<&str>,
        message: Option<&str>,
    ) -> Result<bool, Error> {
        let known = self.kept_starts()?;
        let (mut sent, others): (Vec<Kept>, Vec<Kept>) =
            (known.into_iter()).partition(|kept| ids.contains(&kept.id));
        let Some(first) = sent.first().filter(|_| sent.len() == ids.len()) else {
            return Ok(false);
        };
        if self.other_pairing(&first.clone(), over)? {
            return Err(sent_elsewhere());
        }
        let on_it = |kept: &Kept| {
            kept.state == StartState::Sending
                && kept.thread.as_deref() == Some(thread)
                && kept.link.as_deref() == over
        };
        if sent.iter().all(on_it) {
            return Ok(message.is_none());
        }
        if sent.iter().any(|kept| !first.goes_with(kept)) || first.state != StartState::Ready {
            return Ok(false);
        }
        let mut apart = Vec::new();
        for kept in &mut sent {
            match told(self.leaves_group(kept))? {
                Some(true) => apart.push(kept.write()?),
                Some(false) => {}
                None => return Ok(false),
            }
        }
        if !apart.is_empty() {
            self.store.migrate(&apart)?;
            return Ok(false);
        }
        if let Some(message) = message {
            let first = &sent[0];
            let liq = self.order_liq(first, over)?;
            if first.link.as_deref() != over || first.calls != liq.is_some() {
                return Ok(false);
            }
            sent.sort_by_key(|kept| ids.iter().position(|id| id == &kept.id));
            let order = self.rows_order(&sent, liq.as_deref())?;
            if !order.left.is_empty() || order.message != message {
                return Ok(false);
            }
        }
        let grouped = |kept: &Kept| kept.row().is_some_and(|row| row.together.is_some());
        let of_group = |kept: &Kept| {
            grouped(kept)
                && kept.to.host == sent[0].to.host
                && kept.thread.as_deref() == Some(thread)
        };
        if !grouped(&sent[0])
            && (others.iter().any(of_group) || self.is_shared(&sent[0].to.host, thread)?)
        {
            return Ok(false);
        }
        let several = sent.len() > 1;
        let mut writes = Vec::new();
        for mut kept in sent {
            let again = kept.thread.as_deref() == Some(thread);
            if let What::Row(row) = &mut kept.what {
                row.shared = several || again && row.shared;
            }
            if kept.link.as_deref() != over {
                kept.link = over.map(str::to_owned);
                kept.calls = false;
            }
            kept.thread = Some(thread.to_owned());
            kept.state = StartState::Sending;
            writes.push(kept.write()?);
        }
        self.store.migrate(&writes)?;
        Ok(true)
    }

    pub fn unsend_start(&mut self, id: &str, thread: &str) -> Result<bool, Error> {
        self.advance(id, |kept| {
            let sent = kept.state == StartState::Sending && kept.thread.as_deref() == Some(thread);
            sent.then_some(StartState::Ready)
        })
    }

    pub fn refuse_start(&mut self, id: &str, reason: &str) -> Result<bool, Error> {
        self.advance(id, |kept| {
            matches!(kept.state, StartState::Ready | StartState::Sending)
                .then(|| StartState::Refused(reason.chars().take(MAX_REASON).collect()))
        })
    }

    pub fn retry_start(&mut self, id: &str) -> Result<bool, Error> {
        self.advance(id, |kept| {
            matches!(kept.state, StartState::Refused(_)).then_some(StartState::Ready)
        })
    }

    pub fn cancel_start(&mut self, id: &str) -> Result<bool, Error> {
        let kept = self.current(id)?;
        let Some(kept) = kept.filter(|kept| kept.state != StartState::Canceled) else {
            return Ok(false);
        };
        self.store.migrate(&[kept.given_up()?])?;
        Ok(true)
    }

    pub fn drop_start(&mut self, id: &str) -> Result<bool, Error> {
        let Some(kept) = self.current(id)? else {
            return Ok(false);
        };
        self.store.migrate(&[kept.removal()])?;
        Ok(true)
    }

    pub fn accept_start(
        &mut self,
        id: &str,
        over: Option<&str>,
        grant: Option<&AgentProfileId>,
    ) -> Result<Option<Ran>, Error> {
        let kept = self.current(id)?;
        let Some(kept) = kept.filter(|kept| kept.state == StartState::Sending) else {
            return Ok(None);
        };
        if self.other_pairing(&kept, over)? {
            return Err(sent_elsewhere());
        }
        let Some(row) = kept.row() else {
            return Err(Error::WrongKind);
        };
        let group = self.group_of(&kept)?;
        let worker = kept.worker()?;
        let mut current = known(self.automation(&row.automation))?;
        if let Some(automation) = &current
            && fingerprint(automation)? != row.setup
        {
            current = None;
        }
        let broken = match &current {
            Some(automation) => known(self.broken(automation))?.flatten(),
            None => None,
        };
        let ready = match (&current, &broken) {
            (None, _) => Err("the Automation changed while the agent started".to_owned()),
            (Some(_), Some(broken)) => Err(self.broken_text(broken)?),
            (Some(automation), None) => Ok(automation),
        };
        let id = ActionId::new()?;
        let run = common_run(&group).unwrap_or_else(|| id.clone());
        let settled = self.settled_group(&group, &run)?;
        let mut ran = match ready {
            Ok(automation) => {
                let link = match over.filter(|_| kept.calls && kept.link.as_deref() == over) {
                    Some(link) => self.current_link(&worker.host, &worker.host_name, link)?,
                    None => None,
                };
                let remote = link.is_some().then(|| AgentProfileId::new(OTHER_AGENTS));
                let grant = remote
                    .as_ref()
                    .or(grant.filter(|_| kept.link.is_none() && over.is_none()));
                let assigned = Assigned {
                    id,
                    grant: grant.cloned(),
                    over: link,
                    pairing: over.map(str::to_owned),
                    worker,
                };
                match row.together {
                    Some(_) => self.run_together(automation, &group, &assigned, &settled),
                    None => {
                        self.pending = settled.clone();
                        let given = Given::Worker(&assigned);
                        self.run_steps(automation, &row.row, &row.course(), given)
                    }
                }
            }
            Err(reason) => Ran {
                automation: row.automation.clone(),
                name: row.name.clone(),
                notices: Vec::new(),
                changed: Vec::new(),
                outcome: Err(Error::Refused(reason)),
            },
        };
        if let Err(error) = &ran.outcome {
            if interrupted(error) {
                return Err(error.clone());
            }
            let stopped = current.as_ref().zip(broken.as_ref());
            ran.changed
                .extend(self.record_workers(&group, settled, stopped, run)?);
            if let (Some(automation), None) = (&current, &broken) {
                self.keep_failure(automation, &mut ran);
            }
        }
        ran.changed.push(Changed::Starts);
        Ok(Some(ran))
    }

    pub fn accept_mention(&mut self, id: &str) -> Result<Option<PageId>, Error> {
        let kept = self.current(id)?;
        let Some(kept) = kept.filter(|kept| kept.state == StartState::Sending) else {
            return Ok(None);
        };
        let What::Comment { page, .. } = &kept.what else {
            return Err(Error::WrongKind);
        };
        self.store.migrate(&kept.settled(&kept.worker()?)?)?;
        Ok(Some(page.clone()))
    }

    fn record_workers(
        &mut self,
        group: &[Kept],
        settled: Vec<Write>,
        stopped: Option<(&Automation, &Broken)>,
        run: ActionId,
    ) -> Result<Vec<Changed>, Error> {
        self.pending.clone_from(&settled);
        let mut changed = Vec::new();
        match self.write_workers(group, stopped, run, &mut changed) {
            Ok(()) => Ok(changed),
            Err(error) => {
                self.rollback();
                if interrupted(&error) {
                    return Err(error);
                }
                self.store.migrate(&settled)?;
                Ok(Vec::new())
            }
        }
    }

    fn write_workers(
        &mut self,
        group: &[Kept],
        stopped: Option<(&Automation, &Broken)>,
        run: ActionId,
        changed: &mut Vec<Changed>,
    ) -> Result<(), Error> {
        let rows: Vec<&ForRow> = group.iter().filter_map(Kept::row).collect();
        let row = rows.first().ok_or(Error::NotFound)?;
        let mut found = false;
        for kept in group {
            found |= self.write_worker(kept)?;
        }
        if !found {
            return Err(Error::NotFound);
        }
        let mut touched = vec![Document::Table(row.table.clone())];
        changed.push(Changed::Table(row.table.clone()));
        let told = match stopped {
            Some((automation, broken)) => {
                touched.push(Document::Workspace);
                changed.push(Changed::Automations);
                self.note_stop(automation, broken)?
            }
            None => Told::default(),
        };
        let told = Told {
            cause: row.cause.clone(),
            id: (common_run(group).as_ref() != Some(&run)).then(|| run.clone()),
            run: common_run(group),
            ..told
        };
        self.record_run(
            &row.automation,
            Permission::Role(row.role.clone()),
            touched,
            Vec::new(),
            told,
            changed,
        )?;
        Ok(())
    }

    pub(crate) fn write_worker(&mut self, kept: &Kept) -> Result<bool, Error> {
        let row = kept.row().ok_or(Error::WrongKind)?;
        let database = known(self.database(&row.table))?.flatten();
        let Some(field) = database.and_then(|database| agent_field(&database)) else {
            return Ok(false);
        };
        let worker = kept.worker()?;
        let (doc, index) = self.database_index(&row.table)?;
        if index.cells(&row.row).is_none() {
            return Ok(false);
        }
        crate::database::set_worker(doc, index, &row.table, &row.row, &field, &worker)?;
        Ok(true)
    }

    pub(crate) fn starting(&mut self, host: &str, thread: &str) -> Result<bool, Error> {
        Ok(self.kept_starts()?.iter().any(|kept| {
            kept.to.host == host
                && kept.link.is_none()
                && kept.to.access().is_some()
                && kept.state == StartState::Sending
                && kept.thread.as_deref() == Some(thread)
        }))
    }

    pub(crate) fn starting_over(&mut self, link: &str, thread: &str) -> Result<bool, Error> {
        let sent = self.kept_starts()?.into_iter().find(|kept| {
            kept.link.as_deref() == Some(link)
                && kept.calls
                && kept.state == StartState::Sending
                && kept.thread.as_deref() == Some(thread)
        });
        match sent {
            Some(kept) => self.holds(&kept.to.host, link),
            None => Ok(false),
        }
    }

    pub(crate) fn refuse_starting(
        &mut self,
        reader: &Permission,
        table: &BlockId,
        rows: &[RowId],
        apart: bool,
    ) -> Result<(), Error> {
        for row in rows {
            if self.withheld(table, row)? {
                return Err(Error::Refused(HELD_BACK.into()));
            }
        }
        let moving: HashSet<&RowId> = rows.iter().collect();
        for kept in self.kept_starts()? {
            let waits = matches!(
                kept.state,
                StartState::Asked | StartState::Ready | StartState::Sending
            );
            let (row, how) = match &kept.what {
                _ if !waits => continue,
                What::Row(row) => ((row.table.clone(), row.row.clone()), "assigned to"),
                What::Comment { page, .. } if apart => match self.row_of(page)? {
                    Some(row) => (row, "asked in a comment on"),
                    None => continue,
                },
                What::Comment { .. } => continue,
            };
            if row.0 == *table && moving.contains(&row.1) {
                let title = self.told_title(reader, table, &row.1)?;
                let named = title.map_or_else(|| "a row".to_owned(), |title| quoted(&title));
                return Err(Error::Refused(format!(
                    "An agent is being {how} {named}. Move or merge it once the agent has started, or cancel the start."
                )));
            }
        }
        Ok(())
    }

    pub(crate) fn forget_starts(
        &mut self,
        table: &BlockId,
        removed: bool,
    ) -> Result<Vec<Write>, Error> {
        let mut rows = HashSet::new();
        if !removed && let Some((_, index)) = known(self.database_index(table))? {
            rows.extend(index.rows.iter().map(|row| row.id.clone()));
        }
        let mut forgotten = Vec::new();
        let prefix = format!("{table} ");
        for (id, _) in self.store.kept_under(KeptKind::Run, &prefix)? {
            let row = id[prefix.len()..].split(' ').next();
            if row.is_none_or(|row| !rows.contains(&RowId::stored(row))) {
                forgotten.push(Write::Keep {
                    kind: KeptKind::Run,
                    id,
                    value: None,
                });
            }
        }
        for kind in [KeptKind::Start, KeptKind::Assigned] {
            for (id, value) in self.store.kept_under(kind, "")? {
                let Some((home, row)) = id.split_once(' ') else {
                    continue;
                };
                let at = (BlockId::stored(home), RowId::stored(row));
                let now = self.living(&at.0, &at.1)?;
                let gone = now.0 == *table && !rows.contains(&now.1);
                if !gone && (at.0 != *table || now == at) {
                    continue;
                }
                forgotten.push(Write::Keep {
                    kind,
                    id,
                    value: None,
                });
                let (kept, to) = (kind == KeptKind::Assigned, place(&now.0, &now.1));
                if !gone && kept && self.store.kept(kind, &to)?.is_none() {
                    let value = Some(value);
                    forgotten.push(Write::Keep {
                        kind,
                        id: to,
                        value,
                    });
                }
            }
        }
        for (key, stored) in self.store.remembered_under(THREAD)? {
            let Ok(assigned) = serde_json::from_str::<AssignedRow>(&stored) else {
                continue;
            };
            let mut left = assigned.places();
            let mut changed = false;
            for (home, row) in &mut left {
                let now = self.living(home, row)?;
                if *home == *table && now.0 != *table {
                    (*home, *row) = now;
                    changed = true;
                }
            }
            let before = left.len();
            let mut kept = Vec::with_capacity(before);
            for place in left {
                let now = self.living(&place.0, &place.1)?;
                if now.0 != *table || rows.contains(&now.1) {
                    kept.push(place);
                }
            }
            if changed || kept.len() < before {
                let value = assigned.on(kept).map(|left| encode(&left)).transpose()?;
                forgotten.push(Write::Remember { key, value });
            }
        }
        Ok(forgotten)
    }
}
