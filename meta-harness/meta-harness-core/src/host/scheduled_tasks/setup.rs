use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::webhook::{SignatureEdit, WebhookFilter};
use crate::host::Host;
use crate::t3::answer::{Answer, answers, later};
use crate::t3::projects::live_projects;
use crate::{Delivery, ModelChoice, Permissions, Schedule, ShownName};

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TaskDestination {
    NewThread,
    Continue,
    FreshSession,
}

impl TaskDestination {
    pub(super) fn mode(self) -> &'static str {
        match self {
            Self::NewThread => "new_thread",
            Self::Continue => "continue",
            Self::FreshSession => "fresh_session",
        }
    }

    fn of(task: &Value) -> Option<Self> {
        match task["threadMode"].as_str() {
            Some("new_thread") => Some(Self::NewThread),
            Some("continue") => Some(Self::Continue),
            Some("fresh_session") => Some(Self::FreshSession),
            Some(_) => None,
            None if task["threadId"].is_null() => Some(Self::NewThread),
            None => Some(Self::Continue),
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TaskWorkspace {
    Checkout,
    NewWorktree { base: String, from_origin: bool },
    Worktree { path: String },
}

impl TaskWorkspace {
    pub(super) fn to_t3(&self) -> Value {
        match self {
            Self::Checkout => json!({"type": "root"}),
            Self::NewWorktree { base, from_origin } => {
                json!({"type": "worktree", "baseRef": base, "startFromOrigin": from_origin})
            }
            Self::Worktree { path } => json!({"type": "existing_worktree", "worktreePath": path}),
        }
    }

    fn from_t3(strategy: &Value) -> Option<Self> {
        Some(match strategy["type"].as_str()? {
            "root" => Self::Checkout,
            "worktree" => Self::NewWorktree {
                base: strategy["baseRef"].as_str()?.to_owned(),
                from_origin: strategy["startFromOrigin"] == true,
            },
            "existing_worktree" => Self::Worktree {
                path: strategy["worktreePath"].as_str()?.to_owned(),
            },
            _ => return None,
        })
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct TaskSetup {
    pub project: String,
    pub destination: TaskDestination,
    pub workspace: TaskWorkspace,
    pub model: ModelChoice,
    pub permissions: Permissions,
}

pub(super) fn setup(task: &Value) -> Option<TaskSetup> {
    Some(TaskSetup {
        project: task["projectId"].as_str()?.to_owned(),
        destination: TaskDestination::of(task)?,
        workspace: TaskWorkspace::from_t3(&task["workspaceStrategy"])?,
        model: ModelChoice::read(&task["modelSelection"])?,
        permissions: Permissions::from_mode(task["runtimeMode"].as_str()?)?,
    })
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct NewTask {
    pub id: Option<String>,
    pub title: String,
    pub prompt: String,
    pub schedule: Schedule,
    pub delivery: Delivery,
    pub filters: Vec<WebhookFilter>,
    pub signature: Option<SignatureEdit>,
    pub setup: TaskSetup,
}

impl NewTask {
    pub(crate) fn to_t3(&self) -> Value {
        let mut task = json!({
            "title": self.title,
            "prompt": self.prompt,
            "enabled": true,
            "schedule": super::webhook::schedule(&self.schedule, Some(&self.filters)),
            "projectId": self.setup.project,
            "threadId": null,
            "threadMode": self.setup.destination.mode(),
            "sendMode": self.delivery.mode(),
            "workspaceStrategy": self.setup.workspace.to_t3(),
            "modelSelection": self.setup.model.to_t3(),
            "runtimeMode": self.setup.permissions.mode(),
            "interactionMode": "default",
        });
        if let Some(id) = &self.id {
            task["id"] = json!(id);
        }
        if let Some(signature) = &self.signature {
            task["schedule"]["signature"] = signature.to_t3();
        }
        task
    }
}

answers! {
    #[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
    pub struct TaskProject of "orchestration.subscribeShell.snapshot.projects.[]" {
        pub id: String = "id" required,
        pub root: String = "workspaceRoot",
        pub title: ShownName,
        pub switched_off: Vec<String> => later,
    }
}

pub(crate) fn projects(shell: &Value, settings: &Value) -> Vec<TaskProject> {
    live_projects(shell)
        .filter(|project| project["archivedAt"].is_null())
        .filter_map(TaskProject::read)
        .map(|project| {
            let providers = &settings["projectSettingsOverrides"][&project.id]["providerInstances"];
            let switched_off = providers.as_object().into_iter().flatten();
            TaskProject {
                switched_off: switched_off
                    .filter(|(_, provider)| provider["enabled"] == false)
                    .map(|(instance, _)| instance.clone())
                    .collect(),
                ..project
            }
        })
        .collect()
}

impl Host {
    pub async fn task_projects(&self) -> Result<Vec<TaskProject>, String> {
        let shell = crate::host::fresh_shell(&self.client).await?;
        Ok(projects(&shell, &self.config().await?["settings"]))
    }
}
