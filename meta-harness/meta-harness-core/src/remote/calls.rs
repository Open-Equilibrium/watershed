use crate::api::{
    self, AgentsCall, Call, ConfigCall, HostCall, HostsCall, RemoteCall, RemoteStatus, T3Pairing,
};
use crate::config::{
    ApplyReport, Block, Blocks, Change, Current, Follows, LogEntry, Proposal, SyntaxCheck,
    ValueKind,
};
use crate::hosts::{Access, ClientKind, HostList};
use base64::Engine as _;

use crate::{
    Attachment, AttachmentKind, GitHubRepositoryLookup, GitHubStatus, HostProject, HostSettings,
    HostSettingsPatch, HostThread, ModelChoice, ModelFavorite, ProjectSettings,
    ProjectSettingsPatch, Provider, ProviderLimits, ProviderStatus, UsageReport,
    WorkflowDefinitions, WorkflowInbox, WorkflowRunDetail, WorkflowWrite,
};

use super::Host;

impl Host {
    pub async fn status(&self) -> Result<api::Status, String> {
        self.call(Call::Host(HostCall::Status)).await
    }

    pub async fn threads(&self) -> Result<Vec<HostThread>, String> {
        self.call(Call::Host(HostCall::Threads)).await
    }

    pub async fn providers(&self) -> Result<Vec<Provider>, String> {
        self.call(Call::Host(HostCall::Providers)).await
    }

    pub async fn environment_name(&self) -> Result<String, String> {
        self.call(Call::Host(HostCall::EnvironmentName)).await
    }

    pub async fn environment_machine(&self) -> Result<String, String> {
        self.call(Call::Host(HostCall::EnvironmentMachine)).await
    }

    pub async fn editors(&self) -> Result<Vec<String>, String> {
        self.call(Call::Host(HostCall::Editors)).await
    }

    pub async fn environment_id(&self) -> Result<String, String> {
        self.call(Call::Host(HostCall::EnvironmentId)).await
    }

    pub async fn projects(&self) -> Result<Vec<HostProject>, String> {
        self.call(Call::Host(HostCall::Projects)).await
    }

    pub async fn git_projects(&self) -> Result<Vec<HostProject>, String> {
        self.call(Call::Host(HostCall::GitProjects)).await
    }

    pub async fn github_status(&self) -> Result<GitHubStatus, String> {
        self.call(Call::Host(HostCall::GitHubStatus)).await
    }

    pub async fn lookup_repository(
        &self,
        repository: &str,
    ) -> Result<GitHubRepositoryLookup, String> {
        self.call(Call::Host(HostCall::LookupRepository {
            repository: repository.to_owned(),
        }))
        .await
    }

    pub async fn add_project(&self, root: &str) -> Result<HostProject, String> {
        self.call(Call::Host(HostCall::AddProject {
            root: root.to_owned(),
        }))
        .await
    }

    pub async fn clone_project(&self, remote_url: &str, path: &str) -> Result<HostProject, String> {
        self.call(Call::Host(HostCall::CloneProject {
            remote_url: remote_url.to_owned(),
            path: path.to_owned(),
        }))
        .await
    }

    pub async fn upload_attachment(
        &self,
        kind: AttachmentKind,
        name: &str,
        mime_type: &str,
        bytes: &[u8],
    ) -> Result<Attachment, String> {
        self.call(Call::Host(HostCall::UploadAttachment {
            kind,
            name: name.to_owned(),
            mime_type: mime_type.to_owned(),
            data: base64::engine::general_purpose::STANDARD.encode(bytes),
        }))
        .await
    }

    pub async fn discard_attachment(&self, id: &str) -> Result<(), String> {
        self.call(Call::Host(HostCall::DiscardAttachment(id.to_owned())))
            .await
    }

    pub async fn text_generation_model(&self) -> Result<Option<ModelChoice>, String> {
        self.call(Call::Host(HostCall::TextGenerationModel)).await
    }

    pub async fn set_text_generation_model(&self, choice: &ModelChoice) -> Result<(), String> {
        self.call(Call::Host(HostCall::SetTextGenerationModel(choice.clone())))
            .await
    }

