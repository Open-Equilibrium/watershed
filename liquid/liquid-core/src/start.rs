use serde::{Deserialize, Serialize};

use crate::agent::OTHER_AGENTS;
use crate::assign::{MAX_NAME, agent_field, fingerprint, known, on_one_line};
use crate::automation::{Assigned, Told, encode};
use crate::skipped_step::{SkipReason, StepKind};
use crate::store::{KeptKind, Store, Write};
use crate::{
    ActionId, AgentProfileId, Assign, Assignee, Automation, AutomationId, BlockId, Broken, Cell,
    Changed, ChosenPairing, Document, Error, Permission, Ran, RoleId, RowId, Worker, Workspace,
};

const THREAD: &str = "thread row ";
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
pub struct Start {
    pub id: String,
    pub automation: AutomationId,
    pub name: String,
    pub table: BlockId,
    pub row: RowId,
    pub title: String,
    pub to: Assign,
    pub thread: Option<String>,
    pub over: Option<String>,
    pub held: bool,
    pub state: StartState,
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

#[derive(Serialize, Deserialize)]
struct Kept {
    id: String,
    automation: AutomationId,
    role: RoleId,
    name: String,
    setup: String,
    test: bool,
    table: BlockId,
    row: RowId,
    to: Assign,
    thread: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    link: Option<String>,
    #[serde(default)]
    calls: bool,
    cause: Option<ActionId>,
    state: StartState,
}

impl Kept {
    fn write(&self) -> Result<Write, Error> {
        Ok(self.keep(KeptKind::Start, Some(encode(self)?)))
    }

    fn removal(&self) -> Write {
        self.keep(KeptKind::Start, None)
    }

