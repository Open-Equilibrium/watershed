use meta_harness_core::{
    WorkflowChoice, WorkflowDefinitions, WorkflowFile, WorkflowProblem, WorkflowQuestion,
    WorkflowRunDetail, WorkflowRunSummary, WorkflowStepEntry, WorkflowWrite, visible, visible_name,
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
        let inbox = run(self.host.workflow_runs())?;
        Ok(BridgeWorkflowInbox {
            runs: inbox.runs.into_iter().map(run_summary).collect(),
            questions: inbox.questions.into_iter().map(question_of).collect(),
        })
    }

    pub fn workflow_run(&self, run_id: String) -> Result<BridgeWorkflowDetail, String> {
        let detail: WorkflowRunDetail = run(self.host.workflow_run(&run_id))?;
        Ok(BridgeWorkflowDetail {
            run: run_summary(detail.run),
            steps: detail.steps.into_iter().map(step_entry).collect(),
            questions: detail.questions.into_iter().map(question_of).collect(),
            resumes_at: detail.resumes_at.as_deref().map(visible_name),
            retired: detail.retired,
        })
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
        Ok(definitions_of(run(self.host.workflow_definitions())?))
    }

    pub fn save_workflow_definition(
        &self,
        name: String,
        source: String,
    ) -> Result<BridgeWorkflowWrite, String> {
        Ok(write_of(run(self
            .host
            .save_workflow_definition(&name, &source))?))
    }

    pub fn delete_workflow_definition(&self, name: String) -> Result<BridgeWorkflowWrite, String> {
        Ok(write_of(run(self.host.delete_workflow_definition(&name))?))
    }
}

pub(crate) fn run_summary(run: WorkflowRunSummary) -> BridgeWorkflowRun {
    BridgeWorkflowRun {
        run_id: run.run_id,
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
        ahead: step.ahead,
    }
}

pub(crate) fn question_of(question: WorkflowQuestion) -> BridgeWorkflowQuestion {
    BridgeWorkflowQuestion {
        title: visible(&question.title),
        choices: question.choices.into_iter().map(choice_of).collect(),
        asked: visible_name(&question.asked),
        run_id: question.run_id,
        name: question.name,
    }
}

fn choice_of(choice: WorkflowChoice) -> BridgeWorkflowChoice {
    BridgeWorkflowChoice {
        shown: visible_name(&choice.value),
        description: choice.description.as_deref().map(visible),
        require_reason: choice.require_reason,
        value: choice.value,
    }
}

fn problem_of(problem: WorkflowProblem) -> BridgeWorkflowProblem {
    BridgeWorkflowProblem {
        message: visible(&problem.message),
        line: problem.line,
    }
}

fn write_of(write: WorkflowWrite) -> BridgeWorkflowWrite {
    BridgeWorkflowWrite {
        changed: write.changed,
        problems: write.problems.into_iter().map(problem_of).collect(),
    }
}

fn file_of(file: WorkflowFile) -> BridgeWorkflowFile {
    BridgeWorkflowFile {
        shown_name: visible_name(&file.name),
        workflows: file
            .workflows
            .iter()
            .map(|name| visible_name(name))
            .collect(),
        problems: file.problems.into_iter().map(problem_of).collect(),
        name: file.name,
        source: file.source,
    }
}

pub(crate) fn definitions_of(definitions: WorkflowDefinitions) -> BridgeWorkflowDefinitions {
    BridgeWorkflowDefinitions {
        directory: visible_name(&definitions.directory),
        single: definitions.single,
        files: definitions.files.into_iter().map(file_of).collect(),
        problems: definitions.problems.into_iter().map(problem_of).collect(),
    }
}
