use std::path::{Path, PathBuf};
use std::sync::Arc;

use base64::Engine as _;
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::{Host, Stream};
use crate::api::{self, Call, Checkout, GitCall, ProjectCall, ThreadCall};
use crate::{
    Automation, BranchPullRequests, BrowserAdjust, BrowserViewItem, BrowserViewport, ContentQuery,
    ContentSearch, Context, FileAsset, FileContents, FileEntry, FileShell, FileViewed,
    GitActionRequest, GitProgress, GitStatus, Handoff, HandoffOption, HostResources,
    IssueCandidates, IssueComment, IssueDetail, IssueEdit, IssueListing, IssueQuery, IssueRef,
    IssueScope, IssueThread, LineComment, Lineage, LineageChanges, Listing, LocalServer,
    ModelChoice, Outgoing, Permissions, ProjectScript, PullRequestDetail, PullRequestDiff,
    PullRequestListing, PullRequestQuery, Refs, RemoteBranches, Repository, RequestId,
    ResolvedPullRequest, ReviewGuideState, ReviewThread, ReviewVerdict, ServerBrowserTab, Snapshot,
    StartThread, Statistics, TerminalEvent, ThreadChange, ThreadComment, ThreadEvent, ThreadMatch,
    ThreadSummary, TimelineEvent, Turn, UsageLimits, Watch,
};

fn text_path(path: &Path) -> Result<String, String> {
    path.to_str().map(str::to_owned).ok_or_else(|| {
        format!(
            "{} is not valid UTF-8, so Meta-Harness cannot send it.",
            path.display()
        )
    })
}

impl Host {
    pub async fn project(&self, root: &Path) -> Result<Project, String> {
        let project = Project {
            host: self.clone(),
            root: text_path(root)?,
        };
        project.threads().await?;
        Ok(project)
    }

    pub fn git(&self, root: &Path) -> Result<Git, String> {
        Ok(Git::new(self.clone(), Checkout::Project(text_path(root)?)))
    }
}

fn started_as(requested: Option<&str>, id: String) -> Result<String, String> {
    match requested {
        Some(requested) if requested != id => Err(format!(
            "The host started the thread as {id}, not as {requested}; update Meta-Harness on that host."
        )),
        _ => Ok(id),
    }
}

#[derive(Clone)]
pub struct Project {
    host: Host,
    root: String,
}

impl Project {
    async fn call<T: DeserializeOwned>(&self, call: ProjectCall) -> Result<T, String> {
        self.host
            .call(Call::Project {
                root: self.root.clone(),
                call,
            })
            .await
    }

    pub async fn threads(&self) -> Result<Vec<ThreadSummary>, String> {
        self.call(ProjectCall::Threads).await
    }

    pub async fn start(&self, start: StartThread) -> Result<Thread, String> {
        let requested = start.thread.clone();
        let id: String = self.call(ProjectCall::Start(start)).await?;
        Ok(self.thread(started_as(requested.as_deref(), id)?))
    }

    pub async fn open(&self, id: &str) -> Result<Thread, String> {
        self.call::<()>(ProjectCall::Open(id.to_owned())).await?;
        Ok(self.thread(id.to_owned()))
    }

    fn thread(&self, id: String) -> Thread {
        Thread {
            host: self.host.clone(),
            root: self.root.clone(),
            id,
        }
    }

    pub fn git(&self) -> Git {
        Git::new(self.host.clone(), Checkout::Project(self.root.clone()))
    }

    pub async fn only_thread_in_worktree(&self, thread: &ThreadSummary) -> Result<bool, String> {
        self.call(ProjectCall::OnlyThreadInWorktree(thread.clone()))
            .await
    }

    pub async fn delete(&self, thread: &ThreadSummary, worktree: bool) -> Result<(), String> {
        self.call(ProjectCall::Delete {
            thread: thread.clone(),
            worktree,
        })
        .await
    }

    pub async fn archive(&self, thread: &str, archived: bool) -> Result<(), String> {
        self.call(ProjectCall::Archive {
            thread: thread.to_owned(),
            archived,
        })
        .await
    }

    pub async fn move_thread(&self, thread: &str, root: Option<&str>) -> Result<(), String> {
        self.call(ProjectCall::MoveThread {
            thread: thread.to_owned(),
            root: root.map(str::to_owned),
        })
        .await
    }

