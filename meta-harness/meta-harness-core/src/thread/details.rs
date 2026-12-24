use serde_json::{Value, json};

use super::Thread;
use crate::host::limit_sources;
use crate::host::usage::{ProviderLimits, host_limits};
use crate::store::now_ms;
use crate::t3::{Client, Watch, millis};

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct LocalServer {
    pub host: String,
    pub port: u16,
    pub url: String,
    pub process: Option<String>,
    pub pid: Option<u32>,
    pub terminal: bool,
}

const PAGE_MAX: usize = 25 * 1024 * 1024;

pub(crate) fn editor_ids(config: &serde_json::Value) -> Vec<String> {
    config["availableEditors"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|id| id.as_str().map(str::to_owned))
        .collect()
}

fn plain(text: &str, extra: &str) -> bool {
    !text.is_empty()
        && !text.starts_with('-')
        && text.len() <= 253
        && text
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || extra.contains(character))
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct FileShell {
    pub folder: String,
    pub reveal: Option<String>,
    pub remote_targets: Vec<RemoteOpenTarget>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct RemoteOpenTarget {
    pub kind: String,
    pub host: String,
    pub username: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct HostResources {
    #[serde(default, alias = "cpuUtilization")]
    pub cpu_utilization: Option<f64>,
    #[serde(default, alias = "cpuCount")]
    pub cpu_count: u64,
    #[serde(default, alias = "availableMemoryBytes")]
    pub available_memory_bytes: u64,
    #[serde(default, alias = "totalMemoryBytes")]
    pub total_memory_bytes: u64,
    #[serde(default, alias = "diskFreeBytes")]
    pub disk_free_bytes: Option<u64>,
    #[serde(default, alias = "diskTotalBytes")]
    pub disk_total_bytes: Option<u64>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Delivery {
    #[default]
    Queue,
    SteerOrStart,
}

impl Delivery {
    pub(crate) fn mode(self) -> &'static str {
        match self {
            Self::Queue => "queue",
            Self::SteerOrStart => "auto",
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunStatus {
    Never,
    Queued,
    Running,
    Succeeded,
    Failed,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScheduleKind {
    Interval,
    FixedTime,
    Once,
    Webhook,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Schedule {
    pub kind: ScheduleKind,
    pub every_ms: Option<u64>,
    pub time_of_day: Option<String>,
    pub weekdays: Vec<u8>,
    pub run_at: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Automation {
    pub id: String,
    pub title: String,
    pub schedule: Schedule,
    pub enabled: bool,
    pub runtime_mode: String,
    pub next_run_ms: Option<u64>,
    pub last_run: RunStatus,
    pub blocked_by_policy: Option<String>,
    #[serde(default)]
    pub delivery: Option<Delivery>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pace {
    Ahead,
    On,
    Under,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq)]
pub struct UsageWindow {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub used_percent: f64,
    #[serde(default)]
    pub duration_mins: Option<u64>,
    #[serde(default)]
    pub window_end_ms: Option<u64>,
    pub label: String,
    pub remaining_percent: i64,
    pub resets_at_ms: Option<u64>,
    pub pace: Option<Pace>,
    pub window_left_percent: Option<i64>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq)]
pub struct UsageLimits {
    pub notice: Option<String>,
    #[serde(default)]
    pub needs_access: bool,
    pub windows: Vec<UsageWindow>,
}

pub(crate) fn local_servers(list: &Value, thread: &str) -> Vec<LocalServer> {
    list["servers"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|s| s["terminal"]["threadId"] == thread || s["agent"]["threadId"] == thread)
        .filter_map(|s| {
            Some(LocalServer {
                host: s["host"].as_str()?.to_owned(),
                port: u16::try_from(s["port"].as_u64()?).ok()?,
                url: s["url"].as_str()?.to_owned(),
                process: s["processName"].as_str().map(str::to_owned),
                pid: s["pid"].as_u64().and_then(|pid| u32::try_from(pid).ok()),
                terminal: !s["terminal"].is_null(),
            })
        })
        .collect()
}

pub(crate) fn automations(list: &Value, thread: &str) -> Vec<Automation> {
    bound(list, thread).filter_map(routine).collect()
}

pub(crate) fn bound<'a>(list: &'a Value, thread: &'a str) -> impl Iterator<Item = &'a Value> {
    list["tasks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(move |t| t["threadId"] == thread)
}

async fn task_list(client: &Client) -> Result<Value, String> {
    let list = client.first("scheduledTasks.subscribe").await?;
    list.ok_or("T3 sent no routines".to_owned())
}

async fn delete_routine(client: &Client, id: &str) -> Result<(), String> {
    let deleted = client.call("scheduledTasks.delete", json!({"id": id}));
    deleted.await.map(|_| ())
}

pub(crate) async fn remove_sent(
    client: &Client,
    thread: &str,
    sent: &[Value],
) -> Result<(), String> {
    let list = task_list(client).await?;
    for routine in bound(&list, thread).map(crate::agents::routine_copy) {
        if sent.contains(&routine) {
            delete_routine(client, routine["id"].as_str().unwrap_or_default()).await?;
        } else {
            eprintln!(
                "meta: the routine {} of the moved thread {thread} was changed after it was sent \
                 and stays on this host",
                routine["title"]
            );
        }
    }
    Ok(())
}

fn continues(task: &Value) -> bool {
    matches!(task["threadMode"].as_str(), None | Some("continue"))
}

pub(crate) fn routine(t: &Value) -> Option<Automation> {
    let schedule = &t["schedule"];
    Some(Automation {
        id: t["id"].as_str()?.to_owned(),
        title: t["title"].as_str()?.to_owned(),
        runtime_mode: t["runtimeMode"].as_str().unwrap_or_default().to_owned(),
        schedule: Schedule {
            kind: match schedule["type"].as_str()? {
                "interval" => ScheduleKind::Interval,
                "fixed_time" => ScheduleKind::FixedTime,
                "once" => ScheduleKind::Once,
                "webhook" => ScheduleKind::Webhook,
                _ => return None,
            },
            every_ms: schedule["everyMs"].as_u64(),
            time_of_day: schedule["timeOfDay"].as_str().map(str::to_owned),
            weekdays: schedule["weekdays"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|day| u8::try_from(day.as_u64()?).ok())
                .collect(),
            run_at: schedule["runAt"].as_str().map(str::to_owned),
        },
        enabled: t["enabled"].as_bool().unwrap_or_default(),
        next_run_ms: millis(&t["nextRunAt"]),
        last_run: match t["lastRunStatus"].as_str() {
            Some("succeeded") if t["lastRunQueued"] == true => RunStatus::Queued,
            Some("succeeded") if t["lastRunInProgress"] == true => RunStatus::Running,
            Some("running") => RunStatus::Running,
            Some("succeeded") => RunStatus::Succeeded,
            Some("failed") => RunStatus::Failed,
            _ => RunStatus::Never,
        },
        blocked_by_policy: t["blockedByPolicy"].as_str().map(str::to_owned),
        delivery: continues(t).then(|| match t["sendMode"].as_str() {
            Some("auto") => Delivery::SteerOrStart,
            _ => Delivery::Queue,
        }),
    })
}

pub(crate) fn usage_limits(config: &Value, instance: &str, now_ms: u64) -> Option<UsageLimits> {
    let provider = config["providers"]
        .as_array()?
        .iter()
        .find(|p| p["instanceId"] == instance)?;
    let limits = &provider["usageLimits"];
    (!limits.is_null()).then(|| limits_of(limits, now_ms))
}

pub(crate) fn limits_of(limits: &Value, now_ms: u64) -> UsageLimits {
    let windows = limits["windows"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|window| usage_window(window, now_ms))
        .collect();
    UsageLimits {
        notice: notice(limits),
        needs_access: limits["needsUsageAccess"] == true,
        windows,
    }
}

fn notice(limits: &Value) -> Option<String> {
    if limits["needsUsageAccess"] == true {
        return Some("Allow usage access to show this agent's limits.".to_owned());
    }
    let unavailable = &limits["unavailable"];
    let message = unavailable["message"].as_str();
    match unavailable["reason"].as_str() {
        Some("unsupported") => Some(
            message
                .unwrap_or("This account has no subscription limits.")
                .to_owned(),
        ),
        Some("probeFailed") => Some(message.unwrap_or("Could not read limits.").to_owned()),
        _ => limits["windows"]
            .as_array()
            .is_none_or(Vec::is_empty)
            .then(|| "No limits reported.".to_owned()),
    }
}

fn usage_window(window: &Value, now_ms: u64) -> Option<UsageWindow> {
    let used = window["usedPercent"].as_f64()?.clamp(0.0, 100.0);
    let resets_at = millis(&window["resetsAt"]);
    let left = window["windowDurationMins"]
        .as_u64()
        .filter(|m| *m > 0)
        .zip(resets_at)
        .map(|(minutes, at)| {
            (at.saturating_sub(now_ms) as f64 / (minutes as f64 * 60_000.0)).min(1.0)
        });
    Some(UsageWindow {
        id: window["id"].as_str().unwrap_or_default().to_owned(),
        kind: window["kind"].as_str().unwrap_or_default().to_owned(),
        used_percent: used,
        duration_mins: window["windowDurationMins"].as_u64(),
        window_end_ms: resets_at,
        label: window["label"].as_str()?.to_owned(),
        remaining_percent: (100.0 - used).round() as i64,
        resets_at_ms: resets_at.filter(|at| *at > now_ms),
        pace: left.map(|left| pace(used - (1.0 - left) * 100.0)),
        window_left_percent: left.map(|left| (left * 100.0).round() as i64),
    })
}

fn pace(gap: f64) -> Pace {
    if gap > 5.0 {
        Pace::Ahead
    } else if gap < -5.0 {
        Pace::Under
    } else {
        Pace::On
    }
}

pub(crate) fn schedule_json(schedule: &Schedule) -> Value {
    match schedule.kind {
        ScheduleKind::Interval => json!({"type": "interval", "everyMs": schedule.every_ms}),
        ScheduleKind::FixedTime if schedule.weekdays.is_empty() => {
            json!({"type": "fixed_time", "timeOfDay": schedule.time_of_day})
        }
        ScheduleKind::FixedTime => json!({
            "type": "fixed_time",
            "timeOfDay": schedule.time_of_day,
            "weekdays": schedule.weekdays,
        }),
        ScheduleKind::Once => json!({"type": "once", "runAt": schedule.run_at}),
        ScheduleKind::Webhook => json!({"type": "webhook"}),
    }
}

impl Thread {
    pub async fn servers(&self) -> Result<Watch<Vec<LocalServer>>, String> {
        let thread = self.id.clone();
        let stream = self
            .client
            .stream("subscribeDiscoveredLocalServers", json!({}))
            .await?;
        Watch::follow(stream, move |list| Some(local_servers(list, &thread))).await
    }

    pub async fn automations(&self) -> Result<Watch<Vec<Automation>>, String> {
        let thread = self.id.clone();
        let stream = self
            .client
            .stream("scheduledTasks.subscribe", json!({}))
            .await?;
        Watch::follow(stream, move |list| Some(automations(list, &thread))).await
    }

    pub(crate) async fn add_routine(
        &self,
        agent: &crate::agents::Agent,
        routine: &crate::agents::NewRoutine,
    ) -> Result<Value, String> {
        let mut task = json!({
            "title": routine.title,
            "prompt": routine.prompt,
            "enabled": true,
            "schedule": schedule_json(&routine.schedule),
            "projectId": self.state().projection.thread["projectId"],
            "threadId": self.id,
            "threadMode": "continue",
            "sendMode": routine.delivery.mode(),
            "workspaceStrategy": {"type": "root"},
            "modelSelection": agent.model.to_t3(),
            "runtimeMode": agent.permissions.mode(),
            "interactionMode": "default",
        });
        if let Some(id) = &routine.id {
            task["id"] = json!(id);
        }
        let answer = self.client.call("scheduledTasks.upsert", task).await?;
        Ok(answer["task"].clone())
    }

    pub(crate) async fn set_delivery(&self, id: &str, delivery: Delivery) -> Result<(), String> {
        let list = self.task_list().await?;
        let task = bound(&list, &self.id)
            .find(|task| task["id"] == id)
            .ok_or("This thread no longer has that automation.")?;
        if !continues(task) {
            return Err("Only an automation that continues this thread has a delivery.".to_owned());
        }
        let mut saved = crate::agents::routine_copy(task);
        for key in ["threadId", "projectId", "threadMode", "creationSource"] {
            if let Some(value) = task.get(key) {
                saved[key] = value.clone();
            }
        }
        saved["sendMode"] = json!(delivery.mode());
        saved["requireExisting"] = json!(true);
        self.store_routine(&saved).await.map(|_| ())
    }

    pub(crate) async fn remove_routine(&self, id: &str) -> Result<(), String> {
        delete_routine(&self.client, id).await
    }

    pub(crate) async fn routine_tasks(&self) -> Result<Vec<Value>, String> {
        Ok(bound(&self.task_list().await?, &self.id)
            .map(crate::agents::routine_copy)
            .collect())
    }

    async fn task_list(&self) -> Result<Value, String> {
        task_list(&self.client).await
    }

    pub(crate) async fn save_routine(&self, copy: &Value, existing: bool) -> Result<Value, String> {
        let mut task = self.bind_routine(copy);
        if existing {
            task["requireExisting"] = json!(true);
        }
        let saved = self.store_routine(&task).await?;
        Ok(crate::agents::routine_copy(&saved))
    }

    pub(crate) fn bind_routine(&self, copy: &Value) -> Value {
        let mut task = copy.clone();
        task["threadId"] = json!(self.id);
        task["projectId"] = self.state().projection.thread["projectId"].clone();
        task["threadMode"] = json!("continue");
        task
    }

    pub(crate) async fn store_routine(&self, task: &Value) -> Result<Value, String> {
        let answer = self
            .client
            .call("scheduledTasks.upsert", task.clone())
            .await?;
        Ok(answer["task"].clone())
    }

    pub(crate) async fn rebind_routines(&self, to: &Thread) -> Result<(), String> {
        for task in self.routine_tasks().await? {
            to.save_routine(&task, true).await?;
        }
        Ok(())
    }

    pub(crate) async fn retune_routines(
        &self,
        model: &crate::ModelChoice,
        permissions: crate::Permissions,
    ) -> Result<(), String> {
        for mut task in self.routine_tasks().await? {
            task["modelSelection"] = model.to_t3();
            task["runtimeMode"] = json!(permissions.mode());
            self.save_routine(&task, true).await?;
        }
        Ok(())
    }

    pub async fn html_render_page(&self, attachment: &str, title: &str) -> Result<String, String> {
        let clean = crate::util::collapse(
            &title.replace(|c: char| "\\/:*?\"<>|".contains(c) || c.is_control(), " "),
        );
        let name: String = clean.chars().take(120).collect();
        let name = name.trim();
        let page = self
            .client
            .asset(
                "page",
                json!({"_tag": "attachment", "attachmentId": attachment,
            "fileName": format!("{}.html", if name.is_empty() { "Page" } else { name }),
            "mimeType": "text/html", "disposition": "inline"}),
            )
            .await?;
        if !page.mime_type.starts_with("text/html") {
            return Err(format!("T3 sent {} instead of a page", page.mime_type));
        }
        if page.bytes.len() > PAGE_MAX {
            return Err("The page is larger than 25 MiB.".to_owned());
        }
        Ok(String::from_utf8_lossy(&page.bytes).into_owned())
    }

    pub async fn file_shell(&self) -> Result<FileShell, String> {
        let config = self.client.call("server.getConfig", json!({})).await?;
        Ok(FileShell {
            folder: self.folder(),
            reveal: (config["shellRevealInFileManager"] == true)
                .then(|| config["shellRevealInFileManagerKind"].as_str())
                .flatten()
                .map(str::to_owned),
            remote_targets: config["remoteOpenTargets"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|target| {
                    let kind = target["kind"].as_str()?;
                    let host = target["host"].as_str().filter(|host| plain(host, "-."))?;
                    let username = target["username"].as_str().filter(|name| !name.is_empty());
                    if username.is_some_and(|name| !plain(name, "-._")) {
                        return None;
                    }
                    matches!(kind, "tailscale" | "mdns").then(|| RemoteOpenTarget {
                        kind: kind.to_owned(),
                        host: host.to_owned(),
                        username: username.map(str::to_owned),
                    })
                })
                .collect(),
        })
    }

    pub async fn open_path(&self, path: &str, editor: &str, reveal: bool) -> Result<(), String> {
        let relative = std::path::Path::new(path);
        if path.is_empty()
            || !relative
                .components()
                .all(|part| matches!(part, std::path::Component::Normal(_)))
        {
            return Err(format!("{path} is not a path inside this thread's folder"));
        }
        let target = std::path::Path::new(&self.folder()).join(relative);
        let mut payload = json!({"cwd": target.to_string_lossy(), "editor": editor});
        if reveal {
            payload["reveal"] = json!(true);
        }
        self.client
            .call("shell.openInEditor", payload)
            .await
            .map(|_| ())
    }

    pub async fn usage_limits(&self) -> Result<Option<UsageLimits>, String> {
        let config = self.client.call("server.getConfig", json!({})).await?;
        let instance = self
            .thread_text("/modelSelection/instanceId")
            .unwrap_or_default();
        Ok(usage_limits(&config, &instance, now_ms()))
    }

    pub async fn source_limits(&self) -> Result<Vec<ProviderLimits>, String> {
        let config = self.client.call("server.getConfig", json!({})).await?;
        let now = now_ms();
        let sources = limit_sources::limits(&self.client, &config, now).await;
        if sources.is_empty() {
            return Ok(sources);
        }
        let mut limits = host_limits(&config, now);
        limits.extend(sources);
        Ok(limits)
    }
}
