use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use super::{Shared, sets, to};
use crate::SetupClient;
use crate::api::ConfigCall;
use crate::config::kept::answered;
use crate::config::versions::Registry;
use crate::config::{
    ApplyReport, BlockKind, BlockState, Blocks, Homes, Managed, Person, Proposed, ValueKind,
    tools::target,
};
use crate::host::provider_setup::{self, SignIns};
use crate::store::Store;
use crate::t3::Client;
use crate::thread_state::works_on;
use crate::util::lock;

const LOOK: Duration = Duration::from_secs(30);

const VERSION_LOOK: Duration = Duration::from_secs(10 * 60);

const WAITING: &str = "T3 has not taken the latest MCP servers and Skill switches yet.";

#[derive(Default)]
pub(crate) struct Tools {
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
    retry: bool,
    pub failure: Option<String>,
    pub homes: Option<String>,
    pub refused: BTreeMap<String, String>,
    pub skills: BTreeMap<String, String>,
}

impl Tools {
    pub fn new(sign_ins: Arc<SignIns>) -> Self {
        Self {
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
            outcome.retry = true;
            outcome.failure = Some(WAITING.to_owned());
        }
        self.look(store, homes, t3).await
    }

    pub async fn apply(
        &self,
        store: &Store,
        homes: &Homes,
        t3: &Client,
        record: impl FnOnce(Option<&Value>) -> Result<ApplyReport, String>,
    ) -> Result<(ApplyReport, Outcome), String> {
        let settings = read_settings(store, t3).await.ok();
        if settings.is_none() && !store.current()?.values.is_empty() {
            return Err(UNAVAILABLE.to_owned());
        }
        let mut report = record(settings.as_ref())?;
        let outcome = self.push(store, homes, t3).await;
        if outcome.failure.is_none() {
            report.values = store.current()?.values;
        } else if !report.values.is_empty() {
            report.values = store.current_in(&read_settings(store, t3).await?)?.values;
        }
        Ok((report, outcome))
    }

