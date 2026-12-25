use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use super::{Shared, sets, to, tools};
use crate::SetupClient;
use crate::api::ConfigCall;
use crate::config::versions::Registry;
use crate::config::{
    ApplyReport, BlockKind, BlockState, Blocks, Catalog, Homes, Managed, Person, Proposed,
};
use crate::host::provider_instances::save_instance;
use crate::host::provider_setup::{self, SignIns};
use crate::relay::Relay;
use crate::store::Store;
use crate::t3::Client;
use crate::thread_state::works_on;
use crate::util::lock;

const LOOK: Duration = Duration::from_secs(30);

const VERSION_LOOK: Duration = Duration::from_secs(10 * 60);

const WAITING: &str = "T3 has not taken the latest MCP servers and Skill switches yet.";

#[derive(Default)]
pub(crate) struct Tools {
    relay: Relay,
    person: Arc<Person>,
    sign_ins: Arc<SignIns>,
    serial: tokio::sync::Mutex<()>,
    soon: tokio::sync::Notify,
    outcome: Mutex<Outcome>,
    at_work: Mutex<BTreeSet<String>>,
}

#[derive(Debug, Default, Clone)]
pub(crate) struct Outcome {
    asked: u64,
    pub failure: Option<String>,
    pub homes: Option<String>,
    pub refused: BTreeMap<String, String>,
}

impl Tools {
    pub fn new(relay: Relay, sign_ins: Arc<SignIns>) -> Self {
        Self {
            relay,
            sign_ins,
            ..Self::default()
        }
    }

    pub fn for_person(self, person: Arc<Person>) -> Self {
        Self { person, ..self }
    }

    pub fn person(&self) -> &Person {
        &self.person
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
        self.look(store, homes, t3).await
    }

    pub async fn apply(
        &self,
        store: &Store,
        homes: &Homes,
        t3: &Client,
        record: impl FnOnce(&dyn Fn(&Catalog) -> Managed) -> Result<ApplyReport, String>,
    ) -> Result<(ApplyReport, Outcome), String> {
        let config = t3.call("server.getConfig", json!({})).await;
        let report = record(&|catalog| match &config {
            Ok(config) => {
                let placement = catalog.placed_in(&config["settings"], &self.relay);
                catalog.held_until_taken(&placement.managed)
            }
            Err(_) => catalog.managed.clone(),
        })?;
        Ok((report, self.push(store, homes, t3).await))
    }

    pub async fn look(&self, store: &Store, homes: &Homes, t3: &Client) -> Outcome {
        let _serial = self.serial.lock().await;
        let mut pushed = self.outcome();
        let asked = pushed.failure.is_some();
        match t3.call("server.getConfig", json!({})).await {
            Ok(config) => {
                let settings = &config["settings"];
                let placed = self.place_homes(store, homes, t3, settings).await;
                pushed.homes = placed.err();
                if asked {
                    match place(store, homes, t3, &self.relay, settings).await {
                        Ok(refused) => {
                            pushed.failure = None;
                            pushed.refused = refused;
                        }
                        Err(error) => pushed.failure = Some(error),
                    }
                }
            }
            Err(error) => {
                pushed.failure = asked.then(|| error.clone());
                pushed.homes = Some(error);
            }
        }
        let mut outcome = lock(&self.outcome);
        outcome.homes = pushed.homes.clone();
        outcome.refused = pushed.refused.clone();
        if pushed.failure.is_some() || outcome.asked == pushed.asked {
            outcome.failure = pushed.failure.clone();
        }
        pushed
    }

    pub fn look_soon(&self) {
        self.soon.notify_one();
    }

    pub async fn keep<Looked: Future>(&self, every: Duration, look: impl Fn() -> Looked) {
        loop {
            tokio::select! {
                () = tokio::time::sleep(every) => {}
                () = self.soon.notified() => {}
            }
            look().await;
        }
    }

    pub async fn look_after_work(&self, t3: &Client) {
        t3.follow_shell(|shell| self.look_once_free(shell)).await;
    }

    fn look_once_free(&self, shell: &Value) {
        let mut waiting = lock(&self.at_work);
        if waiting.iter().any(|instance| !works_on(shell, instance)) {
            waiting.clear();
            self.look_soon();
        }
    }

