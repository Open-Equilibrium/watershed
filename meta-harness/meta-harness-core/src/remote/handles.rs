use std::path::{Path, PathBuf};

use base64::Engine as _;
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::{Host, Stream};
use crate::api::{self, Call, Checkout, GitCall, ProjectCall, ThreadCall};
use crate::{
    Automation, BrowserAdjust, BrowserViewItem, BrowserViewport, ContentQuery, ContentSearch,
    Context, FileAsset, FileContents, FileEntry, FileShell, FileViewed, GitActionRequest,
    GitProgress, GitStatus, Handoff, HandoffOption, HostResources, IssueCandidates, IssueComment,
    IssueDetail, IssueEdit, IssueListing, IssueQuery, IssueRef, IssueScope, IssueThread,
    LineComment, Lineage, LineageChanges, Listing, LocalServer, ModelChoice, Outgoing, Permissions,
    ProjectScript, PullRequestDetail, PullRequestDiff, PullRequestListing, PullRequestQuery, Refs,
    Repository, RequestId, ResolvedPullRequest, ReviewGuideState, ReviewThread, ReviewVerdict,
    ServerBrowserTab, Snapshot, StartThread, Statistics, TerminalEvent, ThreadChange,
    ThreadComment, ThreadEvent, ThreadMatch, ThreadSummary, TimelineEvent, Turn, UsageLimits,
    Watch,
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
        Ok(Git {
            host: self.clone(),
            checkout: Checkout::Project(text_path(root)?),
        })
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
        Git {
            host: self.host.clone(),
            checkout: Checkout::Project(self.root.clone()),
        }
    }

    calls! {
        threads() -> Vec<ThreadSummary> => ProjectCall::Threads;
        only_thread_in_worktree(thread: &ThreadSummary) -> bool =>
            ProjectCall::OnlyThreadInWorktree(thread.clone());
        delete(thread: &ThreadSummary, worktree: bool) -> () =>
            ProjectCall::Delete { thread: thread.clone(), worktree };
        archive(thread: &str, archived: bool) -> () =>
            ProjectCall::Archive { thread: thread.to_owned(), archived };
        move_thread(thread: &str, root: Option<&str>) -> () =>
            ProjectCall::MoveThread { thread: thread.to_owned(), root: root.map(str::to_owned) };
        rename(thread: &str, title: &str) -> () =>
            ProjectCall::Rename { thread: thread.to_owned(), title: title.to_owned() };
        change(thread: &str, change: &ThreadChange) -> () =>
            ProjectCall::Change { thread: thread.to_owned(), change: change.clone() };
        search(query: &str) -> Vec<ThreadMatch> => ProjectCall::Search { query: query.to_owned() };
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
        Git {
            host: self.host.clone(),
            checkout: Checkout::Thread { root, id },
        }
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
    pub async fn send(&self, text: &str, steer: bool) -> Result<(), String> {
        self.send_with(text, steer, Outgoing::default()).await
    }

    pub async fn fork(&self, turn: u64, thread: Option<String>) -> Result<String, String> {
        let requested = thread.clone();
        let id: String = self.call(ThreadCall::Fork { turn, thread }).await?;
        started_as(requested.as_deref(), id)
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

    pub async fn set_branch(&self, branch: &str, worktree: Option<&Path>) -> Result<(), String> {
        self.call(ThreadCall::SetBranch {
            branch: branch.to_owned(),
            worktree: worktree.map(text_path).transpose()?,
        })
        .await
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

    calls! {
        title() -> String => ThreadCall::Title;
        worktree() -> Option<PathBuf> => ThreadCall::Worktree;
        ended() -> bool => ThreadCall::Ended;
        snapshot() -> Snapshot => ThreadCall::Snapshot;
        turns() -> Vec<Turn> => ThreadCall::Turns;
        statistics() -> Statistics => ThreadCall::Statistics;
        context() -> Option<Context> => ThreadCall::Context;
        model() -> Option<ModelChoice> => ThreadCall::Model;
        permissions() -> Option<Permissions> => ThreadCall::Permissions;
        record() -> Value => ThreadCall::Record;
        stop() -> () => ThreadCall::Stop;
        usage_limits() -> Option<UsageLimits> => ThreadCall::UsageLimits;
        editors() -> Vec<String> => ThreadCall::Editors;
        host_resources() -> HostResources => ThreadCall::HostResources;
        repositories() -> Vec<Repository> => ThreadCall::Repositories;
        project_scripts() -> Vec<ProjectScript> => ThreadCall::ProjectScripts;
        lineage() -> Lineage => ThreadCall::Lineage;
        merge_back() -> () => ThreadCall::MergeBack;
        disconnect() -> () => ThreadCall::Disconnect;
        handoff_options() -> Vec<HandoffOption> => ThreadCall::HandoffOptions;
        handoff_start(environment_id: &str, project_id: Option<&str>) -> Handoff =>
            ThreadCall::HandoffStart {
                environment_id: environment_id.to_owned(),
                project_id: project_id.map(str::to_owned),
            };
        handoff_cancel() -> () => ThreadCall::HandoffCancel;
        handoff_adopt() -> () => ThreadCall::HandoffAdopt;
        send_with(text: &str, steer: bool, outgoing: Outgoing) -> () =>
            ThreadCall::Send { text: text.to_owned(), steer, outgoing };
        diff(from: u64, to: u64, ignore_whitespace: bool) -> String =>
            ThreadCall::Diff { from, to, ignore_whitespace };
        revert(turn: u64, restore_files: bool) -> String =>
            ThreadCall::Revert { turn, restore_files };
        set_permissions(permissions: Permissions) -> () => ThreadCall::SetPermissions(permissions);
        set_model(model: &ModelChoice) -> () => ThreadCall::SetModel(model.clone());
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
        browser_open(url: Option<&str>, viewport: Option<&BrowserViewport>) -> ServerBrowserTab =>
            ThreadCall::BrowserOpen { url: url.map(str::to_owned), viewport: viewport.cloned() };
        browser_adjust(tab: &str, adjust: &BrowserAdjust) -> () =>
            ThreadCall::BrowserAdjust { tab: tab.to_owned(), adjust: adjust.clone() };
        browser_resize(tab: &str, viewport: &BrowserViewport) -> () =>
            ThreadCall::BrowserResize { tab: tab.to_owned(), viewport: viewport.clone() };
        browser_close(tab: &str) -> () => ThreadCall::BrowserClose(tab.to_owned());
        browser_input(connection: &str, message: Value) -> () =>
            ThreadCall::BrowserInput { connection: connection.to_owned(), message };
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
        search_files(query: ContentQuery) -> ContentSearch => ThreadCall::SearchFiles(query);
        stop_server(pid: u32, port: u16) -> () => ThreadCall::StopServer { pid, port };
        set_automation_enabled(id: &str, enabled: bool) -> () =>
            ThreadCall::SetAutomationEnabled { id: id.to_owned(), enabled };
        run_automation_now(id: &str) -> () => ThreadCall::RunAutomationNow(id.to_owned());
        visit() -> () => ThreadCall::Visit;
        stop_subagent(subagent: &str) -> () => ThreadCall::StopSubagent(subagent.to_owned());
        open_in_editor(editor: &str) -> () => ThreadCall::OpenInEditor(editor.to_owned());
    }
}

#[derive(Clone)]
pub struct Git {
    host: Host,
    checkout: Checkout,
}

impl Git {
    async fn call<T: DeserializeOwned>(&self, call: GitCall) -> Result<T, String> {
        self.host
            .call(Call::Git {
                checkout: self.checkout.clone(),
                call,
            })
            .await
    }

    pub async fn watch(&self) -> Result<Stream<GitStatus>, String> {
        let ((), stream) = self
            .host
            .stream(api::Stream::GitWatch(self.checkout.clone()))
            .await?;
        Ok(stream)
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

    pub async fn set_pull_request_viewed(
        &self,
        number: u64,
        files: Vec<(String, bool)>,
    ) -> Result<(), String> {
        self.call(GitCall::SetPullRequestViewed { number, files })
            .await
    }

    calls! {
        status() -> GitStatus => GitCall::Status;
        refs(query: &str, cursor: u64, limit: u64) -> Refs =>
            GitCall::Refs { query: query.to_owned(), cursor, limit };
        search_entries(query: &str, limit: u64) -> Vec<FileEntry> =>
            GitCall::SearchEntries { query: query.to_owned(), limit };
        switch(name: &str) -> () => GitCall::Switch(name.to_owned());
        create_branch(name: &str) -> () => GitCall::CreateBranch(name.to_owned());
        init() -> () => GitCall::Init;
        pull() -> (String, String) => GitCall::Pull;
        branch_diff(ignore_whitespace: bool, base_ref: Option<&str>) -> String =>
            GitCall::BranchDiff(ignore_whitespace, base_ref.map(str::to_owned));
        uncommitted_diff(ignore_whitespace: bool) -> String =>
            GitCall::UncommittedDiff(ignore_whitespace);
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
        run_pull_request_action(
            number: u64,
            action: &str,
            merge_method: Option<&str>,
            update_method: Option<&str>,
            expected_head_sha: Option<&str>
        ) -> () =>
            GitCall::RunPullRequestAction {
                number,
                action: action.to_owned(),
                merge_method: merge_method.map(str::to_owned),
                update_method: update_method.map(str::to_owned),
                expected_head_sha: expected_head_sha.map(str::to_owned),
            };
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
        pull_request_timeline(number: u64) -> Vec<TimelineEvent> =>
            GitCall::PullRequestTimeline(number);
        submit_review(
            number: u64,
            verdict: ReviewVerdict,
            body: &str,
            comments: &[LineComment]
        ) -> () =>
            GitCall::SubmitReview {
                number,
                verdict,
                body: body.to_owned(),
                comments: comments.to_vec(),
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
