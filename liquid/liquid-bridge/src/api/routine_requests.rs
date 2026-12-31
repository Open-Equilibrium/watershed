use std::collections::HashSet;
use std::sync::{Condvar, LazyLock, Mutex, PoisonError};

use liquid_core::{Changed, Error, RoutineBar, RoutineRequest, RoutineState, Workspace};
use meta_harness_core::remote::Host;
use meta_harness_core::{Delivery, FIRST_WAIT, NewRoutine, Permissions, RoutineStanding, in_time};

use super::details::BridgeSchedule;
use super::replica::LiquidWorkspace;
use super::session::{AgentHost, run};
use crate::frb_generated::RustAutoOpaque;
use crate::message::message;
use crate::mirror::Mirror;
use crate::replica_store::Replica;
use crate::state::locked;

static ASKING: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Mutex::default);
static ASKED: Condvar = Condvar::new();

struct Asking(String);

impl Asking {
    fn alone(id: &str) -> Result<Self, String> {
        let busy = locked(&ASKING);
        let (mut busy, _) = ASKED
            .wait_timeout_while(busy, FIRST_WAIT, |busy| busy.contains(id))
            .unwrap_or_else(PoisonError::into_inner);
        match busy.insert(id.to_owned()) {
            true => Ok(Self(id.to_owned())),
            false => Err("Another check of this Automation did not end in time.".into()),
        }
    }
}