    async fn place_homes(
        &self,
        store: &Store,
        homes: &Homes,
        t3: &Client,
        settings: &Value,
    ) -> Result<(), String> {
        let Some(mut instances) = settings["providerInstances"].as_object().cloned() else {
            return Ok(());
        };
        let (moved, mut failures) = homes.settle(store, &self.person, &instances);
        lock(&self.at_work).clear();
        for (instance, entry) in moved {
            let save = save_instance(t3, json!({}), "upsert", &instance, Some(entry.clone()));
            let home = &entry["config"]["homePath"];
            let new_home = (instances
                .get(&instance)
                .map(|old| &old["config"]["homePath"])
                != Some(home))
            .then(|| home.as_str().map(Path::new))
            .flatten();
            let replaced = provider_setup::replace(t3, &self.sign_ins, &instance, new_home, save);
            match replaced.await {
                Ok(true) => drop(instances.insert(instance, entry)),
                Ok(false) => {
                    failures.push(format!(
                        "A thread is at work on {instance}, so its home is set up after it."
                    ));
                    lock(&self.at_work).insert(instance);
                    self.look_once_free(&*t3.shell().await?);
                }
                Err(error) => failures.push(error),
            }
        }
        failures.extend(homes.tidy(&self.person, &instances).err());
        if failures.is_empty() {
            return Ok(());
        }
        Err(failures.join(" "))
    }
}

async fn place(
    store: &Store,
    homes: &Homes,
    t3: &Client,
    relay: &Relay,
    settings: &Value,
) -> Result<BTreeMap<String, String>, String> {
    let catalog = store.catalog()?;
    let placement = catalog.placed_in(settings, relay);
    if !placement.patch.is_empty() {
        store.hold(&catalog.held_until_taken(&placement.managed))?;
        t3.call("server.updateSettings", json!({"patch": placement.patch}))
            .await
            .map_err(|error| catalog.values.hide_in(error))?;
    }
    store.hold(&placement.managed)?;
    homes.retire_servers()?;
    Ok(placement.refused)
}

impl Outcome {
    pub fn landed_everywhere(&self) -> bool {
        self.failure.is_none() && self.homes.is_none()
    }

    pub fn mark(&self, mut report: ApplyReport, sets: bool) -> ApplyReport {
        for entry in &mut report.blocks {
            let reason = match entry.block.kind {
                BlockKind::McpServer => self
                    .refused
                    .get(&entry.block.name)
                    .or(self.failure.as_ref()),
                BlockKind::Skill if sets => self.homes.as_ref().or(self.failure.as_ref()),
                BlockKind::Skill | BlockKind::Instruction => self.homes.as_ref(),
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
        if let Some(error) = &self.homes {
            return Err(format!(
                "{done}, but not every added provider has it yet, so Meta-Harness tries again: \
                 {error}"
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
        let _edits = self.host.provider_edits().await;
        let outcome = self
            .tools
            .push(&self.store, &self.homes, &self.host.client)
            .await;
        self.thread_sets.wake();
        outcome
    }

    async fn apply_tools(
        &self,
        record: impl FnOnce(&dyn Fn(&Catalog) -> Managed) -> Result<ApplyReport, String>,
    ) -> Result<(ApplyReport, Outcome), String> {
        let _edits = self.host.provider_edits().await;
        let (homes, client) = (&self.homes, &self.host.client);
        let applied = self.tools.apply(&self.store, homes, client, record).await?;
        self.thread_sets.wake();
        Ok(applied)
    }

    pub(super) async fn settle_threads(&self) {
        let settled = self.thread_sets.settle(&self.host.client, &self.store);
        if let Err(error) = settled.await {
            eprintln!("meta: the threads' capability sets wait: {error}");
        }
    }

    async fn look_at_tools(&self) {
        let landed = self.tools.outcome().failure.is_none();
        let client = &self.host.client;
        self.tools.look(&self.store, &self.homes, client).await;
        if !landed {
            self.thread_sets.wake();
        }
    }

    pub(super) async fn keep_tools(&self) {
        let look = async || {
            let _edits = self.host.provider_edits().await;
            self.look_at_tools().await;
        };
        tokio::join!(
            self.tools.keep(LOOK, look),
            self.tools.look_after_work(&self.host.client),
        );
    }

    pub(super) async fn start_sign_in(
        &self,
        instance: &str,
        method: Option<&str>,
        client: &SetupClient,
    ) -> Result<(), String> {
        let _edits = self.host.provider_edits().await;
        self.look_at_tools().await;
        self.host.start_sign_in(instance, method, client).await
    }

    pub(super) async fn check_versions(&self) {
        Registry::of(&self.home)
            .keep_looking(&self.store, VERSION_LOOK)
            .await;
    }
}

pub(super) async fn call(shared: &Shared, client: &str, call: ConfigCall) -> Result<Value, String> {
    let store = &shared.store;
    let write = |blocks: &Blocks| shared.homes.write(blocks, &shared.tools.person().codex);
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
            let (taken, choices) = (sets.as_deref(), [&overwrite[..], &leave]);
            let (report, outcome) = shared
                .apply_tools(|placed| {
                    store.apply_placed(&workspace, &blocks, taken, choices, write, placed)
                })
                .await?;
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
