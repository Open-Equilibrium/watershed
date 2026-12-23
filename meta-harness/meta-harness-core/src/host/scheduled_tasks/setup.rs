use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::webhook::{SignatureEdit, WebhookFilter};
use crate::host::{Host, each, text};
use crate::{Delivery, ModelChoice, Permissions, Schedule};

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
        model: ModelChoice::from_t3(&task["modelSelection"])?,
        permissions: Permissions::from_mode(task["runtimeMode"].as_str()?)?,
    })
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct NewTask {
    #[serde(default)]
    pub id: Option<String>,
    pub title: String,
    pub prompt: String,
    pub schedule: Schedule,
    #[serde(default)]
    pub delivery: Delivery,
    #[serde(default)]
    pub filters: Vec<WebhookFilter>,
    #[serde(default)]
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

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct TaskProject {
    pub id: String,
    pub root: String,
    pub title: String,
    #[serde(default)]
    pub switched_off: Vec<String>,
}

pub(crate) fn projects(shell: &Value, settings: &Value) -> Vec<TaskProject> {
    each(&shell["snapshot"]["projects"])
        .filter(|project| project["deletedAt"].is_null() && project["archivedAt"].is_null())
        .filter_map(|project| {
            let id = project["id"].as_str()?;
            let providers = &settings["projectSettingsOverrides"][id]["providerInstances"];
            Some(TaskProject {
                id: id.to_owned(),
                root: text(&project["workspaceRoot"]),
                title: text(&project["title"]),
                switched_off: providers
                    .as_object()
                    .into_iter()
                    .flatten()
                    .filter(|(_, provider)| provider["enabled"] == false)
                    .map(|(instance, _)| instance.clone())
                    .collect(),
            })
        })
        .collect()
}

impl Host {
    pub async fn task_projects(&self) -> Result<Vec<TaskProject>, String> {
        let shell = self
            .client
            .first("orchestration.subscribeShell")
            .await?
            .ok_or("T3 sent no projects")?;
        Ok(projects(&shell, &self.config().await?["settings"]))
    }
}
