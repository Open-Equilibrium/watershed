use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use futures_util::FutureExt;
use serde_json::{Value, json};
use tokio::sync::{Notify, watch};
use tokio::task::JoinHandle;

use crate::backlog::{self, MOST_BYTES, backlog};
use crate::event::{
    AgentEvent, Attached, ItemDetail, ItemId, ItemKind, ItemStatus, PendingRequest, TurnId,
};
use crate::handoff::Handoff;
use crate::t3::answer::Answer;
use crate::t3::{Client, Projection, Subscription, Using, fresh_id, is_id};
use crate::util::json_size;
use crate::{Attachment, Outgoing};

mod activity;
mod browser_files;
mod command_output;
pub(crate) mod details;
mod earlier;
pub(crate) mod files;
pub(crate) mod lineage;
pub(crate) mod linked;
mod mcp_sign_in;
mod notices;
mod queue;
pub(crate) mod record;
pub(crate) mod repositories;
mod requests;
mod setup;
mod stream;
mod subagents;
mod terminal;
mod timeline_event;
mod told;
mod tool_use;
mod turn_diff;
mod watching;

pub use activity::{BackgroundKind, BackgroundTask, LimitPause, RunPhase, ThreadActivity};
pub(crate) use browser_files::Form;
pub use browser_files::{BrowserDownload, BrowserFile, MAX_BROWSER_FILE_BYTES, MAX_BROWSER_FILES};
pub use command_output::{CommandOutputFrame, CommandOutputKind};
pub(crate) use details::routine;
pub use details::{
    Automation, Delivery, FileShell, HostResources, LocalServer, Pace, RemoteOpenTarget, RunStatus,
    Schedule, ScheduleKind, UsageLimits, UsageWindow,
};
pub use earlier::{EarlierItems, Reach};
pub use lineage::{Lineage, LineageGroup, LineageRelation, LineageRow};
pub use linked::{
    EarlierTurns, LinkedThreadFailure, LinkedThreadFrame, LinkedThreadProblem, LinkedThreadView,
};
pub use mcp_sign_in::McpSignInPage;
pub use notices::{CompactFirst, PromptSuggestion, ThreadFailure};
pub use preview::{
    BrowserAdjust, BrowserLook, BrowserViewItem, BrowserViewport, ServerBrowserTab,
    ServerBrowserTabState,
};
pub use queue::{QueuedMessage, QueuedSource};
use record::{Kept, active, run_id, turns};
pub(crate) use record::{describe, duration, failed, usage_of};
pub use repositories::{ProjectScript, Repository};
pub use setup::{SetupPhase, SetupScript, SetupStage, SetupStageKind, SetupStatus, WorktreeSetup};
use stream::{apply, requests, restore, snapshot};
pub use subagents::{SubagentAsk, SubagentRow, SubagentState};
pub use terminal::TerminalEvent;
#[cfg(test)]
pub(crate) use told::RESUME;
use told::Told;
pub use told::{Resumed, StreamPoint};
pub(crate) use watching::{Held, Leaving, Watching};
mod preview;

const LOOK_AGAIN: std::time::Duration = std::time::Duration::from_secs(1);

fn decode<T: serde::de::DeserializeOwned>(value: Value) -> Result<T, String> {
    serde_json::from_value(value).map_err(|e| format!("T3 sent a thread handoff unexpectedly: {e}"))
}

