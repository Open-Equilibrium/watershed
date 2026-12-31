use serde_json::{Value, json};

use super::Thread;
use crate::api::ThreadCall;
use crate::host::scheduled_tasks::Allowed;
use crate::host::usage::{ProviderLimits, host_limits};
use crate::host::{limit_sources, scheduled_tasks};
use crate::shown::{ShownName, ShownText};
use crate::store::now_ms;
use crate::t3::answer::{answers, each, optional, text};
use crate::t3::config::provider_of;
use crate::t3::{Client, Watch, millis};

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct LocalServer {
    pub host: ShownName,
    pub port: u16,
    pub url: String,
    pub process: Option<ShownName>,
    pub pid: Option<u32>,
    pub terminal: bool,
}

const PAGE_MAX: usize = 25 * 1024 * 1024;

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

answers! {
    strict
    #[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Default)]
    #[serde(default)]
    pub struct HostResources {
        pub cpu_utilization: Option<f64> = "cpuUtilization",
        pub cpu_count: u64 = "cpuCount",
        pub available_memory_bytes: u64 = "availableMemoryBytes",
        pub total_memory_bytes: u64 = "totalMemoryBytes",
        pub disk_free_bytes: Option<u64> = "diskFreeBytes",
        pub disk_total_bytes: Option<u64> = "diskTotalBytes",
    }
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
    pub created_at: String,
    pub title: String,
    pub schedule: Schedule,
    pub enabled: bool,
    pub runtime_mode: String,
    pub next_run_ms: Option<u64>,
    pub last_run: RunStatus,
    pub last_run_ms: Option<u64>,
    pub blocked_by_policy: Option<String>,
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
    pub id: String,
    pub kind: String,
    pub used_percent: f64,
    pub duration_mins: Option<u64>,
    pub window_end_ms: Option<u64>,
    pub label: ShownName,
    pub remaining_percent: i64,
    pub resets_at_ms: Option<u64>,
    pub pace: Option<Pace>,
    pub window_left_percent: Option<i64>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq)]
pub struct UsageLimits {
    pub notice: Option<ShownText>,
    pub needs_access: bool,
    pub windows: Vec<UsageWindow>,
}

