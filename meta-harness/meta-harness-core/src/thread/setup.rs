use serde_json::{Value, json};

use super::Thread;
use super::record::run_at;
use crate::shown::{ShownLines, ShownName};
use crate::t3::{Projection, millis};

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct WorktreeSetup {
    pub phase: SetupPhase,
    pub started_ms: Option<u64>,
    pub ended_ms: Option<u64>,
    pub branch: Option<ShownName>,
    pub base: Option<ShownName>,
    pub worktree: Option<ShownName>,
    pub script: Option<SetupScript>,
    pub stages: Vec<SetupStage>,
    pub error: Option<ShownLines>,
    pub handed_off: bool,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum SetupPhase {
    Running,
    Done,
    Failed,
    Cancelled,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct SetupScript {
    pub name: ShownName,
    pub command: ShownLines,
    #[serde(alias = "terminalId")]
    pub terminal: String,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct SetupStage {
    pub kind: SetupStageKind,
    pub status: SetupStatus,
    pub started_ms: Option<u64>,
    pub ended_ms: Option<u64>,
    pub percent: Option<u32>,
    pub detail: Option<ShownName>,
    pub tail: Vec<ShownName>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum SetupStageKind {
    CheckProject,
    Fetch,
    Checkout,
    Submodules,
    #[serde(rename = "setup-script")]
    Script,
    Agent,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum SetupStatus {
    Pending,
    Running,
    Done,
    Skipped,
    Warning,
    Failed,
}

const PREPARING: &str = "Preparing workspace";
const FAILED: &str = "workspace_preparation_failed";

pub(super) fn is_setup(item: &Value) -> bool {
    match item["type"].as_str() {
        Some("command_execution") => item["input"] == PREPARING,
        Some("run_interrupt_result") => item["status"] == "cancelled",
        Some("error") => item["status"] == "cancelled" && item["failure"]["code"] == FAILED,
        _ => false,
    }
}

pub(super) fn stopped_setup(item: &Value) -> bool {
    (item["type"] == "error" && item["status"] == "failed" && item["failure"]["code"] == FAILED)
        || (item["type"] == "command_execution"
            && item["status"] == "interrupted"
            && item["input"] == PREPARING)
}

pub(super) fn retryable(projection: &Projection, run: &Value) -> bool {
    let preparation = &run["workspacePreparation"];
    let stopped_by = match run["status"].as_str() {
        Some("failed") if !preparation.is_null() => "error",
        Some("interrupted") if run["startedAt"].is_null() && preparation["type"] == "worktree" => {
            "command_execution"
        }
        _ => return false,
    };
    projection
        .turn_items
        .iter()
        .any(|item| item["runId"] == run["id"] && item["type"] == stopped_by && stopped_setup(item))
}

fn read<T: serde::de::DeserializeOwned>(value: &Value) -> Option<T> {
    T::deserialize(value).ok()
}

fn stage(value: &Value) -> Option<SetupStage> {
    Some(SetupStage {
        kind: read(&value["id"])?,
        status: read(&value["status"])?,
        started_ms: millis(&value["startedAt"]),
        ended_ms: millis(&value["endedAt"]),
        percent: read(&value["percent"]),
        detail: read(&value["detail"]),
        tail: read(&value["tail"]).unwrap_or_default(),
    })
}

#[derive(Default)]
pub(super) struct HeldSetup {
    snapshot: Value,
    released: bool,
}

impl HeldSetup {
    pub fn is_empty(&self) -> bool {
        self.snapshot.is_null()
    }

    pub fn take_in(&mut self, latest: Value) {
        let held = &self.snapshot;
        if latest.is_null() {
            self.released = true;
            if held["phase"] == "running" {
                self.snapshot = Value::Null;
            }
            return;
        }
        let outdated = !self.released
            && !held.is_null()
            && held["attemptId"] == latest["attemptId"]
            && held["sequence"].as_u64() > latest["sequence"].as_u64();
        if !outdated {
            *self = Self {
                snapshot: latest,
                released: false,
            };
        }
    }

    pub fn shown(&self, projection: &Projection) -> Option<WorktreeSetup> {
        let snapshot = &self.snapshot;
        let phase = read(&snapshot["phase"])?;
        let ended_ms = millis(&snapshot["endedAt"]);
        let stages: Vec<SetupStage> = snapshot["stages"]
            .as_array()?
            .iter()
            .filter_map(stage)
            .collect();
        let began = projection
            .runs
            .iter()
            .any(|run| !run["startedAt"].is_null());
        if phase != SetupPhase::Running {
            if followed_up(projection).is_some_and(|at| ended_ms <= Some(at)) {
                return None;
            }
            let failed = |stage: &SetupStage| stage.status == SetupStatus::Failed;
            if phase == SetupPhase::Done && began && !stages.iter().any(failed) {
                return None;
            }
        }
        let started = |stage: &SetupStage| {
            stage.kind == SetupStageKind::Agent && stage.status == SetupStatus::Done
        };
        Some(WorktreeSetup {
            phase,
            started_ms: millis(&snapshot["startedAt"]),
            ended_ms,
            branch: read(&snapshot["branch"]),
            base: read(&snapshot["baseRef"]),
            worktree: read(&snapshot["worktreePath"]),
            script: read(&snapshot["setupScript"]),
            error: read(&snapshot["error"]),
            handed_off: began && stages.iter().any(started),
            stages,
        })
    }
}

fn followed_up(projection: &Projection) -> Option<u64> {
    let told: Vec<_> = projection
        .messages
        .iter()
        .filter(|message| message["role"] == "user")
        .map(|message| (&message["id"], millis(&message["createdAt"])))
        .collect();
    let queued = projection
        .runs
        .iter()
        .filter(|run| run["status"] == "queued")
        .filter(|run| !told.iter().any(|(id, _)| **id == run["userMessageId"]))
        .map(|run| (&run["userMessageId"], millis(&run["requestedAt"])));
    let sent: Vec<_> = told.iter().copied().chain(queued).collect();
    let runs = projection.runs.iter();
    let first = runs.min_by_key(|run| run["ordinal"].as_u64());
    let is_later = |(id, _): &(&Value, _)| first.is_some_and(|run| run["userMessageId"] != **id);
    if sent.len() > 1 || sent.iter().any(is_later) {
        sent.into_iter().filter_map(|(_, at)| at).max()
    } else {
        None
    }
}

impl Thread {
    pub async fn retry_setup(&self, turn: u64) -> Result<(), String> {
        let run = {
            let state = self.state();
            let run = run_at(&state.projection, turn)?;
            retryable(&state.projection, run).then(|| run["id"].clone())
        }
        .ok_or_else(|| format!("Turn {turn} has no setup to retry."))?;
        self.begin(json!({"type": "prepared-run.retry", "runId": run}))
            .await
    }

    pub async fn cancel_setup(&self) -> Result<bool, String> {
        let reply = self
            .client
            .call("worktreeSetup.cancel", json!({"threadId": self.id}))
            .await?;
        Ok(reply["cancelled"] == true)
    }
}
