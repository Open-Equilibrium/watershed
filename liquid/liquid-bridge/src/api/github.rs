use crate::api::git::BridgeReadProblem;
use crate::api::session::{AgentHost, run};
use crate::mirror::Mirror;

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeGitHubRepository {
    pub name_with_owner: String,
    pub url: String,
    pub ssh_url: String,
    pub renamed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeGitHubRepositoryLookup {
    pub repository: Option<BridgeGitHubRepository>,
    pub reason: Option<BridgeReadProblem>,
    pub detail: Option<String>,
}

impl AgentHost {
    pub fn github_status(&self) -> Result<BridgeGitHubStatus, String> {
        run(self.host.github_status()).map(Mirror::mirror)
    }

    pub fn lookup_github_repository(
        &self,
        repository: String,
    ) -> Result<BridgeGitHubRepositoryLookup, String> {
        run(self.host.lookup_repository(&repository)).map(Mirror::mirror)
    }
}
