use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use futures_util::FutureExt;
use serde_json::{Value, json};

mod attachments;
pub(crate) mod github_accounts;
pub(crate) mod limit_sources;
pub(crate) mod model_fallback;
pub(crate) mod notices;
pub(crate) mod pasted_key;
pub(crate) mod project_settings;
pub(crate) mod projects;
pub(crate) mod provider_instances;
pub(crate) mod provider_labels;
pub(crate) mod provider_setup;
pub(crate) mod provider_status;
pub(crate) mod provider_update;
pub(crate) mod scheduled_tasks;
pub(crate) mod tool_approvals;
pub(crate) mod usage;
pub(crate) mod workflows;

use crate::ToolChanges;
use crate::git::{optional, text};
use crate::host_settings::{HostSettings, HostSettingsPatch};
use crate::t3::{Client, Server, Using};
use crate::thread::Thread;
use crate::thread_placement::{self, Placement};
use crate::thread_signals::{self, Signals};
use crate::thread_state::{self, Asks, ThreadState};

#[derive(Debug, Clone)]
pub struct HostConfig {
    pub binary: PathBuf,
    pub home: PathBuf,
    pub acp_agents: Vec<AcpAgent>,
}

#[derive(Debug, Clone)]
pub struct AcpAgent {
    pub id: String,
    pub command: PathBuf,
    pub args: Vec<String>,
    pub models: Vec<String>,
}

pub struct Host {
    server: tokio::sync::Mutex<Server>,
    pub(crate) client: Client,
    origin: String,
    settings_edits: tokio::sync::Mutex<()>,
    provider_edits: tokio::sync::Mutex<()>,
    pub(crate) sign_ins: Arc<provider_setup::SignIns>,
}

