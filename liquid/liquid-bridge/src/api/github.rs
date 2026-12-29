use crate::api::session::{AgentHost, run};
use crate::mirror::Mirror;
use meta_harness_core::GitHubRepositoryLookup;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeGitHubState {
    SignedIn,
    SignedOut,
    CliMissing,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeGitHubStatus {
    pub state: BridgeGitHubState,
    pub login: Option<String>,
}

impl AgentHost {
    pub fn github_status(&self) -> Result<BridgeGitHubStatus, String> {
        run(self.host.github_status()).map(Mirror::mirror)
    }

    pub fn lookup_github_repository(
        &self,
        repository: String,
    ) -> Result<GitHubRepositoryLookup, String> {
        run(self.host.lookup_repository(&repository)).map(Mirror::mirror)
    }
}
