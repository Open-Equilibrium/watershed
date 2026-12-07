use meta_harness_core::{
    WorkflowRunDetail, WorkflowRunSummary, WorkflowStepEntry, visible, visible_name,
};

use crate::api::session::{AgentHost, run};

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
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeWorkflowDetail {
    pub run: BridgeWorkflowRun,
    pub steps: Vec<BridgeWorkflowStep>,
}

impl AgentHost {
    pub fn workflow_runs(&self) -> Result<Vec<BridgeWorkflowRun>, String> {
        Ok(run(self.host.workflow_runs())?
            .into_iter()
            .map(run_summary)
            .collect())
    }

    pub fn workflow_run(&self, run_id: String) -> Result<BridgeWorkflowDetail, String> {
        let detail: WorkflowRunDetail = run(self.host.workflow_run(&run_id))?;
        Ok(BridgeWorkflowDetail {
            run: run_summary(detail.run),
            steps: detail.steps.into_iter().map(step_entry).collect(),
        })
    }
}

pub(crate) fn run_summary(run: WorkflowRunSummary) -> BridgeWorkflowRun {
    BridgeWorkflowRun {
        run_id: visible_name(&run.run_id),
        workflow: visible_name(&run.workflow),
        title: visible(&run.title),
        status: visible_name(&run.status),
        detail: run.detail.as_deref().map(visible),
        started: visible_name(&run.started),
        updated: visible_name(&run.updated),
        ended: run.ended.as_deref().map(visible_name),
    }
}

pub(crate) fn step_entry(step: WorkflowStepEntry) -> BridgeWorkflowStep {
    BridgeWorkflowStep {
        name: visible(&step.name),
        kind: visible_name(&step.kind),
        status: visible_name(&step.status),
        attempts: i64::from(step.attempts),
        detail: step.detail.as_deref().map(visible),
    }
}
