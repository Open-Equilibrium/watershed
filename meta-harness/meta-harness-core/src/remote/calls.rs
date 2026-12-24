use std::collections::BTreeMap;

use crate::api::{
    self, AgentsCall, Call, ConfigCall, HostCall, HostsCall, RemoteCall, RemoteStatus, T3Pairing,
};
use crate::config::{
    ApplyReport, Block, Blocks, Change, Current, Follows, HostSets, LogEntry, McpServer, Proposal,
    ServerTools, SetChoice, Sets, SyntaxCheck, ToolChoice, ValueKind, Versions,
};
use crate::hosts::{Access, ClientKind, HostList};
use base64::Engine as _;

use crate::{
    AccountRule, Attachment, AttachmentKind, GitHubAccountHost, GitHubRepositoryLookup,
    GitHubStatus, HostProject, HostSettings, HostSettingsPatch, HostThread, InstanceChange,
    ModelChoice, ModelFallback, ModelFavorite, NewLimitSource, ProjectSettings,
    ProjectSettingsPatch, Provider, ProviderLimits, ProviderStatus, ResetCreditUse,
    SavedLimitSource, Secret, ThreadMatch, ToolApproval, ToolChanges, UsageAnswer, UsagePeriod,
    UsagePriceChange, UsagePrices, UsageRead, UsageSummary, WorkflowDefinitions, WorkflowInbox,
    WorkflowRunDetail, WorkflowWrite,
};

use super::Host;

impl Host {
    pub async fn agent_announcements(&self) -> Result<crate::remote::Stream<()>, String> {
        self.items(api::Stream::AgentAnnouncements).await
    }

    pub async fn thread_changes(&self) -> Result<crate::remote::Stream<()>, String> {
        self.items(api::Stream::ThreadChanges).await
    }

    pub async fn provider_setup(
        &self,
        instance: &str,
    ) -> Result<crate::Watch<crate::ProviderSetup>, String> {
        self.watch(api::Stream::ProviderSetup(instance.to_owned()))
            .await
    }

    pub async fn notices(&self) -> Result<crate::Watch<crate::HostNotices>, String> {
        self.watch(api::Stream::HostNotices).await
    }

    pub async fn watch_scheduled_tasks(
        &self,
    ) -> Result<crate::Watch<Vec<crate::ScheduledTask>>, String> {
        self.watch(api::Stream::ScheduledTasks).await
    }

    pub async fn threads(&self) -> Result<Vec<HostThread>, String> {
        let mut known = self.inner.threads.lock().await;
        let since = Call::Host(HostCall::ThreadsSince(known.revision()));
        let news = self.call(since).await?;
        Ok(known.take(news))
    }

