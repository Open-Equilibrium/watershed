use meta_harness_core::{AccountRule, AccountRuleKind, GitHubAccountHost};

use crate::api::session::{AgentHost, run};

impl AgentHost {
    pub fn github_accounts(&self) -> Result<Vec<GitHubAccountHost>, String> {
        run(self.host.github_accounts())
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
        kind: AccountRuleKind,
        name: String,
        account: Option<String>,
    ) -> Result<(), String> {
        self.set_account(host, Some((kind, name)), account)
    }

    fn set_account(
        &self,
        host: String,
        scope: Option<(AccountRuleKind, String)>,
        account: Option<String>,
    ) -> Result<(), String> {
        run(self.host.set_github_account(&AccountRule {
            host,
            scope,
            account,
        }))
    }
}