    pub async fn source_control_writer_model(&self) -> Result<Option<ModelChoice>, String> {
        self.call(Call::Host(HostCall::SourceControlWriterModel))
            .await
    }

    pub async fn set_source_control_writer_model(
        &self,
        choice: Option<&ModelChoice>,
    ) -> Result<(), String> {
        self.call(Call::Host(HostCall::SetSourceControlWriterModel(
            choice.cloned(),
        )))
        .await
    }

    pub async fn favorites(&self) -> Result<Vec<ModelFavorite>, String> {
        self.call(Call::Host(HostCall::Favorites)).await
    }

    pub async fn catalog(&self, cwd: &str, instance: &str) -> Result<crate::Catalog, String> {
        self.call(Call::Host(HostCall::Catalog {
            cwd: cwd.to_owned(),
            instance: instance.to_owned(),
        }))
        .await
    }

    pub async fn set_favorites(&self, favorites: &[ModelFavorite]) -> Result<(), String> {
        self.call(Call::Host(HostCall::SetFavorites(favorites.to_vec())))
            .await
    }

    pub async fn host_settings(&self) -> Result<HostSettings, String> {
        self.call(Call::Host(HostCall::HostSettings)).await
    }

    pub async fn update_host_settings(&self, patch: &HostSettingsPatch) -> Result<(), String> {
        self.call(Call::Host(HostCall::UpdateHostSettings(patch.clone())))
            .await
    }

    pub async fn project_settings(&self, root: &str) -> Result<ProjectSettings, String> {
        self.call(Call::Host(HostCall::ProjectSettings {
            root: root.to_owned(),
        }))
        .await
    }

    pub async fn update_project_settings(
        &self,
        root: &str,
        patch: &ProjectSettingsPatch,
    ) -> Result<(), String> {
        self.call(Call::Host(HostCall::UpdateProjectSettings {
            root: root.to_owned(),
            patch: patch.clone(),
        }))
        .await
    }

    pub async fn provider_statuses(&self) -> Result<Vec<ProviderStatus>, String> {
        self.call(Call::Host(HostCall::ProviderStatuses)).await
    }

    pub async fn usage(&self, days: u32, time_zone: &str) -> Result<UsageReport, String> {
        self.call(Call::Host(HostCall::Usage {
            days,
            time_zone: time_zone.to_owned(),
        }))
        .await
    }

    pub async fn usage_limits(&self, fresh: bool) -> Result<Vec<ProviderLimits>, String> {
        self.call(Call::Host(HostCall::UsageLimits { fresh })).await
    }

    pub async fn workflow_runs(&self) -> Result<WorkflowInbox, String> {
        self.call(Call::Host(HostCall::Workflows)).await
    }

    pub async fn workflow_run(&self, run_id: &str) -> Result<WorkflowRunDetail, String> {
        self.call(Call::Host(HostCall::WorkflowRun(run_id.to_owned())))
            .await
    }

    pub async fn answer_workflow(
        &self,
        run_id: &str,
        name: &str,
        choice: &str,
        reason: Option<&str>,
    ) -> Result<(), String> {
        self.call(Call::Host(HostCall::AnswerWorkflow {
            run_id: run_id.to_owned(),
            name: name.to_owned(),
            choice: choice.to_owned(),
            reason: reason.map(str::to_owned),
        }))
        .await
    }

    pub async fn resume_workflow(&self, run_id: &str) -> Result<(), String> {
        self.call(Call::Host(HostCall::ResumeWorkflow(run_id.to_owned())))
            .await
    }

    pub async fn cancel_workflow(&self, run_id: &str) -> Result<(), String> {
        self.call(Call::Host(HostCall::CancelWorkflow(run_id.to_owned())))
            .await
    }

    pub async fn workflow_definitions(&self) -> Result<WorkflowDefinitions, String> {
        self.call(Call::Host(HostCall::WorkflowDefinitions)).await
    }

    pub async fn save_workflow_definition(
        &self,
        name: &str,
        source: &str,
    ) -> Result<WorkflowWrite, String> {
        self.call(Call::Host(HostCall::SaveWorkflowDefinition {
            name: name.to_owned(),
            source: source.to_owned(),
        }))
        .await
    }

