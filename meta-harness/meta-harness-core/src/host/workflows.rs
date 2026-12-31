use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Host;
use crate::t3::Client;
use crate::t3::answer::{Answer, answers, each, optional, text};
use crate::{ShownName, ShownText};

answers! {
    #[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
    pub struct WorkflowRunSummary {
        pub run_id: String = "runId",
        pub workflow: ShownName,
        pub title: ShownText,
        pub status: ShownName,
        pub detail: Option<ShownText>,
        pub started: ShownName = "startedAt",
        pub updated: ShownName = "updatedAt",
        pub ended: Option<ShownName> = "endedAt",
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
        pub value: String = "value" required,
        pub description: Option<String>,
        pub require_reason: bool = "requireReason",
    }

    #[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
    pub struct WorkflowQuestion {
        pub run_id: String = "runId",
        pub name: String,
        pub title: String => title_of,
        pub choices: Vec<WorkflowChoice> = "request.choices",
        pub asked: String = "askedAt",
    }

    #[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
    pub struct WorkflowInbox of "workflows.subscribe" {
        pub runs: Vec<WorkflowRunSummary>,
        pub questions: Vec<WorkflowQuestion>,
    }

    #[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
    pub struct WorkflowRunDetail {
        pub run: WorkflowRunSummary,
        pub steps: Vec<WorkflowStepEntry>,
        pub questions: Vec<WorkflowQuestion>,
        pub resumes_at: Option<String> = "run.resumesAt",
        pub retired: bool = "run.retired",
    }

    #[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
    pub struct WorkflowProblem {
        pub message: ShownText,
        pub line: Option<u32> = "line" => |line| line.as_u64()?.try_into().ok(),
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
}

fn title_of(question: &Value) -> String {
    optional(&question["request"]["title"]).unwrap_or_else(|| text(&question["name"]))
}

impl Host {
    pub async fn watch_workflows(&self) -> Result<crate::Watch<WorkflowInbox>, String> {
        let stream = self.client.stream("workflows.subscribe", json!({})).await?;
        crate::Watch::follow(stream, |list| Some(WorkflowInbox::of(list))).await
    }

    pub async fn answer_workflow(
        &self,
        run_id: &str,
        name: &str,
        choice: &str,
        reason: Option<&str>,
    ) -> Result<(), String> {
        let mut payload = json!({"runId": run_id, "name": name, "choice": choice});
        if let Some(reason) = reason.map(str::trim).filter(|r| !r.is_empty()) {
            payload["reason"] = json!(reason);
        }
        self.ask("workflows.answer", payload).await.map(drop)
    }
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
