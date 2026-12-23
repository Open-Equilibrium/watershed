use liquid_channel::Failure;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use visible_text::hides_in_name;

use crate::agent::OTHER_AGENTS;
use crate::agent_grant::{self, HostLink};
use crate::automation::encode;
use crate::store::{KeptKind, Store, Write};
use crate::{Actor, AgentProfileId, Error, GrantState, Mutation, Origin, Request, Workspace};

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

#[derive(PartialEq, Eq, Serialize, Deserialize)]
enum Linked {
    Here,
    To {
        link: String,
        address: String,
        liq: Option<String>,
    },
    Before,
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

fn usable(liq: &&str) -> bool {
    liq.len() <= MAX_LIQ_PATH && !liq.contains(|letter| letter == '"' || hides_in_name(letter))
}

impl<S: Store> Workspace<S> {
    fn linked(&mut self, host: &str) -> Result<Option<Linked>, Error> {
        let kept = self.store.kept(KeptKind::Link, host)?;
        kept.as_deref().map(read).transpose()
    }

    pub fn host_link(&mut self, host: &str) -> Result<Option<String>, Error> {
        Ok(match self.linked(host)? {
            Some(Linked::To { link, .. }) => Some(link),
            _ => None,
        })
    }

    pub(crate) fn liq_on(&mut self, host: &str) -> Result<Option<String>, Error> {
        Ok(match self.linked(host)? {
            Some(Linked::To { liq, .. }) => liq,
            _ => None,
        })
    }

    pub fn link_host(
        &mut self,
        host: &str,
        held: &HeldLink,
        liq: Option<&str>,
    ) -> Result<bool, Error> {
        let known = self.linked(host)?;
        match &known {
            Some(Linked::Here) => return Ok(false),
            Some(Linked::To { link, .. }) if *link != held.link => return Ok(false),
            _ => {}
        }
        let now = Linked::To {
            link: held.link.clone(),
            address: held.address.clone(),
            liq: liq.filter(usable).map(str::to_owned),
        };
        if known.as_ref() != Some(&now) {
            self.keep_link(host, Some(&now))?;
        }
        Ok(true)
    }

    fn keep_link(&mut self, host: &str, known: Option<&Linked>) -> Result<(), Error> {
        self.store.migrate(&[Write::Keep {
            kind: KeptKind::Link,
            id: host.to_owned(),
            value: known.map(encode).transpose()?,
        }])
    }

    fn links(&mut self) -> Result<Vec<(String, Linked)>, Error> {
        let kept = self.store.kept_under(KeptKind::Link, "")?;
        kept.into_iter()
            .map(|(host, kept)| Ok((host, read(&kept)?)))
            .collect()
    }

    pub fn local_host(&mut self, host: &str) -> Result<bool, Error> {
        let claimed = match self.linked(host)? {
            Some(Linked::Here) => return Ok(false),
            Some(Linked::To { link, .. }) => Some(link),
            _ => None,
        };
        for (id, known) in self.links()? {
            if known == Linked::Here {
                self.keep_link(&id, None)?;
            }
        }
        let ended = claimed.map(|link| self.end_link(&link)).transpose()?;
        self.keep_link(host, Some(&Linked::Here))?;
        Ok(ended.unwrap_or_default())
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

    pub fn hosts_linked_before(&mut self) -> Result<Vec<String>, Error> {
        let links = self.links()?.into_iter();
        Ok(links
            .filter(|(_, known)| *known == Linked::Before)
            .map(|(host, _)| host)
            .collect())
    }

    pub fn unlink_host(&mut self, gone: &str) -> Result<(), Error> {
        for (id, known) in self.links()? {
            if matches!(&known, Linked::To { link, .. } if link == gone) {
                self.end_link(gone)?;
                self.keep_link(&id, Some(&Linked::Before))?;
            }
        }
        Ok(())
    }

    fn end_link(&mut self, link: &str) -> Result<bool, Error> {
        let mut ended = false;
        for grant in self.agent_grants()? {
            if grant.state != GrantState::Allowed || grant.link.as_deref() != Some(link) {
                continue;
            }
            let actor = Actor::Person(self.owner().clone());
            self.apply(Request {
                actor,
                origin: Origin::Ui,
                mutation: Mutation::UnlinkAgentGrant {
                    host: grant.host,
                    thread: grant.thread,
                },
            })?;
            ended = true;
        }
        Ok(ended)
    }

    pub fn linked_agent_actor(&mut self, link: &str, thread: &str) -> Result<Actor, Failure> {
        let grants = self.agent_grants()?;
        let grant = grants
            .into_iter()
            .find(|grant| grant.thread == thread && grant.link.as_deref() == Some(link));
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
        let current = self.link_with_liq(host)?.filter(|known| known == link);
        Ok(current.map(|id| HostLink {
            id,
            name: crate::assign::plain(name),
        }))
    }

    fn link_with_liq(&mut self, host: &str) -> Result<Option<String>, Error> {
        Ok(match self.linked(host)? {
            Some(Linked::To {
                link, liq: Some(_), ..
            }) => Some(link),
            _ => None,
        })
    }

    pub(crate) fn passes_calls(&mut self, host: &str, thread: Option<&str>) -> Result<bool, Error> {
        let Some(link) = self.link_with_liq(host)? else {
            return Ok(false);
        };
        let Some(thread) = thread else {
            return Ok(true);
        };
        let grant = self.agent_grant(&agent_grant::key(host, thread))?;
        Ok(grant.is_some_and(|grant| grant.link == Some(link)))
    }
}

pub(crate) fn still_starting() -> Failure {
    Failure::new(
        "busy",
        "Liquid is still handing this thread its row. Run the command again.",
    )
}
