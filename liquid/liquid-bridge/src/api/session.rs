use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::Duration;

use meta_harness_core::ReviewComment;
use meta_harness_core::remote::{Host, Project, Stream, Thread};
use meta_harness_core::{
    Attachment, Automation, BranchNamingMode, HostSettings, HostSettingsPatch, KeepWhen,
    LineageChanges, LocalServer, ModelFavorite, ProviderStatusKey, Retention, SettleAfter,
    SnoozeDay, SnoozePreset, StartThread, ThreadChange, ThreadEvent, ThreadSummary, TurnStatus,
    Watch, Workspace, WorktreeSubmodules, WritingMode, WritingStylePatch, default_home,
    visible_name,
};
use tokio::runtime::{Runtime, RuntimeFlavor};

use crate::api::agents::permissions_of;
use crate::api::attachments::{BridgeAttachment, BridgeAttachmentKind};
use crate::api::details::{
    BridgeAutomation, BridgeHostResources, BridgeLineage, BridgeLocalServer, BridgeProjectScript,
    BridgeRepository, BridgeUsageLimits,
};
use crate::api::events::{BridgeEvent, BridgeFileChange};
use crate::api::files::{
    BridgeContentSearch, BridgeFileAsset, BridgeFileContents, BridgeFileListing,
};
use crate::api::git::GitCheckout;
use crate::api::record::{README, THREAD_FILE, download_dir, record_name, write_folder};
use crate::api::terminal::{BridgeTerminalEvent, grid};
use crate::api::thread::{BridgeContext, BridgeSnapshot, BridgeStatistics, BridgeTurn};
use crate::convert;
use crate::frb_generated::StreamSink;
use crate::keys::{DeviceTokens, Tokens};
use crate::stream::{self, attach, attach_results, until_ended};
use crate::threads;
use liquid_core::LIQUID_AI;

const LINEAGE_SETTLE: Duration = Duration::from_millis(250);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeReviewComment {
    pub section_id: String,
    pub section_title: String,
    pub file_path: String,
    pub start_index: i64,
    pub end_index: i64,
    pub range_label: String,
    pub text: String,
    pub diff: String,
    pub fence_language: Option<String>,
}

impl From<BridgeReviewComment> for ReviewComment {
    fn from(comment: BridgeReviewComment) -> Self {
        Self {
            section_id: comment.section_id,
            section_title: comment.section_title,
            file_path: comment.file_path,
            start_index: comment.start_index.max(0) as u64,
            end_index: comment.end_index.max(0) as u64,
            range_label: comment.range_label,
            text: comment.text,
            diff: comment.diff,
            fence_language: comment.fence_language,
        }
    }
}

