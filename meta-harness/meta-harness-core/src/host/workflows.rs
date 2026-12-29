use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Host, each};
use crate::git::{optional, shown, text};
use crate::t3::Client;
use crate::{ShownName, ShownText};

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct WorkflowRunSummary {
    pub run_id: String,
    pub workflow: ShownName,
    pub title: ShownText,
    pub status: ShownName,
    pub detail: Option<ShownText>,
    pub started: ShownName,
    pub updated: ShownName,
    pub ended: Option<ShownName>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct WorkflowStepEntry {
    pub name: ShownText,
    pub kind: ShownName,
    pub status: ShownName,
    pub attempts: u32,
    pub detail: Option<ShownText>,
    pub ahead: Option<u32>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct WorkflowChoice {
    pub value: String,
    pub description: Option<String>,
    pub require_reason: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct WorkflowQuestion {
    pub run_id: String,
    pub name: String,
    pub title: String,
    pub choices: Vec<WorkflowChoice>,
    pub asked: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct WorkflowInbox {
    pub runs: Vec<WorkflowRunSummary>,
    pub questions: Vec<WorkflowQuestion>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct WorkflowRunDetail {
    pub run: WorkflowRunSummary,
    pub steps: Vec<WorkflowStepEntry>,
    pub questions: Vec<WorkflowQuestion>,
    pub resumes_at: Option<String>,
    pub retired: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct WorkflowProblem {
    pub message: ShownText,
    pub line: Option<u32>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct WorkflowWrite {
    pub changed: bool,
    pub problems: Vec<WorkflowProblem>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct WorkflowFile {
    pub name: String,
    pub source: String,
    pub workflows: Vec<String>,
    pub problems: Vec<WorkflowProblem>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct WorkflowDefinitions {
    pub directory: String,
    pub single: bool,
    pub files: Vec<WorkflowFile>,
    pub problems: Vec<WorkflowProblem>,
}

impl Host {
    pub async fn workflow_runs(&self) -> Result<WorkflowInbox, String> {
        inbox(&self.client).await
    }

    pub async fn workflow_run(&self, run_id: &str) -> Result<WorkflowRunDetail, String> {
        run(&self.client, run_id).await
    }

    pub async fn answer_workflow(
        &self,
        run_id: &str,
        name: &str,
        choice: &str,
        reason: Option<&str>,
    ) -> Result<(), String> {
        answer(&self.client, run_id, name, choice, reason).await
    }

    pub async fn resume_workflow(&self, run_id: &str) -> Result<(), String> {
        resume(&self.client, run_id).await
    }

    pub async fn cancel_workflow(&self, run_id: &str) -> Result<(), String> {
        cancel(&self.client, run_id).await
    }

    pub async fn workflow_definitions(&self) -> Result<WorkflowDefinitions, String> {
        definitions(&self.client).await
    }

    pub async fn save_workflow_definition(
        &self,
        name: &str,
        source: &str,
    ) -> Result<WorkflowWrite, String> {
        save_definition(&self.client, name, source).await
    }

    pub async fn delete_workflow_definition(&self, name: &str) -> Result<WorkflowWrite, String> {
        delete_definition(&self.client, name).await
    }
}

fn run_of(value: &Value) -> WorkflowRunSummary {
    WorkflowRunSummary {
        run_id: text(&value["runId"]),
        workflow: shown(&value["workflow"]),
        title: shown(&value["title"]),
        status: shown(&value["status"]),
        detail: optional(&value["detail"]),
        started: shown(&value["startedAt"]),
        updated: shown(&value["updatedAt"]),
        ended: optional(&value["endedAt"]),
    }
}

fn step_of(value: &Value) -> WorkflowStepEntry {
    WorkflowStepEntry {
        name: shown(&value["name"]),
        kind: shown(&value["kind"]),
        status: shown(&value["status"]),
        attempts: u32::try_from(value["attempts"].as_u64().unwrap_or_default()).unwrap_or(u32::MAX),
        detail: optional(&value["detail"]),
        ahead: value["ahead"]
            .as_u64()
            .map(|n| u32::try_from(n).unwrap_or(u32::MAX)),
    }
}

fn question_of(value: &Value) -> WorkflowQuestion {
    let request = &value["request"];
    WorkflowQuestion {
        run_id: text(&value["runId"]),
        name: text(&value["name"]),
        title: request["title"]
            .as_str()
            .map_or_else(|| text(&value["name"]), str::to_owned),
        choices: each(&request["choices"])
            .filter_map(|choice| {
                Some(WorkflowChoice {
                    value: choice["value"].as_str()?.to_owned(),
                    description: optional(&choice["description"]),
                    require_reason: choice["requireReason"] == true,
                })
            })
            .collect(),
        asked: text(&value["askedAt"]),
    }
}

fn questions_of(value: &Value) -> Vec<WorkflowQuestion> {
    each(value).map(question_of).collect()
}

fn problems_of(value: &Value) -> Vec<WorkflowProblem> {
    each(value)
        .map(|problem| WorkflowProblem {
            message: shown(&problem["message"]),
            line: problem["line"].as_u64().and_then(|n| u32::try_from(n).ok()),
        })
        .collect()
}

pub(crate) async fn inbox(client: &Client) -> Result<WorkflowInbox, String> {
    let snapshot = client
        .first("workflows.subscribe")
        .await?
        .ok_or("T3 sent no workflows.")?;
    Ok(WorkflowInbox {
        runs: each(&snapshot["runs"]).map(run_of).collect(),
        questions: questions_of(&snapshot["questions"]),
    })
}

pub(crate) async fn answer(
    client: &Client,
    run_id: &str,
    name: &str,
    choice: &str,
    reason: Option<&str>,
) -> Result<(), String> {
    let mut payload = json!({"runId": run_id, "name": name, "choice": choice});
    if let Some(reason) = reason.map(str::trim).filter(|r| !r.is_empty()) {
        payload["reason"] = json!(reason);
    }
    client.call("workflows.answer", payload).await.map(|_| ())
}

pub(crate) async fn threads(
    client: &Client,
    run_id: &str,
) -> Result<BTreeMap<String, String>, String> {
    let (mut threads, mut run) = (BTreeMap::new(), Some(run_id.to_owned()));
    while let Some(id) = run {
        let detail = client.call("workflows.get", json!({"runId": id})).await?;
        let steps = each(&detail["steps"]).map(|step| (step, step));
        let asked = each(&detail["questions"]).map(|question| (question, &question["thread"]));
        for (named, at) in asked.chain(steps) {
            if at["environmentId"].is_null()
                && let Some(thread) = at["threadId"].as_str()
            {
                threads.insert(thread.to_owned(), text(&named["name"]));
            }
        }
        run = optional(&detail["run"]["parentRunId"]);
    }
    Ok(threads)
}

pub(crate) async fn resume(client: &Client, run_id: &str) -> Result<(), String> {
    client
        .call("workflows.resume", json!({"runId": run_id}))
        .await
        .map(|_| ())
}

pub(crate) async fn cancel(client: &Client, run_id: &str) -> Result<(), String> {
    client
        .call("workflows.cancel", json!({"runId": run_id}))
        .await
        .map(|_| ())
}

pub(crate) async fn definitions(client: &Client) -> Result<WorkflowDefinitions, String> {
    let read = client.call("workflows.getDefinition", json!({})).await?;
    Ok(WorkflowDefinitions {
        directory: text(&read["directory"]),
        single: read["single"] == true,
        files: each(&read["files"])
            .map(|file| WorkflowFile {
                name: text(&file["name"]),
                source: text(&file["source"]),
                workflows: each(&file["workflows"])
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect(),
                problems: problems_of(&file["problems"]),
            })
            .collect(),
        problems: problems_of(&read["problems"]),
    })
}

fn write_of(value: &Value) -> WorkflowWrite {
    WorkflowWrite {
        changed: value["changed"] == true,
        problems: problems_of(&value["problems"]),
    }
}

pub(crate) async fn save_definition(
    client: &Client,
    name: &str,
    source: &str,
) -> Result<WorkflowWrite, String> {
    let saved = client
        .call(
            "workflows.saveDefinition",
            json!({"name": name, "source": source}),
        )
        .await?;
    Ok(write_of(&saved))
}

pub(crate) async fn delete_definition(
    client: &Client,
    name: &str,
) -> Result<WorkflowWrite, String> {
    let deleted = client
        .call("workflows.deleteDefinition", json!({"name": name}))
        .await?;
    Ok(write_of(&deleted))
}

pub(crate) async fn run(client: &Client, run_id: &str) -> Result<WorkflowRunDetail, String> {
    let detail = client
        .call("workflows.get", json!({"runId": run_id}))
        .await?;
    Ok(WorkflowRunDetail {
        run: run_of(&detail["run"]),
        steps: each(&detail["steps"]).map(step_of).collect(),
        questions: questions_of(&detail["questions"]),
        resumes_at: optional(&detail["run"]["resumesAt"]),
        retired: detail["run"]["retired"] == true,
    })
}
