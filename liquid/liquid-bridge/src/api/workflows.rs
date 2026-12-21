use crate::api::session::{AgentHost, run};
use crate::mirror::Mirror;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeWorkflowRun {
    pub run_id: String,
    pub workflow: String,
    pub title: String,
    pub status: String,
    pub detail: Option<String>,
    pub started: String,
    pub updated: String,
    pub ended: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeWorkflowStep {
    pub name: String,
    pub kind: String,
    pub status: String,
    pub attempts: i64,
    pub detail: Option<String>,
    pub ahead: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeWorkflowChoice {
    pub value: String,
    pub shown: String,
    pub description: Option<String>,
    pub require_reason: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeWorkflowQuestion {
    pub run_id: String,
    pub name: String,
    pub title: String,
    pub choices: Vec<BridgeWorkflowChoice>,
    pub asked: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeWorkflowInbox {
    pub runs: Vec<BridgeWorkflowRun>,
    pub questions: Vec<BridgeWorkflowQuestion>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeWorkflowDetail {
    pub run: BridgeWorkflowRun,
    pub steps: Vec<BridgeWorkflowStep>,
    pub questions: Vec<BridgeWorkflowQuestion>,
    pub resumes_at: Option<String>,
    pub retired: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeWorkflowProblem {
    pub message: String,
    pub line: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeWorkflowWrite {
    pub changed: bool,
    pub problems: Vec<BridgeWorkflowProblem>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeWorkflowFile {
    pub name: String,
    pub shown_name: String,
    pub source: String,
    pub workflows: Vec<String>,
    pub problems: Vec<BridgeWorkflowProblem>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeWorkflowDefinitions {
    pub directory: String,
    pub single: bool,
    pub files: Vec<BridgeWorkflowFile>,
    pub problems: Vec<BridgeWorkflowProblem>,
}

impl AgentHost {
    pub fn workflow_runs(&self) -> Result<BridgeWorkflowInbox, String> {
        run(self.host.workflow_runs()).map(Mirror::mirror)
    }

    pub fn workflow_run(&self, run_id: String) -> Result<BridgeWorkflowDetail, String> {
        run(self.host.workflow_run(&run_id)).map(Mirror::mirror)
    }

    pub fn answer_workflow(
        &self,
        run_id: String,
        name: String,
        choice: String,
        reason: Option<String>,
    ) -> Result<(), String> {
        run(self
            .host
            .answer_workflow(&run_id, &name, &choice, reason.as_deref()))
    }

    pub fn resume_workflow(&self, run_id: String) -> Result<(), String> {
        run(self.host.resume_workflow(&run_id))
    }

    pub fn cancel_workflow(&self, run_id: String) -> Result<(), String> {
        run(self.host.cancel_workflow(&run_id))
    }

    pub fn workflow_definitions(&self) -> Result<BridgeWorkflowDefinitions, String> {
        run(self.host.workflow_definitions()).map(Mirror::mirror)
    }

    pub fn save_workflow_definition(
        &self,
        name: String,
        source: String,
    ) -> Result<BridgeWorkflowWrite, String> {
        run(self.host.save_workflow_definition(&name, &source)).map(Mirror::mirror)
    }

    pub fn delete_workflow_definition(&self, name: String) -> Result<BridgeWorkflowWrite, String> {
        run(self.host.delete_workflow_definition(&name)).map(Mirror::mirror)
    }
}
