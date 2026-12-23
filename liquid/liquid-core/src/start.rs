use serde::{Deserialize, Serialize};

use crate::assign::{MAX_NAME, agent_field, fingerprint, known, on_one_line};
use crate::automation::{Assigned, encode};
use crate::store::{KeptKind, Store, Write};
use crate::{
    ActionId, AgentProfileId, Assign, Assignee, Automation, AutomationId, BlockId, Cell, Changed,
    Document, Error, Permission, Ran, RoleId, RowId, Worker, Workspace,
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
    pub state: StartState,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Order {
    pub title: String,
    pub message: String,
    pub previous: Option<Worker>,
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
            found.push(Start {
                id: kept.id,
                title: title.unwrap_or_default(),
                automation: kept.automation,
                name: kept.name,
                table: kept.table,
                row: kept.row,
                to: kept.to,
                thread: kept.thread,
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
        let (thread, id) = match earlier {
            Some(kept) if !matches!(kept.state, StartState::Refused(_)) => {
                let title = self.shown_title(table, row)?;
                let busy = format!("“{title}” is already being assigned");
                return Err(Error::Refused(busy));
            }
            Some(kept) if kept.setup == setup => (kept.thread, kept.id),
            _ => (None, ActionId::new()?.to_string()),
        };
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

    pub fn start_order(&mut self, id: &str) -> Result<Option<Order>, Error> {
        let Some(kept) = self.current(id)? else {
            return Ok(None);
        };
        let title = known(self.title_for(&kept.role, &kept.table, &kept.row))?;
        let mut order = Order {
            title: title.unwrap_or_default(),
            message: String::new(),
            previous: self.worker_of(&kept)?,
            stale: None,
        };
        let automation = known(self.automation(&kept.automation))?;
        let stale = match &automation {
            None => Some("the Automation was deleted".to_owned()),
            Some(automation) if fingerprint(automation)? != kept.setup => {
                Some("the Automation was changed".to_owned())
            }
            Some(automation) if !kept.test && !automation.on => {
                Some("the Automation was turned off".to_owned())
            }
            Some(automation) => match known(self.meets(&automation.setup, &kept.row))? {
                Some(true) => self.denial(automation, &kept)?,
                Some(false) if kept.test && self.has_row(&kept)? => {
                    self.denial(automation, &kept)?
                }
                _ => Some("the row no longer meets the conditions".to_owned()),
            },
        };
        match (automation, stale) {
            (Some(automation), None) => {
                order.message =
                    self.assign_message(&automation, &kept.table, &kept.row, &kept.id)?;
            }
            (_, reason) => order.stale = reason,
        }
        Ok(Some(order))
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

    pub fn send_start(&mut self, id: &str, thread: &str) -> Result<bool, Error> {
        self.advance(id, |kept| {
            let sends = match kept.state {
                StartState::Ready => true,
                StartState::Sending => kept.thread.as_deref() == Some(thread),
                _ => false,
            };
            if sends {
                kept.thread = Some(thread.to_owned());
                kept.state = StartState::Sending;
            }
            sends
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
        grant: Option<&AgentProfileId>,
    ) -> Result<Option<Ran>, Error> {
        let kept = self.current(id)?;
        let Some(kept) = kept.filter(|kept| kept.state == StartState::Sending) else {
            return Ok(None);
        };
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
        let mut ran = match &current {
            Some(automation) => {
                let assigned = Assigned {
                    grant: grant.cloned(),
                    worker: worker.clone(),
                };
                self.pending = kept.settled(&worker)?;
                self.run_steps(automation, &kept.row, kept.cause.clone(), Some(&assigned))
            }
            None => Ran {
                automation: kept.automation.clone(),
                name: kept.name.clone(),
                notices: Vec::new(),
                changed: Vec::new(),
                outcome: Err(Error::Refused(
                    "the Automation changed while the agent started".into(),
                )),
            },
        };
        if let Err(error) = &ran.outcome {
            if interrupted(error) {
                return Err(error.clone());
            }
            ran.changed.extend(self.record_worker(&kept, &worker)?);
        }
        ran.changed.push(Changed::Starts);
        Ok(Some(ran))
    }

    fn record_worker(&mut self, kept: &Kept, worker: &Worker) -> Result<Vec<Changed>, Error> {
        self.pending = kept.settled(worker)?;
        match self.write_worker(kept, worker) {
            Ok(()) => Ok(vec![Changed::Table(kept.table.clone())]),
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

    fn write_worker(&mut self, kept: &Kept, worker: &Worker) -> Result<(), Error> {
        let database = self.database(&kept.table)?.ok_or(Error::NotFound)?;
        let field = agent_field(&database).ok_or(Error::NotFound)?;
        let (doc, index) = self.database_index(&kept.table)?;
        crate::database::set_worker(doc, index, &kept.table, &kept.row, &field, worker)?;
        self.record_run(
            &kept.automation,
            Permission::Role(kept.role.clone()),
            kept.cause.clone(),
            vec![Document::Table(kept.table.clone())],
            Vec::new(),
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
                && kept.to.access().is_some()
                && kept.state == StartState::Sending
                && kept.thread.as_deref() == Some(thread)
        }))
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
