use meta_harness_core::{
    AccountCandidate, AccountOverride, AccountProject, AccountRuleKind, BrokenAccount, ForceStop,
    ForceStopEnd, GitHubAccountHost, HostNotices, HostPressure, ModelLabel, PressureAgent,
    PressureKind, PressureWarning, ProviderLabel, ProviderUpdate, ToolApproval, UpdateState,
};

use super::visible::Visible;
use super::{fitting, mirrors, same_kinds};
use crate::api::github_accounts::{
    BridgeAccountCandidate, BridgeAccountOverride, BridgeAccountProject, BridgeAccountRuleKind,
    BridgeBrokenAccount, BridgeGitHubAccountHost,
};
use crate::api::host_notices::{
    BridgeForceStop, BridgeForceStopEnd, BridgeHostNotices, BridgeHostPressure, BridgeModelLabel,
    BridgePressureAgent, BridgePressureKind, BridgePressureWarning, BridgeProviderLabel,
    BridgeProviderUpdate, BridgeUpdateState,
};
use crate::api::tool_approvals::BridgeToolApproval;

same_kinds! {
    BridgeAccountRuleKind = AccountRuleKind { Owner, Repository }
    BridgeForceStopEnd = ForceStopEnd { Stopped, ShuttingDown, Shared }
    BridgePressureKind = PressureKind { Memory, Disk, Cpu, Io }
    BridgeUpdateState = UpdateState { Idle, Queued, Running, Succeeded, Failed, Unchanged }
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
    (stop: ForceStop) -> BridgeForceStop { end, shared_with }
    (warning: PressureWarning) -> BridgePressureWarning {
        kind, since_ms: fitting(warning.since_ms),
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
    (update: ProviderUpdate) -> BridgeProviderUpdate {
        instance, driver,
        name: update.name.name(),
        version: update.version.name(),
        latest: update.latest.name(),
        can_update, state,
        finished_ms: fitting(update.finished_ms),
        message: update.message.text(),
    }
    (notices: HostNotices) -> BridgeHostNotices { pressure, updates, providers }
    (label: ModelLabel) -> BridgeModelLabel { id, name: label.name.name() }
    (label: ProviderLabel) -> BridgeProviderLabel {
        instance, driver, name: label.name.name(), told_apart, models,
    }
}