    pub async fn rename(&self, thread: &str, title: &str) -> Result<(), String> {
        self.call(ProjectCall::Rename {
            thread: thread.to_owned(),
            title: title.to_owned(),
        })
        .await
    }

    pub async fn change(&self, thread: &str, change: &ThreadChange) -> Result<(), String> {
        self.call(ProjectCall::Change {
            thread: thread.to_owned(),
            change: change.clone(),
        })
        .await
    }

    pub async fn search(&self, query: &str) -> Result<Vec<ThreadMatch>, String> {
        self.call(ProjectCall::Search {
            query: query.to_owned(),
        })
        .await
    }
}

#[derive(Clone)]
pub struct Thread {
    host: Host,
    root: String,
    id: String,
}

impl Thread {
    async fn call<T: DeserializeOwned>(&self, call: ThreadCall) -> Result<T, String> {
        self.host
            .call(Call::Thread {
                root: self.root.clone(),
                id: self.id.clone(),
                call,
            })
            .await
    }

    fn names(&self) -> (String, String) {
        (self.root.clone(), self.id.clone())
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn git(&self) -> Git {
        let (root, id) = self.names();
        Git::new(self.host.clone(), Checkout::Thread { root, id })
    }

    pub async fn subscribe(&self) -> Result<(Snapshot, Stream<ThreadEvent>), String> {
        let (root, id) = self.names();
        self.host.stream(api::Stream::Subscribe { root, id }).await
    }

    pub async fn servers(&self) -> Result<Watch<Vec<LocalServer>>, String> {
        let (root, id) = self.names();
        let (first, stream) = self.host.stream(api::Stream::Servers { root, id }).await?;
        Ok(Watch::from_stream(first, stream))
    }

    pub async fn automations(&self) -> Result<Watch<Vec<Automation>>, String> {
        let (root, id) = self.names();
        let (first, stream) = self
            .host
            .stream(api::Stream::Automations { root, id })
            .await?;
        Ok(Watch::from_stream(first, stream))
    }

    pub async fn lineage_changes(&self) -> Result<LineageChanges, String> {
        let (root, id) = self.names();
        let ((), stream) = self
            .host
            .stream(api::Stream::LineageChanges { root, id })
            .await?;
        Ok(LineageChanges::from_stream(stream))
    }
}

macro_rules! reads {
    ($($(#[$doc:meta])* $name:ident: $call:ident -> $out:ty;)*) => {
        impl Thread {
            $($(#[$doc])* pub async fn $name(&self) -> Result<$out, String> {
                self.call(ThreadCall::$call).await
            })*
        }
    };
}

reads! {
    title: Title -> String;
    worktree: Worktree -> Option<PathBuf>;
    ended: Ended -> bool;
    snapshot: Snapshot -> Snapshot;
    turns: Turns -> Vec<Turn>;
    statistics: Statistics -> Statistics;
    context: Context -> Option<Context>;
    model: Model -> Option<ModelChoice>;
    permissions: Permissions -> Option<Permissions>;
    record: Record -> Value;
    stop: Stop -> ();
    usage_limits: UsageLimits -> Option<UsageLimits>;
    editors: Editors -> Vec<String>;
    host_resources: HostResources -> HostResources;
    repositories: Repositories -> Vec<Repository>;
    project_scripts: ProjectScripts -> Vec<ProjectScript>;
    lineage: Lineage -> Lineage;
    merge_back: MergeBack -> ();
    disconnect: Disconnect -> ();
}

impl Thread {
    pub async fn handoff_options(&self) -> Result<Vec<HandoffOption>, String> {
        self.call(ThreadCall::HandoffOptions).await
    }

    pub async fn handoff_start(
        &self,
        environment_id: &str,
        project_id: Option<&str>,
    ) -> Result<Handoff, String> {
        self.call(ThreadCall::HandoffStart {
            environment_id: environment_id.to_owned(),
            project_id: project_id.map(str::to_owned),
        })
        .await
    }

    pub async fn handoff_cancel(&self) -> Result<(), String> {
        self.call(ThreadCall::HandoffCancel).await
    }

    pub async fn handoff_adopt(&self) -> Result<(), String> {
        self.call(ThreadCall::HandoffAdopt).await
    }

    pub async fn send(&self, text: &str, steer: bool) -> Result<(), String> {
        self.send_with(text, steer, Outgoing::default()).await
    }

    pub async fn send_with(
        &self,
        text: &str,
        steer: bool,
        outgoing: Outgoing,
    ) -> Result<(), String> {
        self.call(ThreadCall::Send {
            text: text.to_owned(),
            steer,
            outgoing,
        })
        .await
    }

    pub async fn diff(
        &self,
        from: u64,
        to: u64,
        ignore_whitespace: bool,
    ) -> Result<String, String> {
        self.call(ThreadCall::Diff {
            from,
            to,
            ignore_whitespace,
        })
        .await
    }

    pub async fn revert(&self, turn: u64, restore_files: bool) -> Result<String, String> {
        self.call(ThreadCall::Revert {
            turn,
            restore_files,
        })
        .await
    }

    pub async fn fork(&self, turn: u64, thread: Option<String>) -> Result<String, String> {
        let requested = thread.clone();
        let id: String = self.call(ThreadCall::Fork { turn, thread }).await?;
        started_as(requested.as_deref(), id)
    }

    pub async fn set_permissions(&self, permissions: Permissions) -> Result<(), String> {
        self.call(ThreadCall::SetPermissions(permissions)).await
    }

    pub async fn set_model(&self, model: &ModelChoice) -> Result<(), String> {
        self.call(ThreadCall::SetModel(model.clone())).await
    }

    pub async fn send_queued_now(&self, turn: u64) -> Result<(), String> {
        self.call(ThreadCall::SendQueuedNow(turn)).await
    }

    pub async fn edit_queued(&self, turn: u64, text: &str) -> Result<(), String> {
        self.call(ThreadCall::EditQueued {
            turn,
            text: text.to_owned(),
        })
        .await
    }

    pub async fn cancel_queued(&self, turn: u64) -> Result<(), String> {
        self.call(ThreadCall::CancelQueued(turn)).await
    }

    pub async fn respond(&self, request: &RequestId, decision: &str) -> Result<(), String> {
        self.call(ThreadCall::Respond {
            request: request.0.clone(),
            decision: decision.to_owned(),
        })
        .await
    }

    pub async fn answer(
        &self,
        request: &RequestId,
        answers: &[(String, Vec<String>)],
    ) -> Result<(), String> {
        self.call(ThreadCall::Answer {
            request: request.0.clone(),
            answers: answers.to_vec(),
        })
        .await
    }

    pub async fn dismiss(&self, request: &RequestId) -> Result<(), String> {
        self.call(ThreadCall::Dismiss(request.0.clone())).await
    }

    pub async fn answer_secret(
        &self,
        request: &RequestId,
        values: Vec<(String, crate::Secret)>,
    ) -> Result<(), String> {
        self.call(ThreadCall::AnswerSecret {
            request: request.0.clone(),
            values,
        })
        .await
    }

    pub async fn decline_secret(&self, request: &RequestId) -> Result<(), String> {
        self.call(ThreadCall::DeclineSecret(request.0.clone()))
            .await
    }

    pub async fn set_branch(&self, branch: &str, worktree: Option<&Path>) -> Result<(), String> {
        self.call(ThreadCall::SetBranch {
            branch: branch.to_owned(),
            worktree: worktree.map(text_path).transpose()?,
        })
        .await
    }

    pub async fn preview_open(&self, port: u16) -> Result<(), String> {
        self.call(ThreadCall::PreviewOpen(port)).await
    }

    pub async fn preview_close(&self) -> Result<(), String> {
        self.call(ThreadCall::PreviewClose).await
    }

    pub async fn preview_write(&self, connection: &str, data: &[u8]) -> Result<(), String> {
        self.call(ThreadCall::PreviewWrite {
            connection: connection.to_owned(),
            data: base64::engine::general_purpose::STANDARD.encode(data),
        })
        .await
    }

    pub async fn preview_stream(
        &self,
        connection: &str,
        port: u16,
    ) -> Result<Stream<String>, String> {
        let (root, id) = self.names();
        let ((), stream) = self
            .host
            .stream(api::Stream::Preview {
                root,
                id,
                connection: connection.to_owned(),
                port,
            })
            .await?;
        Ok(stream)
    }

    pub async fn browser_tabs(&self) -> Result<Watch<Vec<ServerBrowserTab>>, String> {
        let (root, id) = self.names();
        let (first, stream) = self
            .host
            .stream(api::Stream::BrowserTabs { root, id })
            .await?;
        Ok(Watch::from_stream(first, stream))
    }

    pub async fn browser_open(
        &self,
        url: Option<&str>,
        viewport: Option<&BrowserViewport>,
    ) -> Result<ServerBrowserTab, String> {
        self.call(ThreadCall::BrowserOpen {
            url: url.map(str::to_owned),
            viewport: viewport.cloned(),
        })
        .await
    }

    pub async fn browser_adjust(&self, tab: &str, adjust: &BrowserAdjust) -> Result<(), String> {
        self.call(ThreadCall::BrowserAdjust {
            tab: tab.to_owned(),
            adjust: adjust.clone(),
        })
        .await
    }

    pub async fn browser_resize(
        &self,
        tab: &str,
        viewport: &BrowserViewport,
    ) -> Result<(), String> {
        self.call(ThreadCall::BrowserResize {
            tab: tab.to_owned(),
            viewport: viewport.clone(),
        })
        .await
    }

    pub async fn browser_close(&self, tab: &str) -> Result<(), String> {
        self.call(ThreadCall::BrowserClose(tab.to_owned())).await
    }

    pub async fn browser_input(&self, connection: &str, message: Value) -> Result<(), String> {
        self.call(ThreadCall::BrowserInput {
            connection: connection.to_owned(),
            message,
        })
        .await
    }

    pub async fn browser_view(
        &self,
        connection: &str,
        tab: &str,
        width: u16,
        height: u16,
    ) -> Result<Stream<BrowserViewItem>, String> {
        let (root, id) = self.names();
        let ((), stream) = self
            .host
            .stream(api::Stream::BrowserView {
                root,
                id,
                connection: connection.to_owned(),
                tab: tab.to_owned(),
                width,
                height,
            })
            .await?;
        Ok(stream)
    }

    pub async fn terminal_open(&self, terminal: &str, cols: u16, rows: u16) -> Result<(), String> {
        self.call(ThreadCall::TerminalOpen {
            terminal: terminal.to_owned(),
            cols,
            rows,
        })
        .await
    }

    pub async fn terminal_events(
        &self,
        terminal: &str,
        cols: u16,
        rows: u16,
    ) -> Result<Stream<TerminalEvent>, String> {
        let (root, id) = self.names();
        let ((), stream) = self
            .host
            .stream(api::Stream::Terminal {
                root,
                id,
                terminal: terminal.to_owned(),
                cols,
                rows,
            })
            .await?;
        Ok(stream)
    }

    pub async fn terminal_write(&self, terminal: &str, data: &str) -> Result<(), String> {
        self.call(ThreadCall::TerminalWrite {
            terminal: terminal.to_owned(),
            data: data.to_owned(),
        })
        .await
    }

    pub async fn terminal_resize(
        &self,
        terminal: &str,
        cols: u16,
        rows: u16,
    ) -> Result<(), String> {
        self.call(ThreadCall::TerminalResize {
            terminal: terminal.to_owned(),
            cols,
            rows,
        })
        .await
    }

    pub async fn terminal_clear(&self, terminal: &str) -> Result<(), String> {
        self.call(ThreadCall::TerminalClear(terminal.to_owned()))
            .await
    }

    pub async fn terminal_close(&self, terminal: &str) -> Result<(), String> {
        self.call(ThreadCall::TerminalClose(terminal.to_owned()))
            .await
    }

    pub async fn list_files(&self, directory: Option<&str>) -> Result<Listing, String> {
        self.call(ThreadCall::ListFiles(directory.map(str::to_owned)))
            .await
    }

    pub async fn read_file(&self, path: &str) -> Result<FileContents, String> {
        self.call(ThreadCall::ReadFile(path.to_owned())).await
    }

    pub async fn write_file(&self, path: &str, contents: &str) -> Result<(), String> {
        self.call(ThreadCall::WriteFile {
            path: path.to_owned(),
            contents: contents.to_owned(),
        })
        .await
    }

    pub async fn html_render_page(&self, attachment: &str, title: &str) -> Result<String, String> {
        self.call(ThreadCall::HtmlRenderPage {
            attachment: attachment.to_owned(),
            title: title.to_owned(),
        })
        .await
    }

    pub async fn file_shell(&self) -> Result<FileShell, String> {
        self.call(ThreadCall::FileShell).await
    }

    pub async fn open_path(&self, path: &str, editor: &str, reveal: bool) -> Result<(), String> {
        self.call(ThreadCall::OpenPath {
            path: path.to_owned(),
            editor: editor.to_owned(),
            reveal,
        })
        .await
    }

    pub async fn read_asset(&self, path: &str) -> Result<FileAsset, String> {
        self.call(ThreadCall::ReadAsset(path.to_owned())).await
    }

    pub async fn search_files(&self, query: ContentQuery) -> Result<ContentSearch, String> {
        self.call(ThreadCall::SearchFiles(query)).await
    }

    pub async fn stop_server(&self, pid: u32, port: u16) -> Result<(), String> {
        self.call(ThreadCall::StopServer { pid, port }).await
    }

    pub async fn set_automation_enabled(&self, id: &str, enabled: bool) -> Result<(), String> {
        self.call(ThreadCall::SetAutomationEnabled {
            id: id.to_owned(),
            enabled,
        })
        .await
    }

    pub async fn run_automation_now(&self, id: &str) -> Result<(), String> {
        self.call(ThreadCall::RunAutomationNow(id.to_owned())).await
    }

    pub async fn visit(&self) -> Result<(), String> {
        self.call(ThreadCall::Visit).await
    }

    pub async fn stop_subagent(&self, subagent: &str) -> Result<(), String> {
        self.call(ThreadCall::StopSubagent(subagent.to_owned()))
            .await
    }

    pub async fn open_in_editor(&self, editor: &str) -> Result<(), String> {
        self.call(ThreadCall::OpenInEditor(editor.to_owned())).await
    }
}

#[derive(Clone)]
pub struct Git {
    host: Host,
    checkout: Checkout,
    branch_pulls: Arc<tokio::sync::Mutex<Option<(String, BranchPullRequests)>>>,
}

impl Git {
    fn new(host: Host, checkout: Checkout) -> Self {
        Self {
            host,
            checkout,
            branch_pulls: Arc::default(),
        }
    }

    async fn call<T: DeserializeOwned>(&self, call: GitCall) -> Result<T, String> {
        self.host
            .call(Call::Git {
                checkout: self.checkout.clone(),
                call,
            })
            .await
    }

    pub async fn status(&self) -> Result<GitStatus, String> {
        self.call(GitCall::Status).await
    }

    pub async fn watch(&self) -> Result<Stream<GitStatus>, String> {
        let ((), stream) = self
            .host
            .stream(api::Stream::GitWatch(self.checkout.clone()))
            .await?;
        Ok(stream)
    }

    pub async fn refs(&self, query: &str, cursor: u64, limit: u64) -> Result<Refs, String> {
        self.call(GitCall::Refs {
            query: query.to_owned(),
            cursor,
            limit,
        })
        .await
    }

    pub async fn remote_branches(
        &self,
        query: &str,
        cursor: u64,
        limit: u64,
    ) -> Result<RemoteBranches, String> {
        let mut page: RemoteBranches = self
            .call(GitCall::RemoteBranches {
                query: query.to_owned(),
                cursor,
                limit,
            })
            .await?;
        let mut known = self.branch_pulls.lock().await;
        let fresh = match known.as_ref() {
            Some((last, _)) => cursor == 0 && last == query,
            None => true,
        };
        if fresh {
            let pulls = self.call(GitCall::BranchPullRequests).await?;
            *known = Some((query.to_owned(), pulls));
        } else if let Some((last, _)) = known.as_mut()
            && cursor == 0
        {
            query.clone_into(last);
        }
        if let Some((_, pulls)) = known.as_ref() {
            pulls.attach(&mut page);
        }
        Ok(page)
    }

    pub async fn search_entries(&self, query: &str, limit: u64) -> Result<Vec<FileEntry>, String> {
        self.call(GitCall::SearchEntries {
            query: query.to_owned(),
            limit,
        })
        .await
    }

    pub async fn switch(&self, name: &str) -> Result<(), String> {
        self.call(GitCall::Switch(name.to_owned())).await
    }

    pub async fn create_branch(&self, name: &str) -> Result<(), String> {
        self.call(GitCall::CreateBranch(name.to_owned())).await
    }

    pub async fn init(&self) -> Result<(), String> {
        self.call(GitCall::Init).await
    }

    pub async fn pull(&self) -> Result<(String, String), String> {
        self.call(GitCall::Pull).await
    }

    pub async fn run(&self, request: GitActionRequest) -> Result<Stream<GitProgress>, String> {
        let ((), stream) = self
            .host
            .stream(api::Stream::GitRun {
                checkout: self.checkout.clone(),
                request,
            })
            .await?;
        Ok(stream)
    }

    pub async fn branch_diff(
        &self,
        ignore_whitespace: bool,
        base_ref: Option<&str>,
    ) -> Result<String, String> {
        self.call(GitCall::BranchDiff(
            ignore_whitespace,
            base_ref.map(str::to_owned),
        ))
        .await
    }

    pub async fn uncommitted_diff(&self, ignore_whitespace: bool) -> Result<String, String> {
        self.call(GitCall::UncommittedDiff(ignore_whitespace)).await
    }

    pub async fn resolve_pull_request(
        &self,
        reference: &str,
    ) -> Result<ResolvedPullRequest, String> {
        self.call(GitCall::ResolvePullRequest(reference.to_owned()))
            .await
    }

    pub async fn check_out_pull_request(
        &self,
        reference: &str,
        worktree: bool,
    ) -> Result<(String, Option<PathBuf>), String> {
        self.call(GitCall::CheckOutPullRequest {
            reference: reference.to_owned(),
            worktree,
        })
        .await
    }

    pub async fn publish(
        &self,
        provider: &str,
        repository: &str,
        public: bool,
    ) -> Result<(), String> {
        self.call(GitCall::Publish {
            provider: provider.to_owned(),
            repository: repository.to_owned(),
            public,
        })
        .await
    }

    pub async fn pull_requests(
        &self,
        query: &PullRequestQuery,
    ) -> Result<PullRequestListing, String> {
        self.call(GitCall::PullRequests(query.clone())).await
    }

    pub async fn pull_request(&self, number: u64) -> Result<PullRequestDetail, String> {
        self.call(GitCall::PullRequest(number)).await
    }

    pub async fn run_pull_request_action(
        &self,
        number: u64,
        action: &str,
        merge_method: Option<&str>,
        update_method: Option<&str>,
        expected_head_sha: Option<&str>,
    ) -> Result<(), String> {
        self.call(GitCall::RunPullRequestAction {
            number,
            action: action.to_owned(),
            merge_method: merge_method.map(str::to_owned),
            update_method: update_method.map(str::to_owned),
            expected_head_sha: expected_head_sha.map(str::to_owned),
        })
        .await
    }

    pub async fn pull_request_threads(&self, number: u64) -> Result<Vec<ReviewThread>, String> {
        self.call(GitCall::PullRequestThreads(number)).await
    }

    pub async fn pull_request_thread_comments(
        &self,
        number: u64,
        thread: &str,
        cursor: &str,
    ) -> Result<(Vec<ThreadComment>, Option<String>), String> {
        self.call(GitCall::PullRequestThreadComments {
            number,
            thread: thread.to_owned(),
            cursor: cursor.to_owned(),
        })
        .await
    }

    pub async fn reply_to_thread(
        &self,
        number: u64,
        thread: &str,
        body: &str,
    ) -> Result<(), String> {
        self.call(GitCall::ReplyToThread {
            number,
            thread: thread.to_owned(),
            body: body.to_owned(),
        })
        .await
    }

    pub async fn resolve_thread(
        &self,
        number: u64,
        thread: &str,
        resolved: bool,
    ) -> Result<(), String> {
        self.call(GitCall::ResolveThread {
            number,
            thread: thread.to_owned(),
            resolved,
        })
        .await
    }

    pub async fn update_comment(
        &self,
        number: u64,
        comment: &str,
        body: &str,
    ) -> Result<(), String> {
        self.call(GitCall::UpdateComment {
            number,
            comment: comment.to_owned(),
            body: body.to_owned(),
        })
        .await
    }

    pub async fn review_guide(&self, number: u64) -> Result<ReviewGuideState, String> {
        self.call(GitCall::ReviewGuide(number)).await
    }

    pub async fn generate_review_guide(&self, number: u64) -> Result<(), String> {
        self.call(GitCall::GenerateReviewGuide(number)).await
    }

    pub async fn pull_request_viewed(&self, number: u64) -> Result<Vec<FileViewed>, String> {
        self.call(GitCall::PullRequestViewed(number)).await
    }

    pub async fn set_pull_request_viewed(
        &self,
        number: u64,
        files: Vec<(String, bool)>,
    ) -> Result<(), String> {
        self.call(GitCall::SetPullRequestViewed { number, files })
            .await
    }

    pub async fn pull_request_worktree(
        &self,
        reference: &str,
    ) -> Result<(String, Option<PathBuf>), String> {
        self.call(GitCall::PullRequestWorktree(reference.to_owned()))
            .await
    }

    pub async fn pull_request_files(
        &self,
        number: u64,
        commit: Option<&str>,
    ) -> Result<PullRequestDiff, String> {
        self.call(GitCall::PullRequestFiles {
            number,
            commit: commit.map(str::to_owned),
        })
        .await
    }

    pub async fn pull_request_timeline(&self, number: u64) -> Result<Vec<TimelineEvent>, String> {
        self.call(GitCall::PullRequestTimeline(number)).await
    }

    pub async fn submit_review(
        &self,
        number: u64,
        verdict: ReviewVerdict,
        body: &str,
        comments: &[LineComment],
    ) -> Result<(), String> {
        self.call(GitCall::SubmitReview {
            number,
            verdict,
            body: body.to_owned(),
            comments: comments.to_vec(),
        })
        .await
    }

    pub async fn comment_on_pull_request(&self, number: u64, body: &str) -> Result<(), String> {
        self.call(GitCall::CommentOnPullRequest {
            number,
            body: body.to_owned(),
        })
        .await
    }

    pub async fn issues(&self, query: &IssueQuery) -> Result<IssueListing, String> {
        self.call(GitCall::Issues(query.clone())).await
    }

    pub async fn issue(&self, reference: &IssueRef) -> Result<IssueDetail, String> {
        self.call(GitCall::Issue(reference.clone())).await
    }

    pub async fn issue_comments(
        &self,
        reference: &IssueRef,
        cursor: &str,
    ) -> Result<(Vec<IssueComment>, Option<String>), String> {
        self.call(GitCall::IssueComments {
            reference: reference.clone(),
            cursor: cursor.to_owned(),
        })
        .await
    }

    pub async fn comment_on_issue(
        &self,
        reference: &IssueRef,
        body: &str,
        audience: Option<&str>,
    ) -> Result<(), String> {
        self.call(GitCall::CommentOnIssue {
            reference: reference.clone(),
            body: body.to_owned(),
            audience: audience.map(str::to_owned),
        })
        .await
    }

    pub async fn react_to_issue(
        &self,
        reference: &IssueRef,
        subject: Option<&str>,
        content: &str,
        reacted: bool,
    ) -> Result<(), String> {
        self.call(GitCall::ReactToIssue {
            reference: reference.clone(),
            subject: subject.map(str::to_owned),
            content: content.to_owned(),
            reacted,
        })
        .await
    }

    pub async fn issue_threads(&self, reference: &IssueRef) -> Result<Vec<IssueThread>, String> {
        self.call(GitCall::IssueThreads(reference.clone())).await
    }

    pub async fn update_issue(&self, reference: &IssueRef, edit: &IssueEdit) -> Result<(), String> {
        self.call(GitCall::UpdateIssue {
            reference: reference.clone(),
            edit: edit.clone(),
        })
        .await
    }

    pub async fn set_issue_state(&self, reference: &IssueRef, state: &str) -> Result<(), String> {
        self.call(GitCall::SetIssueState {
            reference: reference.clone(),
            state: state.to_owned(),
        })
        .await
    }

    pub async fn issue_candidates(
        &self,
        scope: &IssueScope,
        query: Option<&str>,
    ) -> Result<IssueCandidates, String> {
        self.call(GitCall::IssueCandidates {
            scope: scope.clone(),
            query: query.map(str::to_owned),
        })
        .await
    }
}
