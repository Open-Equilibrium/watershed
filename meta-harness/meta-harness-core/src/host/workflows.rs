use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Host;
use crate::git::text;
use crate::t3::Client;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct WorkflowRunSummary {
    pub run_id: String,
    pub workflow: String,
    pub title: String,
    pub status: String,
    pub detail: Option<String>,
    pub started: String,
    pub updated: String,
    pub ended: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct WorkflowStepEntry {
    pub name: String,
    pub kind: String,
    pub status: String,
    pub attempts: u32,
    pub detail: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct WorkflowRunDetail {
    pub run: WorkflowRunSummary,
    pub steps: Vec<WorkflowStepEntry>,
}

impl Host {
    pub async fn workflow_runs(&self) -> Result<Vec<WorkflowRunSummary>, String> {
        runs(&self.client).await
    }

    pub async fn workflow_run(&self, run_id: &str) -> Result<WorkflowRunDetail, String> {
        run(&self.client, run_id).await
    }
}

fn optional(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

fn run_of(value: &Value) -> WorkflowRunSummary {
    WorkflowRunSummary {
        run_id: text(&value["runId"]),
        workflow: text(&value["workflow"]),
        title: text(&value["title"]),
        status: text(&value["status"]),
        detail: optional(&value["detail"]),
        started: text(&value["startedAt"]),
        updated: text(&value["updatedAt"]),
        ended: optional(&value["endedAt"]),
    }
}

fn step_of(value: &Value) -> WorkflowStepEntry {
    WorkflowStepEntry {
        name: text(&value["name"]),
        kind: text(&value["kind"]),
        status: text(&value["status"]),
        attempts: u32::try_from(value["attempts"].as_u64().unwrap_or_default()).unwrap_or(u32::MAX),
        detail: optional(&value["detail"]),
    }
}

pub(crate) async fn runs(client: &Client) -> Result<Vec<WorkflowRunSummary>, String> {
    let snapshot = client.first("workflows.subscribe").await?;
    Ok(snapshot
        .iter()
        .flat_map(|snapshot| snapshot["runs"].as_array().into_iter().flatten())
        .map(run_of)
        .collect())
}

pub(crate) async fn run(client: &Client, run_id: &str) -> Result<WorkflowRunDetail, String> {
    let detail = client
        .call("workflows.get", json!({"runId": run_id}))
        .await?;
    Ok(WorkflowRunDetail {
        run: run_of(&detail["run"]),
        steps: detail["steps"]
            .as_array()
            .into_iter()
            .flatten()
            .map(step_of)
            .collect(),
    })
}
