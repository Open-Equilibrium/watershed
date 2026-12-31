use liquid_channel::Failure;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use visible_text::hides_in_name;

use crate::agent::OTHER_AGENTS;
use crate::agent_grant::{self, HostLink};
use crate::assign::{MAX_FIELD_NAME, on_one_line};
use crate::automation::encode;
use crate::clock::now_ms;
use crate::store::{KeptKind, Store, Write};
use crate::{
    Actor, AgentProfileId, Automation, AutomationId, Error, Mutation, Origin, Request, Workspace,
};

pub fn no_access() -> Failure {
    Failure::new(
        "no_access",
        "This thread has no access to the Workspace, or it ended. Only the person can give it.",
    )
}

const MAX_LIQ_PATH: usize = 1_024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldLink {
    pub address: String,
    pub link: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkedAgentHost {
    pub id: String,
    pub name: String,
    pub address: String,
    pub linked: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChosenPairing {
    Same,
    Other,
    Missing,
}

#[derive(PartialEq, Eq, Serialize, Deserialize)]
struct Chosen {
    host: String,
    link: String,
}

#[derive(PartialEq, Eq, Serialize, Deserialize)]
enum Linked {
    Here,
    To {
        link: String,
        address: String,
        name: String,
        liq: Option<String>,
    },
    Before {
        address: String,
        name: String,
    },
}

impl Linked {
    fn over(&self, link: &str) -> bool {
        matches!(self, Self::To { link: known, .. } if known == link)
    }

    fn ended(self) -> Self {
        match self {
            Self::To { address, name, .. } => Self::Before { address, name },
            known => known,
        }
    }
}

pub fn link_of(token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update("liquid agent host link\0");
    hasher.update(token);
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn read(kept: &str) -> Result<Linked, Error> {
    serde_json::from_str(kept).map_err(|_| Error::WrongKind)
}

pub fn callable(liq: &str) -> bool {
    let changed_in_quotes = |letter| ['"', '$', '`'].contains(&letter);
    !liq.trim().is_empty()
        && liq.len() <= MAX_LIQ_PATH
        && !liq.contains(|letter| changed_in_quotes(letter) || hides_in_name(letter))
        && !(liq.starts_with('/') && liq.contains(r"\\"))
}

fn name_or(name: &str, address: &str) -> String {
    let unquoted = name.replace(['“', '”', '"', '„', '‟'], "");
    match on_one_line(&unquoted, MAX_FIELD_NAME) {
        name if name.is_empty() => address.to_owned(),
        name => name,
    }
}

fn keep_link(host: String, known: Option<&Linked>) -> Result<Write, Error> {
    Ok(Write::Keep {
        kind: KeptKind::Link,
        id: host,
        value: known.map(encode).transpose()?,
    })
}

impl<S: Store> Workspace<S> {
    fn linked(&mut self, host: &str) -> Result<Option<Linked>, Error> {
        let kept = self.store.kept(KeptKind::Link, host)?;
        kept.as_deref().map(read).transpose()
    }

    pub(crate) fn liq_on(&mut self, host: &str) -> Result<Option<String>, Error> {
        Ok(match self.linked(host)? {
            Some(Linked::To { liq, .. }) => liq,
            _ => None,
        })
    }

    fn pairings(
        &mut self,
        automation: &Automation,
    ) -> Result<Option<(Chosen, Option<Chosen>)>, Error> {
        let Some(assign) = automation
            .setup
            .assigns()
            .filter(|to| to.access().is_some())
        else {
            return Ok(None);
        };
        let Some(Linked::To { link, .. }) = self.linked(&assign.host)? else {
            return Ok(None);
        };
        let host = assign.host.clone();
        let kept = self.store.kept(KeptKind::Chosen, automation.id.as_str())?;
        let kept = kept.and_then(|kept| serde_json::from_str::<Chosen>(&kept).ok());
        let kept = kept.filter(|kept| kept.host == host);
        Ok(Some((Chosen { host, link }, kept)))
    }

    pub(crate) fn link_now(&mut self, automation: &AutomationId) -> Result<String, Error> {
        let stored = self.automation(automation)?;
        let now = self.pairings(&stored)?;
        let link = now.map(|(now, _)| now.link).unwrap_or_default();
        Ok(format!("{:?} {link}", stored.pairing))
    }

    pub(crate) fn chosen_pairing(
        &mut self,
        automation: &Automation,
    ) -> Result<ChosenPairing, Error> {
        Ok(match self.pairings(automation)? {
            None => ChosenPairing::Same,
            Some((_, None)) => ChosenPairing::Missing,
            Some((now, Some(chosen))) if now == chosen => ChosenPairing::Same,
            Some(_) => ChosenPairing::Other,
        })
    }

    pub(crate) fn pairing_now(
        &mut self,
        automation: &AutomationId,
    ) -> Result<Option<Write>, Error> {
        let stored = self.automation(automation)?;
        let now = self.pairings(&stored)?.map(|(now, _)| now);
        let (kind, id) = (KeptKind::Chosen, automation.to_string());
        if now.is_none() && self.store.kept(kind, &id)?.is_none() {
            return Ok(None);
        }
        let value = now.as_ref().map(encode).transpose()?;
        Ok(Some(Write::Keep { kind, id, value }))
    }

    pub fn choose_pairing(&mut self, automation: &AutomationId) -> Result<(), Error> {
        match self.pairing_now(automation)? {
            Some(chosen) => self.store.migrate(&[chosen]),
            None => Ok(()),
        }
    }

    pub fn link_host(
        &mut self,
        host: &str,
        held: &HeldLink,
        name: &str,
        liq: Option<&str>,
    ) -> Result<bool, Error> {
        match self.linked(host)? {
            Some(Linked::Here) => return Ok(false),
            Some(known @ Linked::To { .. }) if !known.over(&held.link) => return Ok(false),
            _ => {}
        }
        let mut writes = self.unlinking(&held.link, Some(host))?;
        let ended = (!writes.is_empty()).then_some(&*held.link);
        let now = Linked::To {
            link: held.link.clone(),
            address: held.address.clone(),
            name: name_or(name, &held.address),
            liq: liq.filter(|liq| callable(liq)).map(str::to_owned),
        };
        if self.linked(host)?.as_ref() != Some(&now) {
            writes.push(keep_link(host.to_owned(), Some(&now))?);
        }
        self.keep_links(writes, ended)?;
        Ok(true)
    }

    fn unlinking(&mut self, link: &str, except: Option<&str>) -> Result<Vec<Write>, Error> {
        let links = self.links()?.into_iter();
        let elsewhere = links.filter(|(id, known)| Some(id.as_str()) != except && known.over(link));
        elsewhere
            .map(|(id, known)| keep_link(id, Some(&known.ended())))
            .collect()
    }

    fn keep_links(&mut self, writes: Vec<Write>, ended: Option<&str>) -> Result<(), Error> {
        let grants = ended.map(|link| self.grants_over(link)).transpose()?;
        let link = match (ended, grants) {
            (Some(link), Some(grants)) if !grants.is_empty() => link.to_owned(),
            _ if writes.is_empty() => return Ok(()),
            _ => return self.store.migrate(&writes),
        };
        self.pending = writes;
        let done = self.apply(Request {
            actor: Actor::Person(self.owner().clone()),
            origin: Origin::Ui,
            mutation: Mutation::UnlinkAgentGrants { link },
        });
        if done.is_err() {
            self.rollback();
        }
        done.map(drop)
    }

    fn links(&mut self) -> Result<Vec<(String, Linked)>, Error> {
        let kept = self.store.kept_under(KeptKind::Link, "")?;
        kept.into_iter()
            .map(|(host, kept)| Ok((host, read(&kept)?)))
            .collect()
    }

    pub fn local_host(&mut self, host: &str) -> Result<bool, Error> {
        let known = self.linked(host)?;
        if known == Some(Linked::Here) {
            return Ok(false);
        }
        let claimed = match known {
            Some(Linked::To { link, .. }) => Some(link),
            _ => None,
        };
        let mut writes = vec![keep_link(host.to_owned(), Some(&Linked::Here))?];
        for (id, known) in self.links()? {
            if known == Linked::Here {
                writes.push(keep_link(id, None)?);
            }
        }
        self.keep_links(writes, claimed.as_deref())?;
        Ok(claimed.is_some())
    }

    pub fn this_computer(&mut self) -> Result<Option<String>, Error> {
        let mut links = self.links()?.into_iter();
        Ok(links
            .find(|(_, known)| *known == Linked::Here)
            .map(|(id, _)| id))
    }

    pub fn held_links(&mut self) -> Result<Vec<HeldLink>, Error> {
        let links = self.links()?.into_iter();
        Ok(links
            .filter_map(|(_, known)| match known {
                Linked::To { link, address, .. } => Some(HeldLink { address, link }),
                _ => None,
            })
            .collect())
    }

    pub fn linked_hosts(&mut self) -> Result<Vec<LinkedAgentHost>, Error> {
        let links = self.links()?.into_iter();
        Ok(links
            .filter_map(|(id, known)| {
                let linked = matches!(known, Linked::To { .. });
                match known {
                    Linked::Here => None,
                    Linked::To { address, name, .. } | Linked::Before { address, name } => {
                        Some(LinkedAgentHost {
                            id,
                            name,
                            address,
                            linked,
                        })
                    }
                }
            })
            .collect())
    }

    pub fn unlink_host(&mut self, gone: &str) -> Result<(), Error> {
        let writes = self.unlinking(gone, None)?;
        self.keep_links(writes, Some(gone))
    }

    pub fn linked_agent_actor(&mut self, link: &str, thread: &str) -> Result<Actor, Failure> {
        let grants = self.agent_grants()?;
        let now = now_ms();
        let grant = grants.into_iter().find(|grant| {
            grant.thread == thread && grant.link.as_deref() == Some(link) && grant.live(now)
        });
        if let Some(grant) = grant {
            let actor = Actor::Agent {
                profile: AgentProfileId::new(OTHER_AGENTS),
                for_person: self.owner().clone(),
                host: grant.host,
                host_name: grant.host_name,
                thread: grant.thread,
            };
            match self.authority(&actor) {
                Ok(_) => return Ok(actor),
                Err(Error::NoGrant | Error::NotAllowed) => {}
                Err(error) => return Err(error.into()),
            }
        }
        Err(match self.starting_over(link, thread)? {
            true => still_starting(),
            false => no_access(),
        })
    }

    pub(crate) fn current_link(
        &mut self,
        host: &str,
        name: &str,
        link: &str,
    ) -> Result<Option<HostLink>, Error> {
        Ok(match self.linked(host)? {
            Some(Linked::To {
                link: known,
                address,
                liq: Some(_),
                ..
            }) if known == link => Some(HostLink {
                id: known,
                name: name_or(name, &address),
            }),
            _ => None,
        })
    }

    pub(crate) fn liq_over(&mut self, host: &str, link: &str) -> Result<Option<String>, Error> {
        Ok(match self.linked(host)? {
            Some(Linked::To {
                link: known, liq, ..
            }) if known == link => liq,
            _ => None,
        })
    }

    pub(crate) fn is_here(&mut self, host: &str) -> Result<bool, Error> {
        Ok(self.linked(host)? == Some(Linked::Here))
    }

    pub(crate) fn holds(&mut self, host: &str, link: &str) -> Result<bool, Error> {
        Ok(self.linked(host)?.is_some_and(|known| known.over(link)))
    }

    pub(crate) fn granted_over(
        &mut self,
        host: &str,
        thread: &str,
        link: &str,
    ) -> Result<bool, Error> {
        let grant = self.agent_grant(&agent_grant::key(host, thread))?;
        Ok(grant.is_some_and(|grant| grant.link.as_deref() == Some(link)))
    }
}

pub(crate) fn still_starting() -> Failure {
    Failure::new(
        "busy",
        "Liquid is still handing this thread its row. Run the command again.",
    )
}
