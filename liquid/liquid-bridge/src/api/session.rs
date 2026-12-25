use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::Duration;

use meta_harness_core::remote::{Host, Preview, Project, Stream, Thread};
use meta_harness_core::{
    Attachment, Automation, LineageChanges, LocalServer, ModelFavorite, Outgoing,
    PreviewAnnotation, PreviewElement, PreviewRect, PreviewStyleChange, ProviderStatusKey, Reach,
    Resumed, ReviewComment, StartThread, StreamPoint, ThreadChange, ThreadEvent, ThreadReference,
    ThreadSummary, TurnStatus, Watch, Workspace, default_home, from_visible, visible,
    visible_lines, visible_name,
};
use tokio::runtime::{Runtime, RuntimeFlavor};

use crate::api::agents::{bridge_permissions, permissions_of};
use crate::api::attachments::{BridgeAttachment, BridgeAttachmentKind};
use crate::api::details::{
    BridgeAutomation, BridgeDelivery, BridgeHostResources, BridgeLineage, BridgeLocalServer,
    BridgeProjectScript, BridgeRepository, BridgeUsageLimits,
};
use crate::api::events::{BridgeEvent, BridgeEventKind, BridgeFilePatch, BridgeTurnDiff};
use crate::api::file_database::FileDatabase;
use crate::api::files::{
    BridgeContentSearch, BridgeFileAsset, BridgeFileContents, BridgeFileListing,
};
use crate::api::git::GitCheckout;
use crate::api::host_notices::BridgeProviderUpdate;
use crate::api::host_settings::{BridgeHostSettings, BridgeHostSettingsPatch};
use crate::api::provider_setup::BridgeSetupOffer;
use crate::api::record::{README, THREAD_FILE, download_dir, record_name, write_folder};
use crate::api::terminal::{BridgeTerminalEvent, grid};
use crate::api::thread::{
    BridgeContext, BridgeEarlierItems, BridgeSnapshot, BridgeStatistics, BridgeTurn,
};
use crate::api::thread_tools::{BridgeSetChoice, BridgeToolChanges};
use crate::api::usage::BridgeProviderLimits;
use crate::convert;
use crate::frb_generated::StreamSink;
use crate::keys::{DeviceTokens, Tokens};
use crate::linked::Linked;
use crate::mirror::Mirror;
use crate::state::locked;
use crate::stream::{self, Missed, Opened, attach, attach_results, next_item, until_ended};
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeThreadReference {
    pub environment: String,
    pub thread: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgePreviewAnnotation {
    pub page_url: String,
    pub page_title: Option<String>,
    pub comment: String,
    pub elements: Vec<BridgePreviewElement>,
    pub region_count: u32,
    pub stroke_count: u32,
    pub screenshot: Option<String>,
    pub style_changes: Vec<BridgeStyleChange>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeStyleChange {
    pub target_id: String,
    pub selector: Option<String>,
    pub property: String,
    pub previous_value: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgePreviewElement {
    pub id: String,
    pub selector: Option<String>,
    pub tag_name: String,
    pub html_preview: String,
    pub styles: String,
    pub rect: BridgePreviewRect,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BridgePreviewRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl From<BridgePreviewAnnotation> for PreviewAnnotation {
    fn from(annotation: BridgePreviewAnnotation) -> Self {
        Self {
            page_url: annotation.page_url,
            page_title: annotation.page_title,
            comment: annotation.comment,
            elements: annotation
                .elements
                .into_iter()
                .map(PreviewElement::from)
                .collect(),
            region_count: annotation.region_count,
            stroke_count: annotation.stroke_count,
            screenshot: annotation.screenshot,
            style_changes: annotation
                .style_changes
                .into_iter()
                .map(|change| PreviewStyleChange {
                    target_id: change.target_id,
                    selector: change.selector,
                    property: change.property,
                    previous_value: change.previous_value,
                    value: change.value,
                })
                .collect(),
        }
    }
}

impl From<BridgePreviewElement> for PreviewElement {
    fn from(element: BridgePreviewElement) -> Self {
        Self {
            id: element.id,
            selector: element.selector,
            tag_name: element.tag_name,
            html_preview: element.html_preview,
            styles: element.styles,
            rect: PreviewRect::from(element.rect),
        }
    }
}

impl From<BridgePreviewRect> for PreviewRect {
    fn from(rect: BridgePreviewRect) -> Self {
        Self {
            x: rect.x,
            y: rect.y,
            width: rect.width,
            height: rect.height,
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
    pub driver: String,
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

#[flutter_rust_bridge::frb]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeProviderStatus {
    pub instance: String,
    pub name: String,
    pub enabled: bool,
    pub status: BridgeProviderStatusKey,
    pub headline: String,
    pub detail: Option<String>,
    pub version: Option<String>,
    pub driver: String,
    pub usage_access: Option<bool>,
    pub update: Option<BridgeProviderUpdate>,
    pub problem: Option<BridgeProviderProblem>,
    pub setup: Option<BridgeSetupOffer>,
    pub custom_models: Option<Vec<String>>,
    #[frb(default = false)]
    pub removable: bool,
    pub unused_home: Option<BridgeUnusedHome>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct BridgeMcpSignInPage {
    pub provider_thread: String,
    pub url: Option<String>,
    pub signed_in_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeUnusedHome {
    pub folder: String,
    pub holds: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeProviderProblem {
    pub title: String,
    pub message: String,
    pub warning: bool,
}

#[flutter_rust_bridge::frb]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeModel {
    pub id: String,
    pub name: String,
    pub short_name: Option<String>,
    pub sub_provider: Option<String>,
    #[frb(default = false)]
    pub is_new: bool,
    #[frb(default = false)]
    pub is_legacy: bool,
    pub options: Vec<BridgeModelOption>,
}

#[flutter_rust_bridge::frb]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeModelOption {
    pub id: String,
    pub label: String,
    pub role: Option<String>,
    #[frb(default = false)]
    pub toggle: bool,
    pub choices: Vec<String>,
    pub labels: Vec<String>,
    #[frb(default = "const []")]
    pub descriptions: Vec<String>,
    pub default: Option<String>,
    pub current: Option<String>,
}

#[flutter_rust_bridge::frb]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeModelChoice {
    pub instance: String,
    pub model: String,
    pub option_ids: Vec<String>,
    pub values: Vec<String>,
    #[frb(default = "const []")]
    pub toggle_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeModelFallback {
    pub choice: BridgeModelChoice,
    pub provider: String,
    pub resets_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeModelFavorite {
    pub provider: String,
    pub model: String,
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

#[flutter_rust_bridge::frb]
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
    pub regenerating_title: bool,
    pub pull_request: Option<BridgeThreadPullRequest>,
    pub links: Option<Vec<crate::api::git::BridgeLinkedPullRequest>>,
    pub issues: Option<Vec<crate::api::git::BridgeLinkedIssue>>,
    pub signals: BridgeThreadSignals,
    pub provider: Option<String>,
    pub model: Option<String>,
    #[frb(default = "const []")]
    pub earlier_providers: Vec<String>,
    #[frb(default = false)]
    pub reaches_lost: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BridgeThreadSignals {
    pub child: bool,
    pub side_chat_of: Option<String>,
    pub provider_subagent: bool,
    pub subagents: u32,
    pub terminals: u32,
    pub request: Option<String>,
    pub run: Option<String>,
    pub failed_run: bool,
    pub finished_ms: Option<i64>,
    pub quiet: bool,
    pub background_wake: bool,
    pub auto_settle_off: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeThreadPullRequest {
    pub number: i64,
    pub state: BridgePullRequestState,
    pub checks: BridgeChecksState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgePullRequestState {
    Open,
    Draft,
    Merged,
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeChecksState {
    Passing,
    Failing,
    Running,
    None,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BridgeThreadPlacement {
    pub pinned: bool,
    pub pin_order_key: Option<String>,
    pub created_ms: Option<i64>,
    pub inbox_ms: Option<i64>,
    pub sent_ms: Option<i64>,
    pub working: bool,
    pub working_since_ms: Option<i64>,
    pub settled: bool,
    pub settled_ms: Option<i64>,
    pub snoozed_until_ms: Option<i64>,
    pub raised_hand: bool,
    pub completed_run: bool,
    pub active_order_key: String,
    pub ordered: bool,
    pub unsettled_ms: Option<i64>,
    pub snoozed_ms: Option<i64>,
    pub raised_ms: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeThreadChange {
    Pin,
    Unpin,
    Settle,
    Unsettle,
    Unsnooze,
    MarkUnread,
    RegenerateTitle,
    AutoSettle,
    NeverAutoSettle,
    TurnIntoProject,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeThreadUndo {
    Settle,
    Snooze,
    Unpin,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeThreadMatch {
    pub thread_id: String,
    pub snippet: String,
    pub from_person: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeThreadState {
    PendingApproval,
    AwaitingInput,
    NeedsYou,
    SettingUp,
    Connecting,
    Working,
    Waiting,
    Limited,
    Failed,
    PlanReady,
    Completed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeQuestionAnswer {
    pub question: String,
    pub values: Vec<String>,
    pub typed: bool,
}

#[derive(Clone, PartialEq, Eq)]
pub struct BridgeSecretValue {
    pub field: String,
    pub value: String,
}

impl std::fmt::Debug for BridgeSecretValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BridgeSecretValue")
            .field("field", &self.field)
            .finish_non_exhaustive()
    }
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

type Opener =
    fn(Host) -> std::pin::Pin<Box<dyn Future<Output = Result<Stream<()>, String>> + Send>>;

#[flutter_rust_bridge::frb(opaque)]
pub struct AgentHost {
    pub(crate) host: Host,
    pub(crate) linked: Option<Linked>,
    announcements: stream::Generation,
    thread_changes: stream::Generation,
    pub(crate) notices: stream::Generation,
    pub(crate) scheduled_tasks: stream::Generation,
    pub(crate) provider_setups: Arc<Mutex<HashMap<String, tokio::sync::watch::Sender<()>>>>,
}

impl AgentHost {
    pub fn connect(home: Option<String>) -> Result<Self, String> {
        let (folder, found) = match home {
            Some(home) => (PathBuf::from(home), "from META_HARNESS_HOME"),
            None => (default_home()?, "from the default folder"),
        };
        let host = run(Host::connect(&folder, "liquid"))
            .map_err(|error| format!("{error} Liquid looked in {} ({found}).", folder.display()))?;
        Ok(Self {
            host,
            linked: None,
            announcements: stream::Generation::default(),
            thread_changes: stream::Generation::default(),
            notices: stream::Generation::default(),
            scheduled_tasks: stream::Generation::default(),
            provider_setups: Arc::default(),
        })
    }

    pub fn connect_remote(address: String) -> Result<Self, String> {
        Self::connect_remote_with(&DeviceTokens {}, &address)
    }

    pub(crate) fn connect_remote_with(tokens: &dyn Tokens, address: &str) -> Result<Self, String> {
        let token = tokens.read(address)?.ok_or_else(|| {
            format!("Liquid holds no device token for {address}; forget that agent host and pair it again.")
        })?;
        let host = run(Host::connect_to(address, &token, "liquid"))?;
        Ok(Self {
            host,
            linked: Some(Linked::new(address, &token)),
            announcements: stream::Generation::default(),
            thread_changes: stream::Generation::default(),
            notices: stream::Generation::default(),
            scheduled_tasks: stream::Generation::default(),
            provider_setups: Arc::default(),
        })
    }

    pub(crate) fn answers_devices(&self) -> Result<(), String> {
        run(self.host.status()).map(drop)
    }

    pub fn agent_announcements(&self, sink: StreamSink<BridgeEvent>) -> Result<(), String> {
        attach(sink, |deliver| self.agent_announcements_with(deliver))
    }

    #[flutter_rust_bridge::frb(ignore)]
    pub fn agent_announcements_with(
        &self,
        mut deliver: impl FnMut(BridgeEvent) -> bool + Send + 'static,
    ) -> Result<(), String> {
        let open: Opener = |host| Box::pin(async move { host.agent_announcements().await });
        self.repeat(&self.announcements, open, move || {
            deliver(convert::event(BridgeEventKind::AgentChanged, 0))
        });
        Ok(())
    }

    pub fn thread_changes(&self, sink: StreamSink<BridgeEvent>) -> Result<(), String> {
        attach(sink, |deliver| self.thread_changes_with(deliver))
    }

    #[flutter_rust_bridge::frb(ignore)]
    pub fn thread_changes_with(
        &self,
        mut deliver: impl FnMut(BridgeEvent) -> bool + Send + 'static,
    ) -> Result<(), String> {
        let open: Opener = |host| Box::pin(async move { host.thread_changes().await });
        self.repeat(&self.thread_changes, open, move || {
            deliver(convert::event(BridgeEventKind::ThreadsChanged, 0))
        });
        Ok(())
    }

    fn repeat(
        &self,
        generation: &stream::Generation,
        open: Opener,
        mut deliver: impl FnMut() -> bool + Send + 'static,
    ) {
        let host = self.host.clone();
        let mut ended = generation.replace();
        RUNTIME.spawn(async move {
            let Some(Ok(mut signals)) = stream::reconnect(&mut ended, || open(host.clone())).await
            else {
                return;
            };
            loop {
                match stream::until_ended(&mut ended, signals.recv()).await {
                    None => return,
                    Some(Ok(Some(()))) => {}
                    Some(Ok(None) | Err(_)) => {
                        match stream::reconnect(&mut ended, || open(host.clone())).await {
                            Some(Ok(reopened)) => signals = reopened,
                            _ => return,
                        }
                    }
                }
                if !deliver() {
                    return;
                }
            }
        });
    }

    pub fn thread_changes_stop(&self) {
        self.thread_changes.stop();
    }

    pub fn search_threads(&self, query: String) -> Result<Vec<BridgeThreadMatch>, String> {
        let found = run(self.host.search_threads(&query))?;
        Ok(found
            .into_iter()
            .map(|found| BridgeThreadMatch {
                thread_id: found.thread_id,
                snippet: visible(&found.snippet),
                from_person: found.from_person,
            })
            .collect())
    }

    pub fn agent_announcements_stop(&self) {
        self.announcements.stop();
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
                driver: status.driver,
                usage_access: status.usage_access,
                update: status.update.mirror(),
                problem: status.problem.map(|problem| BridgeProviderProblem {
                    title: visible_name(&problem.title),
                    message: visible_lines(&problem.message),
                    warning: problem.warning,
                }),
                setup: status.setup.mirror(),
                custom_models: status
                    .custom_models
                    .map(|models| models.iter().map(|model| visible_name(model)).collect()),
                removable: status.removable,
                unused_home: status.unused_home.map(|unused| BridgeUnusedHome {
                    folder: visible_name(&unused.folder),
                    holds: unused.holds,
                }),
            })
            .collect())
    }

    pub fn refresh_provider(&self, instance: String) -> Result<(), String> {
        run(self.host.refresh_provider(&instance))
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

    pub fn store_pasted_key(
        &self,
        thread: String,
        value: String,
    ) -> Result<Option<String>, String> {
        run(self
            .host
            .store_pasted_key(&thread, meta_harness_core::Secret::from(value)))
    }

    pub fn source_control_writer_model(&self) -> Result<Option<BridgeModelChoice>, String> {
        Ok(run(self.host.source_control_writer_model())?.map(|m| convert::model_choice(&m)))
    }

    pub fn fallback_model(&self) -> Result<Option<BridgeModelChoice>, String> {
        Ok(run(self.host.fallback_model())?.map(|m| convert::model_choice(&m)))
    }

    pub fn set_fallback_model(&self, choice: Option<BridgeModelChoice>) -> Result<(), String> {
        let choice = choice.map(convert::to_model_choice).transpose()?;
        run(self.host.set_fallback_model(choice.as_ref()))
    }

    pub fn model_fallback(
        &self,
        wanted: BridgeModelChoice,
        root: Option<String>,
    ) -> Result<Option<BridgeModelFallback>, String> {
        let wanted = convert::to_model_choice(wanted)?;
        Ok(run(self.host.model_fallback(&wanted, root.as_deref()))?.map(Mirror::mirror))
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

    pub fn catalog(
        &self,
        cwd: String,
        instance: String,
        choice: BridgeSetChoice,
        changes: BridgeToolChanges,
    ) -> Result<BridgeCatalog, String> {
        let catalog = run(self
            .host
            .catalog(&cwd, &instance, choice.to_core()?, changes.mirror()))?;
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
        let live = listed
            .iter()
            .filter(|listed| !listed.thread.archived)
            .map(|listed| listed.thread.id.clone())
            .collect();
        match &self.linked {
            Some(linked) => {
                let host = String::new();
                linked.link.heard(threads::Listing { at, host, live });
            }
            None => {
                if let Some(host) = threads::host() {
                    threads::observe(threads::Listing { at, host, live });
                }
            }
        }
        Ok(listed
            .into_iter()
            .map(|listed| BridgeHostThread {
                root: listed.root,
                thread: convert::thread_summary(listed.thread),
            })
            .collect())
    }

    pub fn git(&self, root: String) -> Result<GitCheckout, String> {
        Ok(GitCheckout::new(self.host.git(Path::new(&root))?))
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

fn outgoing_of(
    attachments: Vec<BridgeAttachment>,
    review_comments: Vec<BridgeReviewComment>,
    preview_annotations: Vec<BridgePreviewAnnotation>,
    threads: Vec<BridgeThreadReference>,
) -> Outgoing {
    Outgoing {
        attachments: attachments.into_iter().map(Attachment::from).collect(),
        review_comments: review_comments
            .into_iter()
            .map(ReviewComment::from)
            .collect(),
        preview_annotations: preview_annotations
            .into_iter()
            .map(PreviewAnnotation::from)
            .collect(),
        threads: threads
            .into_iter()
            .map(|thread| ThreadReference {
                environment: thread.environment,
                thread: thread.thread,
                title: thread.title,
            })
            .collect(),
        ..Outgoing::default()
    }
}

impl AgentProject {
    #[allow(clippy::too_many_arguments)]
    pub fn start(
        &self,
        thread: String,
        text: String,
        title: Option<String>,
        model: BridgeModelChoice,
        base: Option<String>,
        branch: Option<String>,
        worktree: Option<String>,
        permissions: BridgePermissions,
        attachments: Vec<BridgeAttachment>,
        review_comments: Vec<BridgeReviewComment>,
        preview_annotations: Vec<BridgePreviewAnnotation>,
        threads: Vec<BridgeThreadReference>,
        choice: BridgeSetChoice,
        changes: BridgeToolChanges,
        passes_calls: bool,
    ) -> Result<AgentSession, String> {
        let thread = run(self.project.start(StartThread {
            text,
            model: convert::to_model_choice(model)?,
            workspace: match (base, worktree) {
                (Some(base), _) => Workspace::NewWorktree { base, branch },
                (None, Some(path)) => Workspace::Worktree { path: path.into() },
                (None, None) => Workspace::Checkout,
            },
            permissions: permissions_of(permissions),
            message_id: None,
            thread: Some(thread),
            device_calls: passes_calls,
            title,
            set: choice.to_core()?,
            changes: changes.mirror(),
            outgoing: outgoing_of(attachments, review_comments, preview_annotations, threads),
        }))?;
        Ok(AgentSession::new(thread, self.root.clone()))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn start_built_in(
        &self,
        thread: String,
        text: String,
        model: BridgeModelChoice,
        base: Option<String>,
        worktree: Option<String>,
        permissions: BridgePermissions,
        attachments: Vec<BridgeAttachment>,
        review_comments: Vec<BridgeReviewComment>,
        preview_annotations: Vec<BridgePreviewAnnotation>,
        threads: Vec<BridgeThreadReference>,
    ) -> Result<AgentSession, String> {
        self.start_built_in_in(
            &threads::folder()?,
            thread,
            text,
            model,
            base,
            worktree,
            permissions,
            attachments,
            review_comments,
            preview_annotations,
            threads,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn start_built_in_in(
        &self,
        folder: &Path,
        thread: String,
        text: String,
        model: BridgeModelChoice,
        base: Option<String>,
        worktree: Option<String>,
        permissions: BridgePermissions,
        attachments: Vec<BridgeAttachment>,
        review_comments: Vec<BridgeReviewComment>,
        preview_annotations: Vec<BridgePreviewAnnotation>,
        threads: Vec<BridgeThreadReference>,
    ) -> Result<AgentSession, String> {
        threads::remember(folder, &thread, LIQUID_AI)?;
        self.start(
            thread.clone(),
            text,
            None,
            model,
            base,
            None,
            worktree,
            permissions,
            attachments,
            review_comments,
            preview_annotations,
            threads,
            BridgeSetChoice::no_set(),
            BridgeToolChanges::default(),
            false,
        )
        .inspect_err(|_| {
            let _ = threads::forget_thread(folder, &thread);
        })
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

    pub fn delete_unused(&self, id: String) -> Result<bool, String> {
        run(self.project.delete_unused(&id))
    }

    pub fn archive(&self, id: String, archived: bool) -> Result<(), String> {
        run(self.project.archive(&id, archived))
    }

    pub fn rename(&self, id: String, title: String) -> Result<(), String> {
        run(self
            .project
            .rename(&id, &convert::thread_title_input(title)))
    }

    pub fn change_thread(&self, id: String, change: BridgeThreadChange) -> Result<(), String> {
        run(self.project.change(&id, &convert::thread_change(change)))
    }

    pub fn link_issue(
        &self,
        id: String,
        reference: crate::api::git::BridgeIssueRef,
        url: String,
        display_key: String,
        title: String,
    ) -> Result<(), String> {
        run(self
            .project
            .change(&id, &issue_link(reference, &url, &display_key, title)))
    }

    pub fn unlink_issue(
        &self,
        id: String,
        reference: crate::api::git::BridgeIssueRef,
    ) -> Result<(), String> {
        let change = ThreadChange::UnlinkIssue(crate::api::git::core_ref(reference));
        run(self.project.change(&id, &change))
    }

    pub fn link_pull_request(&self, id: String, url: String) -> Result<(), String> {
        let url = meta_harness_core::from_visible(&url);
        let change = ThreadChange::LinkPullRequest { url };
        run(self.project.change(&id, &change))
    }

    pub fn unlink_pull_request(
        &self,
        id: String,
        key: crate::api::git::BridgePullRequestKey,
    ) -> Result<(), String> {
        let change = ThreadChange::UnlinkPullRequest(crate::mirror::Mirror::mirror(key));
        run(self.project.change(&id, &change))
    }

    pub fn watch_pull_request(
        &self,
        id: String,
        key: crate::api::git::BridgePullRequestKey,
        watching: bool,
    ) -> Result<(), String> {
        let key = crate::mirror::Mirror::mirror(key);
        let change = ThreadChange::WatchPullRequest { key, watching };
        run(self.project.change(&id, &change))
    }

    pub fn reorder_thread(
        &self,
        id: String,
        pinned: bool,
        before: Option<String>,
        after: Option<String>,
    ) -> Result<(), String> {
        let change = if pinned {
            ThreadChange::ReorderPinned { before, after }
        } else {
            ThreadChange::ReorderActive { before, after }
        };
        run(self.project.change(&id, &change))
    }

    pub fn move_thread(&self, id: String, root: Option<String>) -> Result<(), String> {
        run(self.project.move_thread(&id, root.as_deref()))
    }

    pub fn snooze_thread(&self, id: String, until_ms: i64) -> Result<(), String> {
        let until_ms = until_ms.max(0) as u64;
        run(self.project.change(&id, &ThreadChange::Snooze { until_ms }))
    }

    pub fn undo_thread(
        &self,
        id: String,
        action: BridgeThreadUndo,
        before: BridgeThreadPlacement,
    ) -> Result<(), String> {
        run(self
            .project
            .change(&id, &convert::thread_undo(action, before)))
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
            let Ok(Some(next)) = next else { return };
            if sender.send(next).await.is_err() {
                return;
            }
        }
    });
    receiver
}

async fn open_stream(thread: &Thread, reach: Reach) -> Result<(BridgeSnapshot, Opened), String> {
    let (mut snapshot, events) = thread.subscribe_through(&reach).await?;
    let point = snapshot.point.take();
    let opened = Opened {
        point,
        events: pump(events),
    };
    Ok((convert::snapshot(snapshot), opened))
}

async fn open_again(
    thread: &Thread,
    point: Option<&StreamPoint>,
    reach: Reach,
) -> Result<Option<(Missed, Opened)>, String> {
    if thread.ended().await? {
        return Ok(None);
    }
    let Some(point) = point else {
        let (snapshot, opened) = open_stream(thread, reach).await?;
        return Ok(Some((Missed::Everything(Box::new(snapshot)), opened)));
    };
    let (resumed, events) = thread.resume(point, &reach).await?;
    let (missed, point) = match resumed {
        Resumed::Missed { events, point } => (Missed::Events(events), Some(point)),
        Resumed::Snapshot(mut snapshot) => {
            let point = snapshot.point.take();
            let snapshot = Box::new(convert::snapshot(*snapshot));
            (Missed::Everything(snapshot), point)
        }
    };
    let events = pump(events);
    Ok(Some((missed, Opened { point, events })))
}

async fn resubscribe(
    thread: Thread,
    point: Option<StreamPoint>,
    loaded: Arc<Mutex<stream::Loaded>>,
    mut ended: tokio::sync::watch::Receiver<()>,
) -> Option<(Missed, Opened)> {
    stream::reconnect(&mut ended, || {
        let (thread, point, loaded) = (&thread, point.as_ref(), &loaded);
        stream::through(loaded, move |reach| open_again(thread, point, reach))
    })
    .await?
    .ok()
    .flatten()
}

pub struct BridgeSubscription {
    pub id: i64,
    pub snapshot: BridgeSnapshot,
}

const UNSTREAMED: usize = 4;

#[flutter_rust_bridge::frb(sync)]
pub fn call_unanswered(error: String) -> bool {
    meta_harness_core::remote::may_pass(&error)
}

#[flutter_rust_bridge::frb(opaque)]
pub struct AgentSession {
    pub(crate) thread: Thread,
    pub(crate) root: String,
    subscriptions: Mutex<HashMap<i64, Opened>>,
    last_subscription: AtomicI64,
    credit: Arc<stream::Credit>,
    ended: tokio::sync::watch::Sender<()>,
    loaded: Arc<Mutex<stream::Loaded>>,
    servers: Mutex<Option<Watch<Vec<LocalServer>>>>,
    automations: Mutex<Option<Watch<Vec<Automation>>>>,
    servers_generation: stream::Generation,
    automations_generation: stream::Generation,
    terminal_generations: Mutex<HashMap<String, stream::Generation>>,
    pub(crate) views: Mutex<HashMap<i64, stream::View>>,
    lineage: Mutex<Option<LineageChanges>>,
    events_generation: stream::Generation,
    lineage_generation: stream::Generation,
    preview: Mutex<Option<(u16, Preview)>>,
    pub(crate) browser: super::browser::BrowserState,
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
            loaded: Arc::default(),
            servers: Mutex::default(),
            automations: Mutex::default(),
            servers_generation: stream::Generation::default(),
            automations_generation: stream::Generation::default(),
            terminal_generations: Mutex::default(),
            views: Mutex::default(),
            lineage: Mutex::default(),
            events_generation: stream::Generation::default(),
            lineage_generation: stream::Generation::default(),
            preview: Mutex::default(),
            browser: super::browser::BrowserState::default(),
        }
    }

    pub fn preview_open(&self, port: i64) -> Result<(), String> {
        let port = u16::try_from(port).map_err(|_| format!("{port} is not a port."))?;
        let mut current = self.preview.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((named, _)) = current.as_ref()
            && *named == port
        {
            return run(self.thread.preview_open(port));
        }
        current.take();
        let preview = run(self.thread.preview(port, port))?;
        *current = Some((port, preview));
        Ok(())
    }

    pub fn preview_close(&self) -> Result<(), String> {
        let current = self
            .preview
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        match current {
            Some((_, preview)) => run(preview.close()),
            None => Ok(()),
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
        run(self.thread.title()).map(convert::thread_title)
    }

    pub fn worktree(&self) -> Result<Option<String>, String> {
        Ok(run(self.thread.worktree())?.map(|path| path.to_string_lossy().into_owned()))
    }

    pub fn subscribe(&self) -> Result<BridgeSubscription, String> {
        let (snapshot, opened) = self.open()?;
        let id = self.last_subscription.fetch_add(1, Ordering::Relaxed) + 1;
        let mut subscriptions = self
            .subscriptions
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        subscriptions.insert(id, opened);
        while subscriptions.len() > UNSTREAMED {
            let oldest = *subscriptions.keys().min().expect("the map is not empty");
            subscriptions.remove(&oldest);
        }
        drop(subscriptions);
        Ok(BridgeSubscription { id, snapshot })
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
        let opened = self
            .subscriptions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&id)
            .ok_or_else(|| "This subscription is not open.".to_owned())?;
        self.spawn_stream(opened, deliver, Some(self.events_generation.replace()));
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
        let (snapshot, opened) = self.open()?;
        self.spawn_stream(opened, deliver, None);
        Ok(snapshot)
    }

    fn spawn_stream(
        &self,
        opened: Opened,
        deliver: impl FnMut(BridgeEvent) -> bool + Send + 'static,
        replaced: Option<tokio::sync::watch::Receiver<u64>>,
    ) {
        let thread = self.thread.clone();
        let ended = self.ended.subscribe();
        let loaded = self.loaded.clone();
        let forwarding = stream::forward(
            opened,
            move |point| resubscribe(thread.clone(), point, loaded.clone(), ended.clone()),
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
        let thread = &self.thread;
        let through = |reach| async move { thread.snapshot_through(&reach).await };
        let read = || run(stream::through(&self.loaded, through)).map(convert::snapshot);
        self.credit.read(read, |snapshot| snapshot.sequence)
    }

    fn open(&self) -> Result<(BridgeSnapshot, Opened), String> {
        let open = |reach| open_stream(&self.thread, reach);
        run(stream::through(&self.loaded, open))
    }

    pub fn earlier(&self, cursor: String) -> Result<BridgeEarlierItems, String> {
        let drops = locked(&self.loaded).drops;
        let read = || run(self.thread.earlier(&cursor));
        let page = self.credit.read(read, |page| convert::int(page.sequence))?;
        let mut loaded = locked(&self.loaded);
        if let Some(from) = page.from.clone().filter(|_| loaded.drops == drops) {
            loaded.reach = from;
        }
        drop(loaded);
        Ok(convert::earlier_items(page))
    }

    #[flutter_rust_bridge::frb(sync)]
    pub fn drop_earlier(&self) {
        locked(&self.loaded).drop_earlier();
    }

    #[allow(clippy::too_many_arguments)]
    pub fn send(
        &self,
        text: String,
        steer: bool,
        attachments: Vec<BridgeAttachment>,
        review_comments: Vec<BridgeReviewComment>,
        preview_annotations: Vec<BridgePreviewAnnotation>,
        threads: Vec<BridgeThreadReference>,
        fresh: bool,
        compact: bool,
    ) -> Result<(), String> {
        let outgoing = Outgoing {
            fresh,
            compact,
            ..outgoing_of(attachments, review_comments, preview_annotations, threads)
        };
        run(self.thread.send_with(&text, steer, outgoing))
    }

    pub fn cancel_setup(&self) -> Result<bool, String> {
        run(self.thread.cancel_setup())
    }

    pub fn retry_setup(&self, turn: i64) -> Result<(), String> {
        run(self.thread.retry_setup(u64::try_from(turn).unwrap_or(0)))
    }

    pub fn move_queued(&self, turn: i64, before: Option<i64>) -> Result<(), String> {
        let number = |turn: i64| u64::try_from(turn).unwrap_or(0);
        run(self.thread.move_queued(number(turn), before.map(number)))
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

    pub fn turn_diff(
        &self,
        from: i64,
        to: i64,
        hide_whitespace: bool,
    ) -> Result<BridgeTurnDiff, String> {
        let (from, to) = turn_range(from, to)?;
        run(self.thread.diff(from, to, hide_whitespace)).map(convert::turn_diff)
    }

    pub fn turn_patch(
        &self,
        from: i64,
        to: i64,
        path: String,
        hide_whitespace: bool,
    ) -> Result<BridgeFilePatch, String> {
        let (from, to) = turn_range(from, to)?;
        run(self.thread.file_patch(from, to, &path, hide_whitespace)).map(convert::file_patch)
    }

    pub fn revert(&self, turn: i64, restore_files: bool) -> Result<String, String> {
        let turn = u64::try_from(turn).map_err(|_| "Turns start at 1.".to_owned())?;
        run(self.thread.revert(turn, restore_files))
    }

    pub fn fork(&self, turn: i64, thread: String) -> Result<(), String> {
        let turn = u64::try_from(turn).map_err(|_| "Turns start at 1.".to_owned())?;
        run(self.thread.fork(turn, Some(thread))).map(drop)
    }

    pub fn side_chat(&self, thread: String) -> Result<(), String> {
        run(self.thread.side_chat(Some(thread))).map(drop)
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
        let asked = run(self.thread.requests())?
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

    pub fn answer_secret(
        &self,
        request: String,
        values: Vec<BridgeSecretValue>,
    ) -> Result<(), String> {
        let values = values
            .into_iter()
            .map(|v| (v.field, meta_harness_core::Secret::from(v.value)))
            .collect();
        run(self
            .thread
            .answer_secret(&meta_harness_core::RequestId(request), values))
    }

    pub fn decline_secret(&self, request: String) -> Result<(), String> {
        run(self
            .thread
            .decline_secret(&meta_harness_core::RequestId(request)))
    }

    pub fn start_mcp_sign_in(&self, server: String) -> Result<BridgeMcpSignInPage, String> {
        let page = run(self.thread.start_mcp_sign_in(&from_visible(&server)))?;
        Ok(BridgeMcpSignInPage {
            provider_thread: page.provider_thread,
            url: page.url.map(|url| (*url).to_owned()),
            signed_in_ms: page.signed_in_ms.map(convert::int),
        })
    }

    pub fn finish_mcp_sign_in(
        &self,
        server: String,
        provider_thread: String,
        address: String,
    ) -> Result<i64, String> {
        let address = meta_harness_core::Secret::from(address);
        run(self
            .thread
            .finish_mcp_sign_in(&from_visible(&server), &provider_thread, address))
        .map(convert::int)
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

    pub fn permissions(&self) -> Result<Option<BridgePermissions>, String> {
        Ok(run(self.thread.permissions())?.map(bridge_permissions))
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

    pub fn repository_git(&self, repository: String) -> GitCheckout {
        GitCheckout::new(self.thread.repository_git(&repository))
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

    pub fn set_automation_delivery(
        &self,
        id: String,
        delivery: BridgeDelivery,
    ) -> Result<(), String> {
        run(self.thread.set_automation_delivery(&id, delivery.mirror()))
    }

    pub fn run_automation_now(&self, id: String) -> Result<(), String> {
        run(self.thread.run_automation_now(&id))
    }

    pub fn visit(&self) -> Result<(), String> {
        run(self.thread.visit())
    }

    pub fn restart_session(&self) -> Result<(), String> {
        run(self.thread.restart_session())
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

    pub fn source_limits(&self) -> Result<Vec<BridgeProviderLimits>, String> {
        run(self.thread.source_limits()).map(Mirror::mirror)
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

    pub fn terminals(&self) -> Result<Vec<String>, String> {
        run(self.thread.terminals())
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
                while let Some(event) = next_item(&mut ended, events.recv()).await {
                    if !deliver(event.map(BridgeTerminalEvent::from)) {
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

    pub fn files_write(&self, path: String, contents: String) -> Result<(), String> {
        run(self.thread.write_file(&path, &contents))
    }

    pub fn html_render_page(&self, attachment: String, title: String) -> Result<String, String> {
        run(self.thread.html_render_page(&attachment, &title))
    }

    pub fn file_shell(&self) -> Result<crate::api::files::BridgeFileShell, String> {
        run(self.thread.file_shell()).map(|shell| crate::api::files::BridgeFileShell {
            folder: shell.folder,
            reveal: shell.reveal,
            remote_targets: shell
                .remote_targets
                .into_iter()
                .map(|target| crate::api::files::BridgeRemoteOpenTarget {
                    kind: target.kind,
                    host: target.host,
                    username: target.username,
                })
                .collect(),
        })
    }

    pub fn open_path(&self, path: String, editor: String, reveal: bool) -> Result<(), String> {
        run(self.thread.open_path(&path, &editor, reveal))
    }

    pub fn files_asset(&self, path: String) -> Result<BridgeFileAsset, String> {
        run(self.thread.read_asset(&path)).map(crate::convert::file_asset)
    }

    pub fn files_asset_part(
        &self,
        path: String,
        offset: i64,
        length: u32,
    ) -> Result<crate::api::files::BridgeFilePart, String> {
        let offset = u64::try_from(offset).map_err(|error| error.to_string())?;
        run(self.thread.read_asset_part(&path, offset, length)).map(|part| {
            crate::api::files::BridgeFilePart {
                size: part.size.try_into().unwrap_or(i64::MAX),
                bytes: part.bytes,
            }
        })
    }

    pub fn file_database(&self, path: String) -> Result<FileDatabase, String> {
        if !cfg!(target_os = "macos") {
            return Err("Database previews need macOS for now.".into());
        }
        let runtime = crate::opening::installed_app_runtime().map_err(crate::message::message)?;
        FileDatabase::open(&runtime, &run(self.thread.read_asset(&path))?.bytes)
    }

    pub fn attachment_media(
        &self,
        id: String,
        name: String,
        mime_type: String,
    ) -> Result<BridgeFileAsset, String> {
        run(self
            .thread
            .read_media(meta_harness_core::Media::Attachment {
                id,
                name,
                mime_type,
            }))
        .map(crate::convert::file_asset)
    }

    pub fn attachment_save(
        &self,
        id: String,
        name: String,
        mime_type: String,
    ) -> Result<String, String> {
        let file = self.attachment_media(id, name.clone(), mime_type)?;
        let downloads = download_dir().ok_or("No Downloads folder was found.")?;
        crate::api::files::save_in(&downloads, &name, &file.bytes)
            .map(|saved| visible_name(&saved.to_string_lossy()))
    }

    pub fn file_media(&self, path: String) -> Result<BridgeFileAsset, String> {
        run(self.thread.read_media(meta_harness_core::Media::File(path)))
            .map(crate::convert::file_asset)
    }

    pub fn file_media_save(&self, path: String) -> Result<String, String> {
        let file = self.file_media(path.clone())?;
        let downloads = download_dir().ok_or("No Downloads folder was found.")?;
        crate::api::files::save_in(&downloads, &path, &file.bytes)
            .map(|saved| visible_name(&saved.to_string_lossy()))
    }

    pub fn recover_from_limit(
        &self,
        resume: Option<bool>,
        snooze: Option<bool>,
    ) -> Result<(), String> {
        run(self.thread.recover_from_limit(resume, snooze))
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
        let files: HashMap<_, _> = run(self.thread.turn_files())?.into_iter().collect();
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
                "changedFiles": t.files,
                "files": files.get(&t.number).into_iter().flatten().map(|f| serde_json::json!({
                    "path": f.path, "kind": f.kind, "added": f.added, "removed": f.removed,
                })).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        });
        let folder_name = record_name(&run(self.thread.title())?, day);
        write_folder(downloads, &folder_name, |folder| {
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

pub(crate) fn issue_link(
    reference: crate::api::git::BridgeIssueRef,
    url: &str,
    display_key: &str,
    title: String,
) -> ThreadChange {
    ThreadChange::LinkIssue {
        reference: crate::api::git::core_ref(reference),
        url: meta_harness_core::from_visible(url),
        display_key: meta_harness_core::from_visible(display_key),
        title,
    }
}

fn turn_range(from: i64, to: i64) -> Result<(u64, u64), String> {
    let turn = |value| {
        u64::try_from(value)
            .ok()
            .filter(|turn| *turn > 0)
            .ok_or_else(|| "Turns start at 1.".to_owned())
    };
    Ok((turn(from)?, turn(to)?))
}
