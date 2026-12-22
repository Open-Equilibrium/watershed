use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::Duration;

use serde_json::{Value, json};

use super::{Shared, sets, to, tools};
use crate::api::ConfigCall;
use crate::config::versions::Registry;
use crate::config::{ApplyReport, BlockKind, BlockState, Blocks, Homes, Proposed};
use crate::relay::Relay;
use crate::store::Store;
use crate::t3::Client;
use crate::util::lock;

const RETRY: Duration = Duration::from_secs(30);

const VERSION_LOOK: Duration = Duration::from_secs(10 * 60);

const WAITING: &str = "T3 has not taken the latest MCP servers and Skill switches yet.";

#[derive(Default)]
pub(crate) struct Tools {
    relay: Relay,
    serial: tokio::sync::Mutex<()>,
    outcome: Mutex<Outcome>,
}

#[derive(Debug, Default, Clone)]
pub(crate) struct Outcome {
    asked: u64,
    pub failure: Option<String>,
    pub refused: BTreeMap<String, String>,
}

impl Tools {
    pub fn new(relay: Relay) -> Self {
        Self {
            relay,
            ..Self::default()
        }
    }

    pub fn outcome(&self) -> Outcome {
        lock(&self.outcome).clone()
    }

    pub async fn push(&self, store: &Store, homes: &Homes, t3: &Client) -> Outcome {
        {
            let mut outcome = lock(&self.outcome);
            outcome.asked += 1;
            outcome.failure = Some(WAITING.to_owned());
        }
        let _serial = self.serial.lock().await;
        let mut pushed = self.outcome();
        match place(store, homes, t3, &self.relay).await {
            Ok(refused) => {
                pushed.failure = None;
                pushed.refused = refused;
            }
            Err(error) => pushed.failure = Some(error),
        }
        let mut outcome = lock(&self.outcome);
        outcome.refused = pushed.refused.clone();
        if pushed.failure.is_some() || outcome.asked == pushed.asked {
            outcome.failure = pushed.failure.clone();
        }
        pushed
    }

    pub async fn retry<Pushed: Future>(&self, every: Duration, push: impl Fn() -> Pushed) {
        loop {
            tokio::time::sleep(every).await;
            if self.outcome().failure.is_some() {
                push().await;
            }
        }
    }
}

async fn place(
    store: &Store,
    homes: &Homes,
    t3: &Client,
    relay: &Relay,
) -> Result<BTreeMap<String, String>, String> {
    let catalog = store.catalog()?;
    let config = t3.call("server.getConfig", json!({})).await?;
    let placement = catalog.placed_in(&config["settings"], relay);
    if !placement.patch.is_empty() {
        let mut either = catalog.managed;
        let placed = placement.managed.clone();
        either.servers.extend(placed.servers);
        either.skills.extend(placed.skills);
        either.relayed.retain(|name| placed.relayed.contains(name));
        store.hold(&either)?;
        t3.call("server.updateSettings", json!({"patch": placement.patch}))
            .await
            .map_err(|error| catalog.values.hide_in(error))?;
    }
    store.hold(&placement.managed)?;
    homes.retire_servers()?;
    Ok(placement.refused)
}

impl Outcome {
    pub fn mark(&self, mut report: ApplyReport, sets: bool) -> ApplyReport {
        for entry in &mut report.blocks {
            let reason = match entry.block.kind {
                BlockKind::McpServer => self
                    .refused
                    .get(&entry.block.name)
                    .or(self.failure.as_ref()),
                BlockKind::Skill if sets => self.failure.as_ref(),
                _ => None,
            };
            if let Some(reason) = reason
                && entry.state == BlockState::Applied
            {
                entry.state = BlockState::Failed(reason.clone());
            }
        }
        report
    }

    fn landed(&self, done: &str, concerns: impl Fn(&str) -> bool) -> Result<(), String> {
        if let Some(error) = &self.failure {
            return Err(format!(
                "{done}, but T3 has not taken it yet, so Meta-Harness tries again: {error}"
            ));
        }
        match self.refused.iter().find(|(name, _)| concerns(name)) {
            Some((_, reason)) => Err(format!("{done}, but one MCP server is off. {reason}")),
            None => Ok(()),
        }
    }
}

