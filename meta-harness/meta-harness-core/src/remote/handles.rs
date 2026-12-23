use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use base64::Engine as _;
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::{Host, Stream};
use crate::api::{self, Call, Checkout, GitCall, ProjectCall, ThreadCall};
use crate::{
    ArtifactPage, AssetPart, Automation, BranchCommits, BranchPullRequests, BrowserAdjust,
    BrowserFile, BrowserLook, BrowserViewItem, BrowserViewport, CommandOutputFrame, ContentQuery,
    ContentSearch, Context, DiffFile, DiffFiles, DiffSource, EarlierItems, FileAsset, FileContents,
    FileEntry, FilePatch, FileShell, FileViewed, GitActionRequest, GitProgress, GitStatus, Handoff,
    HandoffOption, HostResources, IssueCandidates, IssueComment, IssueDetail, IssueEdit,
    IssueListing, IssueQuery, IssueRef, IssueScope, IssueThread, ItemId, LabelCandidate,
    LineComment, LineCount, Lineage, LineageChanges, LinkedThreadFrame, Listing, LocalServer,
    Media, ModelChoice, Outgoing, PendingRequest, Permissions, ProjectScript, ProviderLimits,
    PullRequestAction, PullRequestActivity, PullRequestArtifacts, PullRequestAt, PullRequestDetail,
    PullRequestDiff, PullRequestEdit, PullRequestListing, PullRequestQuery, PullRequestStack,
    Reach, Refs, RemoteBranches, Repository, RequestId, ResolvedPullRequest, Resumed,
    ReviewGuideState, ReviewThread, ReviewVerdict, ReviewerCandidate, ServerBrowserTab, SetChoice,
    Snapshot, StartThread, Statistics, StreamPoint, TerminalEvent, ThreadChange, ThreadComment,
    ThreadEvent, ThreadSummary, ToolChanges, Turn, TurnDiff, TurnFile, UsageLimits, Watch,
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
        self.call::<()>(project.asks(ProjectCall::Find)).await?;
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
    fn asks(&self, call: ProjectCall) -> Call {
        Call::Project {
            root: self.root.clone(),
            call,
        }
    }

    async fn call<T: DeserializeOwned>(&self, call: ProjectCall) -> Result<T, String> {
        self.host.call(self.asks(call)).await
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

    calls! {
        threads() -> Vec<ThreadSummary> => ProjectCall::Threads;
        only_thread_in_worktree(thread: &ThreadSummary) -> bool =>
            ProjectCall::OnlyThreadInWorktree(Box::new(thread.clone()));
        delete(thread: &ThreadSummary, worktree: bool) -> () =>
            ProjectCall::Delete { thread: Box::new(thread.clone()), worktree };
        delete_unused(thread: &str) -> bool => ProjectCall::DeleteUnused(thread.to_owned());
        archive(thread: &str, archived: bool) -> () =>
            ProjectCall::Archive { thread: thread.to_owned(), archived };
        move_thread(thread: &str, root: Option<&str>) -> () =>
            ProjectCall::MoveThread { thread: thread.to_owned(), root: root.map(str::to_owned) };
        rename(thread: &str, title: &str) -> () =>
            ProjectCall::Rename { thread: thread.to_owned(), title: title.to_owned() };
        change(thread: &str, change: &ThreadChange) -> () =>
            ProjectCall::Change { thread: thread.to_owned(), change: change.clone() };
    }
}

#[derive(Clone)]
pub struct Thread {
    host: Host,
    root: String,
    id: String,
}

macro_rules! streams {
    ($($name:ident($($arg:ident: $ty:ty),*) -> $out:ty => $open:ident $variant:ident { $($fields:tt)* };)*) => {
        $(pub async fn $name(&self, $($arg: $ty),*) -> Result<$out, String> {
            self.host.$open(api::Stream::$variant {
                root: self.root.clone(), id: self.id.clone(), $($fields)*
            }).await
        })*
    };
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

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn git(&self) -> Git {
        Git::new(
            self.host.clone(),
            Checkout::Thread {
                root: self.root.clone(),
                id: self.id.clone(),
            },
        )
    }

    pub fn repository_git(&self, repository: &str) -> Git {
        Git::new(
            self.host.clone(),
            Checkout::Repository {
                root: self.root.clone(),
                id: self.id.clone(),
                repository: repository.to_owned(),
            },
        )
    }

    streams! {
        subscribe_through(reach: &Reach) -> (Snapshot, Stream<ThreadEvent>) =>
            stream Subscribe { reach: reach.clone() };
        resume(since: &StreamPoint, reach: &Reach) -> (Resumed, Stream<ThreadEvent>) =>
            stream Resume { since: since.clone(), reach: reach.clone() };
        servers() -> Watch<Vec<LocalServer>> => watch Servers {};
        automations() -> Watch<Vec<Automation>> => watch Automations {};
        lineage_changes() -> LineageChanges => changes LineageChanges {};
        browser_tabs() -> Watch<Vec<ServerBrowserTab>> => watch BrowserTabs {};
        preview_stream(connection: &str, port: u16) -> Stream<String> =>
            items Preview { connection: connection.to_owned(), port };
        browser_view(connection: &str, tab: &str, width: u16, height: u16) -> Stream<BrowserViewItem> =>
            items BrowserView { connection: connection.to_owned(), tab: tab.to_owned(), width, height };
        terminal_events(terminal: &str, cols: u16, rows: u16) -> Stream<TerminalEvent> =>
            items Terminal { terminal: terminal.to_owned(), cols, rows };
        command_output(item: ItemId) -> Stream<CommandOutputFrame> => items CommandOutput { item };
        linked_thread(environment: &str, thread: &str, through: Option<String>) -> Stream<LinkedThreadFrame> =>
            items LinkedThread { environment: environment.to_owned(), thread: thread.to_owned(), through };
    }

    pub async fn subscribe(&self) -> Result<(Snapshot, Stream<ThreadEvent>), String> {
        self.subscribe_through(&Reach::Start).await
    }

    pub async fn snapshot(&self) -> Result<Snapshot, String> {
        self.snapshot_through(&Reach::Start).await
    }

    pub async fn fork(&self, turn: u64, thread: Option<String>) -> Result<String, String> {
        let requested = thread.clone();
        let id: String = self.call(ThreadCall::Fork { turn, thread }).await?;
        started_as(requested.as_deref(), id)
    }

    pub async fn side_chat(&self, thread: Option<String>) -> Result<String, String> {
        let requested = thread.clone();
        let id: String = self.call(ThreadCall::SideChat(thread)).await?;
        started_as(requested.as_deref(), id)
    }

    calls! {
        answer(request: &RequestId, answers: &[(String, Vec<String>)]) -> () =>
            ThreadCall::Answer { request: request.0.clone(), answers: answers.to_vec() };
        answer_secret(request: &RequestId, values: Vec<(String, crate::Secret)>) -> () =>
            ThreadCall::AnswerSecret { request: request.0.clone(), values };
        start_mcp_sign_in(server: &str) -> crate::McpSignInPage =>
            ThreadCall::StartMcpSignIn(server.to_owned());
        finish_mcp_sign_in(server: &str, provider_thread: &str, address: crate::Secret) -> u64 =>
            ThreadCall::FinishMcpSignIn {
                server: server.to_owned(), provider_thread: provider_thread.to_owned(), address
            };
        set_branch(branch: &str, worktree: Option<&Path>) -> () =>
            ThreadCall::SetBranch { branch: branch.to_owned(), worktree: worktree.map(text_path).transpose()? };
        preview_write(connection: &str, data: &[u8]) -> () =>
            ThreadCall::PreviewWrite { connection: connection.to_owned(), data: base64::engine::general_purpose::STANDARD.encode(data) };
        title() -> String => ThreadCall::Title;
        worktree() -> Option<PathBuf> => ThreadCall::Worktree;
        ended() -> bool => ThreadCall::Ended;
        snapshot_through(reach: &Reach) -> Snapshot => ThreadCall::Snapshot { reach: reach.clone() };
        earlier(cursor: &str) -> EarlierItems => ThreadCall::Earlier(cursor.to_owned());
        requests() -> Vec<PendingRequest> => ThreadCall::Requests;
        turns() -> Vec<Turn> => ThreadCall::Turns;
        statistics() -> Statistics => ThreadCall::Statistics;
        context() -> Option<Context> => ThreadCall::Context;
        model() -> Option<ModelChoice> => ThreadCall::Model;
        permissions() -> Option<Permissions> => ThreadCall::Permissions;
        record() -> Value => ThreadCall::Record;
        turn_files() -> Vec<(u64, Vec<TurnFile>)> => ThreadCall::TurnFiles;
        stop() -> () => ThreadCall::Stop;
        usage_limits() -> Option<UsageLimits> => ThreadCall::UsageLimits;
        source_limits() -> Vec<ProviderLimits> => ThreadCall::SourceLimits;
        editors() -> Vec<String> => ThreadCall::Editors;
        host_resources() -> HostResources => ThreadCall::HostResources;
        repositories() -> Vec<Repository> => ThreadCall::Repositories;
        project_scripts() -> Vec<ProjectScript> => ThreadCall::ProjectScripts;
        lineage() -> Lineage => ThreadCall::Lineage;
        merge_back() -> () => ThreadCall::MergeBack;
        disconnect() -> () => ThreadCall::Disconnect;
        handoff_options() -> Vec<HandoffOption> => ThreadCall::HandoffOptions;
        handoff_start(environment_id: &str, project_id: Option<&str>, request: Option<&str>) -> Handoff =>
            ThreadCall::HandoffStart {
                environment_id: environment_id.to_owned(),
                project_id: project_id.map(str::to_owned),
                request: request.map(str::to_owned),
            };
        handoff_cancel() -> () => ThreadCall::HandoffCancel;
        handoff_decline(request: &str) -> () => ThreadCall::HandoffDecline(request.to_owned());
        link_decline(request: &str) -> () => ThreadCall::LinkDecline(request.to_owned());
        handoff_adopt() -> () => ThreadCall::HandoffAdopt;
        cancel_setup() -> bool => ThreadCall::CancelSetup;
        retry_setup(turn: u64) -> () => ThreadCall::RetrySetup(turn);
        move_queued(turn: u64, before: Option<u64>) -> () => ThreadCall::MoveQueued { turn, before };
        send_with(text: &str, steer: bool, outgoing: Outgoing) -> () =>
            ThreadCall::Send { text: text.to_owned(), steer, outgoing };
        diff(from: u64, to: u64, ignore_whitespace: bool) -> TurnDiff =>
            ThreadCall::Diff { from, to, ignore_whitespace };
        file_patch(from: u64, to: u64, path: &str, ignore_whitespace: bool) -> FilePatch =>
            ThreadCall::FilePatch { from, to, ignore_whitespace, path: path.to_owned() };
        revert(turn: u64, restore_files: bool) -> String =>
            ThreadCall::Revert { turn, restore_files };
        set_permissions(permissions: Permissions) -> () => ThreadCall::SetPermissions(permissions);
        set_model(model: &ModelChoice) -> () => ThreadCall::SetModel(model.clone());
        set_tools(set: SetChoice, changes: ToolChanges, turned: BTreeMap<String, bool>) -> () =>
            ThreadCall::SetTools { set, changes, turned };
        send_queued_now(turn: u64) -> () => ThreadCall::SendQueuedNow(turn);
        edit_queued(turn: u64, text: &str) -> () =>
            ThreadCall::EditQueued { turn, text: text.to_owned() };
        cancel_queued(turn: u64) -> () => ThreadCall::CancelQueued(turn);
        respond(request: &RequestId, decision: &str) -> () =>
            ThreadCall::Respond { request: request.0.clone(), decision: decision.to_owned() };
        dismiss(request: &RequestId) -> () => ThreadCall::Dismiss(request.0.clone());
        decline_secret(request: &RequestId) -> () => ThreadCall::DeclineSecret(request.0.clone());
        preview_open(port: u16) -> () => ThreadCall::PreviewOpen(port);
        preview_close() -> () => ThreadCall::PreviewClose;
        browser_open(
            url: Option<&str>, viewport: Option<&BrowserViewport>, look: &BrowserLook
        ) -> ServerBrowserTab => ThreadCall::BrowserOpen {
            url: url.map(str::to_owned),
            viewport: viewport.cloned(),
            look: look.clone(),
        };
        browser_adjust(tab: &str, adjust: &BrowserAdjust) -> () =>
            ThreadCall::BrowserAdjust { tab: tab.to_owned(), adjust: adjust.clone() };
        browser_resize(tab: &str, viewport: &BrowserViewport) -> () =>
            ThreadCall::BrowserResize { tab: tab.to_owned(), viewport: viewport.clone() };
        browser_close(tab: &str) -> () => ThreadCall::BrowserClose(tab.to_owned());
        browser_download(tab: &str, id: &str) -> FileAsset =>
            ThreadCall::BrowserDownload { tab: tab.to_owned(), id: id.to_owned() };
        browser_upload(tab: &str, chooser: &str, files: Vec<BrowserFile>) -> () =>
            ThreadCall::BrowserUpload { tab: tab.to_owned(), chooser: chooser.to_owned(), files };
        browser_input(connection: &str, message: Value) -> () =>
            ThreadCall::BrowserInput { connection: connection.to_owned(), message };
        terminals() -> Vec<String> => ThreadCall::Terminals;
        terminal_open(terminal: &str, cols: u16, rows: u16) -> () =>
            ThreadCall::TerminalOpen { terminal: terminal.to_owned(), cols, rows };
        terminal_write(terminal: &str, data: &str) -> () =>
            ThreadCall::TerminalWrite { terminal: terminal.to_owned(), data: data.to_owned() };
        terminal_resize(terminal: &str, cols: u16, rows: u16) -> () =>
            ThreadCall::TerminalResize { terminal: terminal.to_owned(), cols, rows };
        terminal_clear(terminal: &str) -> () => ThreadCall::TerminalClear(terminal.to_owned());
        terminal_close(terminal: &str) -> () => ThreadCall::TerminalClose(terminal.to_owned());
        list_files(directory: Option<&str>) -> Listing =>
            ThreadCall::ListFiles(directory.map(str::to_owned));
        read_file(path: &str) -> FileContents => ThreadCall::ReadFile(path.to_owned());
        write_file(path: &str, contents: &str) -> () =>
            ThreadCall::WriteFile { path: path.to_owned(), contents: contents.to_owned() };
        html_render_page(attachment: &str, title: &str) -> String =>
            ThreadCall::HtmlRenderPage {
                attachment: attachment.to_owned(),
                title: title.to_owned(),
            };
        file_shell() -> FileShell => ThreadCall::FileShell;
        open_path(path: &str, editor: &str, reveal: bool) -> () =>
            ThreadCall::OpenPath { path: path.to_owned(), editor: editor.to_owned(), reveal };
        read_asset(path: &str) -> FileAsset => ThreadCall::ReadAsset(path.to_owned());
        read_asset_part(path: &str, offset: u64, length: u32) -> AssetPart =>
            ThreadCall::ReadAssetPart { path: path.to_owned(), offset, length };
        read_media(media: Media) -> FileAsset => ThreadCall::ReadMedia(media);
        recover_from_limit(resume: Option<bool>, snooze: Option<bool>) -> () =>
            ThreadCall::RecoverFromLimit { resume, snooze };
        search_files(query: ContentQuery) -> ContentSearch => ThreadCall::SearchFiles(query);
        stop_server(pid: u32, port: u16) -> () => ThreadCall::StopServer { pid, port };
        set_automation_enabled(id: &str, enabled: bool) -> () =>
            ThreadCall::SetAutomationEnabled { id: id.to_owned(), enabled };
        set_automation_delivery(id: &str, delivery: crate::Delivery) -> () =>
            ThreadCall::SetAutomationDelivery { id: id.to_owned(), delivery };
        run_automation_now(id: &str) -> () => ThreadCall::RunAutomationNow(id.to_owned());
        visit() -> () => ThreadCall::Visit;
        restart_session() -> () => ThreadCall::RestartSession;
        linked_thread_earlier(environment: &str, thread: &str) -> () =>
            ThreadCall::LinkedThreadEarlier { environment: environment.to_owned(), thread: thread.to_owned() };
        linked_command_output(environment: &str, thread: &str, item: ItemId) -> CommandOutputFrame =>
            ThreadCall::LinkedCommandOutput {
                environment: environment.to_owned(),
                thread: thread.to_owned(),
                item,
            };
        stop_subagent(subagent: &str) -> () => ThreadCall::StopSubagent(subagent.to_owned());
        open_in_editor(editor: &str) -> () => ThreadCall::OpenInEditor(editor.to_owned());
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

    pub async fn watch(&self) -> Result<Stream<GitStatus>, String> {
        self.host
            .items(api::Stream::GitWatch(self.checkout.clone()))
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

    pub async fn run(&self, request: GitActionRequest) -> Result<Stream<GitProgress>, String> {
        self.host
            .items(api::Stream::GitRun {
                checkout: self.checkout.clone(),
                request,
            })
            .await
    }

    calls! {
        set_pull_request_viewed(number: u64, files: Vec<(String, bool)>) -> () =>
            GitCall::SetPullRequestViewed { number, files };
        status() -> GitStatus => GitCall::Status;
        refs(query: &str, cursor: u64, limit: u64) -> Refs =>
            GitCall::Refs { query: query.to_owned(), cursor, limit };
        search_entries(query: &str, limit: u64) -> Vec<FileEntry> =>
            GitCall::SearchEntries { query: query.to_owned(), limit };
        switch(name: &str) -> () => GitCall::Switch(name.to_owned());
        create_branch(name: &str) -> () => GitCall::CreateBranch(name.to_owned());
        init() -> () => GitCall::Init;
        pull() -> (String, String) => GitCall::Pull;
        diff_files(source: &DiffSource, ignore_whitespace: bool) -> DiffFiles =>
            GitCall::DiffFiles { source: source.clone(), ignore_whitespace };
        file_patch(source: &DiffSource, file: &DiffFile, ignore_whitespace: bool) -> FilePatch =>
            GitCall::FilePatch { source: source.clone(), file: file.clone(), ignore_whitespace };
        branch_commits(base_ref: Option<&str>) -> BranchCommits =>
            GitCall::BranchCommits(base_ref.map(str::to_owned));
        resolve_pull_request(reference: &str) -> ResolvedPullRequest =>
            GitCall::ResolvePullRequest(reference.to_owned());
        check_out_pull_request(reference: &str, worktree: bool) -> (String, Option<PathBuf>) =>
            GitCall::CheckOutPullRequest { reference: reference.to_owned(), worktree };
        publish(provider: &str, repository: &str, public: bool) -> () =>
            GitCall::Publish {
                provider: provider.to_owned(),
                repository: repository.to_owned(),
                public,
            };
        pull_requests(query: &PullRequestQuery) -> PullRequestListing =>
            GitCall::PullRequests(query.clone());
        pull_request(number: u64) -> PullRequestDetail => GitCall::PullRequest(number);
        run_pull_request_action(number: u64, action: &PullRequestAction) -> () =>
            GitCall::RunPullRequestAction { number, action: action.clone() };
        pull_request_sizes(pulls: &[PullRequestAt]) -> Vec<Option<LineCount>> =>
            GitCall::PullRequestSizes(pulls.to_vec());
        forget_pull_request(number: u64) -> () => GitCall::ForgetPullRequest(number);
        update_pull_request(number: u64, edit: &PullRequestEdit) -> () =>
            GitCall::UpdatePullRequest { number, edit: edit.clone() };
        react_to_pull_request(
            number: u64,
            subject: Option<&str>,
            content: &str,
            reacted: bool
        ) -> () =>
            GitCall::ReactToPullRequest {
                number,
                subject: subject.map(str::to_owned),
                content: content.to_owned(),
                reacted,
            };
        reviewer_candidates(number: u64, query: Option<&str>) -> (Vec<ReviewerCandidate>, bool) =>
            GitCall::ReviewerCandidates { number, query: query.map(str::to_owned) };
        request_reviewers(number: u64, reviewers: &[(String, String)], requested: bool) -> () =>
            GitCall::RequestReviewers { number, reviewers: reviewers.to_vec(), requested };
        label_candidates(number: u64) -> (Vec<LabelCandidate>, bool) =>
            GitCall::LabelCandidates(number);
        set_pull_request_labels(number: u64, labels: &[String], applied: bool) -> () =>
            GitCall::SetPullRequestLabels { number, labels: labels.to_vec(), applied };
        pull_request_stack(number: u64) -> Option<PullRequestStack> =>
            GitCall::PullRequestStack(number);
        pull_request_threads(number: u64) -> Vec<ReviewThread> =>
            GitCall::PullRequestThreads(number);
        pull_request_thread_comments(
            number: u64,
            thread: &str,
            cursor: &str
        ) -> (Vec<ThreadComment>, Option<String>) =>
            GitCall::PullRequestThreadComments {
                number,
                thread: thread.to_owned(),
                cursor: cursor.to_owned(),
            };
        reply_to_thread(number: u64, thread: &str, body: &str) -> () =>
            GitCall::ReplyToThread { number, thread: thread.to_owned(), body: body.to_owned() };
        resolve_thread(number: u64, thread: &str, resolved: bool) -> () =>
            GitCall::ResolveThread { number, thread: thread.to_owned(), resolved };
        update_comment(number: u64, comment: &str, body: &str) -> () =>
            GitCall::UpdateComment { number, comment: comment.to_owned(), body: body.to_owned() };
        review_guide(number: u64) -> ReviewGuideState => GitCall::ReviewGuide(number);
        generate_review_guide(number: u64) -> () => GitCall::GenerateReviewGuide(number);
        pull_request_viewed(number: u64) -> Vec<FileViewed> => GitCall::PullRequestViewed(number);
        pull_request_worktree(reference: &str) -> (String, Option<PathBuf>) =>
            GitCall::PullRequestWorktree(reference.to_owned());
        pull_request_files(number: u64, commit: Option<&str>) -> PullRequestDiff =>
            GitCall::PullRequestFiles { number, commit: commit.map(str::to_owned) };
        pull_request_activity(number: u64) -> PullRequestActivity =>
            GitCall::PullRequestActivity(number);
        pull_request_artifacts(at: &ArtifactPage) -> PullRequestArtifacts =>
            GitCall::PullRequestArtifacts(at.clone());
        pull_request_artifact_html(at: &ArtifactPage, artifact: u64, updated: &str)
            -> Option<String> =>
            GitCall::PullRequestArtifactHtml {
                at: at.clone(), artifact, updated: updated.to_owned(),
            };
        submit_review(
            number: u64,
            verdict: ReviewVerdict,
            body: &str,
            comments: &[LineComment],
            expected_head_sha: Option<&str>
        ) -> () =>
            GitCall::SubmitReview {
                number,
                verdict,
                body: body.to_owned(),
                comments: comments.to_vec(),
                expected_head_sha: expected_head_sha.map(str::to_owned),
            };
        comment_on_pull_request(number: u64, body: &str) -> () =>
            GitCall::CommentOnPullRequest { number, body: body.to_owned() };
        issues(query: &IssueQuery) -> IssueListing => GitCall::Issues(query.clone());
        issue(reference: &IssueRef) -> IssueDetail => GitCall::Issue(reference.clone());
        issue_comments(reference: &IssueRef, cursor: &str) -> (Vec<IssueComment>, Option<String>) =>
            GitCall::IssueComments { reference: reference.clone(), cursor: cursor.to_owned() };
        comment_on_issue(reference: &IssueRef, body: &str, audience: Option<&str>) -> () =>
            GitCall::CommentOnIssue {
                reference: reference.clone(),
                body: body.to_owned(),
                audience: audience.map(str::to_owned),
            };
        react_to_issue(
            reference: &IssueRef,
            subject: Option<&str>,
            content: &str,
            reacted: bool
        ) -> () =>
            GitCall::ReactToIssue {
                reference: reference.clone(),
                subject: subject.map(str::to_owned),
                content: content.to_owned(),
                reacted,
            };
        issue_threads(reference: &IssueRef) -> Vec<IssueThread> =>
            GitCall::IssueThreads(reference.clone());
        update_issue(reference: &IssueRef, edit: &IssueEdit) -> () =>
            GitCall::UpdateIssue { reference: reference.clone(), edit: edit.clone() };
        set_issue_state(reference: &IssueRef, state: &str) -> () =>
            GitCall::SetIssueState { reference: reference.clone(), state: state.to_owned() };
        issue_candidates(scope: &IssueScope, query: Option<&str>) -> IssueCandidates =>
            GitCall::IssueCandidates { scope: scope.clone(), query: query.map(str::to_owned) };
    }
}
