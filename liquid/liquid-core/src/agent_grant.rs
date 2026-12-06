use std::time::{SystemTime, UNIX_EPOCH};

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjType, ROOT};

use crate::model::{self, Entry};
use crate::store::Store;
use crate::workspace::Written;
use crate::{
    Actor, AgentProfileId, AreaId, Changed, Document, Error, Mutation, Origin, Request, RoleId,
    Workspace,
};

const GRANTS: &str = "agent_grants";
const PROFILE: &str = "profile";
const ROLE: &str = "role";
const AREA: &str = "area";
const EXPIRES: &str = "expires";
const STATE: &str = "state";
const ALLOWED: &str = "allowed";

pub const MAX_AGENT_GRANTS: usize = 1_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrantState {
    Requested,
    Allowed,
    Denied,
    Revoked,
}

impl GrantState {
    fn name(self) -> &'static str {
        match self {
            Self::Requested => "requested",
            Self::Allowed => "allowed",
            Self::Denied => "denied",
            Self::Revoked => "revoked",
        }
    }

    fn of(text: &str) -> Option<Self> {
        Some(match text {
            "requested" => Self::Requested,
            "allowed" => Self::Allowed,
            "denied" => Self::Denied,
            "revoked" => Self::Revoked,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentGrant {
    pub thread: String,
    pub profile: AgentProfileId,
    pub role: Option<RoleId>,
    pub area: Option<AreaId>,
    pub expires: Option<i64>,
    pub allowed: Option<i64>,
    pub state: GrantState,
}

fn read(entry: &Entry) -> Option<AgentGrant> {
    let text = |key| entry.get(key).filter(|text| !text.is_empty());
    Some(AgentGrant {
        thread: entry.id.clone(),
        profile: AgentProfileId::new(entry.get(PROFILE)?),
        role: text(ROLE).map(RoleId::stored),
        area: text(AREA).map(AreaId::stored),
        expires: text(EXPIRES).and_then(|text| text.parse().ok()),
        allowed: text(ALLOWED).and_then(|text| text.parse().ok()),
        state: GrantState::of(entry.get(STATE)?)?,
    })
}

fn ended(grant: &AgentGrant, now: i64) -> bool {
    match grant.state {
        GrantState::Revoked => true,
        GrantState::Allowed => grant.expires.is_some_and(|at| at <= now),
        GrantState::Requested | GrantState::Denied => false,
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

fn top(doc: &mut AutoCommit) -> Result<automerge::ObjId, Error> {
    match model::child(doc, &ROOT, GRANTS) {
        Some(map) => Ok(map),
        None => Ok(doc.put_object(ROOT, GRANTS, ObjType::Map)?),
    }
}

impl<S: Store> Workspace<S> {
    pub fn agent_grants(&mut self) -> Result<Vec<AgentGrant>, Error> {
        let doc = self.doc(&Document::Workspace)?;
        Ok(
            model::child(doc, &ROOT, GRANTS).map_or_else(Vec::new, |map| {
                model::sorted_in(doc, &map)
                    .iter()
                    .filter_map(read)
                    .collect()
            }),
        )
    }

    pub fn end_ended_agent_grants(
        &mut self,
        listed_at: i64,
        live: &[String],
    ) -> Result<Vec<String>, Error> {
        let ended: Vec<String> = self
            .agent_grants()?
            .into_iter()
            .filter(|grant| {
                grant.state == GrantState::Allowed
                    && grant.expires.is_none()
                    && grant.allowed.is_some_and(|at| at < listed_at)
                    && !live.contains(&grant.thread)
            })
            .map(|grant| grant.thread)
            .collect();
        let owner = self.owner().clone();
        for thread in &ended {
            self.apply(Request {
                actor: Actor::Person(owner.clone()),
                origin: Origin::Ui,
                mutation: Mutation::RevokeAgentGrant {
                    thread: thread.clone(),
                },
            })?;
        }
        Ok(ended)
    }

    pub(crate) fn agent_grant(&mut self, thread: &str) -> Result<Option<AgentGrant>, Error> {
        let doc = self.doc(&Document::Workspace)?;
        Ok(model::entry(doc, GRANTS, thread).and_then(|entry| read(&entry)))
    }

    pub(crate) fn live_agent_grant(&mut self, thread: &str) -> Result<Option<AgentGrant>, Error> {
        let now = now_ms();
        Ok(self.agent_grant(thread)?.filter(|grant| {
            grant.state == GrantState::Allowed
                && grant.role.is_some()
                && grant.expires.is_none_or(|at| at > now)
        }))
    }

    pub(crate) fn write_agent_grant(
        &mut self,
        thread: &str,
        create: bool,
        fields: &[(&str, &str)],
    ) -> Result<Written, Error> {
        let doc = self.doc(&Document::Workspace)?;
        let map = top(doc)?;
        match model::live_in(doc, &map, thread) {
            Some(entry) => {
                for (key, value) in fields {
                    doc.put(&entry, *key, *value)?;
                }
            }
            None if !create => return Err(Error::NotFound),
            None => {
                let listed = model::sorted_in(doc, &map);
                if listed.len() >= MAX_AGENT_GRANTS {
                    let now = now_ms();
                    let evicted = listed
                        .iter()
                        .find(|entry| read(entry).is_some_and(|grant| ended(&grant, now)));
                    let Some(evicted) = evicted else {
                        return Err(Error::TooMany);
                    };
                    if let Some(entry) = model::live_in(doc, &map, &evicted.id) {
                        model::mark_deleted(doc, &entry)?;
                    }
                }
                model::insert_in(doc, &map, thread, fields)?;
            }
        }
        Ok(Written::new(Document::Workspace, Changed::Workspace))
    }

    pub(crate) fn write_request_agent_grant(
        &mut self,
        thread: &str,
        profile: &AgentProfileId,
    ) -> Result<Written, Error> {
        self.write_agent_grant(
            thread,
            true,
            &[
                (PROFILE, profile.as_str()),
                (ROLE, ""),
                (AREA, ""),
                (EXPIRES, ""),
                (STATE, GrantState::Requested.name()),
            ],
        )
    }

    pub(crate) fn write_allow_agent_grant(
        &mut self,
        thread: &str,
        profile: &AgentProfileId,
        role: &RoleId,
        area: Option<&AreaId>,
        expires: Option<i64>,
    ) -> Result<Written, Error> {
        self.role(role)?;
        if let Some(area) = area
            && !self.areas()?.iter().any(|known| known.id == *area)
        {
            return Err(Error::NotFound);
        }
        let expires = expires.map(|at| at.to_string()).unwrap_or_default();
        let allowed = now_ms().to_string();
        self.write_agent_grant(
            thread,
            true,
            &[
                (PROFILE, profile.as_str()),
                (ROLE, role.as_str()),
                (AREA, area.map_or("", AreaId::as_str)),
                (EXPIRES, expires.as_str()),
                (ALLOWED, allowed.as_str()),
                (STATE, GrantState::Allowed.name()),
            ],
        )
    }

    pub(crate) fn write_agent_grant_state(
        &mut self,
        thread: &str,
        state: GrantState,
    ) -> Result<Written, Error> {
        self.write_agent_grant(thread, false, &[(STATE, state.name())])
    }
}