const LIGHT: usize = 64 * 1024;

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ThreadEvent {
    pub sequence: u64,
    pub event: AgentEvent,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnStatus {
    Queued,
    Running,
    Completed,
    Aborted,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Revertible {
    No,
    Chat,
    SharedFolder,
    Files,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct TurnFile {
    pub path: String,
    pub kind: String,
    pub added: u32,
    pub removed: u32,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Turn {
    pub number: u64,
    pub status: TurnStatus,
    pub prompt: String,
    pub started_ms: Option<u64>,
    pub ended_ms: Option<u64>,
    pub files: u32,
    pub added: u32,
    pub removed: u32,
    pub checkpoint: bool,
    pub revertible: Option<Revertible>,
    pub repositories_changed: bool,
    pub retryable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queued: Option<QueuedMessage>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ChatItem {
    pub id: ItemId,
    pub turn: TurnId,
    pub kind: ItemKind,
    pub detail: ItemDetail,
    pub text: String,
    pub status: Option<ItemStatus>,
    pub duration_ms: Option<u64>,
    pub at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Attached::is_empty")]
    pub attached: Attached,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<u64>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub sequence: u64,
    pub turns: Vec<Turn>,
    pub transcript: Vec<ChatItem>,
    pub requests: Vec<PendingRequest>,
    pub handoff: Option<Handoff>,
    pub tools: Option<crate::ThreadTools>,
    pub instructions: Vec<crate::InstructionSource>,
    pub activity: ThreadActivity,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point: Option<StreamPoint>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub earlier: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<u64>,
}

struct State {
    projection: Projection,
    sequence: u64,
    clock: u64,
    moved: Arc<Notify>,
    items: HashMap<String, ItemId>,
    forgotten: u64,
    subscribers: Vec<backlog::Sender<ThreadEvent>>,
    told: Option<Told>,
    watch: watching::Watch,
    ended: bool,
    metadata: u64,
    lineage: watch::Sender<()>,
    activity: ThreadActivity,
    around: notices::Around,
    edge: earlier::Edge,
    reads: earlier::Reads,
}

impl State {
    fn new(projection: Projection, sequence: u64) -> Self {
        Self {
            projection,
            sequence,
            clock: sequence,
            moved: Arc::default(),
            items: HashMap::new(),
            forgotten: 0,
            subscribers: Vec::new(),
            told: None,
            watch: watching::Watch::default(),
            ended: false,
            metadata: 0,
            lineage: watch::Sender::new(()),
            activity: ThreadActivity::default(),
            around: notices::Around::default(),
            edge: earlier::Edge::default(),
            reads: earlier::Reads::default(),
        }
    }
}

struct Follower([JoinHandle<()>; 2]);

impl Drop for Follower {
    fn drop(&mut self) {
        self.0.iter().for_each(JoinHandle::abort);
    }
}

#[derive(Clone, Copy)]
enum Dispatch {
    Auto { steer: bool },
    Queued,
    Fresh,
    Compaction,
}

fn compacts(text: &str) -> bool {
    text.split(char::is_whitespace)
        .next()
        .is_some_and(|command| command.eq_ignore_ascii_case("/compact"))
}

#[derive(Clone)]
pub struct Thread {
    pub(crate) client: Client,
    id: String,
    pub(crate) root: String,
    state: Arc<Mutex<State>>,
    diffs: turn_diff::Held,
    linked: linked::LinkedThreads,
    _follower: Arc<Follower>,
}

fn attend(state: &mut State) -> backlog::Receiver<ThreadEvent> {
    let (sender, receiver) = backlog(MOST_BYTES);
    state.subscribers.retain(|sender| !sender.is_closed());
    if !state.ended {
        state.subscribers.push(sender);
    }
    receiver
}

fn opened(state: &mut State, mut snapshot: Snapshot) -> (Snapshot, backlog::Receiver<ThreadEvent>) {
    let told = state
        .told
        .get_or_insert_with(|| Told::new(snapshot.turns.clone(), told::REMEMBERED));
    snapshot.point = Some(told.point());
    (snapshot, attend(state))
}

async fn subscribe(client: &Client, asked: Value) -> Result<(Subscription, Value), String> {
    let asked = client.stream("orchestration.subscribeThread", asked);
    let mut stream = asked.await?;
    let snapshot = stream
        .initial(|item| (item["kind"] == "snapshot").then_some(item))
        .await?;
    Ok((stream, snapshot))
}

fn window(thread: &str, deltas: bool) -> Value {
    json!({
        "threadId": thread, "requestCompletionMarker": true, "acceptTextDeltas": deltas,
        "acceptBoundedSnapshot": true, "acceptPrunedOffWindowMessages": true,
    })
}

impl Thread {
    pub(crate) async fn follow(client: Client, id: String, root: String) -> Result<Self, String> {
        let (mut stream, mut first) = subscribe(&client, window(&id, true)).await?;
        earlier::cursor_of(&first, "historyCursor")?;
        let records = earlier::records(&client, &id).await?;
        let mut opened = State::new(Projection::default(), 0);
        restore(&mut opened, &mut first, records);
        let state = Arc::new(Mutex::new(opened));
        let around = notices::attend(client.clone(), id.clone(), state.clone());
        let applied = state.clone();
        let (again, thread) = (client.clone(), id.clone());
        let follower = tokio::spawn(async move {
            let mut recalling = earlier::recalled(&again, &thread, &applied).boxed();
            loop {
                let message = tokio::select! {
                    message = stream.recv() => message,
                    () = &mut recalling => {
                        recalling = std::future::pending().boxed();
                        continue;
                    }
                };
                let Some(mut message) = message else { break };
                if message["kind"] != "snapshot" {
                    if apply(&mut crate::util::lock(&applied), &mut message) {
                        continue;
                    }
                    match subscribe(&again, window(&thread, false)).await {
                        Ok(whole) => (stream, message) = whole,
                        Err(_) => break,
                    }
                }
                if earlier::cursor_of(&message, "historyCursor").is_err() {
                    break;
                }
                let Some(records) = earlier::records_again(&again, &thread).await else {
                    break;
                };
                {
                    let mut state = crate::util::lock(&applied);
                    restore(&mut state, &mut message, records);
                    state.lineage.send_replace(());
                }
                recalling = earlier::recalled(&again, &thread, &applied).boxed();
            }
            let mut state = crate::util::lock(&applied);
            state.ended = true;
            state.subscribers.clear();
        });
        Ok(Self {
            client,
            id,
            root,
            state,
            diffs: turn_diff::Held::default(),
            linked: Arc::default(),
            _follower: Arc::new(Follower([follower, around])),
        })
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        crate::util::lock(&self.state)
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub(crate) fn folder(&self) -> String {
        self.worktree().map_or_else(
            || self.root.clone(),
            |path| path.to_string_lossy().into_owned(),
        )
    }

    pub fn git(&self) -> crate::Git {
        let mut git = crate::Git::new(self.client.clone(), self.folder(), Some(self.id.clone()));
        git.follow = Some(self.clone());
        git
    }

    pub(crate) async fn changed_folder(&self, cwd: &str) -> String {
        let mut updates = self.state().lineage.subscribe();
        loop {
            let folder = self.folder();
            if folder != cwd {
                return folder;
            }
            updates.changed().await.expect("the thread owns the sender");
        }
    }

    pub async fn set_branch(
        &self,
        branch: &str,
        worktree: Option<&std::path::Path>,
    ) -> Result<(), String> {
        let worktree = worktree
            .filter(|path| *path != std::path::Path::new(&self.root))
            .map(|p| p.to_string_lossy().into_owned());
        let asked = {
            let mut state = self.state();
            state.metadata += 1;
            state.metadata
        };
        self.dispatch(json!({
            "type": "thread.metadata.update",
            "branch": branch,
            "worktreePath": worktree,
        }))
        .await?;
        let mut state = self.state();
        if state.metadata == asked {
            let thread = &mut state.projection.thread;
            thread["branch"] = json!(branch);
            thread["worktreePath"] = json!(worktree);
            state.lineage.send_replace(());
        }
        Ok(())
    }

    fn thread_text(&self, path: &str) -> Option<String> {
        self.state()
            .projection
            .thread
            .pointer(path)?
            .as_str()
            .map(str::to_owned)
    }

    pub fn worktree(&self) -> Option<PathBuf> {
        self.thread_text("/worktreePath").map(PathBuf::from)
    }

    pub(crate) fn link_origin_label(&self) -> Option<String> {
        self.thread_text("/linkOrigin/label")
    }

    pub(crate) fn link_origin_session(&self) -> Option<String> {
        self.thread_text("/linkOrigin/sessionId")
    }

    pub fn subscribe(&self) -> (Snapshot, backlog::Receiver<ThreadEvent>) {
        let mut state = self.state();
        let snapshot = snapshot(&mut state);
        opened(&mut state, snapshot)
    }

    pub(crate) async fn subscribe_through(
        &self,
        reach: &Reach,
    ) -> Result<(Snapshot, backlog::Receiver<ThreadEvent>), String> {
        self.read_through(reach, opened).await
    }

    pub(crate) async fn resume_through(
        &self,
        since: &StreamPoint,
        reach: &Reach,
    ) -> Result<(Resumed, backlog::Receiver<ThreadEvent>), String> {
        let (resumed, events) = self.resume(since);
        if *reach == Reach::Window || matches!(resumed, Resumed::Missed { .. }) {
            return Ok((resumed, events));
        }
        drop(events);
        let (whole, events) = self.subscribe_through(reach).await?;
        Ok((Resumed::Snapshot(Box::new(whole)), events))
    }

    pub(crate) fn resume(&self, since: &StreamPoint) -> (Resumed, backlog::Receiver<ThreadEvent>) {
        let mut state = self.state();
        state.watch.came_back();
        let size = |state: &State| state.told.as_ref()?.size_since(since);
        let whole = size(&state)
            .is_none_or(|size| size > LIGHT)
            .then(|| snapshot(&mut state));
        let fits = |size| whole.as_ref().is_none_or(|whole| size <= json_size(whole));
        if size(&state).is_some_and(fits)
            && let Some((events, point)) = state.told.as_ref().and_then(|told| told.missed(since))
        {
            return (Resumed::Missed { events, point }, attend(&mut state));
        }
        let whole = whole.unwrap_or_else(|| snapshot(&mut state));
        let (whole, events) = opened(&mut state, whole);
        (Resumed::Snapshot(Box::new(whole)), events)
    }

    pub fn ended(&self) -> bool {
        self.state().ended
    }

    pub fn snapshot(&self) -> Snapshot {
        snapshot(&mut self.state())
    }

    pub(crate) async fn snapshot_through(&self, reach: &Reach) -> Result<Snapshot, String> {
        self.read_through(reach, |_, snapshot| snapshot).await
    }

    pub(crate) fn applied(&self) -> u64 {
        self.state().sequence
    }

    pub fn requests(&self) -> Vec<PendingRequest> {
        requests(&self.state().projection)
    }

    pub(crate) fn known_turns(&self) -> Vec<Turn> {
        turns(&self.state().projection)
    }

    pub fn turn_files(&self) -> Vec<(u64, Vec<TurnFile>)> {
        record::turn_files(&self.state().projection)
    }

    pub(crate) fn idle(&self) -> bool {
        self.none_is(&[TurnStatus::Queued, TurnStatus::Running])
    }

    pub(crate) fn between_turns(&self) -> bool {
        self.none_is(&[TurnStatus::Running])
    }

    fn none_is(&self, states: &[TurnStatus]) -> bool {
        self.state().projection.runs.iter().all(|run| {
            run["status"] == "rolled_back" || !states.contains(&record::turn_status(run))
        })
    }

    pub async fn handoff_options(&self) -> Result<Vec<crate::HandoffOption>, String> {
        let mut offered = self.on_thread("threadHandoff.options", json!({})).await?;
        decode(offered["options"].take())
    }

    pub async fn handoff_start(
        &self,
        environment_id: &str,
        project_id: Option<&str>,
        request: Option<&str>,
    ) -> Result<Handoff, String> {
        let mut payload = json!({"environmentId": environment_id});
        if let Some(project) = project_id {
            payload["projectId"] = json!(project);
        }
        if let Some(request) = request {
            payload["turnItemId"] = json!(request);
        }
        decode(self.on_thread("threadHandoff.start", payload).await?)
    }

    pub async fn send_with(
        &self,
        text: &str,
        steer: bool,
        outgoing: &Outgoing,
    ) -> Result<(), String> {
        let (text, context) = crate::composer::message(text, outgoing)?;
        let id = match &outgoing.send_id {
            Some(id) if is_id("msg", id) => id.clone(),
            Some(_) => return Err("This is not a message ID.".into()),
            None => fresh_id("msg"),
        };
        let mut compacting = false;
        let dispatch = if outgoing.fresh {
            Dispatch::Fresh
        } else if outgoing.compact && !compacts(&text) {
            compacting = self.compact_once().await?;
            Dispatch::Queued
        } else {
            Dispatch::Auto { steer }
        };
        self.post(
            &id,
            &text,
            dispatch,
            &outgoing.attachments,
            outgoing.model.as_deref(),
            context,
        )
        .await
        .map_err(|error| {
            if compacting && !crate::remote::answer_lost(&error) {
                format!("The history is being compacted, but the message was not sent. {error}")
            } else {
                error
            }
        })
    }

    async fn compact_once(&self) -> Result<bool, String> {
        {
            let state = &mut *self.state();
            if !state.around.take_compaction(&state.projection) {
                return Ok(false);
            }
            stream::refresh(state);
        }
        let posted = self
            .post(
                &fresh_id("msg"),
                "/compact",
                Dispatch::Compaction,
                &[],
                None,
                None,
            )
            .await;
        if posted.is_err() {
            let mut state = self.state();
            state.around.return_compaction();
            stream::refresh(&mut state);
        }
        posted.map(|()| true)
    }

    pub(crate) async fn send_once(&self, id: &str, text: &str, steer: bool) -> Result<(), String> {
        if self.recollect(|thread| thread.told(id)).await?.is_some() {
            return Ok(());
        }
        self.post(id, text, Dispatch::Auto { steer }, &[], None, None)
            .await
    }

    fn told(&self, id: &str) -> Option<()> {
        let state = self.state();
        let mut runs = state.projection.runs.iter();
        let told = runs.any(|run| run["userMessageId"] == id)
            || state.projection.prompts().contains_key(id);
        told.then_some(())
    }

    async fn post(
        &self,
        id: &str,
        text: &str,
        dispatch: Dispatch,
        attachments: &[Attachment],
        model: Option<&crate::ModelChoice>,
        context: Option<Value>,
    ) -> Result<(), String> {
        let using = match model {
            Some(choice) => self.client.using(&choice.instance).await?,
            None => self.using().await?,
        };
        let running = self.state().projection.runs.iter().any(active);
        let queued = match dispatch {
            Dispatch::Queued => true,
            Dispatch::Auto { steer: true } | Dispatch::Compaction => false,
            Dispatch::Auto { steer: false } | Dispatch::Fresh => running,
        };
        let (mode, intent) = match (queued, running) {
            (true, _) => (json!({"type": "queue_after_active"}), None),
            (false, true) => (json!({"type": "start_immediately"}), Some("steer")),
            (false, false) => (json!({"type": "start_immediately"}), Some("auto")),
        };
        let mut command = json!({
            "type": "message.dispatch",
            "messageId": id,
            "text": text,
            "attachments": attachments,
            "createdBy": "user",
            "creationSource": "web",
            "dispatchMode": mode,
        });
        if let Some(id) = id.strip_prefix("msg-") {
            command["commandId"] = json!(format!("cmd-{id}"));
        }
        if let Some(model) = model {
            command["modelSelection"] = model.to_t3();
        }
        if let Some(intent) = intent {
            command["deliveryIntent"] = json!(intent);
        }
        if let Some(context) = context {
            command["context"] = context;
        }
        match dispatch {
            Dispatch::Fresh => command["freshContext"] = json!(true),
            Dispatch::Compaction => command["idleCompaction"] = json!("onReturn"),
            Dispatch::Auto { .. } | Dispatch::Queued => {}
        }
        let result = using.dispatch(self.own(command)).await;
        drop(using);
        if let Err(error) = &result
            && crate::remote::answer_lost(error)
            && self.received(id).await
        {
            return Ok(());
        }
        result
    }

    async fn received(&self, id: &str) -> bool {
        if self.told(id).is_some() {
            return true;
        }
        let read = async {
            self.client.reconnected().await?;
            self.on_thread(
                "orchestration.getThreadProjection",
                json!({"fields":["runs","messages"]}),
            )
            .await
        };
        let records = crate::in_time(read).await.unwrap_or_default();
        crate::t3::answer::each(&records["runs"]).any(|run| run["userMessageId"] == id)
            || crate::t3::answer::each(&records["messages"]).any(|message| message["id"] == id)
            || self.told(id).is_some()
    }

    pub(crate) async fn post_with_context(
        &self,
        id: &str,
        text: &str,
        context: Value,
    ) -> Result<(), String> {
        self.post(
            id,
            text,
            Dispatch::Auto { steer: false },
            &[],
            None,
            Some(context),
        )
        .await
    }

    pub(crate) fn reply_to(&self, message: &str) -> Option<(Option<String>, String)> {
        let state = self.state();
        let projection = &state.projection;
        let run = projection
            .runs
            .iter()
            .find(|run| run["userMessageId"] == message)?;
        let outcome = run["status"]
            .as_str()
            .filter(|status| {
                matches!(
                    *status,
                    "completed" | "failed" | "cancelled" | "interrupted" | "rolled_back"
                )
            })
            .map(str::to_owned);
        let text = projection
            .turn_items
            .iter()
            .rev()
            .filter(|item| run["status"] != "rolled_back" && item["runId"] == run["id"])
            .filter(|item| item["type"] == "assistant_message")
            .find_map(|item| item["text"].as_str())
            .unwrap_or_default()
            .to_owned();
        Some((outcome, text))
    }

    pub(crate) async fn set_title(&self, title: &str) -> Result<(), String> {
        self.dispatch(json!({"type": "thread.metadata.update", "title": title}))
            .await
    }

    pub async fn revert(&self, turn: u64, restore_files: bool) -> Result<String, String> {
        self.recollect(|thread| thread.prompt(turn)).await?;
        let (scope, checkpoint, prompt) = {
            let state = self.state();
            let projection = &state.projection;
            let run = record::run_at(projection, turn)?;
            let kept = Kept::of(projection);
            let checkpoint = kept
                .before(turn)
                .ok_or_else(|| format!("Turn {turn} has no checkpoint to revert to."))?;
            if restore_files {
                let why = match kept.revertible(turn) {
                    Revertible::Files => None,
                    Revertible::SharedFolder => Some(
                        "Files are only restored in a worktree of the thread's own.".to_owned(),
                    ),
                    Revertible::No | Revertible::Chat => {
                        Some(format!("The files from before turn {turn} were not kept."))
                    }
                };
                if let Some(why) = why {
                    return Err(format!(
                        "{why} Revert the chat and keep the changes instead."
                    ));
                }
            }
            (
                checkpoint["scopeId"].clone(),
                checkpoint["id"].clone(),
                crate::t3::prompt_of(&projection.prompts(), run).to_owned(),
            )
        };
        self.begin(json!({
            "type": "checkpoint.rollback",
            "scopeId": scope,
            "checkpointId": checkpoint,
            "restoreFiles": restore_files,
        }))
        .await?;
        Ok(prompt)
    }

    fn prompt(&self, turn: u64) -> Option<String> {
        let state = self.state();
        let run = record::run_at(&state.projection, turn).ok()?;
        let prompts = state.projection.prompts();
        prompts
            .get(run["userMessageId"].as_str()?)
            .map(|text| (*text).to_owned())
    }

    pub(crate) fn ran_a_routine_after(&self, turn: u64) -> bool {
        let projection = &self.state().projection;
        projection.runs.iter().any(|run| {
            run["ordinal"].as_u64() > Some(turn)
                && record::turn_status(run) != TurnStatus::Queued
                && record::by_routine(projection, run)
        })
    }

    pub fn context(&self) -> Option<crate::ContextWindow> {
        crate::statistics::context(&self.state().projection)
    }

    pub(crate) fn branch(&self) -> String {
        self.thread_text("/branch").unwrap_or_default()
    }

    pub fn title(&self) -> String {
        self.thread_text("/title").unwrap_or_default()
    }

    fn branch_command(&self, kind: &str, target: &str, point: Value) -> Value {
        json!({"type":kind, "createdBy":"user","creationSource":"web",
            "sourceThreadId": self.id,"targetThreadId": target,
            "sourcePoint":point})
    }

    pub async fn fork(&self, turn: u64, thread: Option<String>) -> Result<String, String> {
        let (run, title) = {
            let state = self.state();
            let run = record::run_at(&state.projection, turn)?["id"].clone();
            (
                run,
                state.projection.thread["title"]
                    .as_str()
                    .unwrap_or("Chat")
                    .to_owned(),
            )
        };
        let point = json!({"type": "run", "runId": run});
        self.branch_off(thread, &format!("{title} fork"), point, false)
            .await
    }

    pub async fn side_chat(&self, thread: Option<String>) -> Result<String, String> {
        let point = json!({"type": "latest_stable"});
        self.branch_off(thread, "Side chat", point, true).await
    }

    async fn branch_off(
        &self,
        thread: Option<String>,
        title: &str,
        point: Value,
        side_chat: bool,
    ) -> Result<String, String> {
        let target = crate::host::pick_thread_id(&self.client, thread.as_deref()).await?;
        let mut command = self.branch_command("thread.fork", &target, point);
        command["title"] = json!(title);
        if side_chat {
            command["sideChat"] = json!(true);
        }
        self.client.dispatch(command).await?;
        Ok(target)
    }

    pub async fn set_model(&self, model: &crate::ModelChoice) -> Result<(), String> {
        let using = self.client.using(&model.instance).await?;
        self.select(&using, model).await
    }

    pub(crate) async fn select(
        &self,
        using: &Using,
        model: &crate::ModelChoice,
    ) -> Result<(), String> {
        let chosen = json!({"type": "thread.model-selection.set", "modelSelection": model.to_t3()});
        using.dispatch(self.own(chosen)).await
    }

    pub(crate) async fn set_tools(&self, tools: &crate::ToolChanges) -> Result<u64, String> {
        let held = |state: &State| state.projection.thread["toolOverrides"].clone();
        let before = held(&self.state());
        let sequence = crate::thread_sets::push(&self.client, &self.id, tools).await?;
        let mut state = self.state();
        if held(&state) == before {
            state.projection.thread["toolOverrides"] = crate::thread_sets::to_t3(tools);
        }
        Ok(sequence)
    }

    pub(crate) fn tools(&self) -> crate::ToolChanges {
        crate::thread_sets::from_t3(&self.state().projection.thread["toolOverrides"])
    }

    pub(crate) fn deleted(&self) -> bool {
        !self.state().projection.thread["deletedAt"].is_null()
    }

    pub(crate) async fn exists(&self) -> Result<bool, String> {
        crate::host::thread_exists(&self.client, &self.id).await
    }

    pub(crate) async fn gone(&self) {
        let missing = tokio::sync::Notify::new();
        let shells = self.client.follow_shell(|shell| {
            let project = self.state().projection.thread["projectId"].clone();
            let mut projects = crate::t3::projects::live_projects(shell);
            let listed = projects.any(|known| known["id"] == project);
            if !project.is_null() && !listed {
                missing.notify_one();
            }
        });
        let looked = async {
            loop {
                missing.notified().await;
                loop {
                    match self.exists().await {
                        Ok(true) => break,
                        Ok(false) => return,
                        Err(_) => tokio::time::sleep(LOOK_AGAIN).await,
                    }
                }
            }
        };
        tokio::select! {
            () = async {
                shells.await;
                std::future::pending().await
            } => {}
            () = looked => {}
        }
    }

    pub(crate) fn unused(&self) -> bool {
        let state = self.state();
        state.projection.runs.is_empty() && state.projection.messages.is_empty()
    }

    pub fn permissions(&self) -> Option<crate::Permissions> {
        self.state().projection.thread["runtimeMode"]
            .as_str()
            .and_then(crate::Permissions::from_mode)
    }

    pub fn model(&self) -> Option<crate::ModelChoice> {
        crate::ModelChoice::read(&self.state().projection.thread["modelSelection"])
    }

    pub async fn send_queued_now(&self, turn: u64) -> Result<(), String> {
        let using = self.using().await?;
        let (queued, running) = {
            let state = self.state();
            let runs = &state.projection.runs;
            let queued = Self::queued(runs, turn)?;
            let running = run_id(runs, active);
            (queued, running)
        };
        let command = match running {
            Some(target) => json!({
                "type": "queued-message.promote-to-steer",
                "queuedRunId": queued,
                "targetRunId": target,
            }),
            None => json!({"type": "queued-run.start", "runId": queued}),
        };
        using.dispatch(self.own(command)).await
    }

    pub async fn edit_queued(&self, turn: u64, text: &str) -> Result<(), String> {
        let run = Self::queued(&self.state().projection.runs, turn)?;
        self.dispatch(json!({"type": "queued-run.edit", "runId": run, "text": text}))
            .await
    }

    pub async fn cancel_queued(&self, turn: u64) -> Result<(), String> {
        let run = Self::queued(&self.state().projection.runs, turn)?;
        self.dispatch(json!({"type": "queued-run.cancel", "runId": run}))
            .await
    }

    fn queued(runs: &[Value], turn: u64) -> Result<Value, String> {
        run_id(runs, |r| {
            r["ordinal"].as_u64() == Some(turn) && r["status"] == "queued"
        })
        .ok_or(format!("Turn {turn} is not queued."))
    }

    async fn using(&self) -> Result<Using, String> {
        let instance = self.thread_text("/modelSelection/instanceId");
        self.client.using(&instance.unwrap_or_default()).await
    }

    async fn begin(&self, command: Value) -> Result<(), String> {
        self.using().await?.dispatch(self.own(command)).await
    }

    async fn dispatch(&self, command: Value) -> Result<(), String> {
        self.client.dispatch(self.own(command)).await
    }

    pub(crate) async fn ask(&self, tag: &str, fields: Value) -> Result<Value, String> {
        self.client.call(tag, fields).await
    }

    pub(crate) async fn on_thread(&self, tag: &str, fields: Value) -> Result<Value, String> {
        self.ask(tag, self.own(fields)).await
    }

    pub(crate) async fn in_folder(&self, tag: &str, mut fields: Value) -> Result<Value, String> {
        fields["cwd"] = json!(self.folder());
        self.ask(tag, fields).await
    }

    pub(crate) async fn command(&self, kind: &str, mut fields: Value) -> Result<Value, String> {
        fields["type"] = json!(kind);
        self.dispatch(fields).await.map(|()| Value::Null)
    }

    fn own(&self, mut command: Value) -> Value {
        command["threadId"] = json!(self.id);
        command
    }
}
