use crate::api::session::{AgentHost, run};
use crate::frb_generated::StreamSink;
use crate::mirror::Mirror;
use crate::stream::{attach_results, connected, follow_list};
use meta_harness_core::{WorkflowProblem, WorkflowRunSummary, WorkflowStepEntry, WorkflowWrite};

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
    pub runs: Vec<WorkflowRunSummary>,
    pub questions: Vec<BridgeWorkflowQuestion>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeWorkflowDetail {
    pub run: WorkflowRunSummary,
    pub steps: Vec<WorkflowStepEntry>,
    pub questions: Vec<BridgeWorkflowQuestion>,
    pub resumes_at: Option<String>,
    pub retired: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeWorkflowFile {
    pub name: String,
    pub shown_name: String,
    pub source: String,
    pub workflows: Vec<String>,
    pub problems: Vec<WorkflowProblem>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeWorkflowDefinitions {
    pub directory: String,
    pub single: bool,
    pub files: Vec<BridgeWorkflowFile>,
    pub problems: Vec<WorkflowProblem>,
}

impl AgentHost {
    pub fn workflows(
        &self,
        reading: i64,
        sink: StreamSink<BridgeWorkflowInbox>,
    ) -> Result<(), String> {
        attach_results(sink, |mut deliver| {
            let host = self.host.clone();
            let show = move |inbox: Result<_, _>| deliver(inbox.map(Mirror::mirror));
            self.workflows.start(reading, async move {
                let open = || host.watch_workflows();
                follow_list(connected(open).await, open, show).await
            });
            Ok(())
        })
    }

    pub fn workflows_stop(&self, reading: i64) {
        self.workflows.stop(reading);
    }

    forward! { host;
        workflow_run(run_id: String) -> BridgeWorkflowDetail = (&run_id) => Mirror::mirror;
        answer_workflow(run_id: String, name: String, choice: String, reason: Option<String>) -> ()
            = (&run_id, &name, &choice, reason.as_deref());
        resume_workflow(run_id: String) -> () = (&run_id);
        cancel_workflow(run_id: String) -> () = (&run_id);
        workflow_definitions() -> BridgeWorkflowDefinitions = () => Mirror::mirror;
        save_workflow_definition(name: String, source: String) -> WorkflowWrite = (&name, &source);
        delete_workflow_definition(name: String) -> WorkflowWrite = (&name);
    }
}
