use meta_harness_core::{GitHubRepositoryLookup, GitHubStatus, visible, visible_name};

use crate::api::git::{BridgeReadProblem, read_problem};
use crate::api::session::{AgentHost, run};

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
        Ok(github_status(run(self.host.github_status())?))
    }

    pub fn lookup_github_repository(
        &self,
        repository: String,
    ) -> Result<BridgeGitHubRepositoryLookup, String> {
        Ok(repository_lookup(run(self
            .host
            .lookup_repository(&repository))?))
    }
}

pub(crate) fn github_status(status: GitHubStatus) -> BridgeGitHubStatus {
    let (state, login) = match status {
        GitHubStatus::SignedIn { login } => {
            (BridgeGitHubState::SignedIn, Some(visible_name(&login)))
        }
        GitHubStatus::SignedOut => (BridgeGitHubState::SignedOut, None),
        GitHubStatus::CliMissing => (BridgeGitHubState::CliMissing, None),
        GitHubStatus::Unknown => (BridgeGitHubState::Unknown, None),
    };
    BridgeGitHubStatus { state, login }
}

pub(crate) fn repository_lookup(lookup: GitHubRepositoryLookup) -> BridgeGitHubRepositoryLookup {
    BridgeGitHubRepositoryLookup {
        repository: lookup.repository.map(|repository| BridgeGitHubRepository {
            name_with_owner: visible_name(&repository.name_with_owner),
            url: visible_name(&repository.url),
            ssh_url: visible_name(&repository.ssh_url),
            renamed: repository.renamed,
        }),
        reason: lookup.reason.map(read_problem),
        detail: lookup.detail.map(|detail| visible(&detail)),
    }
}