    fn keep(&self, kind: KeptKind, value: Option<String>) -> Write {
        let id = place(&self.table, &self.row);
        Write::Keep { kind, id, value }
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
        let row = AssignedRow {
            table: self.table.clone(),
            row: self.row.clone(),
            automation: self.name.chars().take(MAX_NAME).collect(),
            at: crate::clock::now_ms() / 1000,
            title: String::new(),
        };
        Ok(vec![
            self.keep(KeptKind::Assigned, Some(encode(worker)?)),
            Write::Remember {
                key: thread_key(&worker.host, &worker.thread),
                value: Some(encode(&row)?),
            },
            self.removal(),
        ])
    }
}

fn place(table: &BlockId, row: &RowId) -> String {
    format!("{table} {row}")
}

fn thread_key(host: &str, thread: &str) -> String {
    format!("{THREAD}{}", crate::agent_grant::key(host, thread))
}

fn interrupted(error: &Error) -> bool {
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

    pub fn starts(&mut self) -> Result<Vec<Start>, Error> {
        let mut found = Vec::new();
        for kept in self.kept_starts()? {
            let title = known(self.title_for(&kept.role, &kept.table, &kept.row))?;
            let over = kept.link.filter(|_| kept.thread.is_some());
            let held = match &over {
                Some(link) => self.holds(&kept.to.host, link)?,
                None => false,
            };
            found.push(Start {
                id: kept.id,
                title: title.unwrap_or_default(),
                automation: kept.automation,
                name: kept.name,
                table: kept.table,
                row: kept.row,
                to: kept.to,
                thread: kept.thread,
                over,
                held,
                state: kept.state,
            });
        }
        Ok(found)
    }

    pub(crate) fn ask_start(
        &mut self,
        automation: &Automation,
        table: &BlockId,
        row: &RowId,
        cause: Option<ActionId>,
        test: bool,
    ) -> Result<(), Error> {
        let assign = automation.setup.assigns().ok_or(Error::NotFound)?;
        if assign.task.trim().is_empty() {
            return Err(Error::Refused(
                "the step has no task yet; say what the agent should do".into(),
            ));
        }
        let setup = fingerprint(automation)?;
        let earlier = self.kept_starts()?;
        let earlier = earlier
            .into_iter()
            .find(|kept| kept.table == *table && kept.row == *row);
        let (sent, id) = match earlier {
            Some(kept) if !matches!(kept.state, StartState::Refused(_)) => {
                let title = self.shown_title(table, row)?;
                let busy = format!("“{title}” is already being assigned");
                return Err(Error::Refused(busy));
            }
            Some(kept) if kept.setup == setup => {
                let sent = (kept.thread, kept.link, kept.calls);
                (sent, kept.id)
            }
            _ => ((None, None, false), ActionId::new()?.to_string()),
        };
        let (thread, link, calls) = sent;
        let kept = Kept {
            id,
            automation: automation.id.clone(),
            role: automation.role.clone(),
            name: automation.setup.name.clone(),
            setup,
            test,
            table: table.clone(),
            row: row.clone(),
            to: Assign {
                task: String::new(),
                ..assign.clone()
            },
            thread,
            link,
            calls,
            cause,
            state: StartState::Asked,
        };
        self.store.migrate(&[kept.write()?])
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
            } else if confirmed.contains(&kept.id) {
                kept.state = StartState::Ready;
                writes.push(kept.write()?);
            }
        }
        self.store.migrate(&writes)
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
        let automation = known(self.automation(&kept.automation))?;
        let chosen = automation
            .as_ref()
            .is_some_and(|known| known.pairing == ChosenPairing::Same);
        let liq = match over {
            Some(link) if chosen && kept.to.access().is_some() => {
                self.liq_over(&kept.to.host, link)?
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
        let title = known(self.title_for(&kept.role, &kept.table, &kept.row))?;
        let mut order = Order {
            title: title.unwrap_or_default(),
            message: String::new(),
            previous: self.worker_of(&kept)?,
            calls: kept.calls,
            fresh: false,
            stale: None,
        };
        if let (Some(link), Some(previous)) = (over.filter(|_| order.calls), &order.previous) {
            order.fresh = !self.granted_over(&kept.to.host, &previous.thread, link)?;
        }
        let stale = match &automation {
            None => Some("the Automation was deleted".to_owned()),
            Some(automation) if fingerprint(automation)? != kept.setup => {
                Some("the Automation was changed".to_owned())
            }
            Some(automation) if !kept.test && !automation.on => {
                Some("the Automation was turned off".to_owned())
            }
            Some(automation) => match self.denial(automation, &kept)? {
                Some(denied) => Some(denied),
                None => self.unfit(automation, &kept)?,
            },
        };
        let (Some(automation), None) = (automation, &stale) else {
            order.stale = stale;
            return Ok(Some(order));
        };
        let liq = liq.filter(|_| order.calls);
        match self.ordered(&automation, &kept, liq.as_deref()) {
            Ok((title, message)) => {
                if changed {
                    self.store.migrate(&[kept.write()?])?;
                }
                (order.title, order.message) = (title, message);
            }
            Err(error) if interrupted(&error) => return Err(error),
            Err(Error::Refused(reason)) => order.stale = Some(reason),
            Err(_) => order.stale = Some("a step before it cannot run".into()),
        }
        Ok(Some(order))
    }

    fn unfit(&mut self, automation: &Automation, kept: &Kept) -> Result<Option<String>, Error> {
        if let Some(broken) = known(self.broken(automation))?.flatten() {
            return Ok(Some(self.broken_text(&broken)?));
        }
        Ok(match known(self.meets(&automation.setup, &kept.row))? {
            Some(true) => None,
            Some(false) if kept.test && self.has_row(kept)? => None,
            _ => Some("the row no longer meets the conditions".to_owned()),
        })
    }

    fn ordered(
        &mut self,
        automation: &Automation,
        kept: &Kept,
        liq: Option<&str>,
    ) -> Result<(String, String), Error> {
        let (table, row) = (&kept.table, &kept.row);
        let (at, step) = automation.setup.assign_step().ok_or(Error::NotFound)?;
        self.rehearse(automation, table, row, at, |this| {
            if let Some(reason) = this.unmet(table, row, &step.only_if)? {
                let fields = this.fields_of(table)?;
                let what = this.step_text(&fields, &StepKind::of(&step.act))?;
                let does = match reason {
                    SkipReason::NotMet(_) => "runs",
                    SkipReason::FormulaError(_) => "was skipped:",
                };
                let reason = reason.text(&fields);
                return Err(Error::Refused(format!("“{what}” {does} {reason}")));
            }
            let title = this.title_for(&automation.role, table, row)?;
            let message = this.assign_message(automation, table, row, &kept.id, liq)?;
            Ok((title, message))
        })
    }

    fn denial(&mut self, automation: &Automation, kept: &Kept) -> Result<Option<String>, Error> {
        match self.permitted(automation, &kept.table) {
            Ok(()) => Ok(None),
            Err(Error::Denied { capability, table }) => Ok(Some(format!(
                "its Role no longer allows {capability} on “{table}”"
            ))),
            Err(Error::NotFound) => Ok(Some(
                "its Role, or something it uses, was deleted".to_owned(),
            )),
            Err(error) => Err(error),
        }
    }

    fn has_row(&mut self, kept: &Kept) -> Result<bool, Error> {
        let index = known(self.database_index(&kept.table))?;
        Ok(index.is_some_and(|(_, index)| index.cells(&kept.row).is_some()))
    }

    fn worker_of(&mut self, kept: &Kept) -> Result<Option<Worker>, Error> {
        if let Some(database) = known(self.database(&kept.table))?.flatten()
            && let Some((_, index)) = known(self.database_index(&kept.table))?
            && let Some(cells) = index.cells(&kept.row)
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
        let stored = self
            .store
            .kept(KeptKind::Assigned, &place(&kept.table, &kept.row))?;
        Ok(stored.and_then(|stored| serde_json::from_str(&stored).ok()))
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
        let worker = Worker {
            host: kept.to.host.clone(),
            host_name: kept.to.host_name.clone(),
            thread: kept.thread.clone().ok_or(Error::NotFound)?,
            agent: match &kept.to.to {
                Assignee::Agent(agent) => Some(agent.clone()),
                Assignee::Thread(_) => None,
            },
            message: kept.id.clone(),
        };
        let mut current = known(self.automation(&kept.automation))?;
        if let Some(automation) = &current
            && fingerprint(automation)? != kept.setup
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
                self.run_steps(automation, &kept.row, kept.cause.clone(), Some(&assigned))
            }
            Err(reason) => Ran {
                automation: kept.automation.clone(),
                name: kept.name.clone(),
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
                .extend(self.record_worker(&kept, &worker, stopped)?);
        }
        ran.changed.push(Changed::Starts);
        Ok(Some(ran))
    }

