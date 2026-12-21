use super::session::{AgentHost, run};
use crate::mirror::Mirror;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeProjectAction {
    pub id: String,
    pub name: String,
    pub command: String,
    pub icon: String,
    pub run_on_worktree_create: bool,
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

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BridgeProjectSettingsPatch {
    pub actions: Option<Vec<BridgeProjectAction>>,
    pub auto_pull: Option<bool>,
}

impl AgentHost {
    pub fn project_settings(&self, root: String) -> Result<BridgeProjectSettings, String> {
        run(self.host.project_settings(&root)).map(Mirror::mirror)
    }

    pub fn update_project_settings(
        &self,
        root: String,
        patch: BridgeProjectSettingsPatch,
    ) -> Result<(), String> {
        run(self.host.update_project_settings(&root, &patch.mirror()))
    }
}
