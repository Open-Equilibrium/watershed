use serde_json::{Value, json};

use super::Thread;
use crate::t3::{Projection, millis};

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct WorktreeSetup {
    pub phase: SetupPhase,
    pub started_ms: Option<u64>,
    pub ended_ms: Option<u64>,
    pub branch: Option<String>,
    pub base: Option<String>,
    pub worktree: Option<String>,
    pub script: Option<SetupScript>,
    pub stages: Vec<SetupStage>,
    pub error: Option<String>,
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
    pub name: String,
    pub command: String,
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
    pub detail: Option<String>,
    pub tail: Vec<String>,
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
    let told: Vec<(&Value, Option<u64>)> = projection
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
        .map(|run| millis(&run["requestedAt"]));
    let sent: Vec<Option<u64>> = told.iter().map(|(_, at)| *at).chain(queued).collect();
    if sent.len() > 1 {
        sent.into_iter().flatten().max()
    } else {
        None
    }
}

impl Thread {
    pub async fn cancel_setup(&self) -> Result<bool, String> {
        let reply = self
            .client
            .call("worktreeSetup.cancel", json!({"threadId": self.id}))
            .await?;
        Ok(reply["cancelled"] == true)
    }
}
