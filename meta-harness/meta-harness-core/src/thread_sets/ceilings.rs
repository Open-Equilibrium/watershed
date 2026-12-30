use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::config::tools::digest;
use crate::config::{McpServer, json};
use crate::{Blocks, Sets};

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Identity {
    id: Option<String>,
    name: Option<String>,
    definition: Option<String>,
}

fn same(one: Option<&String>, other: Option<&String>) -> bool {
    one.is_some() && one == other
}

impl Identity {
    fn is_surely(&self, other: &Self) -> bool {
        same(self.id.as_ref(), other.id.as_ref())
            || same(self.definition.as_ref(), other.definition.as_ref())
    }

    fn may_be(&self, other: &Self) -> bool {
        self.is_surely(other) || same(self.name.as_ref(), other.name.as_ref())
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Servers {
    ids: BTreeMap<String, String>,
    definitions: BTreeMap<String, String>,
    with_id: BTreeMap<String, BTreeSet<String>>,
    with_definition: BTreeMap<String, BTreeSet<String>>,
}

fn definition(server: &McpServer) -> String {
    digest(&match server {
        McpServer::Command { command, args, .. } => json(&(command.trim(), args)),
        McpServer::Url { url, .. } => json(&url.trim()),
    })
}

fn names(of: &BTreeMap<String, String>) -> BTreeMap<String, BTreeSet<String>> {
    let mut names: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (name, value) in of {
        names.entry(value.clone()).or_default().insert(name.clone());
    }
    names
}

impl Servers {
    pub(crate) fn of(sets: Option<&Sets>, blocks: &Blocks) -> Self {
        let ids = sets.map(|sets| sets.server_ids.clone()).unwrap_or_default();
        let held = blocks.mcp_servers.iter();
        let definitions: BTreeMap<_, _> = held
            .map(|(name, server)| (name.clone(), definition(server)))
            .collect();
        Self {
            with_id: names(&ids),
            with_definition: names(&definitions),
            ids,
            definitions,
        }
    }

    pub(crate) fn identity(&self, name: &str) -> Identity {
        Identity {
            id: self.ids.get(name).cloned(),
            name: Some(name.to_owned()),
            definition: self.definitions.get(name).cloned(),
        }
    }

    fn matching<'a>(&'a self, server: &'a Identity) -> BTreeSet<&'a String> {
        let id = server.id.as_ref().and_then(|id| self.with_id.get(id));
        let definition = server.definition.as_ref();
        let definition = definition.and_then(|held| self.with_definition.get(held));
        let here =
            |name: &&String| self.ids.contains_key(*name) || self.definitions.contains_key(*name);
        let named = server.name.as_ref().filter(here);
        let known = id.into_iter().chain(definition).flatten();
        known.chain(named).collect()
    }
}

type Listed = Vec<(Identity, bool)>;

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
#[serde(from = "Listed", into = "Listed")]
pub struct Ceilings(BTreeMap<Identity, bool>);

impl From<Listed> for Ceilings {
    fn from(listed: Listed) -> Self {
        Self(listed.into_iter().collect())
    }
}

impl From<Ceilings> for Listed {
    fn from(ceilings: Ceilings) -> Self {
        ceilings.0.into_iter().collect()
    }
}

impl Ceilings {
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn add(&mut self, server: &Identity, held: bool) -> bool {
        if self.0.get(server).is_some_and(|known| *known || !held) {
            return false;
        }
        self.0.insert(server.clone(), held);
        true
    }

    pub(crate) fn extend(&mut self, more: Self) {
        for (server, held) in more.0 {
            self.add(&server, held);
        }
    }

    pub(crate) fn held(mut self) -> Self {
        self.0.retain(|_, held| *held);
        self
    }

    pub(crate) fn record(&mut self, server: &Identity) {
        self.add(server, false);
    }

    pub(crate) fn spread(&mut self, servers: &Servers) {
        let mut open: Vec<Identity> = self.0.keys().cloned().collect();
        while let Some(from) = open.pop() {
            for name in servers.matching(&from) {
                let server = servers.identity(name);
                if self.add(&server, self.0[&from]) {
                    open.push(server);
                }
            }
        }
    }

    pub(crate) fn hold(&mut self, servers: Option<&[Identity]>) {
        for (known, held) in &mut self.0 {
            let replaced = |servers: &[Identity]| servers.iter().any(|server| known.may_be(server));
            if servers.is_none_or(replaced) {
                *held = true;
            }
        }
    }

    pub(super) fn remember_removed(&mut self, id: &str) {
        self.record(&Identity {
            id: Some(id.to_owned()),
            ..Identity::default()
        });
    }

    pub(super) fn restore(&mut self, here: &Servers, switches: &mut BTreeMap<String, bool>) {
        self.0.retain(|known, held| {
            if !*held
                && known.name.is_none()
                && known.definition.is_none()
                && let Some(names) = known.id.as_ref().and_then(|id| here.with_id.get(id))
            {
                switches.extend(names.iter().map(|name| (name.clone(), false)));
                return false;
            }
            true
        });
    }

    pub(crate) fn hold_missed(&mut self, switches: &BTreeMap<String, bool>, here: &Servers) {
        for (known, held) in &mut self.0 {
            let name = known.name.as_ref();
            *held |= name
                .filter(|name| switches.get(*name) == Some(&false))
                .is_some_and(|name| {
                    let server = here.identity(name);
                    server.definition.is_none() || server.id != known.id
                });
        }
    }

    pub(crate) fn lift(&mut self, server: &Identity) {
        for (mut known, held) in std::mem::take(&mut self.0) {
            if known.is_surely(server) {
                continue;
            }
            known
                .name
                .take_if(|name| server.name.as_ref() == Some(name));
            if known != Identity::default() {
                self.add(&known, held);
            }
        }
    }

    pub(crate) fn blocks(&self, server: &Identity, by_set: bool) -> bool {
        self.0
            .iter()
            .any(|(known, held)| (*held || !by_set) && known.may_be(server))
    }
}
