use std::collections::HashSet;

use serde_json::{Value, json};

use super::Thread;
use super::notices::{self, Around, CompactFirst, PromptSuggestion, ThreadFailure};
use super::setup::WorktreeSetup;
use super::tool_use::unwrapped;
use crate::event::ItemId;
use crate::t3::{Projection, millis};

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq, Eq)]
#[serde(default)]
pub struct ThreadActivity {
    pub phase: Option<RunPhase>,
    pub background: Vec<BackgroundTask>,
    pub limit: Option<LimitPause>,
    pub suggestion: Option<PromptSuggestion>,
    pub compact_first: Option<CompactFirst>,
    pub setup: Option<WorktreeSetup>,
    pub failure: Option<ThreadFailure>,
    pub revision: u64,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunPhase {
    PreparingWorktree,
    Compacting,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackgroundKind {
    Subagent,
    Command,
    Monitor,
    Task,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct BackgroundTask {
    pub id: String,
    pub kind: BackgroundKind,
    pub label: Option<String>,
    pub progress: Option<String>,
    pub thread: Option<String>,
    pub awaited: bool,
    pub needs_you: bool,
    pub started_ms: Option<u64>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct LimitPause {
    pub reset_ms: Option<u64>,
    pub schedulable: bool,
    pub resumes_ms: Option<u64>,
    pub snoozed: bool,
    pub items: Vec<ItemId>,
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn is(value: &Value, any: &[&str]) -> bool {
    value.as_str().is_some_and(|text| any.contains(&text))
}

fn text(value: &Value) -> Option<String> {
    value
        .as_str()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

fn in_progress(item: &Value) -> bool {
    is(&item["status"], &["pending", "running", "waiting"])
}

fn live(run: &Value) -> bool {
    is(
        &run["status"],
        &["queued", "preparing", "starting", "running"],
    )
}

const READ_FIELDS: [&str; 19] = [
    "type",
    "status",
    "runId",
    "nodeId",
    "startedAt",
    "idleCompaction",
    "failure",
    "nativeItemRef",
    "input",
    "origin",
    "subagentId",
    "monitor",
    "title",
    "prompt",
    "toolName",
    "childThreadId",
    "providerThreadId",
    "completedAt",
    "afterTokenCount",
];

const PROMPT_FIELDS: [&str; 2] = ["text", "attachments"];

pub(super) fn may_change(before: Option<&Value>, item: &Value) -> bool {
    before.is_none_or(|before| {
        let differs = |field: &&str| before[*field] != item[*field];
        before["progress"] != item["progress"]
            || READ_FIELDS.iter().any(|field| differs(field))
            || item["type"] == "user_message" && PROMPT_FIELDS.iter().any(|field| differs(field))
    })
}

pub(super) fn activity(
    projection: &Projection,
    around: &Around,
    id_of: impl FnMut(&Value) -> ItemId,
) -> ThreadActivity {
    let limited = limited_run(projection);
    ThreadActivity {
        phase: phase(projection),
        background: background(projection, limited.map(|(run, _)| run)),
        limit: limited.map(|(run, failure)| pause(projection, run, failure, id_of)),
        suggestion: around.suggestion(projection),
        compact_first: around.compact_first(projection),
        setup: around.setup(projection),
        failure: match limited {
            Some(_) => None,
            None => notices::failure(projection),
        },
        revision: 0,
    }
}

fn phase(projection: &Projection) -> Option<RunPhase> {
    let run = projection
        .runs
        .iter()
        .rfind(|run| is(&run["status"], &["preparing", "starting", "running"]))?;
    if run["status"] == "preparing" {
        return (run["workspacePreparation"]["type"] == "worktree")
            .then_some(RunPhase::PreparingWorktree);
    }
    let mut items = projection
        .turn_items
        .iter()
        .filter(|item| item["runId"] == run["id"]);
    let asked =
        |item: &Value| item["type"] == "user_message" && item["idleCompaction"] == "onReturn";
    let done = |item: &Value| item["type"] == "compaction" && !in_progress(item);
    (items.clone().any(asked) && !items.any(done)).then_some(RunPhase::Compacting)
}

fn latest_run(projection: &Projection) -> Option<&Value> {
    let mut runs: Vec<&Value> = projection.runs.iter().collect();
    runs.sort_by_key(|run| run["ordinal"].as_u64());
    let mut latest = None;
    let mut busy_until = None;
    for run in runs {
        let completed = millis(&run["completedAt"]);
        let withdrawn = run["status"] == "cancelled" && run["startedAt"].is_null();
        let outlived = withdrawn && completed.is_some() && busy_until >= completed;
        if !live(run) && !outlived {
            latest = Some(run);
        }
        if run["status"] != "queued" {
            busy_until = busy_until.max(completed.or(Some(u64::MAX)));
        }
    }
    latest
}

fn limited_run(projection: &Projection) -> Option<(&Value, &Value)> {
    let ended = |run: &Value| millis(&run["completedAt"]).unwrap_or(u64::MAX);
    let run = projection
        .runs
        .iter()
        .filter(|run| run["status"] != "queued")
        .filter(|run| run["status"] != "cancelled" || !run["startedAt"].is_null())
        .max_by_key(|run| (ended(run), run["ordinal"].as_u64()))
        .filter(|run| run["status"] == "failed")?;
    let failure = &root_failure(projection, run)?["failure"];
    let session = session_error(projection);
    let current = session.is_null() || *session == failure["message"];
    (current && failure["class"] == "usage_limit").then_some((run, failure))
}

pub(super) fn root_failure<'a>(projection: &'a Projection, run: &Value) -> Option<&'a Value> {
    projection
        .turn_items
        .iter()
        .filter(|item| {
            item["type"] == "error"
                && item["status"] == "failed"
                && item["runId"] == run["id"]
                && item["nodeId"] == run["rootNodeId"]
        })
        .max_by_key(|item| (millis(&item["updatedAt"]), item["ordinal"].as_u64()))
}

pub(super) fn session_error(projection: &Projection) -> &Value {
    projection
        .provider_sessions
        .iter()
        .rfind(|session| session["providerInstanceId"] == projection.thread["providerInstanceId"])
        .map_or(&Value::Null, |session| &session["lastError"])
}

fn pause(
    projection: &Projection,
    run: &Value,
    failure: &Value,
    mut id_of: impl FnMut(&Value) -> ItemId,
) -> LimitPause {
    let thread = &projection.thread;
    let reset = millis(&failure["resetAt"]);
    let stopped = millis(&run["completedAt"]).or_else(|| millis(&thread["updatedAt"]));
    let schedulable = thread["settledOverride"] != "settled" && reset.is_some() && reset > stopped;
    let recovery = Some(&thread["limitRecovery"])
        .filter(|recovery| recovery["runId"] == run["id"] && millis(&recovery["resetAt"]) == reset);
    let snoozed = millis(&thread["snoozedUntil"]);
    LimitPause {
        reset_ms: reset,
        schedulable,
        resumes_ms: reset
            .filter(|_| {
                schedulable && recovery.is_some_and(|recovery| recovery["autoResume"] == true)
            })
            .map(|reset| snoozed.map_or(reset, |until| until.max(reset))),
        snoozed: reset.is_some()
            && snoozed == reset
            && recovery.is_some_and(|recovery| recovery["snooze"] == true),
        items: projection
            .turn_items
            .iter()
            .filter(|item| item["runId"] == run["id"])
            .filter(|item| {
                item["failure"]["class"] == "usage_limit"
                    || (item["type"] == "system_notice"
                        && item["nativeItemRef"]["nativeId"]
                            .as_str()
                            .is_some_and(|id| id.starts_with("usage-limit:")))
            })
            .map(|item| id_of(&item["id"]))
            .collect(),
    }
}

fn background(projection: &Projection, limited: Option<&Value>) -> Vec<BackgroundTask> {
    let thread = &projection.thread;
    let watched = watched_pull_requests(thread);
    let settled = match limited.or_else(|| latest_run(projection)) {
        None => return watched,
        Some(run) if run["status"] == "rolled_back" => return watched,
        Some(run) => run,
    };
    if !is(
        &settled["status"],
        &["cancelled", "completed", "failed", "interrupted", "waiting"],
    ) {
        return Vec::new();
    }
    let skipped: HashSet<&str> = projection
        .runs
        .iter()
        .filter(|run| live(run) || run["status"] == "rolled_back")
        .filter_map(|run| run["id"].as_str())
        .collect();
    let elsewhere = |item: &Value| {
        item["runId"]
            .as_str()
            .is_some_and(|run| skipped.contains(run))
    };
    let native = |item: &Value| {
        text(&item["nativeItemRef"]["nativeId"])
            .or_else(|| text(&item["id"]))
            .unwrap_or_default()
    };
    let working: Vec<&Value> = projection
        .turn_items
        .iter()
        .filter(|item| {
            in_progress(item)
                && is(
                    &item["type"],
                    &["command_execution", "dynamic_tool", "subagent"],
                )
        })
        .collect();
    let foreground: HashSet<String> = working
        .iter()
        .filter(|item| elsewhere(item))
        .map(|item| native(item))
        .collect();
    let mut tasks: Vec<BackgroundTask> = Vec::new();
    let mut listed = HashSet::new();
    let active = &thread["activeProviderThreadId"];
    let rostered = projection
        .provider_threads
        .iter()
        .filter(|owner| active.is_null() || owner["id"] == *active)
        .flat_map(|owner| list(&owner["pendingBackgroundTasks"]));
    for task in rostered {
        let Some(id) = text(&task["taskId"]) else {
            continue;
        };
        let key = text(&task["nativeItemId"]).unwrap_or_else(|| id.clone());
        if foreground.contains(&id)
            || foreground.contains(&key)
            || tasks.iter().any(|known| known.id == id)
        {
            continue;
        }
        let item = working.iter().rfind(|item| native(item) == key);
        let kind = match task["kind"].as_str() {
            Some("subagent") => BackgroundKind::Subagent,
            Some("command") => BackgroundKind::Command,
            Some("monitor") => BackgroundKind::Monitor,
            _ => BackgroundKind::Task,
        };
        tasks.push(BackgroundTask {
            label: text(&task["description"]).and_then(|label| shown(kind, &label)),
            progress: item.and_then(|item| text(&item["progress"])),
            thread: text(&task["childThreadId"]),
            awaited: awaited(kind) || task["awaited"] == true,
            needs_you: task["needsUserAction"] == true,
            started_ms: item.and_then(|item| millis(&item["startedAt"])),
            id,
            kind,
        });
        listed.insert(key);
    }
    for item in working.iter().filter(|item| !elsewhere(item)) {
        if item["type"] == "dynamic_tool" && item["input"]["persistent"] == true {
            continue;
        }
        let id = if item["origin"] == "app_owned" {
            text(&item["subagentId"]).unwrap_or_else(|| native(item))
        } else {
            native(item)
        };
        if listed.contains(&native(item)) || tasks.iter().any(|known| known.id == id) {
            continue;
        }
        let kind = match item["type"].as_str() {
            Some("subagent") => BackgroundKind::Subagent,
            Some("command_execution") if item["monitor"] == true => BackgroundKind::Monitor,
            Some("command_execution") => BackgroundKind::Command,
            _ => BackgroundKind::Task,
        };
        let named = text(&item["title"]).or_else(|| match kind {
            BackgroundKind::Subagent => text(&item["prompt"]),
            BackgroundKind::Task => text(&item["toolName"]),
            _ => text(&item["input"]),
        });
        tasks.push(BackgroundTask {
            label: named.and_then(|label| shown(kind, &label)),
            progress: text(&item["progress"]),
            thread: text(&item["childThreadId"]),
            awaited: awaited(kind),
            needs_you: false,
            started_ms: millis(&item["startedAt"]),
            id,
            kind,
        });
    }
    tasks.extend(watched);
    let mut children = HashSet::new();
    tasks.retain(|task| {
        task.kind != BackgroundKind::Subagent
            || task
                .thread
                .as_ref()
                .is_none_or(|child| children.insert(child.clone()))
    });
    tasks
}

fn awaited(kind: BackgroundKind) -> bool {
    matches!(kind, BackgroundKind::Subagent | BackgroundKind::Task)
}

fn shown(kind: BackgroundKind, label: &str) -> Option<String> {
    let label = match kind {
        BackgroundKind::Subagent => super::timeline_event::subagent_title(label),
        BackgroundKind::Command | BackgroundKind::Monitor => unwrapped(label).to_owned(),
        BackgroundKind::Task => label.to_owned(),
    };
    (!label.trim().is_empty()).then_some(label)
}

fn watched_pull_requests(thread: &Value) -> Vec<BackgroundTask> {
    list(&thread["pullRequests"])
        .iter()
        .filter(|link| link["watch"].is_object() && link["source"] != "stack-dismissed")
        .map(|link| BackgroundTask {
            id: format!(
                "pull-request-watch:{}/{}#{}",
                link["host"].as_str().unwrap_or_default().to_lowercase(),
                link["repository"]
                    .as_str()
                    .unwrap_or_default()
                    .to_lowercase(),
                link["number"]
            ),
            kind: BackgroundKind::Monitor,
            label: Some(format!("Watching pull request #{}", link["number"])),
            progress: None,
            thread: None,
            awaited: link["watch"]["checksPending"] != false
                || link["watch"]["until"] == "merged"
                || link["snapshot"]["state"] == "merged",
            needs_you: false,
            started_ms: None,
        })
        .collect()
}

impl Thread {
    pub(crate) async fn recover_from_limit(
        &self,
        resume: Option<bool>,
        snooze: Option<bool>,
    ) -> Result<(), String> {
        let mut recovery = {
            let state = self.state();
            let (run, failure) = limited_run(&state.projection)
                .ok_or("This thread is not stopped at a usage limit.")?;
            if failure["resetAt"].is_null() {
                return Err("The reset time is unknown.".to_owned());
            }
            json!({"runId": run["id"], "resetAt": failure["resetAt"]})
        };
        if let Some(resume) = resume {
            recovery["autoResume"] = json!(resume);
        }
        if let Some(snooze) = snooze {
            recovery["snooze"] = json!(snooze);
        }
        self.dispatch(json!({"type": "thread.metadata.update", "limitRecovery": recovery}))
            .await
    }
}
