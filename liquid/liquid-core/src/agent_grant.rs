use automerge::ReadDoc;
use automerge::transaction::Transactable;

use crate::clock::now_ms;
use crate::model::{self, Entry};
use crate::store::{Store, Write};
use crate::workspace::Written;
use crate::{
    Actor, AgentProfileId, AreaId, Changed, Document, Error, Mutation, Origin, Request, RoleId,
    Worker, Workspace,
};

pub(crate) const GRANTS: &str = "agent_grants";
const HOST: &str = "host";
const HOST_NAME: &str = "host_name";
const LINK: &str = "link";
const THREAD: &str = "thread";
const PROFILE: &str = "profile";
const ROLE: &str = "role";
const AREA: &str = "area";
const EXPIRES: &str = "expires";
const STATE: &str = "state";
const ALLOWED: &str = "allowed";

pub const MAX_AGENT_GRANTS: usize = 1_000;

const LINKED_GRANT_MS: i64 = 7 * 24 * 60 * 60 * 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrantState {
    Requested,
    Allowed,
    Denied,
    Revoked,
    Unlinked,
}

impl GrantState {
    fn name(self) -> &'static str {
        match self {
            Self::Requested => "requested",
            Self::Allowed => "allowed",
            Self::Denied => "denied",
            Self::Revoked => "revoked",
            Self::Unlinked => "unlinked",
        }
    }

    fn of(text: &str) -> Option<Self> {
        Some(match text {
            "requested" => Self::Requested,
            "allowed" => Self::Allowed,
            "denied" => Self::Denied,
            "revoked" => Self::Revoked,
            "unlinked" => Self::Unlinked,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentGrant {
    pub host: String,
    pub host_name: String,
    pub link: Option<String>,
    pub thread: String,
    pub profile: AgentProfileId,
    pub role: Option<RoleId>,
    pub area: Option<AreaId>,
    pub expires: Option<i64>,
    pub allowed: Option<i64>,
    pub state: GrantState,
}

impl AgentGrant {
    pub(crate) fn live(&self, now: i64) -> bool {
        self.state == GrantState::Allowed
            && !self.host.is_empty()
            && self.role.is_some()
            && self.expires.is_none_or(|at| at > now)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HostLink {
    pub(crate) id: String,
    pub(crate) name: String,
}

#[derive(Clone, Copy, Debug)]
pub enum Lister<'a> {
    Here(&'a str),
    Over(&'a str),
}

impl Lister<'_> {
    fn lists(&self, grant: &AgentGrant) -> bool {
        match self {
            Self::Here(host) => {
                grant.link.is_none() && grant.host == *host && grant.expires.is_none()
            }
            Self::Over(link) => grant.link.as_deref() == Some(link),
        }
    }
}

pub(crate) enum Through<'a> {
    Here { expires: Option<i64> },
    Link(&'a HostLink),
}

pub(crate) fn key(host: &str, thread: &str) -> String {
    serde_json::json!([host, thread]).to_string()
}

fn time_or_past(text: &str) -> i64 {
    text.parse().unwrap_or(0)
}

fn read(entry: &Entry) -> Option<AgentGrant> {
    let text = |key| entry.get(key).filter(|text| !text.is_empty());
    Some(AgentGrant {
        host: text(HOST).unwrap_or_default().to_owned(),
        host_name: text(HOST_NAME).unwrap_or_default().to_owned(),
        link: text(LINK).map(str::to_owned),
        thread: text(THREAD)?.to_owned(),
        profile: AgentProfileId::new(entry.get(PROFILE)?),
        role: text(ROLE).map(RoleId::stored),
        area: text(AREA).map(AreaId::stored),
        expires: text(EXPIRES).map(time_or_past),
        allowed: text(ALLOWED).map(time_or_past),
        state: GrantState::of(entry.get(STATE)?)?,
    })
}

fn ended(grant: &AgentGrant, now: i64) -> bool {
    match grant.state {
        GrantState::Revoked | GrantState::Unlinked => true,
        GrantState::Allowed => grant.expires.is_some_and(|at| at <= now),
        GrantState::Requested | GrantState::Denied => false,
    }
}

impl<S: Store> Workspace<S> {
    pub fn agent_grants(&mut self) -> Result<Vec<AgentGrant>, Error> {
        let doc = self.doc(&Document::Workspace)?;
        Ok(model::sorted(doc, GRANTS).iter().filter_map(read).collect())
    }

    pub(crate) fn grants_over(&mut self, link: &str) -> Result<Vec<AgentGrant>, Error> {
        let mut grants = self.agent_grants()?;
        grants.retain(|grant| {
            grant.state == GrantState::Allowed && grant.link.as_deref() == Some(link)
        });
        Ok(grants)
    }

    pub(crate) fn drop_hostless_agent_grants(&mut self) -> Result<(), Error> {
        let document = Document::Workspace;
        let doc = self.doc(&document)?;
        let hostless: Vec<_> = model::sorted(doc, GRANTS)
            .into_iter()
            .filter(|entry| entry.get(HOST).is_none_or(str::is_empty))
            .filter_map(|entry| model::live(doc, GRANTS, &entry.id))
            .collect();
        if hostless.is_empty() {
            return Ok(());
        }
        for entry in &hostless {
            model::mark_deleted(doc, entry)?;
        }
        let snapshot = doc.save();
        self.docs.remove(&document);
        self.store.migrate(&[Write::Replace { document, snapshot }])
    }

    pub fn end_ended_agent_grants(
        &mut self,
        listed_at: i64,
        lister: Lister<'_>,
        live: &[String],
    ) -> Result<Vec<String>, Error> {
        let ended: Vec<_> = self
            .agent_grants()?
            .into_iter()
            .filter(|grant| {
                grant.state == GrantState::Allowed
                    && lister.lists(grant)
                    && grant.allowed.is_some_and(|at| at < listed_at)
                    && !live.contains(&grant.thread)
            })
            .map(|grant| (grant.host, grant.thread))
            .collect();
        let owner = self.owner().clone();
        for (host, thread) in &ended {
            self.apply(Request {
                actor: Actor::Person(owner.clone()),
                origin: Origin::Ui,
                mutation: Mutation::RevokeAgentGrant {
                    host: host.clone(),
                    thread: thread.clone(),
                },
            })?;
        }
        Ok(ended.into_iter().map(|(_, thread)| thread).collect())
    }

    pub(crate) fn agent_grant(&mut self, key: &str) -> Result<Option<AgentGrant>, Error> {
        let doc = self.doc(&Document::Workspace)?;
        Ok(model::entry(doc, GRANTS, key)
            .and_then(|entry| read(&entry))
            .filter(|grant| self::key(&grant.host, &grant.thread) == key))
    }

    pub(crate) fn granted_through(
        &mut self,
        worker: &Worker,
        pairing: Option<&str>,
    ) -> Result<bool, Error> {
        let grant = self.live_agent_grant(&key(&worker.host, &worker.thread))?;
        Ok(grant.is_some_and(|grant| grant.link.as_deref() == pairing))
    }

    pub(crate) fn live_agent_grant(&mut self, key: &str) -> Result<Option<AgentGrant>, Error> {
        let now = now_ms();
        Ok(self.agent_grant(key)?.filter(|grant| grant.live(now)))
    }

    pub(crate) fn write_agent_grant(
        &mut self,
        host: &str,
        thread: &str,
        create: bool,
        fields: &[(&str, &str)],
    ) -> Result<Written, Error> {
        let doc = self.doc(&Document::Workspace)?;
        let map = model::top(doc, GRANTS)?;
        let key = key(host, thread);
        match model::live_in(doc, &map, &key) {
            Some(entry) => {
                for (key, value) in fields {
                    doc.put(&entry, *key, *value)?;
                }
            }
            None if !create => return Err(Error::NotFound),
            None => {
                if doc.length(&map) >= MAX_AGENT_GRANTS {
                    let listed = model::sorted_in(doc, &map);
                    if listed.len() >= MAX_AGENT_GRANTS {
                        let now = now_ms();
                        let evicted = listed
                            .iter()
                            .find(|entry| read(entry).is_some_and(|grant| ended(&grant, now)))
                            .ok_or(Error::TooMany)?;
                        if let Some(entry) = model::live_in(doc, &map, &evicted.id) {
                            model::mark_deleted(doc, &entry)?;
                        }
                    }
                }
                let entry = model::insert_in(doc, &map, &key, fields)?;
                doc.put(&entry, HOST, host)?;
                doc.put(&entry, THREAD, thread)?;
            }
        }
        Ok(Written::new(Document::Workspace, Changed::Workspace))
    }

    pub(crate) fn write_request_agent_grant(
        &mut self,
        host: &str,
        thread: &str,
        profile: &AgentProfileId,
    ) -> Result<Written, Error> {
        self.write_agent_grant(
            host,
            thread,
            true,
            &[
                (PROFILE, profile.as_str()),
                (ROLE, ""),
                (AREA, ""),
                (EXPIRES, ""),
                (LINK, ""),
                (HOST_NAME, ""),
                (STATE, GrantState::Requested.name()),
            ],
        )
    }

    pub(crate) fn write_allow_agent_grant(
        &mut self,
        host: &str,
        thread: &str,
        profile: &AgentProfileId,
        role: &RoleId,
        area: Option<&AreaId>,
        through: &Through<'_>,
    ) -> Result<Written, Error> {
        self.role(role)?;
        if let Some(area) = area
            && !self.areas()?.iter().any(|known| known.id == *area)
        {
            return Err(Error::NotFound);
        }
        let allowed = now_ms();
        let (expires, link, name) = match through {
            Through::Here { expires } => (*expires, "", ""),
            Through::Link(HostLink { id, name }) => {
                (Some(allowed + LINKED_GRANT_MS), id.as_str(), name.as_str())
            }
        };
        let expires = expires.map(|at| at.to_string()).unwrap_or_default();
        let allowed = allowed.to_string();
        self.write_agent_grant(
            host,
            thread,
            true,
            &[
                (PROFILE, profile.as_str()),
                (ROLE, role.as_str()),
                (AREA, area.map_or("", AreaId::as_str)),
                (EXPIRES, expires.as_str()),
                (ALLOWED, allowed.as_str()),
                (LINK, link),
                (HOST_NAME, name),
                (STATE, GrantState::Allowed.name()),
            ],
        )
    }

    pub(crate) fn write_agent_grant_state(
        &mut self,
        host: &str,
        thread: &str,
        state: GrantState,
    ) -> Result<Written, Error> {
        self.write_agent_grant(host, thread, false, &[(STATE, state.name())])
    }
}
