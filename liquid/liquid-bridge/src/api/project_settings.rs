use super::session::{AgentHost, run};
use crate::mirror::Mirror;
use meta_harness_core::{ProjectFileStatus, ProjectScriptConfig};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeProjectFile {
    pub status: ProjectFileStatus,
    pub actions: Vec<ProjectScriptConfig>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeProjectSettings {
    pub actions: Vec<ProjectScriptConfig>,
    pub auto_pull: bool,
    pub file: BridgeProjectFile,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BridgeProjectSettingsPatch {
    pub actions: Option<Vec<ProjectScriptConfig>>,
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