impl Shared {
    pub(super) async fn push_tools(&self) -> Outcome {
        let outcome = self
            .tools
            .push(&self.store, &self.homes, &self.host.client)
            .await;
        self.thread_sets.wake();
        outcome
    }

    pub(super) async fn settle_threads(&self) {
        let settled = self.thread_sets.settle(&self.host.client, &self.store);
        if let Err(error) = settled.await {
            eprintln!("meta: the threads' capability sets wait: {error}");
        }
    }

    pub(super) async fn retry_tools(&self) {
        self.tools.retry(RETRY, || self.push_tools()).await;
    }

    pub(super) async fn check_versions(&self) {
        Registry::of(&self.home)
            .keep_looking(&self.store, VERSION_LOOK)
            .await;
    }
}

pub(super) async fn call(shared: &Shared, client: &str, call: ConfigCall) -> Result<Value, String> {
    let store = &shared.store;
    let write = |blocks: &Blocks| shared.homes.write(blocks, &shared.person_codex);
    match call {
        ConfigCall::Current => to(store.current()?),
        ConfigCall::Propose { summary, changes } => {
            to(store.propose(client, &summary, Proposed::Changes(changes))?)
        }
        ConfigCall::Revert(revision) => to(store.propose(
            client,
            &format!("Back to revision {revision}"),
            Proposed::Restore(revision),
        )?),
        ConfigCall::Pending => to(store.pending()?),
        ConfigCall::Approve(number) => {
            let known = shared.tools.outcome().refused;
            let current = store.approve(client, number, write)?;
            let done = format!("Proposal {number} is approved");
            shared
                .push_tools()
                .await
                .landed(&done, |name| !known.contains_key(name))?;
            to(current)
        }
        ConfigCall::Reject(number) => to(store.reject(client, number)?),
        ConfigCall::Log => to(store.log()?),
        ConfigCall::SetValue {
            server,
            kind,
            key,
            value,
        } => {
            store.set_value(&server, kind, &key, &value)?;
            let done = format!("The value for {key} is stored");
            to(shared
                .push_tools()
                .await
                .landed(&done, |name| name == server)?)
        }
        ConfigCall::Follows => to(store.follows()?),
        ConfigCall::Follow(follows) => to(store.follow(&follows)?),
        ConfigCall::Apply {
            workspace,
            blocks,
            sets,
            overwrite,
            leave,
        } => {
            let report = store.apply(
                &workspace,
                &blocks,
                sets.as_deref(),
                [&overwrite, &leave],
                write,
            )?;
            let outcome = shared.push_tools().await;
            if sets.is_some() {
                shared.settle_threads().await;
            }
            to(outcome.mark(report, store.takes_sets()?))
        }
        ConfigCall::Sets => to(store.sets()?),
        ConfigCall::Versions => to(store.versions()?),
        ConfigCall::SetVersionCheck(on) => to(store.check_versions(on)?),
        ConfigCall::FixVersion(server) => to(Registry::of(&shared.home).fix(store, server).await?),
        ConfigCall::ToolChoice { server, thread } => {
            to(tools::choice(shared, &server, &thread).await?)
        }
        ConfigCall::SawTools {
            server,
            given,
            tools,
        } => to(tools::saw(shared, &server, &given, tools).await.map(drop)?),
        ConfigCall::LookUpTools(server) => to(tools::look_up(shared, &server).await?),
        ConfigCall::ServerTools => to(store.server_tools()?),
        ConfigCall::SetThreads => to(sets::counted(shared).await?),
        ConfigCall::Compare { workspace, blocks } => {
            let report = store.compare(&workspace, &blocks)?;
            to(shared.tools.outcome().mark(report, store.takes_sets()?))
        }
        ConfigCall::Check {
            file,
            text,
            mcp_server,
        } => to(crate::config::Checker::from_env()
            .check(&file, &text, mcp_server)
            .await),
    }
}