impl Drop for Asking {
    fn drop(&mut self) {
        locked(&ASKING).remove(&self.0);
        ASKED.notify_all();
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeRoutineRequest {
    pub id: String,
    pub host: String,
    pub thread: String,
    pub title: String,
    pub prompt: String,
    pub schedule: Option<BridgeSchedule>,
    pub damaged: bool,
    pub asked_ms: i64,
    pub declined: bool,
    pub unsettled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeRoutineStanding {
    Ready,
    Restricted,
    AccessEnded,
    OtherHost,
    EarlierThread,
    NoAgent,
    TimePassed,
    NotConnected,
    Unresolved,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeRoutineOutcome {
    Added,
    Declined,
    StillThere,
    Changed,
    Unproven,
    Removed,
    Moved,
    Unconfirmed,
    NotThere,
    Untraced,
    Left,
}

fn asked<T: Send>(answer: impl Future<Output = Result<T, String>> + Send) -> Result<T, String> {
    run(in_time(answer))
}

fn its_host(host: &AgentHost, request: &RoutineRequest) -> Result<Host, String> {
    let (here, host) = asked(host.host.identified())?;
    match here == request.host {
        true => Ok(host),
        false => Err("This Automation was asked for on another agent host.".into()),
    }
}

fn standing(host: &Host, request: &RoutineRequest) -> Result<RoutineStanding, String> {
    let told = asked(host.agent_routine_standing(&request.id))?;
    Ok(read(request, told))
}

fn read(request: &RoutineRequest, told: RoutineStanding) -> RoutineStanding {
    match told {
        RoutineStanding::Unrecorded if request.state == RoutineState::Sent => {
            RoutineStanding::Untraced
        }
        RoutineStanding::Unrecorded => RoutineStanding::Absent,
        told => told,
    }
}

fn never_sent(host: &AgentHost, request: &RoutineRequest) -> bool {
    !request.declined
        && its_host(host, request)
            .and_then(|host| standing(&host, request))
            .is_ok_and(|known| known == RoutineStanding::Absent)
}

pub(crate) fn prepare(host: &Host, id: &str) -> Result<(), String> {
    asked(host.agent_routine_prepare(id))
}

pub(crate) fn deliver(host: &Host, request: RoutineRequest) -> Result<RoutineStanding, String> {
    let schedule: BridgeSchedule = request.times.mirror();
    let routine = NewRoutine {
        id: Some(request.id),
        title: request.title,
        prompt: request.prompt,
        schedule: schedule.to_core()?,
        delivery: Delivery::Queue,
    };
    asked(host.agent_routine_request(&request.thread, routine))
}

impl LiquidWorkspace {
    pub fn routine_requests(&self) -> Result<Vec<BridgeRoutineRequest>, String> {
        self.ask(|workspace| {
            let mut cards = Vec::new();
            let waiting = workspace.waiting_with_damage(|id, raw| {
                cards.push(BridgeRoutineRequest::damaged(id, raw));
            })?;
            cards.extend(waiting.into_iter().map(Mirror::mirror));
            Ok(cards)
        })
    }

    pub fn dismiss_damaged_routine(&self, id: String) -> Result<BridgeRoutineOutcome, String> {
        self.decided(|workspace| workspace.dismiss_damaged_routine(id))?;
        Ok(BridgeRoutineOutcome::Left)
    }

    pub fn routine_request_standing(
        &self,
        host: Option<RustAutoOpaque<AgentHost>>,
        id: String,
    ) -> Result<BridgeRoutineStanding, String> {
        let host = host.as_ref().map(|host| host.blocking_read());
        self.standing_of(host.as_deref(), &id)
    }

    pub(crate) fn standing_of(
        &self,
        host: Option<&AgentHost>,
        id: &str,
    ) -> Result<BridgeRoutineStanding, String> {
        let request = self.ask(|workspace| workspace.open_routine(id))?;
        if request.state.tried() && !host.is_some_and(|host| never_sent(host, &request)) {
            return Ok(BridgeRoutineStanding::Unresolved);
        }
        match self.ask(|workspace| workspace.routine_bar(&request))? {
            Some(RoutineBar::AccessEnded) => return Ok(BridgeRoutineStanding::AccessEnded),
            Some(RoutineBar::TimePassed) => return Ok(BridgeRoutineStanding::TimePassed),
            None => {}
        }
        let Some(host) = host else {
            return Ok(BridgeRoutineStanding::NotConnected);
        };
        let (here, host) = asked(host.host.identified())?;
        if here != request.host {
            return Ok(BridgeRoutineStanding::OtherHost);
        }
        let agents = asked(host.agents())?;
        let current = agents.iter().find(|agent| agent.thread == request.thread);
        Ok(match current.map(|agent| agent.permissions) {
            Some(Permissions::FullAccess) => BridgeRoutineStanding::Ready,
            Some(_) => BridgeRoutineStanding::Restricted,
            None if agents.iter().any(|a| a.threads.contains(&request.thread)) => {
                BridgeRoutineStanding::EarlierThread
            }
            None => BridgeRoutineStanding::NoAgent,
        })
    }

    pub fn expire_switched_routines(&self, host: &AgentHost) -> Result<Vec<String>, String> {
        let (here, host) = asked(host.host.identified())?;
        self.expire_switched(&host, &here)
    }

    pub fn add_requested_routine(
        &self,
        host: &AgentHost,
        id: String,
    ) -> Result<BridgeRoutineOutcome, String> {
        let _asking = Asking::alone(&id)?;
        let request = self.ask(|workspace| workspace.open_routine(&id))?;
        if request.declined {
            return Err("You declined this Automation.".into());
        }
        let host = its_host(host, &request)?;
        if request.state.tried() {
            let known = standing(&host, &request)?;
            if known != RoutineStanding::Absent {
                return self.concluded(&request, known);
            }
        } else if self.expire_switched(&host, &request.host)?.contains(&id) {
            return Err("The agent went on in a new thread, so this request expired.".into());
        }
        self.decided(|workspace| workspace.begin_routine(&id))?;
        prepare(&host, &id)?;
        let request = self.decided(|workspace| workspace.routine_prepared(&id))?;
        let error = match deliver(&host, request.clone()) {
            Ok(known) => return self.concluded(&request, read(&request, known)),
            Err(error) => error,
        };
        match standing(&host, &request) {
            Ok(RoutineStanding::Absent) | Err(_) => Err(error),
            Ok(known) => self.concluded(&request, known),
        }
    }

    pub fn check_requested_routine(
        &self,
        host: &AgentHost,
        id: String,
    ) -> Result<BridgeRoutineOutcome, String> {
        let _asking = Asking::alone(&id)?;
        let (host, request) = self.tried(host, &id)?;
        self.checked(&host, &request)
    }

    pub fn decline_requested_routine(
        &self,
        host: Option<RustAutoOpaque<AgentHost>>,
        id: String,
    ) -> Result<BridgeRoutineOutcome, String> {
        let host = host.as_ref().map(|host| host.blocking_read());
        self.decline_on(host.as_deref(), &id)
    }

    pub(crate) fn decline_on(
        &self,
        host: Option<&AgentHost>,
        id: &str,
    ) -> Result<BridgeRoutineOutcome, String> {
        let request = self.decided(|workspace| workspace.decline_routine(id))?;
        if !request.state.tried() {
            return Ok(BridgeRoutineOutcome::Declined);
        }
        let Some(host) = host else {
            return Ok(BridgeRoutineOutcome::Unconfirmed);
        };
        let _asking = Asking::alone(id)?;
        self.checked(&its_host(host, &request)?, &request)
    }

    pub fn leave_requested_routine(
        &self,
        host: &AgentHost,
        id: String,
    ) -> Result<BridgeRoutineOutcome, String> {
        let _asking = Asking::alone(&id)?;
        let (host, request) = self.tried(host, &id)?;
        let known = asked(host.agent_routine_leave(&id))?;
        self.left(&request, read(&request, known))
    }

    pub(crate) fn left(
        &self,
        request: &RoutineRequest,
        known: RoutineStanding,
    ) -> Result<BridgeRoutineOutcome, String> {
        match known {
            RoutineStanding::Changed
            | RoutineStanding::Unproven
            | RoutineStanding::Moved
            | RoutineStanding::Removed
            | RoutineStanding::Untraced => {
                self.decided(|workspace| workspace.leave_routine(&request.id))?;
                Ok(BridgeRoutineOutcome::Left)
            }
            known => self.concluded(request, known),
        }
    }

    fn tried(&self, host: &AgentHost, id: &str) -> Result<(Host, RoutineRequest), String> {
        let request = self.ask(|workspace| workspace.open_routine(id))?;
        if !request.state.tried() {
            return Err("Nobody tried to add this Automation yet.".into());
        }
        Ok((its_host(host, &request)?, request))
    }

    fn checked(
        &self,
        host: &Host,
        request: &RoutineRequest,
    ) -> Result<BridgeRoutineOutcome, String> {
        let known = match request.declined {
            true => asked(host.agent_routine_withdraw(&request.id))?,
            false => standing(host, request)?,
        };
        self.concluded(request, known)
    }

    pub(crate) fn concluded(
        &self,
        request: &RoutineRequest,
        known: RoutineStanding,
    ) -> Result<BridgeRoutineOutcome, String> {
        let id = &request.id;
        let known = match known {
            RoutineStanding::Removed | RoutineStanding::Kept if request.declined => {
                RoutineStanding::Withdrawn
            }
            known => known,
        };
        Ok(match known {
            RoutineStanding::Unchanged => {
                match self
                    .decided(|workspace| workspace.routine_added(id))?
                    .declined
                {
                    true => BridgeRoutineOutcome::StillThere,
                    false => BridgeRoutineOutcome::Added,
                }
            }
            RoutineStanding::Kept => {
                self.decided(|workspace| workspace.leave_routine(id))?;
                BridgeRoutineOutcome::Left
            }
            RoutineStanding::Withdrawn => {
                self.decided(|workspace| workspace.routine_not_added(id))?;
                BridgeRoutineOutcome::Declined
            }
            RoutineStanding::Changed => BridgeRoutineOutcome::Changed,
            RoutineStanding::Unproven => BridgeRoutineOutcome::Unproven,
            RoutineStanding::Removed => BridgeRoutineOutcome::Removed,
            RoutineStanding::Moved => BridgeRoutineOutcome::Moved,
            RoutineStanding::Unknown => BridgeRoutineOutcome::Unconfirmed,
            RoutineStanding::Absent => BridgeRoutineOutcome::NotThere,
            RoutineStanding::Untraced | RoutineStanding::Unrecorded => {
                BridgeRoutineOutcome::Untraced
            }
        })
    }

    fn expire_switched(&self, host: &Host, here: &str) -> Result<Vec<String>, String> {
        let mut earlier = Vec::new();
        for agent in asked(host.agents())? {
            let current = agent.thread;
            earlier.extend(agent.threads.into_iter().filter(|known| *known != current));
        }
        let mut inner = self.writable().map_err(message)?;
        let expired = inner.workspace.expire_routines(here, &earlier);
        let expired = expired.map_err(message)?;
        if !expired.is_empty() {
            inner.notify(&[Changed::Workspace]);
        }
        Ok(expired)
    }

    fn decided<T>(
        &self,
        settle: impl FnOnce(&mut Workspace<Replica>) -> Result<T, Error>,
    ) -> Result<T, String> {
        let mut inner = self.writable().map_err(message)?;
        let settled = settle(&mut inner.workspace).map_err(message)?;
        inner.notify(&[Changed::Workspace]);
        Ok(settled)
    }
}