pub(crate) fn local_servers(list: &Value, thread: &str) -> Vec<LocalServer> {
    each(&list["servers"])
        .filter(|s| s["terminal"]["threadId"] == thread || s["agent"]["threadId"] == thread)
        .filter_map(|s| {
            Some(LocalServer {
                host: optional(&s["host"])?,
                port: u16::try_from(s["port"].as_u64()?).ok()?,
                url: optional(&s["url"])?,
                process: optional(&s["processName"]),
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
    each(&list["tasks"]).filter(move |t| t["threadId"] == thread)
}

async fn task_list(client: &Client) -> Result<Value, String> {
    let list = client.first("scheduledTasks.subscribe").await?;
    list.ok_or("T3 sent no Automations".to_owned())
}

pub(crate) async fn checked_task_list(client: &Client) -> Result<Value, String> {
    let list = task_list(client).await?;
    scheduled_tasks::tasks(&list)?;
    Ok(list)
}

async fn delete_routine(client: &Client, id: &str) -> Result<(), String> {
    client
        .tell("scheduledTasks.delete", json!({"id": id}))
        .await
}

fn continues(task: &Value) -> bool {
    matches!(task["threadMode"].as_str(), None | Some("continue"))
}

pub(crate) fn routine(t: &Value) -> Option<Automation> {
    let schedule = &t["schedule"];
    Some(Automation {
        id: optional(&t["id"])?,
        created_at: text(&t["createdAt"]),
        title: optional(&t["title"])?,
        runtime_mode: text(&t["runtimeMode"]),
        schedule: Schedule {
            kind: match schedule["type"].as_str()? {
                "interval" => ScheduleKind::Interval,
                "fixed_time" => ScheduleKind::FixedTime,
                "once" => ScheduleKind::Once,
                "webhook" => ScheduleKind::Webhook,
                _ => return None,
            },
            every_ms: schedule["everyMs"].as_u64(),
            time_of_day: optional(&schedule["timeOfDay"]),
            weekdays: each(&schedule["weekdays"])
                .filter_map(|day| u8::try_from(day.as_u64()?).ok())
                .collect(),
            run_at: optional(&schedule["runAt"]),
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
        last_run_ms: millis(&t["lastRunAt"]),
        blocked_by_policy: optional(&t["blockedByPolicy"]),
        delivery: continues(t).then(|| match t["sendMode"].as_str() {
            Some("auto") => Delivery::SteerOrStart,
            _ => Delivery::Queue,
        }),
    })
}

pub(crate) fn usage_limits(config: &Value, instance: &str, now_ms: u64) -> Option<UsageLimits> {
    let limits = &provider_of(config, instance)?["usageLimits"];
    (!limits.is_null()).then(|| limits_of(limits, now_ms))
}

pub(crate) fn limits_of(limits: &Value, now_ms: u64) -> UsageLimits {
    let windows = each(&limits["windows"])
        .filter_map(|window| usage_window(window, now_ms))
        .collect();
    UsageLimits {
        notice: notice(limits),
        needs_access: limits["needsUsageAccess"] == true,
        windows,
    }
}

fn notice(limits: &Value) -> Option<ShownText> {
    if limits["needsUsageAccess"] == true {
        return Some("Allow usage access to show this agent's limits.".into());
    }
    let unavailable = &limits["unavailable"];
    let message = unavailable["message"].as_str();
    match unavailable["reason"].as_str() {
        Some("unsupported") => Some(
            message
                .unwrap_or("This account has no subscription limits.")
                .into(),
        ),
        Some("probeFailed") => Some(message.unwrap_or("Could not read limits.").into()),
        _ => limits["windows"]
            .as_array()
            .is_none_or(Vec::is_empty)
            .then(|| "No limits reported.".into()),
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
        id: text(&window["id"]),
        kind: text(&window["kind"]),
        used_percent: used,
        duration_mins: window["windowDurationMins"].as_u64(),
        window_end_ms: resets_at,
        label: optional(&window["label"])?,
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
        Watch::follow(stream, move |list| {
            scheduled_tasks::tasks(list).ok()?;
            Some(automations(list, &thread))
        })
        .await
    }

    pub(crate) fn new_routine(
        &self,
        agent: &crate::agents::Agent,
        routine: &crate::agents::NewRoutine,
    ) -> Value {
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
        task
    }

    pub(crate) async fn change_automation(
        &self,
        call: &ThreadCall,
        allowed: Allowed<'_>,
    ) -> Result<Value, String> {
        use ThreadCall::{SetAutomationDelivery, SetAutomationEnabled};
        let (SetAutomationEnabled { id, created_at, .. }
        | SetAutomationDelivery { id, created_at, .. }) = call
        else {
            return Err("This call changes no automation.".into());
        };
        let list = self.task_list().await?;
        let task = scheduled_tasks::created(&list, (id, created_at), &json!(self.id), allowed)?;
        match call {
            SetAutomationDelivery { delivery, .. } => self.set_delivery(task, *delivery).await?,
            SetAutomationEnabled { enabled, .. } => {
                scheduled_tasks::set_enabled(&self.client, task, *enabled).await?;
            }
            _ => {}
        }
        Ok(Value::Null)
    }

    pub(crate) async fn set_delivery(
        &self,
        task: &Value,
        delivery: Delivery,
    ) -> Result<(), String> {
        if !continues(task) {
            return Err("Only an automation that continues this thread has a delivery.".to_owned());
        }
        let mut saved = crate::agents::routine_copy(task);
        for key in ["threadId", "projectId", "threadMode"] {
            if let Some(value) = task.get(key) {
                saved[key] = value.clone();
            }
        }
        saved["sendMode"] = json!(delivery.mode());
        saved["requireExisting"] = json!(true);
        let identity =
            crate::agents::routine_identity(task).ok_or(scheduled_tasks::TASK_CHANGED)?;
        scheduled_tasks::unreplaced(&self.store_routine(&saved).await?, identity)
    }

    pub(crate) async fn remove_routine(&self, id: &str) -> Result<(), String> {
        delete_routine(&self.client, id).await
    }

    pub(crate) async fn task_list(&self) -> Result<Value, String> {
        checked_task_list(&self.client).await
    }

    pub(crate) async fn save_routine(
        &self,
        seen: &Value,
        from: &str,
        change: impl FnOnce(Value) -> Result<Option<Value>, String>,
    ) -> Result<(), String> {
        let identity =
            crate::agents::routine_identity(seen).ok_or(scheduled_tasks::TASK_CHANGED)?;
        let list = self.task_list().await?;
        let live = scheduled_tasks::created(&list, identity, &json!(from), &|_| Ok(()))?;
        let Some(copy) = change(crate::agents::remembered_routine(live))? else {
            return Ok(());
        };
        let saved = self.store_routine(&self.bind_existing(&copy, live)).await?;
        scheduled_tasks::unreplaced(&saved, identity)
    }

    pub(crate) fn bind_existing(&self, copy: &Value, live: &Value) -> Value {
        let mut task = self.bind_routine(copy);
        if !live["threadMode"].is_null() {
            task["threadMode"] = live["threadMode"].clone();
        }
        task["requireExisting"] = json!(true);
        task
    }

    pub(crate) fn bind_recreated(&self, copy: &Value) -> Value {
        let mut task = self.bind_routine(copy);
        if copy["threadMode"] == "fresh_session" {
            task["threadMode"] = copy["threadMode"].clone();
        }
        task
    }

    pub(crate) fn bind_routine(&self, copy: &Value) -> Value {
        let mut task = copy.clone();
        if let Some(fields) = task.as_object_mut() {
            fields.remove("createdAt");
        }
        task["threadId"] = json!(self.id);
        task["projectId"] = self.state().projection.thread["projectId"].clone();
        task["threadMode"] = json!("continue");
        task
    }

    pub(crate) async fn store_routine(&self, task: &Value) -> Result<Value, String> {
        let answer = self.ask("scheduledTasks.upsert", task.clone()).await?;
        Ok(answer["task"].clone())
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
        let config = self.client.config().await?;
        Ok(FileShell {
            folder: self.folder(),
            reveal: (config["shellRevealInFileManager"] == true)
                .then(|| config["shellRevealInFileManagerKind"].as_str())
                .flatten()
                .map(str::to_owned),
            remote_targets: each(&config["remoteOpenTargets"])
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
        self.client.tell("shell.openInEditor", payload).await
    }

    pub async fn open_in_editor(&self, editor: &str) -> Result<(), String> {
        let wanted = json!({"editor": editor});
        self.in_folder("shell.openInEditor", wanted).await.map(drop)
    }

    pub async fn usage_limits(&self) -> Result<Option<UsageLimits>, String> {
        let config = self.client.config().await?;
        let instance = self
            .thread_text("/modelSelection/instanceId")
            .unwrap_or_default();
        Ok(usage_limits(&config, &instance, now_ms()))
    }

    pub async fn source_limits(&self) -> Result<Vec<ProviderLimits>, String> {
        let config = self.client.config().await?;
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
