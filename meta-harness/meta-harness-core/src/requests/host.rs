use crate::api::Status;
use crate::host::tool_approvals::revocation;
use crate::requests::Begins::{self, *};
use crate::{
    AccountRule, AddedRoutine, AttachmentKind, Catalog, ForceStop, GitHubAccountHost,
    GitHubRepositoryLookup, GitHubStatus, HostProject, HostSettings, HostSettingsPatch,
    InstanceChange, ModelChoice, ModelFallback, ModelFavorite, NewLimitSource, NewTask,
    ProjectSettings, ProjectSettingsPatch, Provider, ProviderLimits, ProviderStatus,
    ResetCreditUse, SavedLimitSource, Secret, SetChoice, SignInCode, TaskChange, TaskProject,
    ThreadMatch, ToolApproval, ToolChanges, UnfinishedMove, UsageAnswer, UsagePeriod,
    UsagePriceChange, UsagePrices, UsageRead, UsageSummary, WebhookDelivery, WebhookRequest,
    WorkflowDefinitions, WorkflowInbox, WorkflowRunDetail, WorkflowWrite,
};

requests! {
    HostCall of Host answered by crate::Host {
        [Nothing] Status => status -> Status, by_service;
        [Nothing] Providers => providers -> Vec<Provider>;
        [Nothing] EnvironmentName => environment_name -> String
            = ask("server.getConfig", {}) at "environment.label";
        [Nothing] EnvironmentMachine => environment_machine -> String;
        [Nothing] Editors => editors -> Vec<String>
            = ask("server.getConfig", {}) at "availableEditors";
        [Nothing] EnvironmentId => environment_id -> String;
        [Nothing] UnfinishedMoves => unfinished_moves -> Vec<UnfinishedMove>, by_service;
        [Nothing] FinishMove(thread: String) => finish_move -> (), by_service;
        [Nothing] TextGenerationModel => text_generation_model -> Option<ModelChoice>
            = ask("server.getConfig", {}) at "settings.textGenerationModelSelection";
        [Nothing] SetTextGenerationModel(choice: ModelChoice) => set_text_generation_model -> ()
            = ask("server.updateSettings", {"patch": {"textGenerationModelSelection": choice.to_t3()}});
        [Nothing] SourceControlWriterModel => source_control_writer_model -> Option<ModelChoice>
            = ask("server.getConfig", {}) at "settings.sourceControlWriterModelSelection";
        [Nothing] SetSourceControlWriterModel(choice: Option<ModelChoice>)
            => set_source_control_writer_model -> ()
            = ask("server.updateSettings", {"patch": {"sourceControlWriterModelSelection": choice.map(ModelChoice::to_t3)}});
        [Nothing] FallbackModel => fallback_model -> Option<ModelChoice>
            = ask("server.getConfig", {}) at "settings.fallbackModelSelection";
        [Nothing] SetFallbackModel(choice: Option<ModelChoice>) => set_fallback_model -> ()
            = ask("server.updateSettings", {"patch": {"fallbackModelSelection": choice.map(ModelChoice::to_t3)}});
        [Nothing] ModelFallback { #[serde(flatten)] wanted: ModelChoice, root: Option<String> }
            => model_fallback -> Option<ModelFallback>;
        [Nothing] Favorites => favorites -> Vec<ModelFavorite>
            = ask("server.getConfig", {}) at "settings.favorites";
        [Nothing] SetFavorites(favorites: Vec<ModelFavorite>) => set_favorites -> ()
            = ask("server.updateSettings", {"patch": {"favorites": favorites}});
        [Nothing] HostSettings => host_settings -> HostSettings;
        [Nothing] UpdateHostSettings(patch: HostSettingsPatch) => update_host_settings -> ();
        [Nothing] ProjectSettings { root: String } => project_settings -> ProjectSettings;
        [Nothing] UpdateProjectSettings { root: String, patch: ProjectSettingsPatch }
            => update_project_settings -> ();
        [Nothing] ProviderStatuses => provider_statuses -> Vec<ProviderStatus>, by_service;
        [Nothing] UpdateProvider(instance: String) => update_provider -> ();
        [Nothing] ChangeProvider { instance: String, change: InstanceChange }
            => change_provider -> (), by_service;
        [Nothing] InstallProvider(instance: String) => install_provider -> ()
            = ask("provider.install.start", {"instanceId": instance});
        [Nothing] CancelInstall { instance: String, operation: String } => cancel_install -> ()
            = ask("provider.install.cancel", {"instanceId": instance, "operationId": operation});
        [Nothing] StartSignIn { instance: String, method: Option<String> }
            => start_sign_in -> (), by_service;
        [Nothing] AcceptSignIn { instance: String, flow: String, step: String }
            => accept_sign_in -> (), by_service;
        [Nothing] FinishSignIn { instance: String, code: SignInCode }
            => finish_sign_in -> (), by_service;
        [Nothing] CancelSignIn { instance: String, flow: String }
            => cancel_sign_in -> (), by_service;
        [Nothing] SignOut(instance: String) => sign_out -> (), by_service;
        [Nothing] ForceStop(thread: String) => force_stop -> ForceStop;
        [match change {
            TaskChange::Enabled(false) | TaskChange::Delete => Nothing,
            _ => Checked,
        }]
        ChangeTask { id: String, created_at: String, change: TaskChange }
            => change_task -> Option<Secret>, by_service;
        [New(task.setup.permissions)] AddTask(task: NewTask) => add_task -> AddedRoutine, by_service;
        [Nothing] TaskProjects => task_projects -> Vec<TaskProject>;
        [Nothing] TaskWebhook(id: String) => task_webhook -> Secret;
        [Checked] RenewTaskWebhook(id: String) => renew_task_webhook -> Secret;
        [Nothing] TaskDeliveries(id: String) => task_deliveries -> Vec<WebhookDelivery>
            = ask("scheduledTasks.listWebhookDeliveries", {"id": id, "acceptAnyOutcome": true})
                at "deliveries";
        [Nothing] TaskRequest { id: String, delivery: String } => task_request -> WebhookRequest;
        [Nothing] ToolApprovals => tool_approvals -> Vec<ToolApproval>;
        [Nothing] RevokeToolApprovals(approvals: Vec<ToolApproval>) => revoke_tool_approvals -> ()
            = ask("server.updateSettings", {"patch": revocation(approvals)});
        [Nothing] RefreshProvider(instance: String) => refresh_provider -> ()
            = ask("server.refreshProviders", {"instanceId": instance, "refreshModels": true});
        [Nothing] Usage { period: UsagePeriod, how: UsageRead } => usage -> UsageSummary;
        [Nothing] UsageLimits { fresh: bool } => usage_limits -> Vec<ProviderLimits>;
        [Nothing] UsagePrices => usage_prices -> UsagePrices;
        [Nothing] SetUsagePrices(changes: Vec<UsagePriceChange>) => set_usage_prices -> ();
        [Nothing] SetUsageAccess { instance: String, allowed: bool, how: UsageAnswer }
            => set_usage_access -> bool;
        [Nothing] UseResetCredit {
            instance: String,
            credit_id: Option<String>,
            source: Option<String>,
        } => use_reset_credit -> ResetCreditUse;
        [Nothing] LimitSources => limit_sources -> Vec<SavedLimitSource>;
        [Nothing] AddLimitSource(source: NewLimitSource) => add_limit_source -> ();
        [Nothing] RemoveLimitSource(id: String) => remove_limit_source -> ()
            = ask("server.updateSettings", {"patch": {"usageLimitSources": {id: null}}});
        [Nothing] Workflows => workflow_runs -> WorkflowInbox;
        [Nothing] WorkflowRun(run_id: String) => workflow_run -> WorkflowRunDetail
            = ask("workflows.get", {"runId": run_id});
        [Workflow(run_id)] AnswerWorkflow {
            run_id: String,
            name: String,
            choice: String,
            reason: Option<String>,
        } => answer_workflow -> ();
        [Workflow(run_id)] ResumeWorkflow(run_id: String) => resume_workflow -> ()
            = ask("workflows.resume", {"runId": run_id});
        [Nothing] CancelWorkflow(run_id: String) => cancel_workflow -> ()
            = ask("workflows.cancel", {"runId": run_id});
        [Nothing] WorkflowDefinitions => workflow_definitions -> WorkflowDefinitions
            = ask("workflows.getDefinition", {});
        [Nothing] SaveWorkflowDefinition { name: String, source: String }
            => save_workflow_definition -> WorkflowWrite
            = ask("workflows.saveDefinition", {"name": name, "source": source});
        [Nothing] DeleteWorkflowDefinition(name: String)
            => delete_workflow_definition -> WorkflowWrite
            = ask("workflows.deleteDefinition", {"name": name});
        [Nothing] Catalog {
            cwd: String,
            instance: String,
            set: SetChoice,
            changes: ToolChanges,
        } => catalog -> Catalog, by_service;
        [Nothing] Projects => projects -> Vec<HostProject>;
        [Nothing] GitProjects => git_projects -> Vec<HostProject>;
        [Nothing] GitHubStatus => github_status -> GitHubStatus;
        [Nothing] GitHubAccounts => github_accounts -> Vec<GitHubAccountHost>;
        [Nothing] SetGitHubAccount(rule: AccountRule) => set_github_account -> ();
        [Nothing] SetGitHubHost { host: String, on: bool } => set_github_host -> ();
        [Nothing] LookupRepository { repository: String }
            => lookup_repository -> GitHubRepositoryLookup;
        [Nothing] ThreadsSince(since: Option<String>);
        [Nothing] SearchThreads { query: String } => search_threads -> Vec<ThreadMatch>
            = ask("orchestration.searchThreads", {"query": query.trim(), "limit": 50}) at "matches";
        [Nothing] CloneProject { remote_url: String, path: String } => clone_project -> HostProject;
        [Nothing] AddProject { root: String } => add_project -> HostProject;
        [Nothing] UploadAttachment {
            kind: AttachmentKind,
            name: String,
            mime_type: String,
            data: String,
        };
        [Nothing] DiscardAttachment(id: String) => discard_attachment -> ()
            = ask("attachments.delete", {"attachmentId": id});
        [Nothing] StorePastedKey { thread: String, value: Secret }
            => store_pasted_key -> Option<String>;
    }
}
