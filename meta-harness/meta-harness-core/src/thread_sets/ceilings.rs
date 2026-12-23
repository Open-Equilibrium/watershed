use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::config::server_tools::digest;
use crate::config::{McpServer, json};
use crate::{Blocks, Sets, ToolChoice};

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

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
struct Limit {
    most: Option<ToolChoice>,
    held: bool,
}

type Listed = Vec<(Identity, Vec<Limit>)>;

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
#[serde(from = "Listed", into = "Listed")]
pub struct Ceilings(BTreeMap<Identity, Vec<Limit>>);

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

    fn add(&mut self, server: &Identity, new: &Limit) -> bool {
        let limits = self.0.entry(server.clone()).or_default();
        match limits.iter_mut().find(|known| known.most == new.most) {
            Some(known) if known.held || !new.held => return false,
            Some(known) => known.held = true,
            None => limits.push(new.clone()),
        }
        true
    }

    pub(crate) fn extend(&mut self, more: Self) {
        for (server, limits) in more.0 {
            for limit in &limits {
                self.add(&server, limit);
            }
        }
    }

    pub(crate) fn off(&self) -> Self {
        let mut off = Self::default();
        for (server, limits) in &self.0 {
            let held = limits.iter().any(|limit| limit.held);
            off.add(server, &Limit { most: None, held });
        }
        off
    }

    pub(crate) fn held(mut self) -> Self {
        for limits in self.0.values_mut() {
            limits.retain(|limit| limit.held);
        }
        self.0.retain(|_, limits| !limits.is_empty());
        self
    }

    pub(crate) fn record(&mut self, server: &Identity, most: Option<ToolChoice>) {
        self.add(server, &Limit { most, held: false });
    }

    pub(crate) fn spread(&mut self, servers: &Servers) {
        let mut open: Vec<Identity> = self.0.keys().cloned().collect();
        while let Some(from) = open.pop() {
            let limits = self.0[&from].clone();
            for name in servers.matching(&from) {
                let server = servers.identity(name);
                let mut more = false;
                for limit in &limits {
                    more |= self.add(&server, limit);
                }
                open.extend(more.then_some(server));
            }
        }
    }

    pub(crate) fn hold(&mut self, servers: Option<&[Identity]>) {
        for (known, limits) in &mut self.0 {
            let replaced = |servers: &[Identity]| servers.iter().any(|server| known.may_be(server));
            if servers.is_none_or(replaced) {
                limits.iter_mut().for_each(|limit| limit.held = true);
            }
        }
    }

    pub(crate) fn lift(&mut self, server: &Identity) {
        for (mut known, limits) in std::mem::take(&mut self.0) {
            if known.is_surely(server) {
                continue;
            }
            known
                .name
                .take_if(|name| server.name.as_ref() == Some(name));
            if known != Identity::default() {
                self.extend(Self([(known, limits)].into()));
            }
        }
    }

    pub(crate) fn allow(&self, server: &Identity, given: &ToolChoice, by_set: bool) -> bool {
        let known = self.0.iter().filter(|(known, _)| known.may_be(server));
        let limits = known.flat_map(|(_, limits)| limits);
        let mut limits = limits.filter(|limit| limit.held || !by_set);
        limits.all(|limit| {
            let most = limit.most.as_ref();
            most.is_some_and(|most| given.is_within(most))
        })
    }

    pub(crate) fn holds(&self, server: &Identity) -> bool {
        let mut known = self.0.iter();
        known.any(|(known, limits)| known.may_be(server) && limits.iter().any(|limit| limit.held))
    }
}