pub(crate) fn each(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

impl Host {
    pub async fn start(config: HostConfig) -> Result<Self, String> {
        let binary = crate::t3::verified(&config.binary).await?;
        Self::start_then(
            &binary,
            &config.home,
            &config.acp_agents,
            &BTreeSet::new(),
            || (),
        )
        .await
    }

    pub(crate) async fn start_then(
        binary: &crate::t3::Verified,
        home: &Path,
        agents: &[AcpAgent],
        managed: &BTreeSet<String>,
        started: impl FnOnce(),
    ) -> Result<Self, String> {
        std::fs::create_dir_all(home)
            .map_err(|e| format!("Could not create T3's data folder: {e}"))?;
        let prepare = || write_settings(home, agents, managed);
        let server = Server::start(binary, home, prepare).await?;
        started();
        let client = Client::connect(&server.origin, server.issuer()).await?;
        Ok(Self {
            origin: server.origin.clone(),
            server: tokio::sync::Mutex::new(server),
            client,
            settings_edits: tokio::sync::Mutex::default(),
            provider_edits: tokio::sync::Mutex::default(),
            sign_ins: Arc::default(),
        })
    }

    async fn config(&self) -> Result<Value, String> {
        self.client.call("server.getConfig", json!({})).await
    }

    async fn update_settings(&self, patch: Value) -> Result<(), String> {
        self.client
            .call("server.updateSettings", json!({"patch": patch}))
            .await
            .map(|_| ())
    }

    pub fn git(&self, root: &str) -> crate::Git {
        crate::Git::new(self.client.clone(), root.to_owned(), None)
    }

    pub async fn project(&self, root: &Path) -> Result<Project, String> {
        let root = root.to_string_lossy().into_owned();
        let known = |shell: &Value| {
            each(&shell["snapshot"]["projects"])
                .find(|p| {
                    p["workspaceRoot"].as_str() == Some(root.as_str()) && p["deletedAt"].is_null()
                })
                .and_then(|p| p["id"].as_str().map(str::to_owned))
        };
        let mut existing = known(&*shell_snapshot(&self.client).await?);
        if existing.is_none() {
            existing = known(&*fresh_shell(&self.client).await?);
        }
        let id = match existing {
            Some(id) => id,
            None => {
                let id = crate::t3::fresh_id("project");
                self.client
                    .command(
                        "projects.mutate",
                        json!({
                            "type": "project.create",
                            "projectId": id,
                            "title": Path::new(&root).file_name().map_or("project".into(), |n| n.to_string_lossy()),
                            "workspaceRoot": root,
                            "createWorkspaceRootIfMissing": false,
                            "defaultModelSelection": null,
                        }),
                    )
                    .await?;
                id
            }
        };
        Ok(Project {
            client: self.client.clone(),
            id,
            root,
        })
    }

    pub async fn threads(&self) -> Result<Vec<HostThread>, String> {
        threads_with_terminals(&self.client).await
    }

    pub(crate) async fn listed(&self) -> Result<Vec<HostThread>, String> {
        listed_threads(&self.client).await
    }

    pub async fn thread_changes(&self) -> Result<crate::Watch<()>, String> {
        thread_changes(&self.client).await
    }

    pub async fn search_threads(&self, query: &str) -> Result<Vec<ThreadMatch>, String> {
        let found = self
            .client
            .call(
                "orchestration.searchThreads",
                json!({"query": query.trim(), "limit": 50}),
            )
            .await?;
        Ok(each(&found["matches"])
            .filter_map(|found| {
                Some(ThreadMatch {
                    thread_id: found["threadId"].as_str()?.to_owned(),
                    snippet: found["snippet"].as_str().unwrap_or_default().to_owned(),
                    from_person: found["source"] == "user",
                })
            })
            .collect())
    }

    pub(crate) async fn catalog(
        &self,
        cwd: &str,
        instance: &str,
        tools: &ToolChanges,
    ) -> Result<Catalog, String> {
        self.client
            .call("server.refreshProviders", json!({"cwd": cwd}))
            .await?;
        Ok(catalog_of(&self.config().await?, cwd, instance, tools))
    }

    pub async fn providers(&self) -> Result<Vec<Provider>, String> {
        Ok(providers_of(&self.config().await?))
    }

    pub async fn environment_name(&self) -> Result<String, String> {
        let config = self.config().await?;
        Ok(text(&config["environment"]["label"]))
    }

    pub(crate) async fn scheduled_tasks(&self) -> Result<Value, String> {
        crate::thread::details::checked_task_list(&self.client).await
    }

    pub(crate) async fn peer_url(&self) -> Result<String, String> {
        let config = self.config().await?;
        let tailnet = each(&config["directEndpoints"])
            .find(|endpoint| endpoint["kind"] == "tailnet")
            .and_then(|endpoint| endpoint["httpBaseUrl"].as_str().map(str::to_owned));
        Ok(tailnet.unwrap_or_else(|| self.origin.clone()))
    }

    pub async fn environment_id(&self) -> Result<String, String> {
        let config = self.config().await?;
        match config["environment"]["environmentId"].as_str() {
            Some(id) if !id.is_empty() => Ok(id.to_owned()),
            _ => Err("T3 reports no environment id.".to_owned()),
        }
    }

    pub async fn editors(&self) -> Result<Vec<String>, String> {
        Ok(crate::thread::editor_ids(&self.config().await?))
    }

    pub async fn environment_machine(&self) -> Result<String, String> {
        let config = self.config().await?;
        Ok(config["settings"]["environmentIcon"]
            .as_str()
            .or_else(|| config["environment"]["platform"]["machine"].as_str())
            .unwrap_or("server")
            .to_owned())
    }

    pub async fn text_generation_model(&self) -> Result<Option<ModelChoice>, String> {
        let config = self.config().await?;
        Ok(ModelChoice::from_t3(
            &config["settings"]["textGenerationModelSelection"],
        ))
    }

    pub async fn set_text_generation_model(&self, choice: &ModelChoice) -> Result<(), String> {
        self.update_settings(json!({
            "textGenerationModelSelection": choice.to_t3(),
        }))
        .await
    }

    pub async fn source_control_writer_model(&self) -> Result<Option<ModelChoice>, String> {
        let config = self.config().await?;
        Ok(ModelChoice::from_t3(
            &config["settings"]["sourceControlWriterModelSelection"],
        ))
    }

    pub async fn set_source_control_writer_model(
        &self,
        choice: Option<&ModelChoice>,
    ) -> Result<(), String> {
        self.update_settings(json!({
            "sourceControlWriterModelSelection": choice.map(ModelChoice::to_t3),
        }))
        .await
    }

    pub async fn favorites(&self) -> Result<Vec<ModelFavorite>, String> {
        let config = self.config().await?;
        Ok(serde_json::from_value(config["settings"]["favorites"].clone()).unwrap_or_default())
    }

    pub async fn set_favorites(&self, favorites: &[ModelFavorite]) -> Result<(), String> {
        self.update_settings(json!({"favorites": favorites})).await
    }

    pub async fn host_settings(&self) -> Result<HostSettings, String> {
        let config = self.config().await?;
        Ok(HostSettings::from_t3(&config["settings"]))
    }

    pub async fn update_host_settings(&self, patch: &HostSettingsPatch) -> Result<(), String> {
        let written = patch.to_t3();
        if written.get("storageCleanup").is_some()
            && self.host_settings().await?.worktree_policy_overrides
        {
            return Err(
                "T3's project policy sets worktree cleanup, so its rules cannot be changed here."
                    .to_owned(),
            );
        }
        self.update_settings(written).await
    }

    pub(crate) async fn provider_edits(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.provider_edits.lock().await
    }

    pub(crate) async fn provider_instances(&self) -> Result<Value, String> {
        let config = self.config().await?;
        Ok(config["settings"]["providerInstances"].clone())
    }

    pub(crate) async fn set_provider_instances(&self, instances: Value) -> Result<(), String> {
        self.update_settings(json!({"providerInstances": instances}))
            .await
    }

    pub async fn shutdown(&self) {
        self.client.close();
        self.server.lock().await.stop().await;
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.client.close();
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Provider {
    pub instance: String,
    pub driver: String,
    pub name: String,
    pub available: bool,
    pub models: Vec<Model>,
}

pub fn providers_of(config: &Value) -> Vec<Provider> {
    each(&config["providers"])
        .filter(|p| p["enabled"].as_bool().unwrap_or(true))
        .map(|p| Provider {
            instance: text(&p["instanceId"]),
            driver: text(&p["driver"]),
            name: provider_name(p),
            available: p["availability"] != "unavailable" && p["status"] != "error",
            models: each(&p["models"])
                .map(|m| Model {
                    id: text(&m["slug"]),
                    name: text(&m["name"]),
                    short_name: short_model_name(m, p),
                    sub_provider: optional(&m["subProvider"]),
                    is_new: m["badge"] == "new",
                    is_legacy: m["isLegacy"] == true,
                    options: each(&m["capabilities"]["optionDescriptors"])
                        .map(model_option)
                        .collect(),
                })
                .collect(),
        })
        .collect()
}

fn provider_name(provider: &Value) -> String {
    provider["displayName"]
        .as_str()
        .map_or_else(|| text(&provider["instanceId"]), str::to_owned)
}

fn short_model_name(model: &Value, provider: &Value) -> Option<String> {
    optional(&model["shortName"])
        .or_else(|| short_name(model["name"].as_str()?, provider["driver"].as_str()?))
}

fn model_option(option: &Value) -> ModelOption {
    let offered =
        |choice: &&Value| each(&option["promptInjectedValues"]).all(|typed| *typed != choice["id"]);
    ModelOption {
        id: text(&option["id"]),
        label: text(&option["label"]),
        role: optional(&option["role"]),
        toggle: option["type"] == "boolean",
        choices: each(&option["options"])
            .filter(offered)
            .map(|c| ModelOptionChoice {
                id: text(&c["id"]),
                label: text(&c["label"]),
                description: optional(&c["description"]),
            })
            .collect(),
        default: each(&option["options"])
            .find(|c| c["isDefault"] == true)
            .map(|c| text(&c["id"])),
        current: match &option["currentValue"] {
            Value::Bool(on) => Some(on.to_string()),
            value => optional(value),
        },
    }
}

fn short_name(name: &str, driver: &str) -> Option<String> {
    let families: &[&str] = match driver {
        "claudeAgent" => &["Claude "],
        "codex" => &["GPT-", "GPT "],
        "antigravity" => &["Gemini "],
        _ => &[],
    };
    let rest = families
        .iter()
        .find_map(|family| name.strip_prefix(family))?
        .trim();
    let unnoted = rest.split('(').next().unwrap_or_default();
    unnoted
        .split([' ', '-'])
        .any(|word| word.starts_with(|first: char| first.is_ascii_alphabetic()))
        .then(|| {
            if rest.contains(' ') {
                rest.to_owned()
            } else {
                rest.replace('-', " ")
            }
        })
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Model {
    pub id: String,
    pub name: String,
    pub short_name: Option<String>,
    pub sub_provider: Option<String>,
    pub is_new: bool,
    pub is_legacy: bool,
    pub options: Vec<ModelOption>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ModelOption {
    pub id: String,
    pub label: String,
    pub role: Option<String>,
    pub toggle: bool,
    pub choices: Vec<ModelOptionChoice>,
    pub default: Option<String>,
    pub current: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ModelOptionChoice {
    pub id: String,
    pub label: String,
    pub description: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(untagged)]
pub enum OptionValue {
    Toggle(bool),
    Text(String),
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct SlashCommand {
    pub name: String,
    pub description: String,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct ProviderSkill {
    pub name: String,
    pub description: String,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct Catalog {
    pub commands: Vec<SlashCommand>,
    pub skills: Vec<ProviderSkill>,
}

pub(crate) fn catalog_of(
    config: &Value,
    cwd: &str,
    instance: &str,
    tools: &ToolChanges,
) -> Catalog {
    let Some(snapshot) = each(&config["providers"])
        .find(|p| p["instanceId"] == instance)
        .and_then(|p| each(&p["workspaceSnapshots"]).find(|s| s["cwd"] == cwd))
    else {
        return Catalog::default();
    };
    let on: HashSet<String> = tools
        .skills
        .keys()
        .map(|name| name.to_lowercase())
        .collect();
    let off: HashSet<String> = each(&config["settings"]["disabledSkills"])
        .map(|name| text(name).to_lowercase())
        .filter(|name| !on.contains(name))
        .collect();
    let offered = |entry: &&Value| !off.contains(&text(&entry["name"]).to_lowercase());
    Catalog {
        commands: each(&snapshot["slashCommands"])
            .filter(offered)
            .map(|c| SlashCommand {
                name: text(&c["name"]),
                description: text(&c["description"]),
            })
            .collect(),
        skills: each(&snapshot["skills"])
            .filter(|s| s["enabled"] == true && offered(s))
            .map(|s| ProviderSkill {
                name: text(&s["name"]),
                description: text(&s["description"]),
            })
            .collect(),
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ModelChoice {
    pub instance: String,
    pub model: String,
    pub options: Vec<(String, OptionValue)>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ModelFavorite {
    pub provider: String,
    pub model: String,
}

impl ModelChoice {
    pub(crate) fn to_t3(&self) -> Value {
        json!({
            "instanceId": self.instance,
            "model": self.model,
            "options": self.options.iter().map(|(id, value)| json!({"id": id, "value": value})).collect::<Vec<_>>(),
        })
    }

    pub(crate) fn from_t3(value: &Value) -> Option<Self> {
        Some(Self {
            instance: value["instanceId"].as_str()?.to_owned(),
            model: value["model"].as_str()?.to_owned(),
            options: each(&value["options"])
                .filter_map(|o| {
                    Some((
                        o["id"].as_str()?.to_owned(),
                        serde_json::from_value(o["value"].clone()).ok()?,
                    ))
                })
                .collect(),
        })
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct HostThread {
    pub root: String,
    pub thread: ThreadSummary,
}

pub(crate) const TERMINALS: &str = "subscribeTerminalMetadata";
const CHANGES_SETTLE: Duration = Duration::from_millis(500);

fn undo_commands(thread: &str, action: Undoable, before: &Placement, now: u64) -> Vec<Value> {
    let mut pin = json!({"type": "thread.pin", "threadId": thread});
    if let Some(key) = &before.pin_order_key {
        pin["orderKey"] = json!(key);
    }
    let snooze = before
        .snoozed_until_ms
        .filter(|until| *until > now && !before.raised_hand)
        .map(|until| {
            json!({
                "type": "thread.snooze",
                "threadId": thread,
                "snoozedUntil": crate::t3::iso(until),
            })
        });
    match action {
        Undoable::Snooze => vec![snooze.unwrap_or_else(
            || json!({"type": "thread.unsnooze", "threadId": thread, "reason": "user"}),
        )],
        Undoable::Unpin => std::iter::once(pin).chain(snooze).collect(),
        Undoable::Settle => {
            let active = before.ordered.then(|| {
                json!({
                    "type": "thread.active.reorder",
                    "threadId": thread,
                    "orderKey": before.active_order_key,
                })
            });
            std::iter::once(json!({
                "type": "thread.unsettle",
                "threadId": thread,
                "reason": "user",
                "restoreUnsettledAt": before.unsettled_ms.map(crate::t3::iso),
            }))
            .chain(active)
            .chain(before.pinned.then_some(pin))
            .chain(snooze)
            .collect()
        }
    }
}

const NO_ROOM: &str = "There is no room to place this thread there.";

pub(crate) fn thread_summary(t: &Value, children: Option<Asks>) -> ThreadSummary {
    let provider =
        optional(&t["providerInstanceId"]).or_else(|| optional(&t["modelSelection"]["instanceId"]));
    ThreadSummary {
        id: text(&t["id"]),
        title: text(&t["title"]),
        updated_ms: crate::t3::millis(&t["updatedAt"]),
        branch: t["branch"].as_str().map(str::to_owned),
        worktree: t["worktreePath"].as_str().map(PathBuf::from),
        running: !t["activeRunId"].is_null(),
        archived: !t["archivedAt"].is_null(),
        visited_ms: crate::t3::millis(&t["lastVisitedAt"]),
        state: thread_state::of(t, children),
        placement: thread_placement::of(t, children),
        regenerating_title: !t["titleRegeneration"].is_null(),
        pull_request: crate::git::pull_request::of_thread(t),
        links: crate::git::pull_request::links_of(t),
        issues: crate::git::issue::linked_to(t),
        signals: thread_signals::of(t),
        model: optional(&t["modelSelection"]["model"]),
        earlier_providers: each(&t["providerInstanceHistory"])
            .filter_map(Value::as_str)
            .filter(|earlier| Some(*earlier) != provider.as_deref())
            .map(str::to_owned)
            .collect(),
        provider,
        reaches_lost: false,
        agent: None,
    }
}

pub(crate) async fn pick_thread_id(
    client: &Client,
    requested: Option<&str>,
) -> Result<String, String> {
    let Some(id) = requested else {
        return Ok(crate::t3::fresh_id("thread"));
    };
    match find_thread(client, id).await? {
        Some(_) => Err(exists(id)),
        None => Ok(id.to_owned()),
    }
}

fn exists(id: &str) -> String {
    format!("Thread {id} already exists.")
}

async fn find_thread(client: &Client, id: &str) -> Result<Option<HostThread>, String> {
    if !crate::t3::is_id("thread", id) {
        return Err(format!(
            "{id} is not a thread id (thread-<24 lowercase hex digits>)."
        ));
    }
    if !thread_known(client, id).await? {
        return Ok(None);
    }
    Ok(listed_threads(client)
        .await?
        .into_iter()
        .find(|listed| listed.thread.id == id))
}

pub(crate) async fn delete_unused(client: &Client, thread: &str) -> Result<bool, String> {
    client
        .dispatch(json!({"type": "thread.delete", "threadId": thread, "onlyIfUnused": true}))
        .await?;
    Ok(!thread_exists(client, thread).await?)
}

pub(crate) async fn thread_exists(client: &Client, id: &str) -> Result<bool, String> {
    Ok(existing_threads(client, &[id]).await?.contains(id))
}

pub(crate) async fn may_go_on(client: &Client, id: &str) -> Result<(), String> {
    let asked = json!({"threadId": id, "fields": []});
    let read = client.call("orchestration.getThreadProjection", asked);
    let thread = &crate::in_time(read).await?["thread"];
    if !thread["deletedAt"].is_null() {
        return Ok(());
    }
    let mode = thread["runtimeMode"].as_str();
    Permissions::FullAccess.check_existing(mode.and_then(Permissions::from_mode))
}

pub(crate) async fn thread_known(client: &Client, id: &str) -> Result<bool, String> {
    Ok(link_metadata(client, &[id]).await?.get(id).is_some())
}

async fn link_metadata(client: &Client, ids: &[&str]) -> Result<Value, String> {
    let input = json!({"threadIds": ids});
    crate::in_time(client.call("orchestration.getThreadLinkMetadata", input)).await
}

pub(crate) async fn delete_without_project(client: &Client, id: &str) -> Result<(), String> {
    if !thread_known(client, id).await? || thread_exists(client, id).await? {
        return Ok(());
    }
    client
        .dispatch(json!({"type": "thread.delete", "threadId": id}))
        .await
}

pub(crate) async fn existing_threads(
    client: &Client,
    ids: &[&str],
) -> Result<HashSet<String>, String> {
    if ids.is_empty() {
        return Ok(HashSet::new());
    }
    let found = link_metadata(client, ids).await?;
    let found = ids.iter().filter_map(|id| Some((*id, found.get(*id)?)));
    let found: Vec<_> = found.collect();
    if found.is_empty() {
        return Ok(HashSet::new());
    }
    let snapshot = fresh_shell(client).await?;
    let projects: HashSet<&str> = each(&snapshot["snapshot"]["projects"])
        .filter(|p| p["deletedAt"].is_null())
        .filter_map(|p| p["id"].as_str())
        .collect();
    Ok(found
        .into_iter()
        .filter(|(_, thread)| {
            let project = &thread["projectId"];
            project.is_null() || project.as_str().is_some_and(|id| projects.contains(id))
        })
        .map(|(id, _)| id.to_owned())
        .collect())
}

async fn listed_threads(client: &Client) -> Result<Vec<HostThread>, String> {
    Ok(threads_of(&*fresh_shell(client).await?))
}

pub(crate) async fn threads_with_terminals(client: &Client) -> Result<Vec<HostThread>, String> {
    let (shell, terminals) = tokio::join!(shell_snapshot(client), client.first(TERMINALS));
    let running = thread_signals::running_terminals(terminals.ok().flatten().as_ref());
    let mut threads = threads_of(&*shell?);
    for listed in &mut threads {
        listed.thread.signals.terminals =
            running.get(&listed.thread.id).copied().unwrap_or_default();
    }
    Ok(threads)
}

pub(crate) async fn thread_changes(client: &Client) -> Result<crate::Watch<()>, String> {
    client.open()?;
    let client = client.clone();
    let (wake, latest) = tokio::sync::watch::channel(());
    let task = tokio::spawn(async move {
        let changed = tokio::sync::Notify::new();
        let tell = async {
            loop {
                changed.notified().await;
                tokio::time::sleep(CHANGES_SETTLE).await;
                let _ = changed.notified().now_or_never();
                wake.send_replace(());
            }
        };
        tokio::select! {
            () = client.follow_shell(|_| changed.notify_one()) => {}
            () = client.follow(TERMINALS, json!({}), |_| changed.notify_one()) => {}
            () = tell => {}
        }
    });
    Ok(crate::Watch::of(latest, task))
}

fn threads_of(snapshot: &Value) -> Vec<HostThread> {
    let roots: HashMap<&str, &str> = each(&snapshot["snapshot"]["projects"])
        .filter(|p| p["deletedAt"].is_null())
        .filter_map(|p| Some((p["id"].as_str()?, p["workspaceRoot"].as_str()?)))
        .collect();
    let asked = thread_signals::asks_of_children(&snapshot["snapshot"]["threads"]);
    let mut threads: Vec<HostThread> = each(&snapshot["snapshot"]["threads"])
        .filter(|t| t["deletedAt"].is_null())
        .filter_map(|t| {
            let root = roots.get(t["projectId"].as_str()?)?;
            Some(HostThread {
                root: (*root).to_owned(),
                thread: thread_summary(t, t["id"].as_str().and_then(|id| asked.get(id).copied())),
            })
        })
        .collect();
    crate::thread_list::in_order(&mut threads);
    threads
}

pub(crate) async fn shell_snapshot(client: &Client) -> Result<Arc<Value>, String> {
    client.shell().await
}

pub(crate) async fn fresh_shell(client: &Client) -> Result<Arc<Value>, String> {
    client.shell_from_now().await
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ThreadAgent {
    pub id: String,
    pub title: String,
    pub current: bool,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ThreadSummary {
    pub id: String,
    pub title: String,
    pub updated_ms: Option<u64>,
    pub branch: Option<String>,
    pub worktree: Option<PathBuf>,
    pub running: bool,
    pub archived: bool,
    pub visited_ms: Option<u64>,
    pub state: Option<ThreadState>,
    pub placement: Placement,
    pub regenerating_title: bool,
    pub pull_request: Option<crate::ThreadPullRequest>,
    pub links: Vec<crate::LinkedPullRequest>,
    pub issues: Vec<crate::LinkedIssue>,
    pub signals: Signals,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub earlier_providers: Vec<String>,
    #[serde(default)]
    pub reaches_lost: bool,
    pub agent: Option<ThreadAgent>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Undoable {
    Settle,
    Snooze,
    Unpin,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ThreadChange {
    Pin,
    Unpin,
    Settle,
    Unsettle,
    Snooze {
        until_ms: u64,
    },
    Unsnooze,
    MarkUnread,
    RegenerateTitle,
    ReorderPinned {
        before: Option<String>,
        after: Option<String>,
    },
    ReorderActive {
        before: Option<String>,
        after: Option<String>,
    },
    LinkIssue {
        reference: crate::IssueRef,
        url: String,
        display_key: String,
        title: String,
    },
    UnlinkIssue(crate::IssueRef),
    LinkPullRequest {
        url: String,
    },
    UnlinkPullRequest(crate::PullRequestKey),
    WatchPullRequest {
        key: crate::PullRequestKey,
        watching: bool,
    },
    Undo {
        action: Undoable,
        before: Placement,
    },
    AutoSettle(bool),
    TurnIntoProject,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ThreadMatch {
    pub thread_id: String,
    pub snippet: String,
    pub from_person: bool,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub enum Workspace {
    Checkout,
    NewWorktree {
        base: String,
        branch: Option<String>,
    },
    Worktree {
        path: PathBuf,
    },
    FromOrigin {
        branch: String,
    },
}

#[derive(
    serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord,
)]
pub enum Permissions {
    Supervised,
    AutoAcceptEdits,
    Auto,
    FullAccess,
}

impl Permissions {
    pub(crate) fn check_existing(self, held: Option<Self>) -> Result<(), String> {
        if self == Self::FullAccess && held != Some(self) {
            return Err(
                "The host operator must confirm Full Access for this thread in T3 Code.".into(),
            );
        }
        Ok(())
    }

    pub fn from_mode(mode: &str) -> Option<Self> {
        [
            Self::Supervised,
            Self::AutoAcceptEdits,
            Self::Auto,
            Self::FullAccess,
        ]
        .into_iter()
        .find(|permissions| permissions.mode() == mode)
    }

    pub fn mode(self) -> &'static str {
        match self {
            Self::Supervised => "approval-required",
            Self::AutoAcceptEdits => "auto-accept-edits",
            Self::Auto => "auto",
            Self::FullAccess => "full-access",
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub struct StartThread {
    pub text: String,
    pub model: ModelChoice,
    pub workspace: Workspace,
    pub permissions: Permissions,
    pub message_id: Option<String>,
    pub thread: Option<String>,
    pub device_calls: bool,
    pub title: Option<String>,
    pub set: crate::SetChoice,
    pub changes: crate::ToolChanges,
    #[serde(flatten)]
    pub outgoing: crate::Outgoing,
}

pub(crate) async fn delete_thread(
    client: &Client,
    root: &str,
    thread: &ThreadSummary,
    worktree: bool,
) -> Result<(), String> {
    let unused = worktree && only_thread_in_worktree(client, thread).await?;
    client
        .dispatch(json!({"type": "thread.delete", "threadId": thread.id}))
        .await?;
    let Some(path) = thread.worktree.as_ref().filter(|_| unused) else {
        return Ok(());
    };
    let alone = worktree_users(client, path)
        .await?
        .is_some_and(|users| users.iter().all(|id| *id == thread.id));
    if !alone {
        return Ok(());
    }
    client
        .call(
            "vcs.removeWorktree",
            json!({"cwd": root, "path": path.to_string_lossy(), "force": true}),
        )
        .await
        .map(|_| ())
}

async fn only_thread_in_worktree(client: &Client, thread: &ThreadSummary) -> Result<bool, String> {
    let Some(path) = &thread.worktree else {
        return Ok(false);
    };
    Ok(worktree_users(client, path)
        .await?
        .is_some_and(|users| !users.is_empty() && users.iter().all(|id| *id == thread.id)))
}

async fn worktree_users(client: &Client, path: &Path) -> Result<Option<Vec<String>>, String> {
    let users = client
        .call(
            "orchestration.getWorktreeThreadIds",
            json!({"worktreePath": path.to_string_lossy()}),
        )
        .await?;
    Ok(users["threadIds"].as_array().and_then(|ids| {
        ids.iter()
            .map(|id| id.as_str().map(str::to_owned))
            .collect()
    }))
}

pub(crate) struct Launch {
    pub(crate) existing: bool,
    pub(crate) created: bool,
    title: String,
    text: String,
    context: Option<Value>,
    start: StartThread,
}

#[derive(Clone)]
pub struct Project {
    pub(crate) client: Client,
    pub(crate) id: String,
    pub(crate) root: String,
}

impl Project {
    pub async fn start(&self, start: StartThread) -> Result<Thread, String> {
        let (thread, left) = self.place(start.thread.as_deref()).await?;
        let using = self.client.using(&start.model.instance).await?;
        let tools = ToolChanges::default();
        let launch = self.prepare(&using, &thread, left, start, &tools).await?;
        if launch.existing {
            crate::thread_sets::push(&self.client, &thread, &tools).await?;
        }
        self.launch(using, &thread, launch).await?;
        self.open_started(&thread).await
    }

    pub(crate) async fn place(
        &self,
        requested: Option<&str>,
    ) -> Result<(String, Option<Thread>), String> {
        let Some(id) = requested else {
            return Ok((crate::t3::fresh_id("thread"), None));
        };
        match find_thread(&self.client, id).await? {
            None => Ok((id.to_owned(), None)),
            Some(listed) if listed.root != self.root => Err(exists(id)),
            Some(_) => {
                let left = self.open(id).await?;
                if left.unused() {
                    Ok((id.to_owned(), Some(left)))
                } else {
                    Err(exists(id))
                }
            }
        }
    }

    pub(crate) async fn prepare(
        &self,
        using: &Using,
        thread: &str,
        left: Option<Thread>,
        start: StartThread,
        tools: &ToolChanges,
    ) -> Result<Launch, String> {
        let title = start
            .title
            .clone()
            .unwrap_or_else(|| start.text.lines().next().unwrap_or_default().to_owned());
        let (text, context) = crate::composer::message(&start.text, &start.outgoing)?;
        let launch = Launch {
            existing: left.is_some(),
            created: left.is_none() && !tools.is_empty(),
            title,
            text,
            context,
            start,
        };
        let (title, start) = (&launch.title, &launch.start);
        if let Some(left) = left {
            start.permissions.check_existing(left.permissions())?;
            left.set_title(title).await?;
            left.select(using, &start.model).await?;
            if start.permissions != Permissions::FullAccess {
                left.set_permissions(start.permissions).await?;
            }
        }
        if !launch.created {
            return Ok(launch);
        }
        self.client
            .dispatch(json!({
                "type": "thread.create",
                "threadId": thread,
                "projectId": self.id,
                "title": title,
                "modelSelection": start.model.to_t3(),
                "runtimeMode": start.permissions.mode(),
                "interactionMode": "default",
                "branch": null,
                "worktreePath": null,
                "createdBy": "user",
                "creationSource": "web",
                "toolOverrides": crate::thread_sets::to_t3(tools),
            }))
            .await?;
        Ok(launch)
    }

    pub(crate) async fn open_started(&self, thread: &str) -> Result<Thread, String> {
        self.open(thread).await.map_err(|error| {
            format!("The thread {thread} started, but could not be followed: {error}")
        })
    }

    pub(crate) async fn launch(
        &self,
        using: Using,
        thread: &str,
        launch: Launch,
    ) -> Result<(), String> {
        let Launch {
            existing,
            created,
            title,
            text,
            context,
            start,
        } = launch;
        let strategy = match &start.workspace {
            Workspace::Checkout => json!({"type": "root"}),
            Workspace::NewWorktree { base, branch } => {
                let mut strategy = json!({"type": "worktree", "baseRef": base});
                if let Some(branch) = branch {
                    strategy["branch"] = json!(branch);
                }
                strategy
            }
            Workspace::Worktree { path } => {
                json!({"type": "existing_worktree", "worktreePath": path.to_string_lossy()})
            }
            Workspace::FromOrigin { branch } => json!({
                "type": "worktree",
                "baseRef": branch,
                "branch": branch,
                "startFromOrigin": true,
            }),
        };
        if (existing || created) && start.permissions == Permissions::FullAccess {
            start
                .permissions
                .check_existing(self.open(thread).await?.permissions())?;
        }
        using
            .command(
                "orchestration.launchThread",
                json!({
                    "threadId": thread,
                    "reuseExistingThread": existing || created,
                    "projectId": self.id,
                    "title": title,
                    "modelSelection": start.model.to_t3(),
                    "runtimeMode": start.permissions.mode(),
                    "interactionMode": "default",
                    "workspaceStrategy": strategy,
                    "initialMessage": initial_message(&start, &text, context),
                }),
            )
            .await
    }

    pub fn git(&self) -> crate::Git {
        crate::Git::new(self.client.clone(), self.root.clone(), None)
    }

    pub async fn threads(&self) -> Result<Vec<ThreadSummary>, String> {
        let listed = listed_threads(&self.client).await?;
        Ok(listed
            .into_iter()
            .filter(|listed| listed.root == self.root)
            .map(|listed| listed.thread)
            .collect())
    }

    pub async fn only_thread_in_worktree(&self, thread: &ThreadSummary) -> Result<bool, String> {
        only_thread_in_worktree(&self.client, thread).await
    }

    pub async fn delete(&self, thread: &ThreadSummary, worktree: bool) -> Result<(), String> {
        delete_thread(&self.client, &self.root, thread, worktree).await
    }

    pub async fn delete_unused(&self, thread: &str) -> Result<bool, String> {
        delete_unused(&self.client, thread).await
    }

    pub async fn archive(&self, thread: &str, archived: bool) -> Result<(), String> {
        let kind = if archived {
            "thread.archive"
        } else {
            "thread.unarchive"
        };
        self.client
            .dispatch(json!({"type": kind, "threadId": thread}))
            .await
    }

    pub(crate) fn root(&self) -> &str {
        &self.root
    }

    pub async fn move_thread(&self, thread: &str, root: Option<&str>) -> Result<(), String> {
        let target = match root {
            None => json!({"type": "scratch"}),
            Some(root) => {
                let snapshot = shell_snapshot(&self.client).await?;
                let id = each(&snapshot["snapshot"]["projects"])
                    .filter(|p| p["deletedAt"].is_null())
                    .find(|p| p["workspaceRoot"] == root)
                    .and_then(|p| p["id"].as_str())
                    .ok_or("T3 has no project at that folder")?
                    .to_owned();
                json!({"type": "project", "projectId": id})
            }
        };
        self.client
            .call(
                "threads.moveWorkspace",
                json!({"threadId": thread, "target": target}),
            )
            .await
            .map(|_| ())
    }

    pub async fn rename(&self, thread: &str, title: &str) -> Result<(), String> {
        self.client
            .dispatch(json!({"type": "thread.metadata.update", "threadId": thread, "title": title}))
            .await
    }

    pub async fn change(&self, thread: &str, change: &ThreadChange) -> Result<(), String> {
        let command = match change {
            ThreadChange::Pin => {
                let mut command = json!({"type": "thread.pin", "threadId": thread});
                let keys = listed_threads(&self.client)
                    .await?
                    .into_iter()
                    .filter(|listed| listed.thread.placement.pinned)
                    .filter_map(|listed| listed.thread.placement.pin_order_key);
                if let Some(key) = thread_placement::top_of_pinned_run(keys) {
                    command["orderKey"] = json!(key);
                }
                command
            }
            ThreadChange::Unpin => json!({"type": "thread.unpin", "threadId": thread}),
            ThreadChange::Settle => json!({"type": "thread.settle", "threadId": thread}),
            ThreadChange::Unsettle => {
                json!({"type": "thread.unsettle", "threadId": thread, "reason": "user"})
            }
            ThreadChange::Snooze { until_ms } => json!({
                "type": "thread.snooze",
                "threadId": thread,
                "snoozedUntil": crate::t3::iso(*until_ms),
            }),
            ThreadChange::Unsnooze => {
                json!({"type": "thread.unsnooze", "threadId": thread, "reason": "user"})
            }
            ThreadChange::MarkUnread => json!({"type": "thread.mark-unread", "threadId": thread}),
            ThreadChange::RegenerateTitle => json!({
                "type": "thread.metadata.update",
                "threadId": thread,
                "regenerateTitle": true,
            }),
            ThreadChange::ReorderPinned { before, after } => json!({
                "type": "thread.pin.reorder",
                "threadId": thread,
                "orderKey": thread_placement::key_within(before.as_deref(), after.as_deref(), None)
                    .ok_or(NO_ROOM)?,
            }),
            ThreadChange::ReorderActive { before, after } => json!({
                "type": "thread.active.reorder",
                "threadId": thread,
                "orderKey": thread_placement::key_within(
                    before.as_deref(),
                    after.as_deref(),
                    Some(thread_placement::active_key_at(crate::store::now_ms())),
                )
                .ok_or(NO_ROOM)?,
            }),
            ThreadChange::LinkIssue {
                reference,
                url,
                display_key,
                title,
            } => {
                let mut command = reference.link_fields();
                command["type"] = json!("thread.issue.link");
                command["threadId"] = json!(thread);
                command["projectId"] = json!(reference.project_id);
                command["url"] = json!(url);
                command["displayKey"] = json!(display_key);
                command["title"] = json!(title);
                command["source"] = json!("manual");
                command
            }
            ThreadChange::Undo { action, before } => {
                for command in undo_commands(thread, *action, before, crate::store::now_ms()) {
                    self.client.dispatch(command).await?;
                }
                return Ok(());
            }
            ThreadChange::AutoSettle(enabled) => {
                json!({"type": "thread.auto-settle.set", "threadId": thread, "enabled": enabled})
            }
            ThreadChange::TurnIntoProject => {
                return self
                    .client
                    .call("projects.createFromThread", json!({"threadId": thread}))
                    .await
                    .map(|_| ());
            }
            ThreadChange::UnlinkIssue(reference) => {
                let mut command = reference.link_fields();
                command["type"] = json!("thread.issue.unlink");
                command["threadId"] = json!(thread);
                command
            }
            ThreadChange::LinkPullRequest { url } => {
                let mut command = crate::PullRequestKey::of_url(url)
                    .ok_or("This is not the address of a pull request.")?
                    .link_fields();
                command["type"] = json!("thread.pull-request.link");
                command["threadId"] = json!(thread);
                command["url"] = json!(url.trim());
                command["source"] = json!("manual");
                command
            }
            ThreadChange::UnlinkPullRequest(key) => {
                let mut command = key.link_fields();
                command["type"] = json!("thread.pull-request.unlink");
                command["threadId"] = json!(thread);
                command
            }
            ThreadChange::WatchPullRequest { key, watching } => {
                let mut command = key.link_fields();
                command["type"] = json!("thread.pull-request.watch");
                command["threadId"] = json!(thread);
                command["watching"] = json!(watching);
                command
            }
        };
        self.client.dispatch(command).await
    }

    pub async fn open(&self, id: &str) -> Result<Thread, String> {
        Thread::follow(self.client.clone(), id.to_owned(), self.root.clone()).await
    }
}

pub(crate) fn write_settings(
    home: &Path,
    agents: &[AcpAgent],
    managed: &BTreeSet<String>,
) -> Result<(), String> {
    if agents.is_empty() && managed.is_empty() {
        return Ok(());
    }
    let dir = home.join("userdata");
    let file = dir.join("settings.json");
    let mut settings: Value = match std::fs::read_to_string(&file) {
        Ok(text) => serde_json::from_str(&text)
            .ok()
            .filter(|settings: &Value| {
                settings.is_object()
                    && settings
                        .get("providerInstances")
                        .is_none_or(|instances| instances.is_object() || instances.is_null())
            })
            .ok_or_else(|| {
                format!(
                    "T3's settings file {} does not hold a JSON object with an object of provider \
                     instances; it was left unchanged.",
                    file.display()
                )
            })?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => json!({}),
        Err(error) => return Err(format!("Could not read T3's settings: {error}")),
    };
    let mut commands: BTreeSet<_> = managed
        .iter()
        .filter(|name| settings["mcpServers"][*name]["transport"]["type"] == "stdio")
        .map(String::as_str)
        .collect();
    if !commands.is_empty()
        && let Some(eager) = settings.get("eagerMcpServers")
    {
        let invalid =
            "T3's eagerMcpServers setting must be a list of names. It was left unchanged.";
        for entry in eager.as_array().ok_or(invalid)? {
            commands.remove(entry.as_str().ok_or(invalid)?);
        }
    }
    if !commands.is_empty() {
        let mut eager = each(&settings["eagerMcpServers"])
            .cloned()
            .collect::<Vec<_>>();
        eager.extend(commands.into_iter().map(Value::from));
        settings["eagerMcpServers"] = eager.into();
    } else if agents.is_empty() {
        return Ok(());
    }
    for agent in agents {
        settings["providerInstances"][&agent.id] = json!({
            "driver": "acpRegistry",
            "config": {
                "source": "local",
                "commandPath": agent.command.to_string_lossy(),
                "commandArgs": agent.args,
                "customModels": agent.models,
            },
        });
    }
    std::fs::create_dir_all(&dir).map_err(|e| format!("Could not create T3's data folder: {e}"))?;
    crate::platform::write_atomic(&file, settings.to_string().as_bytes(), true)
        .map_err(|e| format!("Could not write T3's settings: {e}"))
}

fn initial_message(start: &StartThread, text: &str, context: Option<Value>) -> Value {
    let mut message = json!({"text": text, "attachments": start.outgoing.attachments});
    if let Some(id) = &start.message_id {
        message["messageId"] = json!(id);
    }
    if let Some(context) = context {
        message["context"] = context;
    }
    message
}

#[cfg(test)]
impl Host {
    pub(crate) fn scripted(client: Client, binary: crate::t3::Verified) -> Self {
        Self {
            server: tokio::sync::Mutex::new(Server::stopped(binary)),
            client,
            origin: String::new(),
            settings_edits: Default::default(),
            provider_edits: Default::default(),
            sign_ins: Arc::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_puts_a_thread_back_where_it_was() {
        const WAKE: u64 = 1_796_126_400_000;
        let kinds = |action, before: &Placement| -> Vec<String> {
            undo_commands("t", action, before, WAKE - 1)
                .iter()
                .map(|command| text(&command["type"]))
                .collect()
        };
        let plain = Placement::default();
        assert_eq!(kinds(Undoable::Settle, &plain), ["thread.unsettle"]);
        assert_eq!(kinds(Undoable::Snooze, &plain), ["thread.unsnooze"]);
        assert_eq!(kinds(Undoable::Unpin, &plain), ["thread.pin"]);
        let placed = Placement {
            pinned: true,
            pin_order_key: Some("h".to_owned()),
            ordered: true,
            active_order_key: "k".to_owned(),
            unsettled_ms: Some(WAKE),
            snoozed_until_ms: Some(WAKE),
            ..Placement::default()
        };
        let commands = undo_commands("t", Undoable::Settle, &placed, WAKE - 1);
        assert_eq!(commands[0]["restoreUnsettledAt"], crate::t3::iso(WAKE));
        assert_eq!(commands[1]["orderKey"], "k");
        assert_eq!(commands[2]["orderKey"], "h");
        assert_eq!(commands[3]["snoozedUntil"], crate::t3::iso(WAKE));
        assert_eq!(kinds(Undoable::Snooze, &placed), ["thread.snooze"]);
        assert_eq!(undo_commands("t", Undoable::Unpin, &placed, WAKE).len(), 1);
    }
}