    calls! {
        change_task(id: &str, change: crate::TaskChange) -> Option<crate::Secret> =>
            Call::Host(HostCall::ChangeTask { id: id.to_owned(), change });
        add_task(task: crate::NewTask) -> crate::AddedRoutine => Call::Host(HostCall::AddTask(task));
        task_projects() -> Vec<crate::TaskProject> => Call::Host(HostCall::TaskProjects);
        task_webhook(id: &str) -> crate::Secret => Call::Host(HostCall::TaskWebhook(id.to_owned()));
        renew_task_webhook(id: &str) -> crate::Secret =>
            Call::Host(HostCall::RenewTaskWebhook(id.to_owned()));
        task_deliveries(id: &str) -> Vec<crate::WebhookDelivery> =>
            Call::Host(HostCall::TaskDeliveries(id.to_owned()));
        task_request(id: &str, delivery: &str) -> crate::WebhookRequest =>
            Call::Host(HostCall::TaskRequest { id: id.to_owned(), delivery: delivery.to_owned() });
        upload_attachment(kind: AttachmentKind, name: &str, mime_type: &str, bytes: &[u8]) -> Attachment =>
            Call::Host(HostCall::UploadAttachment {
                kind, name: name.to_owned(), mime_type: mime_type.to_owned(),
                data: base64::engine::general_purpose::STANDARD.encode(bytes),
            });
        status() -> api::Status => Call::Host(HostCall::Status);
        search_threads(query: &str) -> Vec<ThreadMatch> =>
            Call::Host(HostCall::SearchThreads { query: query.to_owned() });
        providers() -> Vec<Provider> => Call::Host(HostCall::Providers);
        environment_name() -> String => Call::Host(HostCall::EnvironmentName);
        environment_machine() -> String => Call::Host(HostCall::EnvironmentMachine);
        editors() -> Vec<String> => Call::Host(HostCall::Editors);
        environment_id() -> String => Call::Host(HostCall::EnvironmentId);
        unfinished_moves() -> Vec<crate::UnfinishedMove> => Call::Host(HostCall::UnfinishedMoves);
        finish_move(thread: &str) -> () =>
            Call::Host(HostCall::FinishMove(thread.to_owned()));
        projects() -> Vec<HostProject> => Call::Host(HostCall::Projects);
        git_projects() -> Vec<HostProject> => Call::Host(HostCall::GitProjects);
        github_status() -> GitHubStatus => Call::Host(HostCall::GitHubStatus);
        github_accounts() -> Vec<GitHubAccountHost> => Call::Host(HostCall::GitHubAccounts);
        set_github_account(rule: &AccountRule) -> () =>
            Call::Host(HostCall::SetGitHubAccount(rule.clone()));
        set_github_host(host: &str, on: bool) -> () =>
            Call::Host(HostCall::SetGitHubHost { host: host.to_owned(), on });
        lookup_repository(repository: &str) -> GitHubRepositoryLookup =>
            Call::Host(HostCall::LookupRepository { repository: repository.to_owned() });
        add_project(root: &str) -> HostProject =>
            Call::Host(HostCall::AddProject { root: root.to_owned() });
        clone_project(remote_url: &str, path: &str) -> HostProject =>
            Call::Host(HostCall::CloneProject {
                remote_url: remote_url.to_owned(),
                path: path.to_owned(),
            });
        discard_attachment(id: &str) -> () =>
            Call::Host(HostCall::DiscardAttachment(id.to_owned()));
        store_pasted_key(thread: &str, value: Secret) -> Option<String> =>
            Call::Host(HostCall::StorePastedKey { thread: thread.to_owned(), value });
        text_generation_model() -> Option<ModelChoice> => Call::Host(HostCall::TextGenerationModel);
        set_text_generation_model(choice: &ModelChoice) -> () =>
            Call::Host(HostCall::SetTextGenerationModel(choice.clone()));
        source_control_writer_model() -> Option<ModelChoice> =>
            Call::Host(HostCall::SourceControlWriterModel);
        set_source_control_writer_model(choice: Option<&ModelChoice>) -> () =>
            Call::Host(HostCall::SetSourceControlWriterModel(choice.cloned()));
        fallback_model() -> Option<ModelChoice> => Call::Host(HostCall::FallbackModel);
        set_fallback_model(choice: Option<&ModelChoice>) -> () =>
            Call::Host(HostCall::SetFallbackModel(choice.cloned()));
        model_fallback(wanted: &ModelChoice, root: Option<&str>) -> Option<ModelFallback> =>
            Call::Host(HostCall::ModelFallback {
                wanted: wanted.clone(),
                root: root.map(str::to_owned),
            });
        favorites() -> Vec<ModelFavorite> => Call::Host(HostCall::Favorites);
        catalog(cwd: &str, instance: &str, set: SetChoice, changes: ToolChanges) -> crate::Catalog =>
            Call::Host(HostCall::Catalog {
                cwd: cwd.to_owned(), instance: instance.to_owned(), set, changes,
            });
        set_favorites(favorites: &[ModelFavorite]) -> () =>
            Call::Host(HostCall::SetFavorites(favorites.to_vec()));
        host_settings() -> HostSettings => Call::Host(HostCall::HostSettings);
        update_host_settings(patch: &HostSettingsPatch) -> () =>
            Call::Host(HostCall::UpdateHostSettings(patch.clone()));
        project_settings(root: &str) -> ProjectSettings =>
            Call::Host(HostCall::ProjectSettings { root: root.to_owned() });
        update_project_settings(root: &str, patch: &ProjectSettingsPatch) -> () =>
            Call::Host(HostCall::UpdateProjectSettings {
                root: root.to_owned(),
                patch: patch.clone(),
            });
        provider_statuses() -> Vec<ProviderStatus> => Call::Host(HostCall::ProviderStatuses);
        update_provider(instance: &str) -> () =>
            Call::Host(HostCall::UpdateProvider(instance.to_owned()));
        change_provider(instance: &str, change: InstanceChange) -> () =>
            Call::Host(HostCall::ChangeProvider { instance: instance.to_owned(), change });
        install_provider(instance: &str) -> () =>
            Call::Host(HostCall::InstallProvider(instance.to_owned()));
        cancel_install(instance: &str, operation: &str) -> () =>
            Call::Host(HostCall::CancelInstall {
                instance: instance.to_owned(),
                operation: operation.to_owned(),
            });
        start_sign_in(instance: &str, method: Option<&str>) -> () =>
            Call::Host(HostCall::StartSignIn {
                instance: instance.to_owned(),
                method: method.map(str::to_owned),
            });
        accept_sign_in(instance: &str, flow: &str, step: &str) -> () =>
            Call::Host(HostCall::AcceptSignIn {
                instance: instance.to_owned(),
                flow: flow.to_owned(),
                step: step.to_owned(),
            });
        finish_sign_in(instance: &str, code: crate::SignInCode) -> () =>
            Call::Host(HostCall::FinishSignIn { instance: instance.to_owned(), code });
        cancel_sign_in(instance: &str, flow: &str) -> () =>
            Call::Host(HostCall::CancelSignIn {
                instance: instance.to_owned(),
                flow: flow.to_owned(),
            });
        sign_out(instance: &str) -> () =>
            Call::Host(HostCall::SignOut(instance.to_owned()));
        force_stop(thread: &str) -> crate::ForceStop =>
            Call::Host(HostCall::ForceStop(thread.to_owned()));
        tool_approvals() -> Vec<ToolApproval> => Call::Host(HostCall::ToolApprovals);
        revoke_tool_approvals(approvals: &[ToolApproval]) -> () =>
            Call::Host(HostCall::RevokeToolApprovals(approvals.to_vec()));
        refresh_provider(instance: &str) -> () =>
            Call::Host(HostCall::RefreshProvider(instance.to_owned()));
        usage(period: &UsagePeriod, how: UsageRead) -> UsageSummary =>
            Call::Host(HostCall::Usage { period: period.clone(), how });
        usage_limits(fresh: bool) -> Vec<ProviderLimits> =>
            Call::Host(HostCall::UsageLimits { fresh });
        usage_prices() -> UsagePrices => Call::Host(HostCall::UsagePrices);
        set_usage_prices(changes: &[UsagePriceChange]) -> () =>
            Call::Host(HostCall::SetUsagePrices(changes.to_vec()));
        set_usage_access(instance: &str, allowed: bool, how: UsageAnswer) -> bool =>
            Call::Host(HostCall::SetUsageAccess { instance: instance.to_owned(), allowed, how });
        use_reset_credit(
            instance: &str,
            credit_id: Option<&str>,
            source: Option<&str>
        ) -> ResetCreditUse =>
            Call::Host(HostCall::UseResetCredit {
                instance: instance.to_owned(),
                credit_id: credit_id.map(str::to_owned),
                source: source.map(str::to_owned),
            });
        limit_sources() -> Vec<SavedLimitSource> => Call::Host(HostCall::LimitSources);
        add_limit_source(source: &NewLimitSource) -> () =>
            Call::Host(HostCall::AddLimitSource(source.clone()));
        remove_limit_source(id: &str) -> () =>
            Call::Host(HostCall::RemoveLimitSource(id.to_owned()));
        workflow_runs() -> WorkflowInbox => Call::Host(HostCall::Workflows);
        workflow_run(run_id: &str) -> WorkflowRunDetail =>
            Call::Host(HostCall::WorkflowRun(run_id.to_owned()));
        answer_workflow(run_id: &str, name: &str, choice: &str, reason: Option<&str>) -> () =>
            Call::Host(HostCall::AnswerWorkflow {
                run_id: run_id.to_owned(),
                name: name.to_owned(),
                choice: choice.to_owned(),
                reason: reason.map(str::to_owned),
            });
        resume_workflow(run_id: &str) -> () =>
            Call::Host(HostCall::ResumeWorkflow(run_id.to_owned()));
        cancel_workflow(run_id: &str) -> () =>
            Call::Host(HostCall::CancelWorkflow(run_id.to_owned()));
        workflow_definitions() -> WorkflowDefinitions => Call::Host(HostCall::WorkflowDefinitions);
        save_workflow_definition(name: &str, source: &str) -> WorkflowWrite =>
            Call::Host(HostCall::SaveWorkflowDefinition {
                name: name.to_owned(),
                source: source.to_owned(),
            });
        delete_workflow_definition(name: &str) -> WorkflowWrite =>
            Call::Host(HostCall::DeleteWorkflowDefinition(name.to_owned()));
        config() -> Current => Call::Config(ConfigCall::Current);
        propose(summary: &str, changes: Vec<Change>) -> u64 =>
            Call::Config(ConfigCall::Propose { summary: summary.to_owned(), changes });
        propose_revert(revision: u64) -> u64 => Call::Config(ConfigCall::Revert(revision));
        pending() -> Vec<Proposal> => Call::Config(ConfigCall::Pending);
        approve(number: u64) -> Current => Call::Config(ConfigCall::Approve(number));
        reject(number: u64) -> () => Call::Config(ConfigCall::Reject(number));
        log() -> Vec<LogEntry> => Call::Config(ConfigCall::Log);
        set_value(server: &str, kind: ValueKind, key: &str, value: crate::Secret) -> () =>
            Call::Config(ConfigCall::SetValue {
                server: server.to_owned(),
                kind,
                key: key.to_owned(),
                value,
            });
        follows() -> Option<Follows> => Call::Config(ConfigCall::Follows);
        follow(follows: Follows) -> () => Call::Config(ConfigCall::Follow(follows));
        apply(
            workspace: Follows,
            blocks: Blocks,
            sets: Option<Sets>,
            overwrite: Vec<Block>,
            leave: Vec<Block>
        ) -> ApplyReport =>
            Call::Config(ConfigCall::Apply { workspace, blocks, sets: sets.map(Box::new), overwrite, leave });
        sets() -> HostSets => Call::Config(ConfigCall::Sets);
        versions() -> Versions => Call::Config(ConfigCall::Versions);
        set_version_check(on: bool) -> () => Call::Config(ConfigCall::SetVersionCheck(on));
        fix_version(server: McpServer) -> McpServer => Call::Config(ConfigCall::FixVersion(server));
        set_threads() -> BTreeMap<String, u64> => Call::Config(ConfigCall::SetThreads);
        tool_choice(server: &str, thread: &str) -> Option<ToolChoice> =>
            Call::Config(ConfigCall::ToolChoice {
                server: server.to_owned(),
                thread: thread.to_owned(),
            });
        saw_tools(server: &str, given: &str, tools: ServerTools) -> () =>
            Call::Config(ConfigCall::SawTools {
                server: server.to_owned(),
                given: given.to_owned(),
                tools,
            });
        look_up_tools(server: &str) -> ServerTools =>
            Call::Config(ConfigCall::LookUpTools(server.to_owned()));
        server_tools() -> BTreeMap<String, ServerTools> => Call::Config(ConfigCall::ServerTools);
        check(file: &str, text: &str, mcp_server: bool) -> SyntaxCheck =>
            Call::Config(ConfigCall::Check {
                file: file.to_owned(),
                text: text.to_owned(),
                mcp_server,
            });
        compare(workspace: &str, blocks: Blocks) -> ApplyReport =>
            Call::Config(ConfigCall::Compare { workspace: workspace.to_owned(), blocks });
        remote_on(port: u16) -> RemoteStatus => Call::Remote(RemoteCall::On { port });
        remote_off() -> () => Call::Remote(RemoteCall::Off);
        remote_status() -> Option<RemoteStatus> => Call::Remote(RemoteCall::Status);
        invite(kind: ClientKind, access: Access) -> String => Call::Invite { kind, access };
        t3_pairing(label: &str) -> T3Pairing =>
            Call::Hosts(HostsCall::T3Pairing { label: label.to_owned() });
        adopt_agent(thread: &str, carry: crate::agents::AgentCarry) -> () =>
            Call::Hosts(HostsCall::Carry { thread: thread.to_owned(), carry: Box::new(carry) });
        carry_tools(thread: &str, tools: crate::CarriedTools) -> () =>
            Call::Hosts(HostsCall::CarryTools { thread: thread.to_owned(), tools });
        agent_adopted(thread: &str, handoff: &str) -> bool =>
            Call::Hosts(HostsCall::Adopted {
                thread: thread.to_owned(),
                handoff: handoff.to_owned(),
            });
        free_device_calls(thread: &str) -> () =>
            Call::Hosts(HostsCall::FreeDeviceCalls(thread.to_owned()));
        holds_limits() -> bool => Call::Hosts(HostsCall::HoldsLimits);
        revoke_client(name: &str) -> () => Call::Hosts(HostsCall::Revoke(name.to_owned()));
        host_add(address: &str, code: &str, access: Option<Access>) -> (String, Access) =>
            Call::Hosts(HostsCall::Add {
                address: address.to_owned(),
                code: code.to_owned().into(),
                access,
            });
        host_remove(name: &str) -> String => Call::Hosts(HostsCall::Remove(name.to_owned()));
        hosts() -> HostList => Call::Hosts(HostsCall::List);
        agents() -> Vec<crate::Agent> => Call::Agents(AgentsCall::List);
        agent_create(new: crate::NewAgent) -> crate::Agent => Call::Agents(AgentsCall::Create(new));
        agent_remove(name: &str) -> std::path::PathBuf =>
            Call::Agents(AgentsCall::Remove(name.to_owned()));
        agent_routines(name: &str) -> Vec<crate::Automation> =>
            Call::Agents(AgentsCall::Routines(name.to_owned()));
        agent_routine_add(name: &str, routine: crate::NewRoutine) -> crate::AddedRoutine =>
            Call::Agents(AgentsCall::AddRoutine { name: name.to_owned(), routine });
        agent_routine_remove(name: &str, id: &str) -> () =>
            Call::Agents(AgentsCall::RemoveRoutine { name: name.to_owned(), id: id.to_owned() });
        agent_update(
            name: &str,
            rename: Option<String>,
            icon: Option<String>,
            model: Option<crate::ModelChoice>,
            permissions: Option<crate::Permissions>,
            set: Option<SetChoice>
        ) -> crate::Agent =>
            Call::Agents(AgentsCall::Update {
                name: name.to_owned(),
                rename,
                icon,
                model,
                permissions,
                set,
            });
        agent_instructions(name: &str) -> String =>
            Call::Agents(AgentsCall::Instructions(name.to_owned()));
        agent_set_instructions(name: &str, text: &str) -> () =>
            Call::Agents(AgentsCall::SetInstructions {
                name: name.to_owned(),
                text: text.to_owned(),
            });
        agent_changes(name: &str) -> Vec<crate::AgentChange> =>
            Call::Agents(AgentsCall::Changes(name.to_owned()));
        agent_apply(name: &str, change: i64) -> () =>
            Call::Agents(AgentsCall::Apply { name: name.to_owned(), change });
        agent_undo(name: &str, change: i64) -> () =>
            Call::Agents(AgentsCall::Undo { name: name.to_owned(), change });
        agent_mention(name: &str, root: &str, thread: &str, text: &str) -> String =>
            Call::Agents(AgentsCall::Mention {
                name: name.to_owned(),
                root: root.to_owned(),
                thread: thread.to_owned(),
                text: text.to_owned(),
            });
        agent_mentions(thread: &str) -> Vec<crate::Mention> =>
            Call::Agents(AgentsCall::Mentions(thread.to_owned()));
    }
}
