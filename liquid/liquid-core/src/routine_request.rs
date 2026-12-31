use jiff::Timestamp;
use liquid_channel::{Failure, MAX_ROUTINE_PROMPT, MAX_ROUTINE_REQUESTS, MAX_ROUTINE_TITLE};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::agent::LIQUID_AI;
use crate::agent_grant;
use crate::automation::encode;
use crate::cli::{Answer, Call, usage};
use crate::clock::now_ms;
use crate::store::{KeptKind, MAX_KEPT_ROUTINES, Store, Write};
use crate::{Actor, Changed, Error, Workspace, id};

const WEEKDAYS: [&str; 7] = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];
const MOST_MINUTES: u32 = 365 * 24 * 60;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RoutineTimes {
    Every { minutes: u32 },
    Daily { at: String, weekdays: Vec<u8> },
    Once { at: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RoutineState {
    Waiting,
    Begun,
    Sent,
    Added,
    Declined,
    Expired,
    Left,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoutineBar {
    AccessEnded,
    TimePassed,
}

impl RoutineState {
    fn open(self) -> bool {
        self == Self::Waiting || self.tried()
    }

    pub fn tried(self) -> bool {
        matches!(self, Self::Begun | Self::Sent)
    }

    fn told(self) -> &'static str {
        match self {
            Self::Waiting | Self::Begun | Self::Sent => "waiting",
            Self::Added => "added",
            Self::Declined => "declined",
            Self::Expired => "expired",
            Self::Left => "closed",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoutineRequest {
    pub id: String,
    pub host: String,
    pub thread: String,
    pub title: String,
    pub prompt: String,
    pub times: RoutineTimes,
    pub asked: i64,
    pub state: RoutineState,
    pub declined: bool,
}

impl RoutineRequest {
    fn read(id: &str, stored: &str) -> Option<Self> {
        let request: Self = serde_json::from_str(stored).ok()?;
        (request.id == id
            && !request.host.is_empty()
            && !request.thread.is_empty()
            && !request.title.trim().is_empty()
            && !request.prompt.trim().is_empty()
            && request.times.valid())
        .then_some(request)
    }

    pub fn still_waiting(id: &str, stored: &str) -> bool {
        #[derive(Deserialize)]
        struct Status {
            id: String,
            state: RoutineState,
            declined: bool,
        }
        serde_json::from_str::<Status>(stored).is_ok_and(|status| {
            status.id == id && status.state == RoutineState::Waiting && !status.declined
        })
    }

    fn asked_by(&self, host: &str, thread: &str) -> bool {
        self.host == host && self.thread == thread
    }

    fn told(&self) -> &'static str {
        match self.declined {
            true => RoutineState::Declined.told(),
            false => self.state.told(),
        }
    }

    fn asks_the_same(&self, other: &Self) -> bool {
        self.title == other.title && self.prompt == other.prompt && self.times == other.times
    }

    fn print(&self) -> Result<String, Error> {
        let asked = (
            &self.host,
            &self.thread,
            &self.title,
            &self.prompt,
            &self.times,
        );
        let digest = Sha256::digest(encode(&asked)?);
        Ok(digest.iter().map(|byte| format!("{byte:02x}")).collect())
    }

    fn drop_kept(&self) -> Result<Vec<Write>, Error> {
        let mut writes = vec![Write::Keep {
            kind: KeptKind::Routine,
            id: self.id.clone(),
            value: None,
        }];
        if self.told() == RoutineState::Declined.told() {
            writes.push(Write::Keep {
                kind: KeptKind::Refused,
                id: self.print()?,
                value: Some(String::new()),
            });
        }
        Ok(writes)
    }

    fn keep(&self) -> Result<Write, Error> {
        Ok(Write::Keep {
            kind: KeptKind::Routine,
            id: self.id.clone(),
            value: Some(encode(self)?),
        })
    }
}

fn times(call: &Call) -> Result<RoutineTimes, Failure> {
    if call
        .args
        .get("webhook")
        .is_some_and(|given| !given.is_null())
    {
        return Err(Failure::new(
            "refused",
            "An Automation asked for here runs at set times. It cannot have a webhook.",
        ));
    }
    let weekdays = call.text("on")?;
    match (call.text("every")?, call.text("at")?, call.text("once")?) {
        (Some(every), None, None) if weekdays.is_none() => {
            let minutes = every.parse().ok();
            let minutes = minutes.filter(|minutes| (1..=MOST_MINUTES).contains(minutes));
            Ok(RoutineTimes::Every {
                minutes: minutes.ok_or_else(|| {
                    usage(format!("--every takes 1 to {MOST_MINUTES} whole minutes."))
                })?,
            })
        }
        (None, Some(at), None) => Ok(RoutineTimes::Daily {
            at: time_of_day(at)?,
            weekdays: weekdays.map_or(Ok(Vec::new()), days)?,
        }),
        (None, None, Some(at)) if weekdays.is_none() => {
            if !later(at) {
                return Err(usage(
                    "--once takes a later moment with its offset, such as 2030-01-31T07:30:00+01:00.",
                ));
            }
            Ok(RoutineTimes::Once { at: at.to_owned() })
        }
        _ => Err(usage(
            "Give one of --every, --at and --once. Only --at takes --on.",
        )),
    }
}

impl RoutineTimes {
    pub fn valid(&self) -> bool {
        match self {
            Self::Every { minutes } => (1..=MOST_MINUTES).contains(minutes),
            Self::Daily { at, weekdays } => {
                time_of_day(at).is_ok() && weekdays.iter().all(|day| *day < 7)
            }
            Self::Once { at } => at.parse::<Timestamp>().is_ok(),
        }
    }
}

fn later(at: &str) -> bool {
    at.parse::<Timestamp>()
        .is_ok_and(|at| at.as_millisecond() > now_ms())
}

fn time_of_day(at: &str) -> Result<String, Failure> {
    let parts = at.split_once(':').filter(|_| at.len() == 5);
    let below = |text: &str, most: u8| {
        text.bytes().all(|byte| byte.is_ascii_digit())
            && text.len() == 2
            && text.parse::<u8>().is_ok_and(|part| part < most)
    };
    match parts {
        Some((hour, minute)) if below(hour, 24) && below(minute, 60) => Ok(at.to_owned()),
        _ => Err(usage("--at takes a time of day such as 07:30.")),
    }
}

fn days(given: &str) -> Result<Vec<u8>, Failure> {
    let mut chosen = Vec::new();
    for name in given.split(',') {
        let day = WEEKDAYS.iter().zip(0..).find(|(known, _)| **known == name);
        let (_, day) =
            day.ok_or_else(|| usage(format!("--on takes days from {}.", WEEKDAYS.join(","))))?;
        chosen.push(day);
    }
    chosen.sort_unstable();
    chosen.dedup();
    if chosen.len() == WEEKDAYS.len() {
        chosen.clear();
    }
    Ok(chosen)
}

fn written<'a>(call: &Call<'a>, key: &str, most: usize) -> Result<&'a str, Failure> {
    let text = call.required(key)?;
    if text.trim().is_empty() {
        return Err(usage(format!("The argument {key} is empty.")));
    }
    if text.chars().count() > most {
        let holds = format!("The argument {key} has at most {most} characters.");
        return Err(Failure::limit("limit", holds, most, Some("routine add")));
    }
    Ok(text)
}

impl<S: Store> Workspace<S> {
    fn routine_requests(&mut self) -> Result<Vec<RoutineRequest>, Error> {
        self.read_routines(|_, _| {})
    }

    fn read_routines(
        &mut self,
        mut damaged: impl FnMut(String, &str),
    ) -> Result<Vec<RoutineRequest>, Error> {
        let mut requests = Vec::new();
        for (id, kept) in self.store.kept_under(KeptKind::Routine, "")? {
            match RoutineRequest::read(&id, &kept) {
                Some(request) => requests.push(request),
                None => damaged(id, &kept),
            }
        }
        requests.sort_by_key(|request| request.asked);
        Ok(requests)
    }

    fn may_still_ask(&mut self, request: &RoutineRequest) -> Result<bool, Error> {
        let key = agent_grant::key(&request.host, &request.thread);
        Ok(self.live_agent_grant(&key)?.is_some())
    }

    pub(crate) fn routine_add(&mut self, call: &mut Call) -> Answer {
        let Actor::Agent {
            profile,
            host,
            thread,
            ..
        } = call.actor
        else {
            return Err(Error::NotAllowed.into());
        };
        if profile.as_str() == LIQUID_AI {
            return Err(Failure::new(
                "refused",
                "Only a persistent agent has routines.",
            ));
        }
        let title = written(call, "title", MAX_ROUTINE_TITLE)?;
        if title.contains(char::is_control) {
            return Err(usage("A routine's title is one line."));
        }
        let request = RoutineRequest {
            id: id::fresh()?,
            host: host.clone(),
            thread: thread.clone(),
            title: title.trim().to_owned(),
            prompt: written(call, "text", MAX_ROUTINE_PROMPT)?.to_owned(),
            times: times(call)?,
            asked: now_ms(),
            state: RoutineState::Waiting,
            declined: false,
        };
        let all = self.routine_requests()?;
        let own = || all.iter().filter(|known| known.asked_by(host, thread));
        let denied = || Failure::new("denied", "The person declined this routine.");
        for known in own().filter(|known| known.asks_the_same(&request)) {
            if known.told() == RoutineState::Declined.told() {
                return Err(denied());
            }
            if known.state.open() {
                return Ok(json!({"routine": known.id, "state": known.told()}));
            }
        }
        if self
            .store
            .kept(KeptKind::Refused, &request.print()?)?
            .is_some()
        {
            return Err(denied());
        }
        if own().filter(|known| known.state.open()).count() >= MAX_ROUTINE_REQUESTS {
            let holds = format!("At most {MAX_ROUTINE_REQUESTS} routines of a thread wait.");
            return Err(Failure::limit(
                "limit",
                holds,
                MAX_ROUTINE_REQUESTS,
                Some("routine add"),
            ));
        }
        let mut writes = vec![request.keep()?];
        let mut settled = all.iter().filter(|known| !known.state.open());
        for _ in MAX_KEPT_ROUTINES..=all.len() {
            let oldest = settled.next().ok_or_else(|| {
                let holds = format!("At most {MAX_KEPT_ROUTINES} routines wait on a device.");
                Failure::limit("limit", holds, MAX_KEPT_ROUTINES, Some("routine add"))
            })?;
            writes.extend(oldest.drop_kept()?);
        }
        self.store.migrate(&writes)?;
        call.changed.push(Changed::Workspace);
        Ok(json!({"routine": request.id, "state": request.told()}))
    }

    pub(crate) fn routines_listed(&mut self, call: &Call) -> Answer {
        let Actor::Agent { host, thread, .. } = call.actor else {
            return Err(Error::NotAllowed.into());
        };
        let mut own = self.routine_requests()?;
        own.retain(|known| known.asked_by(host, thread));
        let told = own.iter().map(|known| {
            json!({
                "id": known.id,
                "title": known.title,
                "asked": known.asked,
                "state": known.told(),
            })
        });
        Ok(json!({"routines": told.collect::<Value>()}))
    }

    pub fn dismiss_damaged_routine(&mut self, id: String) -> Result<(), Error> {
        let kind = KeptKind::Routine;
        let kept = self.store.kept(kind, &id)?.ok_or(Error::NotFound)?;
        if RoutineRequest::read(&id, &kept).is_some() {
            return Err(Error::Changed);
        }
        self.store.migrate(&[Write::Keep {
            kind,
            id,
            value: None,
        }])
    }

    pub fn waiting_with_damage(
        &mut self,
        damaged: impl FnMut(String, &str),
    ) -> Result<Vec<RoutineRequest>, Error> {
        let mut waiting = self.read_routines(damaged)?;
        waiting.retain(|request| request.state.open());
        Ok(waiting)
    }

    pub fn routine_bar(&mut self, request: &RoutineRequest) -> Result<Option<RoutineBar>, Error> {
        if !self.may_still_ask(request)? {
            return Ok(Some(RoutineBar::AccessEnded));
        }
        let passed = matches!(&request.times, RoutineTimes::Once { at } if !later(at));
        Ok(passed.then_some(RoutineBar::TimePassed))
    }

    pub fn open_routine(&mut self, id: &str) -> Result<RoutineRequest, Error> {
        let kept = self.store.kept(KeptKind::Routine, id)?;
        kept.and_then(|kept| RoutineRequest::read(id, &kept))
            .filter(|request| request.state.open())
            .ok_or(Error::NotFound)
    }

    fn sendable_routine(&mut self, id: &str) -> Result<RoutineRequest, Error> {
        let request = self.open_routine(id)?;
        if request.declined {
            return Err(Error::Refused("You declined this Automation.".into()));
        }
        match self.routine_bar(&request)? {
            Some(RoutineBar::AccessEnded) => Err(Error::NoGrant),
            Some(RoutineBar::TimePassed) => Err(Error::Refused(
                "The time of this Automation has passed.".into(),
            )),
            None => Ok(request),
        }
    }

    pub fn begin_routine(&mut self, id: &str) -> Result<RoutineRequest, Error> {
        let request = self.sendable_routine(id)?;
        match request.state {
            RoutineState::Sent => Ok(request),
            _ => self.settle_routine(request, RoutineState::Begun),
        }
    }

    pub fn routine_prepared(&mut self, id: &str) -> Result<RoutineRequest, Error> {
        let request = self.sendable_routine(id)?;
        if !request.state.tried() {
            return Err(Error::NotFound);
        }
        self.settle_routine(request, RoutineState::Sent)
    }

    pub fn routine_added(&mut self, id: &str) -> Result<RoutineRequest, Error> {
        let request = self.open_routine(id)?;
        match request.declined {
            true => Ok(request),
            false => self.settle_routine(request, RoutineState::Added),
        }
    }

    pub fn decline_routine(&mut self, id: &str) -> Result<RoutineRequest, Error> {
        let mut request = self.open_routine(id)?;
        request.declined = true;
        let state = match request.state.tried() {
            true => request.state,
            false => RoutineState::Declined,
        };
        self.settle_routine(request, state)
    }

    pub fn routine_not_added(&mut self, id: &str) -> Result<(), Error> {
        let request = self.open_routine(id)?;
        self.settle_routine(request, RoutineState::Declined)
            .map(drop)
    }

    pub fn leave_routine(&mut self, id: &str) -> Result<(), Error> {
        let request = self.open_routine(id)?;
        if !request.state.tried() {
            return Err(Error::Refused(
                "Nobody tried to add this Automation yet.".into(),
            ));
        }
        self.settle_routine(request, RoutineState::Left).map(drop)
    }

    pub fn expire_routines(
        &mut self,
        host: &str,
        earlier: &[String],
    ) -> Result<Vec<String>, Error> {
        let mut requests = self.routine_requests()?;
        requests.retain(|request| {
            request.state == RoutineState::Waiting
                && request.host == host
                && earlier.contains(&request.thread)
        });
        let mut writes = Vec::new();
        for request in &mut requests {
            request.state = RoutineState::Expired;
            writes.push(request.keep()?);
        }
        if !writes.is_empty() {
            self.store.migrate(&writes)?;
        }
        Ok(requests.into_iter().map(|request| request.id).collect())
    }

    fn settle_routine(
        &mut self,
        mut request: RoutineRequest,
        state: RoutineState,
    ) -> Result<RoutineRequest, Error> {
        request.state = state;
        self.store.migrate(&[request.keep()?])?;
        Ok(request)
    }
}
