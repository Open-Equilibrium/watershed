//! A project's own T3 settings on Liquid's Projects page: its actions, automatic pull and the
//! `t3.json` its checkout declares (ADR-0350).

use meta_harness_core::{
    ProjectFileStatus, ProjectScriptConfig, ProjectSettings, ProjectSettingsPatch,
};

use super::session::{AgentHost, run};

/// One of a project's actions, as T3 saves it; an empty `id` is a new action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeProjectAction {
    pub id: String,
    pub name: String,
    pub command: String,
    pub icon: String,
    pub run_on_worktree_create: bool,
    /// The agent waits for the action to finish before it starts.
    pub wait_for_setup: bool,
    pub run_on_settle: bool,
    pub stop_on_settle: bool,
    pub preview_url: Option<String>,
    pub auto_open_preview: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeProjectFileStatus {
    Missing,
    Invalid,
    Valid,
}

/// The actions a checkout's `t3.json` declares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeProjectFile {
    pub status: BridgeProjectFileStatus,
    pub actions: Vec<BridgeProjectAction>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeProjectSettings {
    pub actions: Vec<BridgeProjectAction>,
    pub auto_pull: bool,
    pub file: BridgeProjectFile,
}

/// The settings to change; an unset field keeps T3's value.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BridgeProjectSettingsPatch {
    pub actions: Option<Vec<BridgeProjectAction>>,
    pub auto_pull: Option<bool>,
}

impl From<ProjectScriptConfig> for BridgeProjectAction {
    fn from(action: ProjectScriptConfig) -> Self {
        Self {
            id: action.id,
            name: action.name,
            command: action.command,
            icon: action.icon,
            run_on_worktree_create: action.run_on_worktree_create,
            wait_for_setup: action.wait_for_setup,
            run_on_settle: action.run_on_settle,
            stop_on_settle: action.stop_on_settle,
            preview_url: action.preview_url,
            auto_open_preview: action.auto_open_preview,
        }
    }
}

impl From<BridgeProjectAction> for ProjectScriptConfig {
    fn from(action: BridgeProjectAction) -> Self {
        Self {
            id: action.id,
            name: action.name,
            command: action.command,
            icon: action.icon,
            run_on_worktree_create: action.run_on_worktree_create,
            wait_for_setup: action.wait_for_setup,
            run_on_settle: action.run_on_settle,
            stop_on_settle: action.stop_on_settle,
            preview_url: action.preview_url,
            auto_open_preview: action.auto_open_preview,
        }
    }
}

impl From<ProjectSettings> for BridgeProjectSettings {
    fn from(settings: ProjectSettings) -> Self {
        Self {
            actions: settings.scripts.into_iter().map(Into::into).collect(),
            auto_pull: settings.auto_pull,
            file: BridgeProjectFile {
                status: match settings.file.status {
                    ProjectFileStatus::Missing => BridgeProjectFileStatus::Missing,
                    ProjectFileStatus::Invalid => BridgeProjectFileStatus::Invalid,
                    ProjectFileStatus::Valid => BridgeProjectFileStatus::Valid,
                },
                actions: settings.file.scripts.into_iter().map(Into::into).collect(),
            },
        }
    }
}

impl From<BridgeProjectSettingsPatch> for ProjectSettingsPatch {
    fn from(patch: BridgeProjectSettingsPatch) -> Self {
        Self {
            scripts: patch
                .actions
                .map(|actions| actions.into_iter().map(Into::into).collect()),
            auto_pull: patch.auto_pull,
        }
    }
}

impl AgentHost {
    pub fn project_settings(&self, root: String) -> Result<BridgeProjectSettings, String> {
        Ok(run(self.host.project_settings(&root))?.into())
    }

    pub fn update_project_settings(
        &self,
        root: String,
        patch: BridgeProjectSettingsPatch,
    ) -> Result<(), String> {
        run(self.host.update_project_settings(&root, &patch.into()))
    }
}
