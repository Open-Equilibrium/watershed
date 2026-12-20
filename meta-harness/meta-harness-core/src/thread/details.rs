use serde_json::{Value, json};

use super::Thread;
use crate::store::now_ms;
use crate::t3::{Watch, millis};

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
    pub cpu_utilization: Option<f64>,
    pub cpu_count: u64,
    pub available_memory_bytes: u64,
    pub total_memory_bytes: u64,
    pub disk_free_bytes: Option<u64>,
    pub disk_total_bytes: Option<u64>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunStatus {
    Never,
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
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pace {
    Ahead,
    On,
    Under,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct UsageWindow {
    pub label: String,
    pub remaining_percent: i64,
    pub resets_at_ms: Option<u64>,
    pub pace: Option<Pace>,
    pub window_left_percent: Option<i64>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct UsageLimits {
    pub notice: Option<String>,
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

fn bound<'a>(list: &'a Value, thread: &'a str) -> impl Iterator<Item = &'a Value> {
    list["tasks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(move |t| t["threadId"] == thread)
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
            Some("running") => RunStatus::Running,
            Some("succeeded") => RunStatus::Succeeded,
            Some("failed") => RunStatus::Failed,
            _ => RunStatus::Never,
        },
        blocked_by_policy: t["blockedByPolicy"].as_str().map(str::to_owned),
    })
}

pub(crate) fn usage_limits(config: &Value, instance: &str, now_ms: u64) -> Option<UsageLimits> {
    let provider = config["providers"]
        .as_array()?
        .iter()
        .find(|p| p["instanceId"] == instance)?;
    let limits = &provider["usageLimits"];
    if limits.is_null() {
        return None;
    }
    let windows = limits["windows"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|window| usage_window(window, now_ms))
        .collect();
    Some(UsageLimits {
        notice: notice(limits),
        windows,
    })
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
    Some(UsageWindow {
        label: window["label"].as_str()?.to_owned(),
        remaining_percent: (100.0 - used).round() as i64,
        resets_at_ms: resets_at.filter(|at| *at > now_ms),
        pace: pace(window, used, resets_at, now_ms),
        window_left_percent: window_left(window, resets_at, now_ms),
    })
}

fn window_left(window: &Value, resets_at: Option<u64>, now_ms: u64) -> Option<i64> {
    let minutes = window["windowDurationMins"].as_u64().filter(|m| *m > 0)?;
    let left = resets_at?.saturating_sub(now_ms) as f64 / (minutes as f64 * 60_000.0);
    Some((left.clamp(0.0, 1.0) * 100.0).round() as i64)
}

fn pace(window: &Value, used: f64, resets_at: Option<u64>, now_ms: u64) -> Option<Pace> {
    let minutes = window["windowDurationMins"].as_u64().filter(|m| *m > 0)?;
    let length = minutes as f64 * 60_000.0;
    let resets_at = resets_at? as f64;
    let elapsed = ((length - (resets_at - now_ms as f64)) / length).clamp(0.0, 1.0);
    let gap = used - elapsed * 100.0;
    Some(if gap > 5.0 {
        Pace::Ahead
    } else if gap < -5.0 {
        Pace::Under
    } else {
        Pace::On
    })
}

fn schedule_json(schedule: &Schedule) -> Value {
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

    pub async fn stop_server(&self, pid: u32, port: u16) -> Result<(), String> {
        self.client
            .call("preview.stopLocalServer", json!({"pid": pid, "port": port}))
            .await
            .map(|_| ())
    }

    pub async fn automations(&self) -> Result<Watch<Vec<Automation>>, String> {
        let thread = self.id.clone();
        let stream = self
            .client
            .stream("scheduledTasks.subscribe", json!({}))
            .await?;
        Watch::follow(stream, move |list| Some(automations(list, &thread))).await
    }

    pub async fn set_automation_enabled(&self, id: &str, enabled: bool) -> Result<(), String> {
        self.client
            .call(
                "scheduledTasks.setEnabled",
                json!({"id": id, "enabled": enabled}),
            )
            .await
            .map(|_| ())
    }

    pub async fn run_automation_now(&self, id: &str) -> Result<(), String> {
        self.client
            .call("scheduledTasks.runNow", json!({"id": id}))
            .await
            .map(|_| ())
    }

    pub(crate) async fn add_routine(
        &self,
        agent: &crate::agents::Agent,
        routine: &crate::agents::NewRoutine,
    ) -> Result<crate::agents::AddedRoutine, String> {
        let project = self.state().projection.thread["projectId"].clone();
        let answer = self
            .client
            .call(
                "scheduledTasks.upsert",
                json!({
                    "title": routine.title,
                    "prompt": routine.prompt,
                    "enabled": true,
                    "schedule": schedule_json(&routine.schedule),
                    "projectId": project,
                    "threadId": self.id,
                    "threadMode": "continue",
                    "workspaceStrategy": {"type": "root"},
                    "modelSelection": agent.model.to_t3(),
                    "runtimeMode": agent.permissions.mode(),
                    "interactionMode": "default",
                }),
            )
            .await?;
        let task = &answer["task"];
        Ok(crate::agents::AddedRoutine {
            id: task["id"]
                .as_str()
                .ok_or("T3 saved the routine without an id")?
                .to_owned(),
            webhook: task["webhook"]["url"]
                .as_str()
                .or_else(|| task["webhook"]["path"].as_str())
                .map(str::to_owned),
        })
    }

    pub(crate) async fn remove_routine(&self, id: &str) -> Result<(), String> {
        self.client
            .call("scheduledTasks.delete", json!({"id": id}))
            .await
            .map(|_| ())
    }

    pub(crate) async fn routine_tasks(&self) -> Result<Vec<Value>, String> {
        let list = self
            .client
            .first("scheduledTasks.subscribe")
            .await?
            .ok_or("T3 sent no routines")?;
        Ok(bound(&list, &self.id)
            .map(crate::agents::routine_copy)
            .collect())
    }

    pub(crate) async fn save_routine(&self, copy: &Value, existing: bool) -> Result<Value, String> {
        let mut task = copy.clone();
        task["threadId"] = json!(self.id);
        task["projectId"] = self.state().projection.thread["projectId"].clone();
        task["threadMode"] = json!("continue");
        if existing {
            task["requireExisting"] = json!(true);
        }
        let answer = self.client.call("scheduledTasks.upsert", task).await?;
        Ok(crate::agents::routine_copy(&answer["task"]))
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

    pub async fn editors(&self) -> Result<Vec<String>, String> {
        Ok(editor_ids(
            &self.client.call("server.getConfig", json!({})).await?,
        ))
    }

    pub async fn open_in_editor(&self, editor: &str) -> Result<(), String> {
        self.client
            .call(
                "shell.openInEditor",
                json!({"cwd": self.folder(), "editor": editor}),
            )
            .await
            .map(|_| ())
    }

    pub async fn html_render_page(&self, attachment: &str, title: &str) -> Result<String, String> {
        let name: String = title
            .chars()
            .map(|c| {
                if "\\/:*?\"<>|".contains(c) || c.is_control() {
                    ' '
                } else {
                    c
                }
            })
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(120)
            .collect();
        let name = name.trim();
        let created = self
            .client
            .call(
                "assets.createUrl",
                json!({"resource": {"_tag": "attachment", "attachmentId": attachment,
                    "fileName": format!("{}.html", if name.is_empty() { "Page" } else { name }),
                    "mimeType": "text/html", "disposition": "inline"}}),
            )
            .await?;
        let url = created["relativeUrl"]
            .as_str()
            .ok_or("T3 gave no address for the page")?;
        let page = self.client.get(url).await?;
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

    pub async fn host_resources(&self) -> Result<HostResources, String> {
        let value = self
            .client
            .call("server.getHostResources", json!({}))
            .await?;
        Ok(HostResources {
            cpu_utilization: value["cpuUtilization"].as_f64(),
            cpu_count: value["cpuCount"].as_u64().unwrap_or_default(),
            available_memory_bytes: value["availableMemoryBytes"].as_u64().unwrap_or_default(),
            total_memory_bytes: value["totalMemoryBytes"].as_u64().unwrap_or_default(),
            disk_free_bytes: value["diskFreeBytes"].as_u64(),
            disk_total_bytes: value["diskTotalBytes"].as_u64(),
        })
    }

    pub async fn usage_limits(&self) -> Result<Option<UsageLimits>, String> {
        let config = self.client.call("server.getConfig", json!({})).await?;
        let instance = self.state().projection.thread["modelSelection"]["instanceId"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        Ok(usage_limits(&config, &instance, now_ms()))
    }
}