pub(crate) static RUNTIME: LazyLock<Runtime> = LazyLock::new(|| {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("the bridge runtime starts")
});

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeProvider {
    pub instance: String,
    pub name: String,
    pub available: bool,
    pub models: Vec<BridgeModel>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeProviderStatusKey {
    Disabled,
    Neutral,
    Ready,
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeProviderStatus {
    pub instance: String,
    pub name: String,
    pub enabled: bool,
    pub status: BridgeProviderStatusKey,
    pub headline: String,
    pub detail: Option<String>,
    pub version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeModel {
    pub id: String,
    pub name: String,
    pub options: Vec<BridgeModelOption>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeModelOption {
    pub id: String,
    pub label: String,
    pub choices: Vec<String>,
    pub labels: Vec<String>,
    pub default: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeModelChoice {
    pub instance: String,
    pub model: String,
    pub option_ids: Vec<String>,
    pub values: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeModelFavorite {
    pub provider: String,
    pub model: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeHostSettings {
    pub settle_on_merge: bool,
    pub settle_after_days: Option<u32>,
    pub keep_pull_requests: bool,
    pub start_from_remote: bool,
    pub writing_mode: BridgeWritingMode,
    pub custom_instructions: String,
    pub follow_templates: bool,
    pub snooze_presets: Vec<BridgeSnoozePreset>,
    pub auto_resume_limited_threads: bool,
    pub snooze_limited_threads: bool,
    pub add_project_base_directory: String,
    pub ghq_clone_layout: bool,
    pub thread_title_instructions: String,
    pub worktrees_directory: String,
    pub worktree_submodules: BridgeWorktreeSubmodules,
    pub branch_naming_mode: BridgeBranchNamingMode,
    pub branch_name_prefix: String,
    pub branch_name_instructions: String,
    pub worktree_keep_when: BridgeKeepWhen,
    pub worktree_after: BridgeRetention,
    pub worktree_settled_after: BridgeRetention,
    pub worktree_on_delete: bool,
    pub worktree_on_merge: bool,
    pub worktree_unchanged: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeWorktreeSubmodules {
    Inherit,
    Recursive,
    TopLevel,
    Skip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeBranchNamingMode {
    Static,
    Semantic,
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeKeepWhen {
    AnyLocalFiles,
    UncommittedChanges,
    TrackedChanges,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BridgeRetention {
    pub enabled: bool,
    pub days: u32,
}

impl From<WorktreeSubmodules> for BridgeWorktreeSubmodules {
    fn from(submodules: WorktreeSubmodules) -> Self {
        match submodules {
            WorktreeSubmodules::Inherit => Self::Inherit,
            WorktreeSubmodules::Recursive => Self::Recursive,
            WorktreeSubmodules::TopLevel => Self::TopLevel,
            WorktreeSubmodules::Skip => Self::Skip,
        }
    }
}

impl From<BridgeWorktreeSubmodules> for WorktreeSubmodules {
    fn from(submodules: BridgeWorktreeSubmodules) -> Self {
        match submodules {
            BridgeWorktreeSubmodules::Inherit => Self::Inherit,
            BridgeWorktreeSubmodules::Recursive => Self::Recursive,
            BridgeWorktreeSubmodules::TopLevel => Self::TopLevel,
            BridgeWorktreeSubmodules::Skip => Self::Skip,
        }
    }
}

impl From<BranchNamingMode> for BridgeBranchNamingMode {
    fn from(mode: BranchNamingMode) -> Self {
        match mode {
            BranchNamingMode::Static => Self::Static,
            BranchNamingMode::Semantic => Self::Semantic,
            BranchNamingMode::Custom => Self::Custom,
        }
    }
}

impl From<BridgeBranchNamingMode> for BranchNamingMode {
    fn from(mode: BridgeBranchNamingMode) -> Self {
        match mode {
            BridgeBranchNamingMode::Static => Self::Static,
            BridgeBranchNamingMode::Semantic => Self::Semantic,
            BridgeBranchNamingMode::Custom => Self::Custom,
        }
    }
}

impl From<KeepWhen> for BridgeKeepWhen {
    fn from(keep: KeepWhen) -> Self {
        match keep {
            KeepWhen::AnyLocalFiles => Self::AnyLocalFiles,
            KeepWhen::UncommittedChanges => Self::UncommittedChanges,
            KeepWhen::TrackedChanges => Self::TrackedChanges,
        }
    }
}

impl From<BridgeKeepWhen> for KeepWhen {
    fn from(keep: BridgeKeepWhen) -> Self {
        match keep {
            BridgeKeepWhen::AnyLocalFiles => Self::AnyLocalFiles,
            BridgeKeepWhen::UncommittedChanges => Self::UncommittedChanges,
            BridgeKeepWhen::TrackedChanges => Self::TrackedChanges,
        }
    }
}

impl From<Retention> for BridgeRetention {
    fn from(retention: Retention) -> Self {
        match retention {
            Retention::Off => Self {
                enabled: false,
                days: 0,
            },
            Retention::Days(days) => Self {
                enabled: true,
                days,
            },
        }
    }
}

impl From<BridgeRetention> for Retention {
    fn from(retention: BridgeRetention) -> Self {
        if retention.enabled {
            Self::Days(retention.days)
        } else {
            Self::Off
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeSnoozePreset {
    pub kind: BridgeSnoozeKind,
    pub minutes: u32,
    pub day: BridgeSnoozeDay,
    pub time: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeSnoozeKind {
    After,
    At,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeSnoozeDay {
    Today,
    Tomorrow,
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
}

impl From<SnoozeDay> for BridgeSnoozeDay {
    fn from(day: SnoozeDay) -> Self {
        match day {
            SnoozeDay::Today => Self::Today,
            SnoozeDay::Tomorrow => Self::Tomorrow,
            SnoozeDay::Monday => Self::Monday,
            SnoozeDay::Tuesday => Self::Tuesday,
            SnoozeDay::Wednesday => Self::Wednesday,
            SnoozeDay::Thursday => Self::Thursday,
            SnoozeDay::Friday => Self::Friday,
            SnoozeDay::Saturday => Self::Saturday,
            SnoozeDay::Sunday => Self::Sunday,
        }
    }
}

impl From<BridgeSnoozeDay> for SnoozeDay {
    fn from(day: BridgeSnoozeDay) -> Self {
        match day {
            BridgeSnoozeDay::Today => Self::Today,
            BridgeSnoozeDay::Tomorrow => Self::Tomorrow,
            BridgeSnoozeDay::Monday => Self::Monday,
            BridgeSnoozeDay::Tuesday => Self::Tuesday,
            BridgeSnoozeDay::Wednesday => Self::Wednesday,
            BridgeSnoozeDay::Thursday => Self::Thursday,
            BridgeSnoozeDay::Friday => Self::Friday,
            BridgeSnoozeDay::Saturday => Self::Saturday,
            BridgeSnoozeDay::Sunday => Self::Sunday,
        }
    }
}

impl From<SnoozePreset> for BridgeSnoozePreset {
    fn from(preset: SnoozePreset) -> Self {
        match preset {
            SnoozePreset::After { minutes } => Self {
                kind: BridgeSnoozeKind::After,
                minutes,
                day: BridgeSnoozeDay::Today,
                time: String::new(),
            },
            SnoozePreset::At { day, time } => Self {
                kind: BridgeSnoozeKind::At,
                minutes: 0,
                day: day.into(),
                time,
            },
        }
    }
}

impl From<BridgeSnoozePreset> for SnoozePreset {
    fn from(preset: BridgeSnoozePreset) -> Self {
        match preset.kind {
            BridgeSnoozeKind::After => Self::After {
                minutes: preset.minutes,
            },
            BridgeSnoozeKind::At => Self::At {
                day: preset.day.into(),
                time: preset.time,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeWritingMode {
    RepoConventions,
    ConventionalCommits,
    Custom,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BridgeHostSettingsPatch {
    pub settle_on_merge: Option<bool>,
    pub settle_after_days: Option<u32>,
    pub settle_after_off: bool,
    pub keep_pull_requests: Option<bool>,
    pub start_from_remote: Option<bool>,
    pub writing_mode: Option<BridgeWritingMode>,
    pub custom_instructions: Option<String>,
    pub follow_templates: Option<bool>,
    pub snooze_presets: Option<Vec<BridgeSnoozePreset>>,
    pub auto_resume_limited_threads: Option<bool>,
    pub snooze_limited_threads: Option<bool>,
    pub add_project_base_directory: Option<String>,
    pub ghq_clone_layout: Option<bool>,
    pub thread_title_instructions: Option<String>,
    pub worktrees_directory: Option<String>,
    pub worktree_submodules: Option<BridgeWorktreeSubmodules>,
    pub branch_naming_mode: Option<BridgeBranchNamingMode>,
    pub branch_name_prefix: Option<String>,
    pub branch_name_instructions: Option<String>,
    pub worktree_keep_when: Option<BridgeKeepWhen>,
    pub worktree_after: Option<BridgeRetention>,
    pub worktree_settled_after: Option<BridgeRetention>,
    pub worktree_on_delete: Option<bool>,
    pub worktree_on_merge: Option<bool>,
    pub worktree_unchanged: Option<bool>,
}

impl From<WritingMode> for BridgeWritingMode {
    fn from(mode: WritingMode) -> Self {
        match mode {
            WritingMode::RepoConventions => Self::RepoConventions,
            WritingMode::ConventionalCommits => Self::ConventionalCommits,
            WritingMode::Custom => Self::Custom,
        }
    }
}

impl From<BridgeWritingMode> for WritingMode {
    fn from(mode: BridgeWritingMode) -> Self {
        match mode {
            BridgeWritingMode::RepoConventions => Self::RepoConventions,
            BridgeWritingMode::ConventionalCommits => Self::ConventionalCommits,
            BridgeWritingMode::Custom => Self::Custom,
        }
    }
}

impl From<HostSettings> for BridgeHostSettings {
    fn from(settings: HostSettings) -> Self {
        Self {
            settle_on_merge: settings.settle_on_merge,
            settle_after_days: match settings.settle_after {
                SettleAfter::Off => None,
                SettleAfter::Days(days) => Some(days),
            },
            keep_pull_requests: settings.keep_pull_requests,
            start_from_remote: settings.start_from_remote,
            writing_mode: settings.writing.mode.into(),
            custom_instructions: settings.writing.custom_instructions,
            follow_templates: settings.writing.follow_templates,
            snooze_presets: settings
                .snooze_presets
                .into_iter()
                .map(Into::into)
                .collect(),
            auto_resume_limited_threads: settings.auto_resume_limited_threads,
            snooze_limited_threads: settings.snooze_limited_threads,
            add_project_base_directory: settings.add_project_base_directory,
            ghq_clone_layout: settings.ghq_clone_layout,
            thread_title_instructions: settings.thread_title_instructions,
            worktrees_directory: settings.worktrees_directory,
            worktree_submodules: settings.worktree_submodules.into(),
            branch_naming_mode: settings.branch_naming_mode.into(),
            branch_name_prefix: settings.branch_name_prefix,
            branch_name_instructions: settings.branch_name_instructions,
            worktree_keep_when: settings.worktree_keep_when.into(),
            worktree_after: settings.worktree_after.into(),
            worktree_settled_after: settings.worktree_settled_after.into(),
            worktree_on_delete: settings.worktree_on_delete,
            worktree_on_merge: settings.worktree_on_merge,
            worktree_unchanged: settings.worktree_unchanged,
        }
    }
}

impl From<BridgeHostSettingsPatch> for HostSettingsPatch {
    fn from(patch: BridgeHostSettingsPatch) -> Self {
        let settle_after = if patch.settle_after_off {
            Some(SettleAfter::Off)
        } else {
            patch.settle_after_days.map(SettleAfter::Days)
        };
        Self {
            settle_on_merge: patch.settle_on_merge,
            settle_after,
            keep_pull_requests: patch.keep_pull_requests,
            start_from_remote: patch.start_from_remote,
            writing: WritingStylePatch {
                mode: patch.writing_mode.map(WritingMode::from),
                custom_instructions: patch.custom_instructions,
                follow_templates: patch.follow_templates,
            },
            snooze_presets: patch
                .snooze_presets
                .map(|presets| presets.into_iter().map(Into::into).collect()),
            auto_resume_limited_threads: patch.auto_resume_limited_threads,
            snooze_limited_threads: patch.snooze_limited_threads,
            add_project_base_directory: patch.add_project_base_directory,
            ghq_clone_layout: patch.ghq_clone_layout,
            thread_title_instructions: patch.thread_title_instructions,
            worktrees_directory: patch.worktrees_directory,
            worktree_submodules: patch.worktree_submodules.map(Into::into),
            branch_naming_mode: patch.branch_naming_mode.map(Into::into),
            branch_name_prefix: patch.branch_name_prefix,
            branch_name_instructions: patch.branch_name_instructions,
            worktree_keep_when: patch.worktree_keep_when.map(Into::into),
            worktree_after: patch.worktree_after.map(Into::into),
            worktree_settled_after: patch.worktree_settled_after.map(Into::into),
            worktree_on_delete: patch.worktree_on_delete,
            worktree_on_merge: patch.worktree_on_merge,
            worktree_unchanged: patch.worktree_unchanged,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeSlashCommand {
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeProviderSkill {
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeCatalog {
    pub commands: Vec<BridgeSlashCommand>,
    pub skills: Vec<BridgeProviderSkill>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgePermissions {
    Supervised,
    AutoAcceptEdits,
    Auto,
    FullAccess,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeHostThread {
    pub root: String,
    pub thread: BridgeThreadSummary,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeThreadSummary {
    pub id: String,
    pub title: String,
    pub updated_ms: Option<i64>,
    pub branch: Option<String>,
    pub worktree: Option<String>,
    pub running: bool,
    pub archived: bool,
    pub visited_ms: Option<i64>,
    pub state: Option<BridgeThreadState>,
    pub placement: BridgeThreadPlacement,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BridgeThreadPlacement {
    pub pinned: bool,
    pub pin_order_key: Option<String>,
    pub created_ms: Option<i64>,
    pub inbox_ms: Option<i64>,
    pub sent_ms: Option<i64>,
    pub working: bool,
    pub settled: bool,
    pub settled_ms: Option<i64>,
    pub snoozed_until_ms: Option<i64>,
    pub raised_hand: bool,
    pub completed_run: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeThreadChange {
    Pin,
    Unpin,
    Settle,
    Unsettle,
    Unsnooze,
    MarkUnread,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeThreadMatch {
    pub thread_id: String,
    pub snippet: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeThreadState {
    PendingApproval,
    AwaitingInput,
    Working,
    Connecting,
    Waiting,
    Failed,
    Completed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeQuestionAnswer {
    pub question: String,
    pub values: Vec<String>,
    pub typed: bool,
}

pub(crate) fn run<T: Send>(future: impl Future<Output = T> + Send) -> T {
    match tokio::runtime::Handle::try_current() {
        Ok(current) if current.runtime_flavor() == RuntimeFlavor::MultiThread => {
            tokio::task::block_in_place(|| RUNTIME.handle().block_on(future))
        }
        Ok(_) => std::thread::scope(|scope| {
            scope
                .spawn(|| RUNTIME.block_on(future))
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
        }),
        Err(_) => RUNTIME.block_on(future),
    }
}

#[flutter_rust_bridge::frb(opaque)]
pub struct AgentHost {
    pub(crate) host: Host,
    pub(crate) local: bool,
}

impl AgentHost {
    pub fn connect(home: Option<String>) -> Result<Self, String> {
        let (folder, found) = match home {
            Some(home) => (PathBuf::from(home), "from META_HARNESS_HOME"),
            None => (default_home()?, "from the default folder"),
        };
        let host = run(Host::connect(&folder, "liquid"))
            .map_err(|error| format!("{error} Liquid looked in {} ({found}).", folder.display()))?;
        Ok(Self { host, local: true })
    }

    pub fn connect_remote(address: String) -> Result<Self, String> {
        Self::connect_remote_with(&DeviceTokens {}, &address)
    }

    pub(crate) fn connect_remote_with(tokens: &dyn Tokens, address: &str) -> Result<Self, String> {
        let token = tokens.read(address)?.ok_or_else(|| {
            format!("Liquid holds no device token for {address}; forget that agent host and pair it again.")
        })?;
        let host = run(Host::connect_to(address, &token, "liquid"))?;
        Ok(Self { host, local: false })
    }

    pub(crate) fn answers_devices(&self) -> Result<(), String> {
        run(self.host.status()).map(drop)
    }

    pub fn providers(&self) -> Result<Vec<BridgeProvider>, String> {
        Ok(run(self.host.providers())?
            .into_iter()
            .map(convert::provider)
            .collect())
    }

    pub fn provider_statuses(&self) -> Result<Vec<BridgeProviderStatus>, String> {
        Ok(run(self.host.provider_statuses())?
            .into_iter()
            .map(|status| BridgeProviderStatus {
                instance: status.instance,
                name: status.name,
                enabled: status.enabled,
                status: match status.status {
                    ProviderStatusKey::Disabled => BridgeProviderStatusKey::Disabled,
                    ProviderStatusKey::Neutral => BridgeProviderStatusKey::Neutral,
                    ProviderStatusKey::Ready => BridgeProviderStatusKey::Ready,
                    ProviderStatusKey::Warning => BridgeProviderStatusKey::Warning,
                    ProviderStatusKey::Error => BridgeProviderStatusKey::Error,
                },
                headline: status.headline,
                detail: status.detail,
                version: status.version,
            })
            .collect())
    }

    pub fn environment_name(&self) -> Result<String, String> {
        run(self.host.environment_name()).map(|name| visible_name(&name))
    }

    pub fn text_generation_model(&self) -> Result<Option<BridgeModelChoice>, String> {
        Ok(run(self.host.text_generation_model())?.map(|m| convert::model_choice(&m)))
    }

    pub fn upload_attachment(
        &self,
        kind: BridgeAttachmentKind,
        name: String,
        mime_type: String,
        bytes: Vec<u8>,
    ) -> Result<BridgeAttachment, String> {
        run(self
            .host
            .upload_attachment(kind.into(), &name, &mime_type, &bytes))
        .map(BridgeAttachment::from)
    }

    pub fn discard_attachment(&self, id: String) -> Result<(), String> {
        run(self.host.discard_attachment(&id))
    }

    pub fn source_control_writer_model(&self) -> Result<Option<BridgeModelChoice>, String> {
        Ok(run(self.host.source_control_writer_model())?.map(|m| convert::model_choice(&m)))
    }

    pub fn set_source_control_writer_model(
        &self,
        choice: Option<BridgeModelChoice>,
    ) -> Result<(), String> {
        let choice = choice.map(convert::to_model_choice).transpose()?;
        run(self.host.set_source_control_writer_model(choice.as_ref()))
    }

    pub fn set_text_generation_model(&self, choice: BridgeModelChoice) -> Result<(), String> {
        run(self
            .host
            .set_text_generation_model(&convert::to_model_choice(choice)?))
    }

    pub fn favorites(&self) -> Result<Vec<BridgeModelFavorite>, String> {
        Ok(run(self.host.favorites())?
            .into_iter()
            .map(|favorite| BridgeModelFavorite {
                provider: favorite.provider,
                model: favorite.model,
            })
            .collect())
    }

    pub fn catalog(&self, cwd: String, instance: String) -> Result<BridgeCatalog, String> {
        let catalog = run(self.host.catalog(&cwd, &instance))?;
        Ok(BridgeCatalog {
            commands: catalog
                .commands
                .into_iter()
                .map(|command| BridgeSlashCommand {
                    name: command.name,
                    description: command.description,
                })
                .collect(),
            skills: catalog
                .skills
                .into_iter()
                .map(|skill| BridgeProviderSkill {
                    name: skill.name,
                    description: skill.description,
                })
                .collect(),
        })
    }

    pub fn host_settings(&self) -> Result<BridgeHostSettings, String> {
        Ok(run(self.host.host_settings())?.into())
    }

    pub fn update_host_settings(&self, patch: BridgeHostSettingsPatch) -> Result<(), String> {
        run(self.host.update_host_settings(&patch.into()))
    }

    pub fn set_favorites(&self, favorites: Vec<BridgeModelFavorite>) -> Result<(), String> {
        let favorites: Vec<ModelFavorite> = favorites
            .into_iter()
            .map(|favorite| ModelFavorite {
                provider: favorite.provider,
                model: favorite.model,
            })
            .collect();
        run(self.host.set_favorites(&favorites))
    }

    pub fn threads(&self) -> Result<Vec<BridgeHostThread>, String> {
        let at = threads::now_ms();
        let listed = run(self.host.threads())?;
        if self.local {
            threads::observe(
                at,
                listed
                    .iter()
                    .filter(|listed| !listed.thread.archived)
                    .map(|listed| listed.thread.id.clone())
                    .collect(),
            );
        }
        Ok(listed
            .into_iter()
            .map(|listed| BridgeHostThread {
                root: listed.root,
                thread: convert::thread_summary(listed.thread),
            })
            .collect())
    }

    pub fn project(&self, root: String) -> Result<AgentProject, String> {
        let project = run(self.host.project(Path::new(&root)))?;
        Ok(AgentProject {
            project: Arc::new(project),
            root,
        })
    }
}

#[flutter_rust_bridge::frb(opaque)]
pub struct AgentProject {
    pub(crate) project: Arc<Project>,
    pub(crate) root: String,
}

impl AgentProject {
    pub fn start(
        &self,
        text: String,
        model: BridgeModelChoice,
        base: Option<String>,
        worktree: Option<String>,
        permissions: BridgePermissions,
        attachments: Vec<BridgeAttachment>,
    ) -> Result<AgentSession, String> {
        let thread = run(self.project.start(StartThread {
            text,
            model: convert::to_model_choice(model)?,
            workspace: match (base, worktree) {
                (Some(base), _) => Workspace::NewWorktree { base },
                (None, Some(path)) => Workspace::Worktree { path: path.into() },
                (None, None) => Workspace::Checkout,
            },
            permissions: permissions_of(permissions),
            message_id: None,
            attachments: attachments.into_iter().map(Attachment::from).collect(),
        }))?;
        Ok(AgentSession::new(thread, self.root.clone()))
    }

    pub fn start_built_in(
        &self,
        text: String,
        model: BridgeModelChoice,
        base: Option<String>,
        worktree: Option<String>,
        permissions: BridgePermissions,
        attachments: Vec<BridgeAttachment>,
    ) -> Result<AgentSession, String> {
        self.start_built_in_in(
            &threads::folder()?,
            text,
            model,
            base,
            worktree,
            permissions,
            attachments,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn start_built_in_in(
        &self,
        folder: &Path,
        text: String,
        model: BridgeModelChoice,
        base: Option<String>,
        worktree: Option<String>,
        permissions: BridgePermissions,
        attachments: Vec<BridgeAttachment>,
    ) -> Result<AgentSession, String> {
        let created_worktree = base.is_some();
        let session = self.start(text, model, base, worktree, permissions, attachments)?;
        if let Err(error) = threads::remember(folder, &session.id(), LIQUID_AI) {
            let _ = self.delete(session.id(), created_worktree);
            return Err(error);
        }
        Ok(session)
    }

    pub fn open(&self, id: String) -> Result<AgentSession, String> {
        let thread = run(self.project.open(&id))?;
        Ok(AgentSession::new(thread, self.root.clone()))
    }

    async fn summary(&self, id: &str) -> Result<ThreadSummary, String> {
        self.project
            .threads()
            .await?
            .into_iter()
            .find(|t| t.id == id)
            .ok_or_else(|| "This session no longer exists.".to_owned())
    }

    pub fn only_session_in_worktree(&self, id: String) -> Result<bool, String> {
        run(async {
            let summary = self.summary(&id).await?;
            self.project.only_thread_in_worktree(&summary).await
        })
    }

    pub fn delete(&self, id: String, worktree: bool) -> Result<(), String> {
        run(async {
            let summary = self.summary(&id).await?;
            self.project.delete(&summary, worktree).await
        })
    }

    pub fn archive(&self, id: String, archived: bool) -> Result<(), String> {
        run(self.project.archive(&id, archived))
    }

    pub fn rename(&self, id: String, title: String) -> Result<(), String> {
        run(self.project.rename(&id, &title))
    }

    pub fn change_thread(&self, id: String, change: BridgeThreadChange) -> Result<(), String> {
        run(self.project.change(&id, &convert::thread_change(change)))
    }

    pub fn snooze_thread(&self, id: String, until_ms: i64) -> Result<(), String> {
        let until_ms = until_ms.max(0) as u64;
        run(self.project.change(&id, &ThreadChange::Snooze { until_ms }))
    }

    pub fn search_threads(&self, query: String) -> Result<Vec<BridgeThreadMatch>, String> {
        let found = run(self.project.search(&query))?;
        Ok(found
            .into_iter()
            .map(|found| BridgeThreadMatch {
                thread_id: found.thread_id,
                snippet: found.snippet,
            })
            .collect())
    }

    pub fn git(&self) -> GitCheckout {
        GitCheckout::new(self.project.git())
    }
}

fn pump(mut events: Stream<ThreadEvent>) -> tokio::sync::mpsc::Receiver<ThreadEvent> {
    let (sender, receiver) = tokio::sync::mpsc::channel(1);
    RUNTIME.spawn(async move {
        loop {
            let next = tokio::select! {
                next = events.recv() => next,
                () = sender.closed() => return,
            };
            let Some(next) = next else { return };
            if sender.send(next).await.is_err() {
                return;
            }
        }
    });
    receiver
}

async fn subscribe_again(
    thread: &Thread,
) -> Result<Option<tokio::sync::mpsc::Receiver<ThreadEvent>>, String> {
    if thread.ended().await? {
        return Ok(None);
    }
    let (_, events) = thread.subscribe().await?;
    Ok(Some(pump(events)))
}

async fn resubscribe(
    thread: Thread,
    mut ended: tokio::sync::watch::Receiver<()>,
) -> Option<tokio::sync::mpsc::Receiver<ThreadEvent>> {
    stream::reconnect(&mut ended, || subscribe_again(&thread))
        .await?
        .ok()
        .flatten()
}

pub struct BridgeSubscription {
    pub id: i64,
    pub snapshot: BridgeSnapshot,
}

const UNSTREAMED: usize = 4;

#[flutter_rust_bridge::frb(opaque)]
pub struct AgentSession {
    pub(crate) thread: Thread,
    pub(crate) root: String,
    subscriptions: Mutex<HashMap<i64, tokio::sync::mpsc::Receiver<ThreadEvent>>>,
    last_subscription: AtomicI64,
    credit: Arc<stream::Credit>,
    ended: tokio::sync::watch::Sender<()>,
    servers: Mutex<Option<Watch<Vec<LocalServer>>>>,
    automations: Mutex<Option<Watch<Vec<Automation>>>>,
    servers_generation: stream::Generation,
    automations_generation: stream::Generation,
    terminal_generations: Mutex<HashMap<String, stream::Generation>>,
    lineage: Mutex<Option<LineageChanges>>,
    events_generation: stream::Generation,
    lineage_generation: stream::Generation,
}

impl Drop for AgentSession {
    fn drop(&mut self) {
        self.credit.close();
    }
}

impl AgentSession {
    #[flutter_rust_bridge::frb(ignore)]
    pub fn follow(thread: Thread, root: String) -> Self {
        Self::new(thread, root)
    }

    fn new(thread: Thread, root: String) -> Self {
        Self {
            thread,
            root,
            subscriptions: Mutex::default(),
            last_subscription: AtomicI64::default(),
            credit: Arc::default(),
            ended: tokio::sync::watch::channel(()).0,
            servers: Mutex::default(),
            automations: Mutex::default(),
            servers_generation: stream::Generation::default(),
            automations_generation: stream::Generation::default(),
            terminal_generations: Mutex::default(),
            lineage: Mutex::default(),
            events_generation: stream::Generation::default(),
            lineage_generation: stream::Generation::default(),
        }
    }

    pub fn id(&self) -> String {
        self.thread.id().to_owned()
    }

    pub fn built_in(&self) -> Result<bool, String> {
        self.built_in_in(&threads::folder()?)
    }

    pub(crate) fn built_in_in(&self, folder: &Path) -> Result<bool, String> {
        Ok(threads::profile_of(folder, &self.id())
            .is_some_and(|profile| profile.as_str() == LIQUID_AI))
    }

    pub fn title(&self) -> Result<String, String> {
        run(self.thread.title())
    }

    pub fn worktree(&self) -> Result<Option<String>, String> {
        Ok(run(self.thread.worktree())?.map(|path| path.to_string_lossy().into_owned()))
    }

    pub fn subscribe(&self) -> Result<BridgeSubscription, String> {
        let (snapshot, events) = run(self.thread.subscribe())?;
        let id = self.last_subscription.fetch_add(1, Ordering::Relaxed) + 1;
        let mut subscriptions = self
            .subscriptions
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        subscriptions.insert(id, pump(events));
        while subscriptions.len() > UNSTREAMED {
            let oldest = *subscriptions.keys().min().expect("the map is not empty");
            subscriptions.remove(&oldest);
        }
        drop(subscriptions);
        Ok(BridgeSubscription {
            id,
            snapshot: convert::snapshot(snapshot),
        })
    }

    pub fn events(&self, id: i64, sink: StreamSink<BridgeEvent>) -> Result<(), String> {
        attach(sink, |deliver| self.events_with(id, deliver))
    }

    #[flutter_rust_bridge::frb(ignore)]
    pub fn events_with(
        &self,
        id: i64,
        deliver: impl FnMut(BridgeEvent) -> bool + Send + 'static,
    ) -> Result<(), String> {
        let receiver = self
            .subscriptions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&id)
            .ok_or_else(|| "This subscription is not open.".to_owned())?;
        self.spawn_stream(receiver, deliver, Some(self.events_generation.replace()));
        Ok(())
    }

    pub fn events_stop(&self) {
        self.events_generation.stop();
    }

    #[flutter_rust_bridge::frb(ignore)]
    pub fn forward(
        &self,
        deliver: impl FnMut(BridgeEvent) -> bool + Send + 'static,
    ) -> Result<BridgeSnapshot, String> {
        let (snapshot, events) = run(self.thread.subscribe())?;
        self.spawn_stream(pump(events), deliver, None);
        Ok(convert::snapshot(snapshot))
    }

    fn spawn_stream(
        &self,
        receiver: tokio::sync::mpsc::Receiver<ThreadEvent>,
        deliver: impl FnMut(BridgeEvent) -> bool + Send + 'static,
        replaced: Option<tokio::sync::watch::Receiver<u64>>,
    ) {
        let thread = self.thread.clone();
        let ended = self.ended.subscribe();
        let forwarding = stream::forward(
            receiver,
            move || resubscribe(thread.clone(), ended.clone()),
            self.credit.clone(),
            deliver,
        );
        RUNTIME.spawn(async move {
            match replaced {
                Some(mut replaced) => {
                    until_ended(&mut replaced, forwarding).await;
                }
                None => forwarding.await,
            }
        });
    }

    pub fn confirm_applied(&self, applied: i64) {
        self.credit.confirm(u64::try_from(applied).unwrap_or(0));
    }

    pub fn snapshot(&self) -> Result<BridgeSnapshot, String> {
        self.credit.begin_snapshot();
        let snapshot = run(self.thread.snapshot()).map(convert::snapshot);
        self.credit
            .end_snapshot(snapshot.as_ref().ok().map(|snapshot| snapshot.sequence));
        snapshot
    }

    pub fn send(
        &self,
        text: String,
        steer: bool,
        attachments: Vec<BridgeAttachment>,
        review_comments: Vec<BridgeReviewComment>,
    ) -> Result<(), String> {
        let attachments: Vec<Attachment> = attachments.into_iter().map(Attachment::from).collect();
        let review_comments: Vec<ReviewComment> = review_comments
            .into_iter()
            .map(ReviewComment::from)
            .collect();
        run(self
            .thread
            .send_with(&text, steer, &attachments, &review_comments))
    }

    pub fn stop(&self) -> Result<(), String> {
        run(self.thread.stop())
    }

    pub fn turns(&self) -> Result<Vec<BridgeTurn>, String> {
        Ok(run(self.thread.turns())?
            .into_iter()
            .map(convert::turn)
            .collect())
    }

    pub fn turn_changes(
        &self,
        from: i64,
        to: i64,
        hide_whitespace: bool,
    ) -> Result<Vec<BridgeFileChange>, String> {
        let diff = self.range_diff(from, to, hide_whitespace)?;
        Ok(convert::diff_files(&diff)
            .into_iter()
            .map(|(file, _)| file)
            .collect())
    }

    pub fn turn_patch(
        &self,
        from: i64,
        to: i64,
        path: String,
        hide_whitespace: bool,
    ) -> Result<String, String> {
        let diff = self.range_diff(from, to, hide_whitespace)?;
        Ok(convert::diff_files(&diff)
            .into_iter()
            .find(|(file, _)| file.path == path)
            .map(|(_, patch)| patch)
            .unwrap_or_default())
    }

    fn range_diff(&self, from: i64, to: i64, hide_whitespace: bool) -> Result<String, String> {
        let from = u64::try_from(from)
            .ok()
            .filter(|turn| *turn > 0)
            .ok_or_else(|| "Turns start at 1.".to_owned())?;
        let to = u64::try_from(to).map_err(|_| "Turns start at 1.".to_owned())?;
        run(self.thread.diff(from, to, hide_whitespace))
    }

    pub fn revert(&self, turn: i64, restore_files: bool) -> Result<String, String> {
        let turn = u64::try_from(turn).map_err(|_| "Turns start at 1.".to_owned())?;
        run(self.thread.revert(turn, restore_files))
    }

    pub fn fork(&self, turn: i64) -> Result<String, String> {
        let turn = u64::try_from(turn).map_err(|_| "Turns start at 1.".to_owned())?;
        run(self.thread.fork(turn))
    }

    pub fn respond(&self, request: String, decision: String) -> Result<(), String> {
        run(self
            .thread
            .respond(&meta_harness_core::RequestId(request), &decision))
    }

    pub fn answer(
        &self,
        request: String,
        answers: Vec<BridgeQuestionAnswer>,
    ) -> Result<(), String> {
        let asked = run(self.thread.snapshot())?
            .requests
            .into_iter()
            .find_map(|pending| match pending.request {
                meta_harness_core::Request::Questions(questions) if pending.id.0 == request => {
                    Some(questions)
                }
                _ => None,
            })
            .unwrap_or_default();
        let answers: Vec<(String, Vec<String>)> = answers
            .into_iter()
            .map(|a| {
                let values = convert::answer_values(&asked, &a.question, a.values, a.typed);
                (a.question, values)
            })
            .collect();
        run(self
            .thread
            .answer(&meta_harness_core::RequestId(request), &answers))
    }

    pub fn dismiss(&self, request: String) -> Result<(), String> {
        run(self.thread.dismiss(&meta_harness_core::RequestId(request)))
    }

    pub fn statistics(&self) -> Result<BridgeStatistics, String> {
        run(self.thread.statistics()).map(convert::statistics)
    }

    pub fn context(&self) -> Result<Option<BridgeContext>, String> {
        Ok(run(self.thread.context())?.map(convert::context))
    }

    pub fn model(&self) -> Result<Option<BridgeModelChoice>, String> {
        Ok(run(self.thread.model())?.map(|m| convert::model_choice(&m)))
    }

    pub fn set_model(&self, model: BridgeModelChoice) -> Result<(), String> {
        run(self.thread.set_model(&convert::to_model_choice(model)?))
    }

    pub fn set_permissions(&self, permissions: BridgePermissions) -> Result<(), String> {
        run(self.thread.set_permissions(permissions_of(permissions)))
    }

    pub fn send_queued_now(&self, turn: i64) -> Result<(), String> {
        run(self
            .thread
            .send_queued_now(u64::try_from(turn).unwrap_or(0)))
    }

    pub fn edit_queued(&self, turn: i64, text: String) -> Result<(), String> {
        run(self
            .thread
            .edit_queued(u64::try_from(turn).unwrap_or(0), &text))
    }

    pub fn cancel_queued(&self, turn: i64) -> Result<(), String> {
        run(self.thread.cancel_queued(u64::try_from(turn).unwrap_or(0)))
    }

    pub fn git(&self) -> GitCheckout {
        GitCheckout::new(self.thread.git())
    }

    pub fn set_branch(&self, branch: String, worktree: Option<String>) -> Result<(), String> {
        run(self
            .thread
            .set_branch(&branch, worktree.as_deref().map(Path::new)))
    }

    pub fn servers_subscribe(&self) -> Result<Vec<BridgeLocalServer>, String> {
        let watch = run(self.thread.servers())?;
        let current = convert::local_servers(watch.current());
        *self.servers.lock().unwrap_or_else(PoisonError::into_inner) = Some(watch);
        Ok(current)
    }

    pub fn servers_events(&self, sink: StreamSink<Vec<BridgeLocalServer>>) -> Result<(), String> {
        attach(sink, |deliver| self.servers_with(deliver))
    }

    #[flutter_rust_bridge::frb(ignore)]
    pub fn servers_with(
        &self,
        mut deliver: impl FnMut(Vec<BridgeLocalServer>) -> bool + Send + 'static,
    ) -> Result<(), String> {
        let watch = self
            .servers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
            .ok_or_else(|| "Subscribe to the servers before streaming them.".to_owned())?;
        let thread = self.thread.clone();
        let mut ended = self.servers_generation.replace();
        RUNTIME.spawn(async move {
            stream::follow_watch(
                watch,
                &mut ended,
                || thread.servers(),
                |servers| deliver(convert::local_servers(servers)),
            )
            .await;
        });
        Ok(())
    }

    pub fn servers_stop(&self) {
        self.servers_generation.stop();
    }

    pub fn stop_server(&self, pid: i64, port: i64) -> Result<(), String> {
        let pid =
            u32::try_from(pid).map_err(|_| "This server has no process to stop.".to_owned())?;
        let port = u16::try_from(port).map_err(|_| "This server has no port.".to_owned())?;
        run(self.thread.stop_server(pid, port))
    }

    pub fn automations_subscribe(&self) -> Result<Vec<BridgeAutomation>, String> {
        let watch = run(self.thread.automations())?;
        let current = convert::automations(watch.current());
        *self
            .automations
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(watch);
        Ok(current)
    }

    pub fn automations_events(
        &self,
        sink: StreamSink<Vec<BridgeAutomation>>,
    ) -> Result<(), String> {
        attach(sink, |deliver| self.automations_with(deliver))
    }

    #[flutter_rust_bridge::frb(ignore)]
    pub fn automations_with(
        &self,
        mut deliver: impl FnMut(Vec<BridgeAutomation>) -> bool + Send + 'static,
    ) -> Result<(), String> {
        let watch = self
            .automations
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
            .ok_or_else(|| "Subscribe to the automations before streaming them.".to_owned())?;
        let thread = self.thread.clone();
        let mut ended = self.automations_generation.replace();
        RUNTIME.spawn(async move {
            stream::follow_watch(
                watch,
                &mut ended,
                || thread.automations(),
                |tasks| deliver(convert::automations(tasks)),
            )
            .await;
        });
        Ok(())
    }

    pub fn automations_stop(&self) {
        self.automations_generation.stop();
    }

    pub fn set_automation_enabled(&self, id: String, enabled: bool) -> Result<(), String> {
        run(self.thread.set_automation_enabled(&id, enabled))
    }

    pub fn run_automation_now(&self, id: String) -> Result<(), String> {
        run(self.thread.run_automation_now(&id))
    }

    pub fn visit(&self) -> Result<(), String> {
        run(self.thread.visit())
    }

    pub fn lineage_subscribe(&self) -> Result<BridgeLineage, String> {
        let changes = run(self.thread.lineage_changes())?;
        let lineage = run(self.thread.lineage())?;
        *self.lineage.lock().unwrap_or_else(PoisonError::into_inner) = Some(changes);
        Ok(convert::lineage(lineage))
    }

    pub fn lineage_events(&self, sink: StreamSink<BridgeLineage>) -> Result<(), String> {
        attach_results(sink, |deliver| self.lineage_with(deliver))
    }

    #[flutter_rust_bridge::frb(ignore)]
    pub fn lineage_with(
        &self,
        mut deliver: impl FnMut(Result<BridgeLineage, String>) -> bool + Send + 'static,
    ) -> Result<(), String> {
        let mut changes = self
            .lineage
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
            .ok_or_else(|| "Subscribe to the lineage before streaming it.".to_owned())?;
        let thread = self.thread.clone();
        let mut ended = self.lineage_generation.replace();
        RUNTIME.spawn(async move {
            loop {
                match until_ended(&mut ended, changes.changed()).await {
                    None => break,
                    Some(true) => {
                        if until_ended(&mut ended, tokio::time::sleep(LINEAGE_SETTLE))
                            .await
                            .is_none()
                        {
                            break;
                        }
                    }
                    Some(false) => {
                        match stream::reconnect(&mut ended, || thread.lineage_changes()).await {
                            None => break,
                            Some(Ok(reopened)) => changes = reopened,
                            Some(Err(error)) => {
                                deliver(Err(error));
                                break;
                            }
                        }
                    }
                }
                let delivered = match until_ended(&mut ended, thread.lineage()).await {
                    Some(Ok(lineage)) => deliver(Ok(convert::lineage(lineage))),
                    Some(Err(error)) if meta_harness_core::remote::connection_lost(&error) => true,
                    Some(Err(error)) => deliver(Err(error)),
                    None => break,
                };
                if !delivered {
                    break;
                }
            }
        });
        Ok(())
    }

    pub fn lineage_stop(&self) {
        self.lineage_generation.stop();
    }

    pub fn merge_back(&self) -> Result<(), String> {
        run(self.thread.merge_back())
    }

    pub fn disconnect(&self) -> Result<(), String> {
        run(self.thread.disconnect())
    }

    pub fn stop_subagent(&self, id: String) -> Result<(), String> {
        run(self.thread.stop_subagent(&id))
    }

    pub fn usage_limits(&self) -> Result<Option<BridgeUsageLimits>, String> {
        Ok(run(self.thread.usage_limits())?.map(convert::usage_limits))
    }

    pub fn editors(&self) -> Result<Vec<String>, String> {
        run(self.thread.editors())
    }

    pub fn repositories(&self) -> Result<Vec<BridgeRepository>, String> {
        Ok(convert::repositories(run(self.thread.repositories())?))
    }

    pub fn project_scripts(&self) -> Result<Vec<BridgeProjectScript>, String> {
        Ok(convert::project_scripts(run(self
            .thread
            .project_scripts())?))
    }

    pub fn open_in_editor(&self, editor: String) -> Result<(), String> {
        run(self.thread.open_in_editor(&editor))
    }

    pub fn terminal_open(&self, terminal: String, cols: i64, rows: i64) -> Result<(), String> {
        let (cols, rows) = grid(cols, rows)?;
        run(self.thread.terminal_open(&terminal, cols, rows))
    }

    pub fn terminal_write(&self, terminal: String, data: String) -> Result<(), String> {
        run(self.thread.terminal_write(&terminal, &data))
    }

    pub fn terminal_resize(&self, terminal: String, cols: i64, rows: i64) -> Result<(), String> {
        let (cols, rows) = grid(cols, rows)?;
        run(self.thread.terminal_resize(&terminal, cols, rows))
    }

    pub fn terminal_clear(&self, terminal: String) -> Result<(), String> {
        run(self.thread.terminal_clear(&terminal))
    }

    pub fn terminal_close(&self, terminal: String) -> Result<(), String> {
        run(self.thread.terminal_close(&terminal))
    }

    pub fn terminal_events(
        &self,
        terminal: String,
        cols: i64,
        rows: i64,
        sink: StreamSink<BridgeTerminalEvent>,
    ) -> Result<(), String> {
        let (cols, rows) = grid(cols, rows)?;
        let mut ended = self
            .terminal_generations
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(terminal.clone())
            .or_default()
            .replace();
        let thread = self.thread.clone();
        attach_results(sink, move |mut deliver| {
            RUNTIME.spawn(async move {
                let mut events = match thread.terminal_events(&terminal, cols, rows).await {
                    Ok(events) => events,
                    Err(error) => {
                        deliver(Err(error));
                        return;
                    }
                };
                while let Some(Some(event)) = until_ended(&mut ended, events.recv()).await {
                    if !deliver(Ok(BridgeTerminalEvent::from(event))) {
                        return;
                    }
                }
            });
            Ok(())
        })
    }

    pub fn terminal_stop(&self, terminal: String) {
        if let Some(generation) = self
            .terminal_generations
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&terminal)
        {
            generation.stop();
        }
    }

    pub fn files_list(&self, directory: Option<String>) -> Result<BridgeFileListing, String> {
        run(self.thread.list_files(directory.as_deref())).map(BridgeFileListing::from)
    }

    pub fn files_read(&self, path: String) -> Result<BridgeFileContents, String> {
        run(self.thread.read_file(&path)).map(BridgeFileContents::from)
    }

    pub fn files_asset(&self, path: String) -> Result<BridgeFileAsset, String> {
        run(self.thread.read_asset(&path)).map(crate::convert::file_asset)
    }

    pub fn files_save(&self, path: String) -> Result<String, String> {
        let file = BridgeFileContents::from(run(self.thread.read_file(&path))?);
        let downloads = download_dir().ok_or("No Downloads folder was found.")?;
        let name = path.rsplit('/').next().unwrap_or(&path);
        crate::api::files::save_contents(&downloads, name, &file)
            .map(|saved| saved.to_string_lossy().into_owned())
    }

    pub fn files_search(
        &self,
        query: String,
        limit: i64,
        case_sensitive: bool,
        whole_word: bool,
        regex: bool,
    ) -> Result<BridgeContentSearch, String> {
        let query = meta_harness_core::ContentQuery {
            query,
            limit: u64::try_from(limit).unwrap_or(200),
            case_sensitive,
            whole_word,
            regex,
        };
        run(self.thread.search_files(query)).map(BridgeContentSearch::from)
    }

    pub fn host_resources(&self) -> Result<BridgeHostResources, String> {
        Ok(convert::host_resources(run(self.thread.host_resources())?))
    }

    pub fn export_record(&self, host: String, day: String) -> Result<String, String> {
        let downloads = download_dir().ok_or("No Downloads folder was found.")?;
        self.export_record_to(&downloads, &host, &day)
            .map(|folder| folder.to_string_lossy().into_owned())
    }

    #[flutter_rust_bridge::frb(ignore)]
    pub(crate) fn export_record_to(
        &self,
        downloads: &Path,
        host: &str,
        day: &str,
    ) -> Result<PathBuf, String> {
        let thread = run(self.thread.record())?;
        let turns = run(self.thread.turns())?;
        let harness = self.model()?.map(|m| m.instance);
        let record = serde_json::json!({
            "schema": "watershed-session-record-v2",
            "host": host,
            "harness": harness,
            "project": self.root,
            "branch": thread["thread"]["branch"],
            "turns": turns.iter().map(|t| serde_json::json!({
                "number": t.number,
                "status": match t.status {
                    TurnStatus::Queued => "queued",
                    TurnStatus::Running => "running",
                    TurnStatus::Completed => "completed",
                    TurnStatus::Aborted => "aborted",
                },
                "startedMs": t.started_ms,
                "endedMs": t.ended_ms,
                "files": t.files.iter().map(|f| serde_json::json!({
                    "path": f.path, "kind": f.kind, "added": f.added, "removed": f.removed,
                })).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        });
        write_folder(downloads, &record_name(&self.title()?, day), |folder| {
            let write = |name: &str, text: String| {
                std::fs::write(folder.join(name), text)
                    .map_err(|error| format!("could not write {name}: {error}"))
            };
            write(THREAD_FILE, thread.to_string())?;
            write("record.json", format!("{record:#}"))?;
            write("README.txt", README.to_owned())
        })
    }
}