    pub async fn look(&self, store: &Store, homes: &Homes, t3: &Client) -> Outcome {
        let _serial = self.serial.lock().await;
        let mut pushed = self.outcome();
        match read_settings(store, t3).await {
            Ok(settings) => {
                let placed = self.place_homes(store, homes, t3, &settings).await;
                pushed.homes = placed.err();
                pushed.skills = homes.refused_skills();
                match place(store, t3, &settings, !pushed.retry).await {
                    Ok(refused) => {
                        pushed.retry = false;
                        pushed.failure = None;
                        pushed.refused = refused;
                    }
                    Err(error) => pushed.failure = Some(error),
                }
            }
            Err(error) => {
                pushed.failure = pushed.failure.map(|_| error.clone());
                pushed.homes = Some(error);
            }
        }
        let mut outcome = lock(&self.outcome);
        outcome.homes = pushed.homes.clone();
        outcome.refused = pushed.refused.clone();
        outcome.skills = pushed.skills.clone();
        if outcome.asked == pushed.asked {
            outcome.retry = pushed.retry;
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
            let save = t3.change_instance(json!({}), "upsert", &instance, Some(entry.clone()));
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

const UNAVAILABLE: &str = "Cannot read T3 settings on this host to check the MCP values.";
const UNKNOWN: &str =
    "T3 did not confirm the MCP settings. Check the configuration before trying again.";

async fn read_settings(store: &Store, t3: &Client) -> Result<Value, String> {
    let settings = t3
        .call("server.getSettings", json!({}))
        .await
        .map_err(|_| UNAVAILABLE.to_owned())?;
    store.observe(&settings)?;
    Ok(settings)
}

async fn save(
    store: &Store,
    t3: &Client,
    patch: Value,
    only: Option<&str>,
    mut managed: Managed,
    skills: BTreeSet<String>,
) -> Result<(), String> {
    let servers = || patch["mcpServers"].as_object().into_iter().flatten();
    for (name, entry) in servers() {
        if !entry.is_null() {
            managed.pending.insert(name.clone(), target(entry));
        }
    }
    managed.skills.extend(skills.iter().cloned());
    store.hold(&managed)?;
    let saved = t3
        .call("server.updateSettings", json!({"patch": patch}))
        .await
        .map_err(|error| match error.as_str() {
            crate::t3::config::WRITE_DENIED => crate::t3::config::WRITE_DENIED.to_owned(),
            _ => UNKNOWN.to_owned(),
        })?;
    let held = saved["mcpServers"].as_object().ok_or(UNKNOWN)?;
    for (name, entry) in servers() {
        if entry.is_null() {
            if held.contains_key(name) {
                store.observe(&saved)?;
                return Err(format!("T3 still has the MCP server {name} after removal."));
            }
        } else if held.get(name).is_none_or(|actual| {
            actual["enabled"] != entry["enabled"] || target(actual) != managed.pending[name]
        }) {
            store.observe(&saved)?;
            return Err(format!(
                "T3 did not confirm the requested settings for MCP server {name}."
            ));
        }
    }
    managed.skills = skills;
    store.confirm_values(&saved, only, managed)
}

pub(crate) async fn set_value(
    store: &Store,
    t3: &Client,
    server: &str,
    kind: ValueKind,
    key: &str,
    value: &str,
) -> Result<(), String> {
    crate::config::check_value(kind, value)?;
    let mut held = read_settings(store, t3).await?;
    let mut catalog = store.catalog()?;
    if catalog.values.renamed().next().is_some() {
        place(store, t3, &held, false).await.map_err(|_| {
            "T3 has not finished an MCP server rename. Retry after it completes.".to_owned()
        })?;
        held = read_settings(store, t3).await?;
        catalog = store.catalog()?;
    }
    let mut placed = catalog.placed_in(&held);
    if let Some(reason) = placed.refused.remove(server) {
        return Err(reason);
    }
    if !catalog.managed.servers.contains_key(server)
        || !catalog.blocks.mcp_servers.contains_key(server)
    {
        return Err(format!(
            "Apply the MCP server {server} on this host before setting {key}."
        ));
    }
    store.remember_key(server, kind, key)?;
    let mut entry = placed.patch["mcpServers"][server].take();
    let variables = entry["transport"][kind.field()]
        .as_array_mut()
        .ok_or(UNAVAILABLE)?;
    variables.retain(|v| v["name"] != key);
    if !value.is_empty() {
        variables.push(json!({"name":key,"value":value,"sensitive":true}));
    }
    let skills = catalog.managed.skills.clone();
    save(
        store,
        t3,
        json!({"mcpServers":{(server):entry}}),
        Some(server),
        catalog.managed,
        skills,
    )
    .await?;
    let present = store.catalog()?.values.source(server, kind, key).is_some();
    if present == value.is_empty() {
        return Err(UNKNOWN.to_owned());
    }
    Ok(())
}

async fn place(
    store: &Store,
    t3: &Client,
    settings: &Value,
    missing_only: bool,
) -> Result<BTreeMap<String, String>, String> {
    if !settings["mcpServers"].is_object() {
        return Err(UNAVAILABLE.to_owned());
    }
    let mut catalog = store.catalog()?;
    let before = missing_only.then(|| catalog.managed.clone());
    let placement = catalog.placement(settings, missing_only);
    if placement.patch.is_empty() && before.as_ref() == Some(&catalog.managed) {
        return Ok(placement.refused);
    }
    if let Some(reason) = catalog
        .values
        .renamed()
        .find_map(|name| placement.refused.get(name))
    {
        store.hold(&catalog.managed)?;
        return Err(reason.clone());
    }
    if placement.patch.is_empty() {
        catalog.managed.skills = placement.skills;
        store.hold(&catalog.managed)?;
    } else {
        save(
            store,
            t3,
            Value::Object(placement.patch),
            None,
            catalog.managed,
            placement.skills,
        )
        .await?;
    }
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
                    .failure
                    .as_ref()
                    .or_else(|| self.refused.get(&entry.block.name)),
                BlockKind::Skill => self
                    .skills
                    .get(&entry.block.name)
                    .or(self.homes.as_ref())
                    .or(self.failure.as_ref().filter(|_| sets)),
                BlockKind::Instruction => self.homes.as_ref(),
            };
            if let Some(reason) = reason
                && entry.state == BlockState::Applied
            {
                entry.state = BlockState::Failed(reason.clone());
            }
        }
        report
    }