    pub async fn delete_workflow_definition(&self, name: &str) -> Result<WorkflowWrite, String> {
        self.call(Call::Host(HostCall::DeleteWorkflowDefinition(
            name.to_owned(),
        )))
        .await
    }

    pub async fn config(&self) -> Result<Current, String> {
        self.call(Call::Config(ConfigCall::Current)).await
    }

    pub async fn propose(&self, summary: &str, changes: Vec<Change>) -> Result<u64, String> {
        self.call(Call::Config(ConfigCall::Propose {
            summary: summary.to_owned(),
            changes,
        }))
        .await
    }

    pub async fn propose_revert(&self, revision: u64) -> Result<u64, String> {
        self.call(Call::Config(ConfigCall::Revert(revision))).await
    }

    pub async fn pending(&self) -> Result<Vec<Proposal>, String> {
        self.call(Call::Config(ConfigCall::Pending)).await
    }

    pub async fn approve(&self, number: u64) -> Result<Current, String> {
        self.call(Call::Config(ConfigCall::Approve(number))).await
    }

    pub async fn reject(&self, number: u64) -> Result<(), String> {
        self.call(Call::Config(ConfigCall::Reject(number))).await
    }

    pub async fn log(&self) -> Result<Vec<LogEntry>, String> {
        self.call(Call::Config(ConfigCall::Log)).await
    }

    pub async fn set_value(
        &self,
        server: &str,
        kind: ValueKind,
        key: &str,
        value: crate::Secret,
    ) -> Result<(), String> {
        self.call(Call::Config(ConfigCall::SetValue {
            server: server.to_owned(),
            kind,
            key: key.to_owned(),
            value,
        }))
        .await
    }

    pub async fn follows(&self) -> Result<Option<Follows>, String> {
        self.call(Call::Config(ConfigCall::Follows)).await
    }

    pub async fn follow(&self, follows: Follows) -> Result<(), String> {
        self.call(Call::Config(ConfigCall::Follow(follows))).await
    }

    pub async fn apply(
        &self,
        workspace: Follows,
        blocks: Blocks,
        overwrite: Vec<Block>,
    ) -> Result<ApplyReport, String> {
        self.call(Call::Config(ConfigCall::Apply {
            workspace,
            blocks,
            overwrite,
        }))
        .await
    }

    pub async fn check(
        &self,
        file: &str,
        text: &str,
        mcp_server: bool,
    ) -> Result<SyntaxCheck, String> {
        self.call(Call::Config(ConfigCall::Check {
            file: file.to_owned(),
            text: text.to_owned(),
            mcp_server,
        }))
        .await
    }

    pub async fn compare(&self, workspace: &str, blocks: Blocks) -> Result<ApplyReport, String> {
        self.call(Call::Config(ConfigCall::Compare {
            workspace: workspace.to_owned(),
            blocks,
        }))
        .await
    }

    pub async fn remote_on(&self, port: u16) -> Result<RemoteStatus, String> {
        self.call(Call::Remote(RemoteCall::On { port })).await
    }

    pub async fn remote_off(&self) -> Result<(), String> {
        self.call(Call::Remote(RemoteCall::Off)).await
    }

    pub async fn remote_status(&self) -> Result<Option<RemoteStatus>, String> {
        self.call(Call::Remote(RemoteCall::Status)).await
    }

    pub async fn invite(&self, kind: ClientKind, access: Access) -> Result<String, String> {
        self.call(Call::Invite { kind, access }).await
    }

    pub async fn t3_pairing(&self, label: &str) -> Result<T3Pairing, String> {
        self.call(Call::Hosts(HostsCall::T3Pairing {
            label: label.to_owned(),
        }))
        .await
    }

    pub async fn adopt_agent(
        &self,
        thread: &str,
        carry: crate::agents::AgentCarry,
    ) -> Result<(), String> {
        self.call(Call::Hosts(HostsCall::Carry {
            thread: thread.to_owned(),
            carry,
        }))
        .await
    }

    pub async fn revoke_client(&self, name: &str) -> Result<(), String> {
        self.call(Call::Hosts(HostsCall::Revoke(name.to_owned())))
            .await
    }

