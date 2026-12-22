use meta_harness_core::AccountRule;

use crate::api::session::{AgentHost, run};
use crate::mirror::Mirror;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeAccountRuleKind {
    Owner,
    Repository,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeAccountOverride {
    pub kind: BridgeAccountRuleKind,
    pub name: String,
    pub account: String,
    pub signed_in: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeAccountCandidate {
    pub kind: BridgeAccountRuleKind,
    pub name: String,
    pub account: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeAccountProject {
    pub root: String,
    pub repository: String,
    pub inherited: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeBrokenAccount {
    pub account: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeGitHubAccountHost {
    pub host: String,
    pub active: Option<String>,
    pub default_account: Option<String>,
    pub logins: Vec<String>,
    pub broken: Vec<BridgeBrokenAccount>,
    pub environment_variable: Option<String>,
    pub overrides: Vec<BridgeAccountOverride>,
    pub candidates: Vec<BridgeAccountCandidate>,
    pub projects: Vec<BridgeAccountProject>,
    pub off: bool,
}

impl AgentHost {
    pub fn github_accounts(&self) -> Result<Vec<BridgeGitHubAccountHost>, String> {
        run(self.host.github_accounts()).map(Mirror::mirror)
    }

    pub fn set_github_host(&self, host: String, enabled: bool) -> Result<(), String> {
        run(self.host.set_github_host(&host, enabled))
    }

    pub fn set_github_default_account(
        &self,
        host: String,
        account: Option<String>,
    ) -> Result<(), String> {
        self.set_account(host, None, account)
    }

    pub fn set_github_account_override(
        &self,
        host: String,
        kind: BridgeAccountRuleKind,
        name: String,
        account: Option<String>,
    ) -> Result<(), String> {
        self.set_account(host, Some((kind, name)), account)
    }

    fn set_account(
        &self,
        host: String,
        scope: Option<(BridgeAccountRuleKind, String)>,
        account: Option<String>,
    ) -> Result<(), String> {
        run(self.host.set_github_account(&AccountRule {
            host,
            scope: scope.map(|(kind, name)| (kind.mirror(), name)),
            account,
        }))
    }
}