    fn landed(&self, done: &str, before: &Self) -> Result<(), String> {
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
        for (what, now, before) in [
            ("MCP server", &self.refused, &before.refused),
            ("skill", &self.skills, &before.skills),
        ] {
            if let Some((_, reason)) = now.iter().find(|(name, _)| !before.contains_key(*name)) {
                return Err(format!("{done}, but one {what} is off. {reason}"));
            }
        }
        Ok(())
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
        record: impl FnOnce(Option<&Value>) -> Result<ApplyReport, String>,
    ) -> Result<(ApplyReport, Outcome), String> {
        let _edits = self.host.provider_edits().await;
        let (homes, client) = (&self.homes, &self.host.client);
        let applied = self.tools.apply(&self.store, homes, client, record).await?;
        self.thread_sets.wake();
        Ok(applied)
    }

    fn reported(&self, mut report: ApplyReport) -> Result<ApplyReport, String> {
        let blocks = self.store.current()?.blocks;
        self.homes.report_written(&mut report, &blocks);
        Ok(report)
    }

    pub(super) async fn settle_threads(&self) {
        let settled = self.thread_sets.settle(&self.host.client, &self.store);
        if let Err(error) = settled.await {
            eprintln!("meta: the threads' capability sets wait: {error}");
        }
    }

    async fn look_at_tools(&self) {
        let before = self.tools.outcome();
        let client = &self.host.client;
        let after = self.tools.look(&self.store, &self.homes, client).await;
        if before.failure.is_some() || before.refused != after.refused {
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
        ConfigCall::Current => {
            let _edits = shared.host.provider_edits().await;
            to(store.current_in(&read_settings(store, &shared.host.client).await?)?)
        }
        ConfigCall::Propose { summary, changes } => {
            to(store.propose(client, &summary, Proposed::Changes(changes))?)
        }
        ConfigCall::Submit {
            summary,
            submission,
        } => to(store.submit(client, &summary, *submission)?),
        ConfigCall::Revert(revision) => to(store.propose(
            client,
            &format!("Back to revision {revision}"),
            Proposed::Restore(revision),
        )?),
        ConfigCall::Pending => to(store.pending()?),
        ConfigCall::Approve(number) | ConfigCall::ApproveReviewed { number, .. } => {
            let _edits = shared.host.provider_edits().await;
            let before = shared.tools.outcome();
            if let ConfigCall::ApproveReviewed {
                revision, digest, ..
            } = call
            {
                store.approve_reviewed(client, number, Some((revision, &digest)), write)?;
            } else {
                store.approve(client, number, write)?;
            }
            let done = format!("Proposal {number} is approved");
            let outcome = shared
                .tools
                .push(store, &shared.homes, &shared.host.client)
                .await;
            shared.thread_sets.wake();
            outcome.landed(&done, &before)?;
            to(store.current()?)
        }
        ConfigCall::Reject(number) => to(store.reject(client, number)?),
        ConfigCall::Log => to(store.log()?),
        ConfigCall::SetValue {
            server,
            kind,
            key,
            value,
        } => {
            let _edits = shared.host.provider_edits().await;
            to(set_value(store, &shared.host.client, &server, kind, &key, &value).await?)
        }
        ConfigCall::Follows => to(store.follows()?),
        ConfigCall::Follow(follows) => to(store.follow(&follows)?),
        ConfigCall::Apply {
            workspace,
            blocks,
            sets,
            mut choices,
        } => {
            let taken = sets.as_deref();
            let answers = shared
                .homes
                .take_answers(&mut choices, &store.current()?.blocks);
            let (report, outcome) = shared
                .apply_tools(|settings| {
                    store.apply_placed(&workspace, &blocks, taken, &choices, write, settings)
                })
                .await?;
            if sets.is_some() {
                shared.settle_threads().await;
            }
            answered(&answers);
            to(shared.reported(outcome.mark(report, store.takes_sets()?))?)
        }
        ConfigCall::Sets => to(store.sets()?),
        ConfigCall::Versions => to(store.versions()?),
        ConfigCall::SetVersionCheck(on) => to(store.check_versions(on)?),
        ConfigCall::FixVersion(server) => to(Registry::of(&shared.home).fix(store, server).await?),
        ConfigCall::SetThreads => to(sets::counted(shared).await?),
        ConfigCall::Compare { workspace, blocks } => {
            let _edits = shared.host.provider_edits().await;
            let settings = read_settings(store, &shared.host.client).await?;
            let report = store.compare(&workspace, &blocks, Some(&settings))?;
            let report = shared.tools.outcome().mark(report, store.takes_sets()?);
            to(shared.reported(report)?)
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