    pub async fn host_add(
        &self,
        address: &str,
        code: &str,
        access: Option<Access>,
    ) -> Result<(String, Access), String> {
        self.call(Call::Hosts(HostsCall::Add {
            address: address.to_owned(),
            code: code.to_owned(),
            access,
        }))
        .await
    }

    pub async fn host_remove(&self, name: &str) -> Result<String, String> {
        self.call(Call::Hosts(HostsCall::Remove(name.to_owned())))
            .await
    }

    pub async fn hosts(&self) -> Result<HostList, String> {
        self.call(Call::Hosts(HostsCall::List)).await
    }

    pub async fn agents(&self) -> Result<Vec<crate::Agent>, String> {
        self.call(Call::Agents(AgentsCall::List)).await
    }

    pub async fn agent_announcements(&self) -> Result<crate::remote::Stream<()>, String> {
        let ((), stream) = self.stream(api::Stream::AgentAnnouncements).await?;
        Ok(stream)
    }

    pub async fn agent_create(&self, new: crate::NewAgent) -> Result<crate::Agent, String> {
        self.call(Call::Agents(AgentsCall::Create(new))).await
    }

    pub async fn agent_remove(&self, name: &str) -> Result<std::path::PathBuf, String> {
        self.call(Call::Agents(AgentsCall::Remove(name.to_owned())))
            .await
    }

    pub async fn agent_routines(&self, name: &str) -> Result<Vec<crate::Automation>, String> {
        self.call(Call::Agents(AgentsCall::Routines(name.to_owned())))
            .await
    }

    pub async fn agent_routine_add(
        &self,
        name: &str,
        routine: crate::NewRoutine,
    ) -> Result<crate::AddedRoutine, String> {
        self.call(Call::Agents(AgentsCall::AddRoutine {
            name: name.to_owned(),
            routine,
        }))
        .await
    }

    pub async fn agent_routine_remove(&self, name: &str, id: &str) -> Result<(), String> {
        self.call(Call::Agents(AgentsCall::RemoveRoutine {
            name: name.to_owned(),
            id: id.to_owned(),
        }))
        .await
    }

    pub async fn agent_update(
        &self,
        name: &str,
        rename: Option<String>,
        icon: Option<String>,
        model: Option<crate::ModelChoice>,
        permissions: Option<crate::Permissions>,
    ) -> Result<crate::Agent, String> {
        self.call(Call::Agents(AgentsCall::Update {
            name: name.to_owned(),
            rename,
            icon,
            model,
            permissions,
        }))
        .await
    }

    pub async fn agent_instructions(&self, name: &str) -> Result<String, String> {
        self.call(Call::Agents(AgentsCall::Instructions(name.to_owned())))
            .await
    }

    pub async fn agent_set_instructions(&self, name: &str, text: &str) -> Result<(), String> {
        self.call(Call::Agents(AgentsCall::SetInstructions {
            name: name.to_owned(),
            text: text.to_owned(),
        }))
        .await
    }

    pub async fn agent_changes(&self, name: &str) -> Result<Vec<crate::AgentChange>, String> {
        self.call(Call::Agents(AgentsCall::Changes(name.to_owned())))
            .await
    }

    pub async fn agent_apply(&self, name: &str, change: i64) -> Result<(), String> {
        self.call(Call::Agents(AgentsCall::Apply {
            name: name.to_owned(),
            change,
        }))
        .await
    }

    pub async fn agent_undo(&self, name: &str, change: i64) -> Result<(), String> {
        self.call(Call::Agents(AgentsCall::Undo {
            name: name.to_owned(),
            change,
        }))
        .await
    }

    pub async fn agent_mention(
        &self,
        name: &str,
        root: &str,
        thread: &str,
        text: &str,
    ) -> Result<String, String> {
        self.call(Call::Agents(AgentsCall::Mention {
            name: name.to_owned(),
            root: root.to_owned(),
            thread: thread.to_owned(),
            text: text.to_owned(),
        }))
        .await
    }

    pub async fn agent_mentions(&self, thread: &str) -> Result<Vec<crate::Mention>, String> {
        self.call(Call::Agents(AgentsCall::Mentions(thread.to_owned())))
            .await
    }
}
