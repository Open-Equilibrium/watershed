use std::process::Command;

use liquid_core::HeldLink;
use meta_harness_core::remote;

use super::replica::LiquidWorkspace;
use super::session::{AgentHost, run};
use crate::keys::{DeviceTokens, Tokens, random_hex};
use crate::linked::Linked;
use crate::message::message;
use crate::mirror::Mirror;
use crate::state::LINKS;
use crate::wire::Wire;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgePairing {
    pub host: String,
    pub client: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeReach {
    Connected,
    Offline,
    HostOlder,
    HostNewer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeHostAccess {
    Ready,
    NoLiq,
    Refused,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeLinkedHost {
    pub id: String,
    pub name: String,
    pub address: String,
    pub linked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeKnownHosts {
    pub this_computer: Option<String>,
    pub linked: Vec<BridgeLinkedHost>,
}

pub(crate) struct Reported<'a> {
    pub(crate) id: &'a str,
    pub(crate) name: &'a str,
    pub(crate) liq: Option<&'a str>,
}

pub fn pair_agent_host(address: String, code: String) -> Result<BridgePairing, String> {
    let client = client_name(&computer_name(), &tag()?)?;
    pair_with(&DeviceTokens {}, &address, &code, &client)
}

const NAME_CHARS: usize = 64;

pub(crate) fn client_name(computer: &str, tag: &str) -> Result<String, String> {
    let words: Vec<String> = computer
        .split(|character: char| !character.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    if words.is_empty() {
        return Err("This computer has no name to pair under.".into());
    }
    let room = NAME_CHARS.saturating_sub("liquid--".len() + tag.len());
    let computer: String = words.join("-").chars().take(room).collect();
    Ok(format!("liquid-{}-{tag}", computer.trim_end_matches('-')))
}

pub(crate) fn tag() -> Result<String, String> {
    Ok(random_hex()?[..4].to_owned())
}

pub(crate) fn computer_name() -> String {
    let name = if cfg!(target_os = "macos") {
        Command::new("scutil")
            .args(["--get", "ComputerName"])
            .output()
            .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
            .unwrap_or_default()
    } else if cfg!(windows) {
        std::env::var("COMPUTERNAME").unwrap_or_default()
    } else {
        std::fs::read_to_string("/proc/sys/kernel/hostname").unwrap_or_default()
    };
    name.trim().to_owned()
}

pub fn forget_agent_host(address: String) -> Result<(), String> {
    DeviceTokens {}.delete(&address)
}

pub fn reach_local_agent_host(home: Option<String>) -> Result<BridgeReach, String> {
    reach(AgentHost::connect(home).map(drop))
}

pub fn reach_remote_agent_host(address: String) -> Result<BridgeReach, String> {
    reach_remote_with(&DeviceTokens {}, &address)
}

fn reach(connected: Result<(), String>) -> Result<BridgeReach, String> {
    match connected {
        Ok(()) => Ok(BridgeReach::Connected),
        Err(error) if remote::connection_lost(&error) => Ok(BridgeReach::Offline),
        Err(error) => match remote::older_side(&error) {
            Some(remote::OlderSide::Host) => Ok(BridgeReach::HostOlder),
            Some(remote::OlderSide::Client) => Ok(BridgeReach::HostNewer),
            None => Err(error),
        },
    }
}

pub(crate) fn pair_with(
    tokens: &dyn Tokens,
    address: &str,
    code: &str,
    client: &str,
) -> Result<BridgePairing, String> {
    if tokens.read(address)?.is_some() {
        return Err(format!(
            "Liquid already holds a device token for {address}; forget that agent host before pairing it again."
        ));
    }
    let paired = run(remote::pair(address, code, client))?;
    if let Err(error) = device_answers(address, &paired.token, client) {
        return Err(if error == REFUSED_CALL {
            format!(
                "That code pairs a host, not a device: enter a code from meta invite --device instead. The host keeps this device paired as {client}; run meta host revoke {client} there to remove that pairing."
            )
        } else {
            format!(
                "Could not check the pairing: {error} The host keeps this device paired as {client}; meta host revoke {client} there removes it."
            )
        });
    }
    tokens.write(address, &paired.token).map_err(|error| {
        format!(
            "{error} The host keeps this device paired; meta host revoke {client} there removes it."
        )
    })?;
    Ok(BridgePairing {
        host: paired.name,
        client: client.to_owned(),
    })
}

const REFUSED_CALL: &str = "This client may not make that call.";

fn device_answers(address: &str, token: &str, client: &str) -> Result<(), String> {
    let host = run(remote::Host::connect_to(address, token, client))?;
    run(host.status()).map(drop)
}

impl AgentHost {
    pub fn probe(&self) {
        run(self.host.probe());
    }

    pub fn environment_machine(&self) -> Result<String, String> {
        run(self.host.environment_machine())
    }

    pub fn editors(&self) -> Result<Vec<String>, String> {
        run(self.host.editors())
    }

    pub fn environment_id(&self) -> Result<String, String> {
        let id = run(self.host.environment_id())?;
        if self.linked.is_none() {
            crate::threads::set_host(id.clone());
        }
        Ok(id)
    }

    #[flutter_rust_bridge::frb(sync)]
    pub fn pairing(&self) -> Option<String> {
        self.linked
            .as_ref()
            .map(|linked| linked.link.held.link.clone())
    }
}

pub fn saved_pairing(address: String) -> Result<Option<String>, String> {
    saved_pairing_with(&DeviceTokens {}, &address)
}

pub(crate) fn saved_pairing_with(
    tokens: &dyn Tokens,
    address: &str,
) -> Result<Option<String>, String> {
    Ok(tokens.read(address)?.as_deref().map(liquid_core::link_of))
}

fn holds(tokens: &dyn Tokens, held: &HeldLink) -> Result<bool, String> {
    Ok(saved_pairing_with(tokens, &held.address)?.as_ref() == Some(&held.link))
}

impl LiquidWorkspace {
    pub fn answer_host(&self, host: &AgentHost, name: String) -> Result<BridgeHostAccess, String> {
        self.answer_host_with(&DeviceTokens {}, host, &name)
    }

    pub(crate) fn answer_host_with(
        &self,
        tokens: &dyn Tokens,
        host: &AgentHost,
        name: &str,
    ) -> Result<BridgeHostAccess, String> {
        let Some(linked) = &host.linked else {
            return Ok(BridgeHostAccess::Ready);
        };
        linked.stop();
        self.unlink_forgotten_hosts_with(tokens)?;
        let id = host.environment_id()?;
        let liq = run(host.host.status())?.liq;
        let reported = Reported {
            id: &id,
            name,
            liq: liq.as_deref(),
        };
        self.answer_link(tokens, linked, &reported, host.host.clone())
    }

    pub(crate) fn answer_link(
        &self,
        tokens: &dyn Tokens,
        linked: &Linked,
        reported: &Reported<'_>,
        wire: impl Wire,
    ) -> Result<BridgeHostAccess, String> {
        let held = &linked.link.held;
        let mut inner = self.writable().map_err(message)?;
        inner.know_this_computer().map_err(message)?;
        if !holds(tokens, held)? {
            return Err(format!(
                "This device is no longer paired with {}.",
                held.address
            ));
        }
        let Reported { id, name, liq } = *reported;
        let liq = liq.filter(|liq| liquid_core::callable(liq));
        let known = inner.workspace.link_host(id, held, name, liq);
        inner.notify(&LINKS);
        if !known.map_err(message)? {
            linked.stop();
            return Ok(BridgeHostAccess::Refused);
        }
        linked.answer(wire, self.door(), &mut inner);
        Ok(match liq {
            Some(_) => BridgeHostAccess::Ready,
            None => BridgeHostAccess::NoLiq,
        })
    }

    pub fn unlink_forgotten_hosts(&self) -> Result<(), String> {
        self.unlink_forgotten_hosts_with(&DeviceTokens {})
    }

    pub(crate) fn unlink_forgotten_hosts_with(&self, tokens: &dyn Tokens) -> Result<(), String> {
        for held in self.ask(|workspace| workspace.held_links())? {
            if holds(tokens, &held)? {
                continue;
            }
            let mut inner = self.writable().map_err(message)?;
            let unlinked = inner.workspace.unlink_host(&held.link);
            inner.notify(&LINKS);
            let answered = inner.answer_held();
            unlinked.and(answered).map_err(message)?;
        }
        Ok(())
    }

    pub fn known_hosts(&self) -> Result<BridgeKnownHosts, String> {
        let mut inner = self.state()?;
        if !self.read_only {
            inner.know_this_computer().map_err(message)?;
        }
        Ok(BridgeKnownHosts {
            this_computer: inner.workspace.this_computer().map_err(message)?,
            linked: inner.workspace.linked_hosts().map_err(message)?.mirror(),
        })
    }
}

pub(crate) fn reach_remote_with(tokens: &dyn Tokens, address: &str) -> Result<BridgeReach, String> {
    reach(AgentHost::connect_remote_with(tokens, address).and_then(|host| host.answers_devices()))
}
