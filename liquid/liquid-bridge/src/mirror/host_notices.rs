use meta_harness_core::{
    AccountCandidate, AccountOverride, AccountProject, AccountRuleKind, BrokenAccount,
    GitHubAccountHost, HostNotices, HostPressure, PressureAgent, ToolApproval,
};

use super::visible::Visible;
use super::{fitting, mirrors, same_kinds};
use crate::api::github_accounts::{
    BridgeAccountCandidate, BridgeAccountOverride, BridgeAccountProject, BridgeAccountRuleKind,
    BridgeBrokenAccount, BridgeGitHubAccountHost,
};
use crate::api::host_notices::{BridgeHostNotices, BridgeHostPressure, BridgePressureAgent};
use crate::api::tool_approvals::BridgeToolApproval;

same_kinds! {
    BridgeAccountRuleKind = AccountRuleKind { Owner, Repository }
}

mirrors! {
    (approval: ToolApproval) -> BridgeToolApproval {
        project_id, instance, server, tool,
        project: approval.project.name(),
        provider: approval.provider.name(),
    }
    (approval: BridgeToolApproval) -> ToolApproval {
        project_id, instance, server, tool, project, provider,
    }
    (rule: AccountOverride) -> BridgeAccountOverride { kind, name, account, signed_in }
    (candidate: AccountCandidate) -> BridgeAccountCandidate { kind, name, account }
    (project: AccountProject) -> BridgeAccountProject { root, repository, inherited }
    (broken: BrokenAccount) -> BridgeBrokenAccount { account, error: broken.error.text() }
    (host: GitHubAccountHost) -> BridgeGitHubAccountHost {
        host, active, default_account, logins, broken, environment_variable, overrides, candidates,
        projects, off,
    }
    (agent: PressureAgent) -> BridgePressureAgent {
        thread_id: agent.thread, agent: agent.agent.name(), memory_bytes, cpu_cores,
    }
    (pressure: HostPressure) -> BridgeHostPressure {
        warnings,
        disk_free_bytes: fitting(pressure.disk_free_bytes),
        mac_agent_bytes: fitting(pressure.mac_memory.as_ref().and_then(|mac| mac.agent_bytes)),
        mac_memory: pressure.mac_memory.is_some(),
        by_cpu,
        agents,
    }
    (notices: HostNotices) -> BridgeHostNotices { pressure, updates, providers }
}
