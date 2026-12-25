use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::agent::OTHER_AGENTS;
use crate::assign::{MAX_NAME, agent_field, fingerprint, known, on_one_line};
use crate::automation::{Assigned, Course, Given, Told, encode};
use crate::skipped_step::{SkipReason, StepKind};
use crate::store::{KeptKind, Store, Write};
use crate::told_name::quoted;
use crate::{
    ActionId, Actor, AgentProfileId, Assign, Assignee, Automation, AutomationId, BlockId, Broken,
    Cell, Changed, ChosenPairing, CommentId, Document, Error, FieldId, NamedStart, PageId,
    Permission, Ran, RoleId, RowId, Worker, Workspace,
};

const THREAD: &str = "thread row ";
const HELD_BACK: &str = "A row from outside is held back. Let it through before you move it.";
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
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Order {
    pub title: String,
    pub message: String,
    pub previous: Option<Worker>,
    pub calls: bool,
    pub fresh: bool,
    pub stale: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssignedRow {
    pub table: BlockId,
    pub row: RowId,
    pub automation: String,
    pub at: i64,
    #[serde(skip)]
    pub title: String,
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
    automation: AutomationId,
    role: RoleId,
    name: String,
    setup: String,
    test: bool,
    table: BlockId,
    row: RowId,
    cause: Option<ActionId>,
    #[serde(default)]
    run: Option<ActionId>,
    #[serde(default)]
    from: usize,
    #[serde(default)]
    waited: Option<String>,
    #[serde(default)]
    question: u64,
    #[serde(default)]
    open: Vec<FieldId>,
    #[serde(default)]
    filled: Vec<FieldId>,
    #[serde(default)]
    outside: bool,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub(crate) enum What {
    Row(Box<ForRow>),
    Comment { page: PageId, comment: CommentId },
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Kept {
    pub(crate) id: String,
    pub(crate) to: Assign,
    pub(crate) thread: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) link: Option<String>,
    #[serde(default)]
    pub(crate) calls: bool,
    pub(crate) state: StartState,
    #[serde(flatten)]
    pub(crate) what: What,
}

impl Kept {
    pub(crate) fn write(&self) -> Result<Write, Error> {
        Ok(self.keep(KeptKind::Start, Some(encode(self)?)))
    }

    fn removal(&self) -> Write {
        self.keep(KeptKind::Start, None)
    }

    fn keep(&self, kind: KeptKind, value: Option<String>) -> Write {
        let id = match &self.what {
            What::Row(row) => place(&row.table, &row.row),
            What::Comment { page, comment } => crate::mention::place(page, comment, &self.to),
        };
        Write::Keep { kind, id, value }
    }

    fn row(&self) -> Option<&ForRow> {
        match &self.what {
            What::Row(row) => Some(row),
            What::Comment { .. } => None,
        }
    }

    fn outside(&self) -> bool {
        self.row().is_some_and(|row| row.outside)
    }

    fn worker(&self) -> Result<Worker, Error> {
        Ok(Worker {
            host: self.to.host.clone(),
            host_name: self.to.host_name.clone(),
            thread: self.thread.clone().ok_or(Error::NotFound)?,
            agent: match &self.to.to {
                Assignee::Agent(agent) => Some(agent.clone()),
                Assignee::Thread(_) => None,
            },
            message: self.id.clone(),
        })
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

    fn settled(&self, worker: &Worker) -> Result<Vec<Write>, Error> {
        let mut writes = vec![
            self.keep(KeptKind::Assigned, Some(encode(worker)?)),
            self.removal(),
        ];
        if let Some(row) = self.row() {
            let assigned = AssignedRow {
                table: row.table.clone(),
                row: row.row.clone(),
                automation: row.name.chars().take(MAX_NAME).collect(),
                at: crate::clock::now_ms() / 1000,
                title: String::new(),
            };
            writes.push(Write::Remember {
                key: thread_key(&worker.host, &worker.thread),
                value: Some(encode(&assigned)?),
            });
        }
        Ok(writes)
    }
}

fn place(table: &BlockId, row: &RowId) -> String {
    format!("{table} {row}")
}

fn thread_key(host: &str, thread: &str) -> String {
    format!("{THREAD}{}", crate::agent_grant::key(host, thread))
}

pub(crate) fn interrupted(error: &Error) -> bool {
    matches!(
        error,
        Error::Storage(_) | Error::Document(_) | Error::Random
    )
}

fn sent_elsewhere() -> Error {
    Error::Refused("the start is on its way over another pairing".into())
}

impl<S: Store> Workspace<S> {
    fn kept_starts(&mut self) -> Result<Vec<Kept>, Error> {
        let stored = self.store.kept_under(KeptKind::Start, "")?;
        Ok(stored
            .iter()
            .filter_map(|(_, stored)| serde_json::from_str(stored).ok())
            .collect())
    }

    fn current(&mut self, id: &str) -> Result<Option<Kept>, Error> {
        Ok(self.kept_starts()?.into_iter().find(|kept| kept.id == id))
    }

    fn advance(&mut self, id: &str, change: impl FnOnce(&mut Kept) -> bool) -> Result<bool, Error> {
        let Some(mut kept) = self.current(id)? else {
            return Ok(false);
        };
        if !change(&mut kept) {
            return Ok(false);
        }
        self.store.migrate(&[kept.write()?])?;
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
                },
                outside: row.outside,
            })
        });
        Ok(asked.collect())
    }

    pub fn starts(&mut self) -> Result<Vec<Start>, Error> {
        let mut found = Vec::new();
        for kept in self.kept_starts()? {
            let outside = kept.outside();
            let over = kept.link.filter(|_| kept.thread.is_some());
            let held = match &over {
                Some(link) => self.holds(&kept.to.host, link)?,
                None => false,
            };
            let (title, what) = match kept.what {
                What::Row(row) => (
                    known(self.title_for(&row.role, &row.table, &row.row))?,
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
            });
        }
        Ok(found)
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
        let earlier = self.kept_starts()?;
        let of_row = |kept: &ForRow| kept.table == *table && kept.row == *row;
        let earlier = earlier
            .into_iter()
            .find(|kept| kept.row().is_some_and(of_row));
        let (sent, id) = match earlier {
            Some(kept) if !matches!(kept.state, StartState::Refused(_)) => {
                let title = self.shown_title(&Permission::Owner, table, row)?;
                let busy = format!("{} is already being assigned", quoted(&title));
                return Err(Error::Refused(busy));
            }
            Some(kept) if kept.row().is_some_and(|row| row.setup == setup) => {
                let sent = (kept.thread, kept.link, kept.calls);
                (sent, kept.id)
            }
            _ => ((None, None, false), ActionId::new()?.to_string()),
        };
        let (thread, link, calls) = sent;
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
                run: course.run.clone(),
                from: course.from,
                waited: course.id.clone(),
                question: course.question,
                open: course.open.clone(),
                filled: course.filled.clone(),
                outside: self.outside_state(table, row)?.is_some() && !automation.setup.outside,
            })),
        };
        kept.write()
    }

    pub fn confirm_starts(
        &mut self,
        confirmed: &[String],
        declined: &[String],
    ) -> Result<(), Error> {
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
        let kept = self.kept_starts()?.into_iter();
        Ok(kept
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
            let waits = kept.outside() && kept.state == StartState::Asked;
            if waits {
                kept.state = StartState::Ready;
            }
            waits
        })
    }

    fn other_pairing(&mut self, kept: &Kept, over: Option<&str>) -> Result<bool, Error> {
        Ok(match kept.link.as_deref() {
            link if over == link => false,
            Some(link) => self.holds(&kept.to.host, link)?,
            None => kept.thread.is_some() && self.is_here(&kept.to.host)?,
        })
    }

    pub fn start_order(&mut self, id: &str, over: Option<&str>) -> Result<Option<Order>, Error> {
        let Some(mut kept) = self.current(id)? else {
            return Ok(None);
        };
        let liq = match (over, &kept.what) {
            (Some(link), What::Row(row)) if kept.to.access().is_some() => {
                let automation = known(self.automation(&row.automation))?;
                let chosen = automation.is_some_and(|known| known.pairing == ChosenPairing::Same);
                match chosen {
                    true => self.liq_over(&kept.to.host, link)?,
                    false => None,
                }
            }
            _ => None,
        };
        let open = matches!(kept.state, StartState::Asked | StartState::Ready);
        let elsewhere = kept.link.as_deref() != over;
        let bound = !open || kept.thread.is_some() && self.other_pairing(&kept, over)?;
        if elsewhere && bound {
            return Err(sent_elsewhere());
        }
        let mut changed = false;
        if open {
            changed = elsewhere || kept.calls != liq.is_some();
            kept.calls = liq.is_some();
            if elsewhere {
                (kept.link, kept.thread) = (over.map(str::to_owned), None);
            }
        }
        let liq = liq.filter(|_| kept.calls);
        let mut order = match &kept.what {
            What::Row(row) => self.row_order(&kept.id, row, liq.as_deref())?,
            What::Comment { page, comment } => {
                self.mention_order(&kept.id, &kept.to, page, comment)?
            }
        };
        order.calls = kept.calls;
        if let (Some(link), Some(previous)) = (over.filter(|_| order.calls), &order.previous) {
            order.fresh = !self.granted_over(&kept.to.host, &previous.thread, link)?;
        }
        if changed && order.stale.is_none() {
            self.store.migrate(&[kept.write()?])?;
        }
        Ok(Some(order))
    }

    fn row_order(&mut self, id: &str, row: &ForRow, liq: Option<&str>) -> Result<Order, Error> {
        let title = known(self.title_for(&row.role, &row.table, &row.row))?;
        let mut order = Order {
            title: title.unwrap_or_default(),
            message: String::new(),
            previous: self.worker_of(row)?,
            calls: false,
            fresh: false,
            stale: None,
        };
        let automation = known(self.automation(&row.automation))?;
        let stale = match &automation {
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
        };
        let (Some(automation), None) = (automation, &stale) else {
            order.stale = stale;
            return Ok(order);
        };
        match self.ordered(&automation, row, id, liq) {
            Ok((title, message)) => (order.title, order.message) = (title, message),
            Err(error) if interrupted(&error) => return Err(error),
            Err(Error::Refused(reason)) => order.stale = Some(reason),
            Err(_) => order.stale = Some("a step before it cannot run".into()),
        }
        Ok(order)
    }

    fn unfit(&mut self, automation: &Automation, kept: &ForRow) -> Result<Option<String>, Error> {
        if self.withheld(&kept.table, &kept.row)? {
            return Ok(Some("its row is held back".into()));
        }
        if let Some(broken) = known(self.broken(automation))?.flatten() {
            return Ok(Some(self.broken_text(&broken)?));
        }
        let mut setup = automation.setup.clone();
        let index = known(self.table_index(&kept.table))?.map(|(_, index)| index);
        let marks = index.and_then(|index| index.marks(&kept.row));
        let filled = |field: &FieldId| {
            let mark = marks.and_then(|marks| marks.get(field.as_str()));
            mark.is_some_and(|mark| !mark.open() && mark.automation == kept.automation)
        };
        let own = |field: &FieldId| kept.test || kept.filled.contains(field) && filled(field);
        setup.conditions.retain(|condition| !own(&condition.field));
        Ok(match known(self.meets(&setup, &kept.row))? {
            Some(true) => None,
            _ => Some("the row no longer meets the conditions".to_owned()),
        })
    }

    fn ordered(
        &mut self,
        automation: &Automation,
        kept: &ForRow,
        id: &str,
        liq: Option<&str>,
    ) -> Result<(String, String), Error> {
        let (table, row) = (&kept.table, &kept.row);
        let (at, step) = automation.setup.assign_step().ok_or(Error::NotFound)?;
        self.rehearse(automation, table, row, kept.from..at, |this| {
            if let Some(reason) = this.unmet(table, row, &step.only_if)? {
                let fields = this.fields_of(table)?;
                let what = this.step_text(&fields, &StepKind::of(&step.act))?;
                let does = match reason {
                    SkipReason::NotMet(_) => "runs",
                    SkipReason::FormulaError(_) => "was skipped:",
                };
                let reason = reason.text(&fields);
                return Err(Error::Refused(format!("{} {does} {reason}", quoted(&what))));
            }
            let title = this.title_for(&automation.role, table, row)?;
            let message = this.assign_message(automation, table, row, id, liq)?;
            Ok((title, message))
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

    fn worker_of(&mut self, kept: &ForRow) -> Result<Option<Worker>, Error> {
        self.worker_at(&kept.table, &kept.row)
    }

    pub(crate) fn worker_at(
        &mut self,
        table: &BlockId,
        row: &RowId,
    ) -> Result<Option<Worker>, Error> {
        if let Some(database) = known(self.database(table))?.flatten()
            && let Some((_, index)) = known(self.database_index(table))?
            && let Some(cells) = index.cells(row)
        {
            let mut held = database
                .fields
                .iter()
                .map(|field| cells.get(field.id.as_str()));
            let worker = held.find_map(|cell| match cell {
                Some(Cell::Agent(worker)) => Some(worker.as_ref().clone()),
                _ => None,
            });
            if worker.is_some() {
                return Ok(worker);
            }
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

    pub fn send_start(
        &mut self,
        id: &str,
        thread: &str,
        over: Option<&str>,
    ) -> Result<bool, Error> {
        let Some(kept) = self.current(id)? else {
            return Ok(false);
        };
        if self.other_pairing(&kept, over)? {
            return Err(sent_elsewhere());
        }
        self.advance(id, |kept| match kept.state {
            StartState::Ready => {
                if kept.link.as_deref() != over {
                    kept.link = over.map(str::to_owned);
                    kept.calls = false;
                }
                kept.thread = Some(thread.to_owned());
                kept.state = StartState::Sending;
                true
            }
            StartState::Sending => {
                kept.thread.as_deref() == Some(thread) && kept.link.as_deref() == over
            }
            _ => false,
        })
    }

    pub fn unsend_start(&mut self, id: &str, thread: &str) -> Result<bool, Error> {
        self.advance(id, |kept| {
            let sent = kept.state == StartState::Sending && kept.thread.as_deref() == Some(thread);
            if sent {
                kept.state = StartState::Ready;
            }
            sent
        })
    }

    pub fn refuse_start(&mut self, id: &str, reason: &str) -> Result<bool, Error> {
        self.advance(id, |kept| {
            let open = matches!(kept.state, StartState::Ready | StartState::Sending);
            if open {
                kept.state = StartState::Refused(reason.chars().take(MAX_REASON).collect());
            }
            open
        })
    }

    pub fn retry_start(&mut self, id: &str) -> Result<bool, Error> {
        self.advance(id, |kept| {
            let refused = matches!(kept.state, StartState::Refused(_));
            if refused {
                kept.state = StartState::Ready;
            }
            refused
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
                    grant: grant.cloned(),
                    over: link,
                    pairing: over.map(str::to_owned),
                    worker: worker.clone(),
                };
                self.pending = kept.settled(&worker)?;
                let course = Course {
                    id: row.waited.clone(),
                    question: row.question,
                    open: row.open.clone(),
                    filled: row.filled.clone(),
                    run: row.run.clone(),
                    from: row.from,
                    cause: row.cause.clone(),
                    test: row.test,
                    ..Course::default()
                };
                self.run_steps(automation, &row.row, &course, Given::Worker(&assigned))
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
                .extend(self.record_worker(&kept, row, &worker, stopped)?);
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

    fn record_worker(
        &mut self,
        kept: &Kept,
        row: &ForRow,
        worker: &Worker,
        stopped: Option<(&Automation, &Broken)>,
    ) -> Result<Vec<Changed>, Error> {
        self.pending = kept.settled(worker)?;
        let mut changed = vec![Changed::Table(row.table.clone())];
        changed.extend(stopped.map(|_| Changed::Automations));
        match self.write_worker(row, worker, stopped, &mut changed) {
            Ok(()) => Ok(changed),
            Err(error) => {
                self.rollback();
                if interrupted(&error) {
                    return Err(error);
                }
                self.store.migrate(&kept.settled(worker)?)?;
                Ok(Vec::new())
            }
        }
    }

    fn write_worker(
        &mut self,
        kept: &ForRow,
        worker: &Worker,
        stopped: Option<(&Automation, &Broken)>,
        changed: &mut Vec<Changed>,
    ) -> Result<(), Error> {
        let database = self.database(&kept.table)?.ok_or(Error::NotFound)?;
        let field = agent_field(&database).ok_or(Error::NotFound)?;
        let (doc, index) = self.database_index(&kept.table)?;
        crate::database::set_worker(doc, index, &kept.table, &kept.row, &field, worker)?;
        let mut touched = vec![Document::Table(kept.table.clone())];
        let told = match stopped {
            Some((automation, broken)) => {
                touched.push(Document::Workspace);
                self.note_stop(automation, broken)?
            }
            None => Told::default(),
        };
        let told = Told {
            cause: kept.cause.clone(),
            run: kept.run.clone(),
            ..told
        };
        self.record_run(
            &kept.automation,
            Permission::Role(kept.role.clone()),
            touched,
            Vec::new(),
            told,
            changed,
        )?;
        Ok(())
    }

    pub fn row_of_thread(
        &mut self,
        host: &str,
        thread: &str,
    ) -> Result<Option<AssignedRow>, Error> {
        let stored = self.remembered(&thread_key(host, thread))?;
        let row = stored.and_then(|stored| serde_json::from_str::<AssignedRow>(&stored).ok());
        let Some(mut row) = row else {
            return Ok(None);
        };
        (row.table, row.row) = self.living(&row.table, &row.row)?;
        let title = known(self.shown_title(&Permission::Owner, &row.table, &row.row))?;
        Ok(title.map(|title| {
            row.title = on_one_line(&title, MAX_NAME);
            row
        }))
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
                    "An agent is being {how} {named}. Move it once the agent has started, or cancel the start."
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
        let rows: HashSet<RowId> = match known(self.database_index(table))? {
            Some((_, index)) if !removed => {
                let rows = index.rows.iter();
                rows.map(|row| row.id.clone()).collect()
            }
            _ => HashSet::new(),
        };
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
            let Ok(mut assigned) = serde_json::from_str::<AssignedRow>(&stored) else {
                continue;
            };
            let now = self.living(&assigned.table, &assigned.row)?;
            let value = if now.0 == *table && !rows.contains(&now.1) {
                None
            } else if assigned.table == *table && now.0 != *table {
                (assigned.table, assigned.row) = now;
                Some(encode(&assigned)?)
            } else {
                continue;
            };
            forgotten.push(Write::Remember { key, value });
        }
        Ok(forgotten)
    }
}