    fn record_worker(
        &mut self,
        kept: &Kept,
        worker: &Worker,
        stopped: Option<(&Automation, &Broken)>,
    ) -> Result<Vec<Changed>, Error> {
        self.pending = kept.settled(worker)?;
        match self.write_worker(kept, worker, stopped) {
            Ok(()) => {
                let mut changed = vec![Changed::Table(kept.table.clone())];
                changed.extend(stopped.map(|_| Changed::Automations));
                Ok(changed)
            }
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
        kept: &Kept,
        worker: &Worker,
        stopped: Option<(&Automation, &Broken)>,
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
        self.record_run(
            &kept.automation,
            Permission::Role(kept.role.clone()),
            kept.cause.clone(),
            touched,
            Vec::new(),
            told,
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
        let title = known(self.shown_title(&row.table, &row.row))?;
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

    pub(crate) fn forget_starts(
        &mut self,
        table: &BlockId,
        removed: bool,
    ) -> Result<Vec<Write>, Error> {
        let rows: Vec<RowId> = match known(self.database_index(table))? {
            Some((_, index)) if !removed => index.rows.iter().map(|row| row.id.clone()).collect(),
            _ => Vec::new(),
        };
        let gone = |row: &str| !rows.iter().any(|kept| kept.as_str() == row);
        let mut forgotten = Vec::new();
        let prefix = format!("{table} ");
        for kind in [KeptKind::Start, KeptKind::Assigned] {
            for (id, _) in self.store.kept_under(kind, &prefix)? {
                if gone(&id[prefix.len()..]) {
                    let value = None;
                    forgotten.push(Write::Keep { kind, id, value });
                }
            }
        }
        for (key, stored) in self.store.remembered_under(THREAD)? {
            let row = serde_json::from_str::<AssignedRow>(&stored).ok();
            if row.is_some_and(|row| row.table == *table && gone(row.row.as_str())) {
                forgotten.push(Write::Remember { key, value: None });
            }
        }
        Ok(forgotten)
    }
}
