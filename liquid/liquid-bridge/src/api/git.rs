use meta_harness_core::remote::{Git, Stream};
use meta_harness_core::{
    ArtifactPage, BranchCommits, BranchPullRequest, FileEntry, GitAction, GitActionRequest,
    GitStatus, IssueComment, IssueEdit, IssueEvent, IssueLinkedPullRequest, IssueRef, IssueScope,
    IssueSummary, IssueThread, IssueTracker, LineCount, PullRequestAbilities, PullRequestAction,
    PullRequestActivity, PullRequestArtifacts, PullRequestAt, PullRequestCheck, PullRequestEdit,
    PullRequestLabel, PullRequestStack, PullRequestSummary, Reaction, ReadProblem,
    ResolvedPullRequest, ReviewVerdict, ThreadComment, from_visible,
};

use crate::api::diff_lines::BridgeDiffLines;
use crate::api::events::{BridgeDiffFiles, BridgeDiffSource, BridgeFileChange, BridgeFilePatch};
use crate::api::session::{RUNTIME, run};
use crate::convert;
use crate::frb_generated::StreamSink;
use crate::given::each;
use crate::mirror::Mirror;
use crate::stream::{Generation, Items, attach_results, follow_items};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeIssueQuery {
    pub state: String,
    pub involvement: String,
    pub query: Option<String>,
    pub labels: Vec<String>,
    pub assignee: Option<String>,
    pub sort: Option<String>,
    pub hidden_projects: Vec<String>,
    pub host: Option<String>,
    pub cursors: Vec<BridgeIssueCursor>,
    pub project: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeIssueCursor {
    pub key: String,
    pub cursor: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeIssueProject {
    pub id: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeIssueCommentPage {
    pub comments: Vec<IssueComment>,
    pub more: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeIssueChoice {
    pub value: String,
    pub shown: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeIssueCandidates {
    pub labels: Vec<BridgeIssueChoice>,
    pub assignees: Vec<BridgeIssueChoice>,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeIssueListing {
    pub issues: Vec<IssueSummary>,
    pub problems: Vec<String>,
    pub projects: Vec<BridgeIssueProject>,
    pub scopes: Vec<IssueScope>,
    pub trackers: Vec<IssueTracker>,
    pub next_cursors: Vec<BridgeIssueCursor>,
    pub reason: Option<ReadProblem>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeIssueDetail {
    pub summary: IssueSummary,
    pub body: String,
    pub reactions: Option<Vec<Reaction>>,
    pub comments: Vec<IssueComment>,
    pub comments_cursor: Option<String>,
    pub comments_unavailable: bool,
    pub comment_audiences: bool,
    pub events: Vec<IssueEvent>,
    pub linked: Vec<IssueLinkedPullRequest>,
    pub states: Vec<BridgeIssueChoice>,
    pub raw_title: String,
    pub raw_body: String,
    pub labels: Vec<BridgeIssueChoice>,
    pub assignees: Vec<BridgeIssueChoice>,
    pub can_comment: bool,
    pub can_edit: bool,
    pub can_label: bool,
    pub can_assign: bool,
    pub can_set_state: bool,
    pub can_react: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeListCursor {
    pub key: String,
    pub cursor: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgePullRequestFilter {
    pub state: String,
    pub involvement: String,
    pub draft: Option<String>,
    pub review: Option<String>,
    pub checks: Option<String>,
    pub query: Option<String>,
    pub projects: Vec<String>,
    pub cursors: Option<Vec<BridgeListCursor>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgePullRequestListing {
    pub pull_requests: Vec<PullRequestSummary>,
    pub problems: Vec<String>,
    pub next_cursors: Option<Vec<BridgeListCursor>>,
    pub reason: Option<ReadProblem>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeGitStatus {
    pub repository: bool,
    pub branch: Option<String>,
    pub head_sha: Option<String>,
    pub default_branch: bool,
    pub remote: bool,
    pub provider: Option<String>,
    pub changes: Vec<BridgeFileChange>,
    pub working_added: i64,
    pub working_removed: i64,
    pub branch_base: Option<String>,
    pub branch_added: i64,
    pub branch_removed: i64,
    pub upstream: bool,
    pub ahead: i64,
    pub behind: i64,
    pub ahead_of_default: Option<i64>,
    pub pull_request: Option<BranchPullRequest>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgePullRequestDetail {
    pub number: i64,
    pub title: String,
    pub body: String,
    pub url: String,
    pub state: String,
    pub draft: bool,
    pub base: String,
    pub head: String,
    pub conflicting: bool,
    pub files: i64,
    pub added: i64,
    pub removed: i64,
    pub checks: Vec<PullRequestCheck>,
    pub checks_state: String,
    pub checks_summary: String,
    pub action: Option<String>,
    pub merge_method: String,
    pub merge_methods: Vec<String>,
    pub default_merge_method: Option<String>,
    pub auto_merge: Option<bool>,
    pub auto_merge_method: Option<String>,
    pub head_sha: Option<String>,
    pub edit_comment: bool,
    pub fix_prompt: String,
    pub resolve_prompt: String,
    pub actions: Vec<String>,
    pub update_methods: Vec<String>,
    pub behind_by: Option<i64>,
    pub viewed_files: Option<String>,
    pub inline_comment: bool,
    pub range_comment: bool,
    pub reply: bool,
    pub resolve: bool,
    pub author: Option<String>,
    pub viewer: Option<String>,
    pub reviewers: Option<Vec<String>>,
    pub labels: Option<Vec<PullRequestLabel>>,
    pub review_decision: Option<String>,
    pub raw_title: Option<String>,
    pub raw_body: Option<String>,
    pub can: Option<PullRequestAbilities>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeArtifactHtml {
    pub source: String,
    pub page: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeReviewer {
    pub id: String,
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeReviewerCandidate {
    pub reviewer: BridgeReviewer,
    pub login: String,
    pub name: Option<String>,
    pub requested: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeReviewerCandidates {
    pub candidates: Vec<BridgeReviewerCandidate>,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeLabelCandidate {
    pub name: String,
    pub shown: String,
    pub color: Option<String>,
    pub description: Option<String>,
    pub applied: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeLabelCandidates {
    pub candidates: Vec<BridgeLabelCandidate>,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeStackHeads {
    pub number: i64,
    pub heads: Vec<BridgeStackHead>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeStackHead {
    pub number: i64,
    pub head_sha: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeFileViewed {
    pub key: String,
    pub state: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeViewedChange {
    pub key: String,
    pub viewed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeReviewGuide {
    pub guide: Option<BridgeGuide>,
    pub run: Option<BridgeGuideRun>,
    pub current_head_sha: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeGuide {
    pub head_sha: String,
    pub generated_at: String,
    pub stops: Vec<BridgeGuideStop>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeGuideStop {
    pub title: String,
    pub summary: String,
    pub attention_kind: Option<String>,
    pub attention_note: Option<String>,
    pub excerpts: Vec<BridgeGuideExcerpt>,
    pub files: Vec<BridgeGuideFile>,
    pub notes: Vec<BridgeGuideNote>,
    pub questions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeGuideExcerpt {
    pub key: String,
    pub path: String,
    pub side: String,
    pub start: i64,
    pub end: i64,
    pub caption: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeGuideFile {
    pub key: String,
    pub path: String,
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeGuideNote {
    pub key: String,
    pub path: String,
    pub line: i64,
    pub title: String,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeGuideRun {
    pub failed: bool,
    pub head_sha: String,
    pub at: String,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeReviewThread {
    pub id: String,
    pub key: String,
    pub path: String,
    pub line: Option<i64>,
    pub side: String,
    pub resolved: bool,
    pub outdated: bool,
    pub comments: Vec<ThreadComment>,
    pub comment_count: i64,
    pub more: Option<String>,
    pub can_resolve: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeThreadPage {
    pub comments: Vec<ThreadComment>,
    pub more: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BridgeLineSide {
    Added,
    Deleted,
    Context,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeReviewPosition {
    pub side: BridgeLineSide,
    pub old_line: Option<i64>,
    pub new_line: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeLineComment {
    pub key: String,
    pub position: BridgeReviewPosition,
    pub start: Option<BridgeReviewPosition>,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgePullRequestFile {
    pub file: BridgeFileChange,
    pub lines: BridgeDiffLines,
    pub without_spaces: BridgeDiffLines,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgePullRequestDiff {
    pub files: Vec<BridgePullRequestFile>,
    pub more: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeGitProgressKind {
    Phase,
    Hook,
    Output,
    Finished,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeGitProgress {
    pub kind: BridgeGitProgressKind,
    pub text: String,
    pub description: Option<String>,
    pub pull_request: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeRef {
    pub name: String,
    pub shown: String,
    pub remote: Option<String>,
    pub current: bool,
    pub default: bool,
    pub worktree: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeRefs {
    pub refs: Vec<BridgeRef>,
    pub next: Option<i64>,
    pub total: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeRemoteBranch {
    pub name: String,
    pub shown: String,
    pub remote: String,
    pub default: bool,
    pub pull_request: Option<PullRequestSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeRemoteBranches {
    pub branches: Vec<BridgeRemoteBranch>,
    pub next: Option<i64>,
    pub total: i64,
    pub problems: Vec<String>,
    pub reason: Option<ReadProblem>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeCheckedOut {
    pub branch: String,
    pub worktree: Option<String>,
}

impl Items<GitStatus> for Stream<GitStatus> {
    async fn next(&mut self) -> Result<Option<GitStatus>, String> {
        self.recv().await
    }
}

#[flutter_rust_bridge::frb(opaque)]
pub struct GitCheckout {
    git: Git,
    status: Generation,
}

impl GitCheckout {
    pub(crate) fn new(git: Git) -> Self {
        Self {
            git,
            status: Generation::default(),
        }
    }

    pub fn status(&self, local_only: bool) -> Result<BridgeGitStatus, String> {
        if local_only {
            run(self.git.local_status())
        } else {
            run(self.git.status())
        }
        .map(convert::git_status)
    }

    pub fn watch(&self, sink: StreamSink<BridgeGitStatus>) -> Result<(), String> {
        attach_results(sink, |deliver| self.watch_with(deliver))
    }

    #[flutter_rust_bridge::frb(ignore)]
    pub fn watch_with(
        &self,
        mut deliver: impl FnMut(Result<BridgeGitStatus, String>) -> bool + Send + 'static,
    ) -> Result<(), String> {
        let git = self.git.clone();
        let mut ended = self.status.replace();
        RUNTIME.spawn(async move {
            follow_items(
                &mut ended,
                || git.watch(),
                |status| deliver(status.map(convert::git_status)),
            )
            .await;
        });
        Ok(())
    }

    pub fn watch_stop(&self) {
        self.status.stop();
    }

    pub fn search_entries(&self, query: String, limit: i64) -> Result<Vec<FileEntry>, String> {
        run(self.git.search_entries(&query, unsigned(limit, 8))).map(Mirror::mirror)
    }

    pub fn refs(&self, query: String, cursor: i64, limit: i64) -> Result<BridgeRefs, String> {
        run(self
            .git
            .refs(&query, unsigned(cursor, 0), unsigned(limit, 50)))
        .map(Mirror::mirror)
    }

    pub fn remote_branches(
        &self,
        query: String,
        cursor: i64,
        limit: i64,
    ) -> Result<BridgeRemoteBranches, String> {
        run(self
            .git
            .remote_branches(&query, unsigned(cursor, 0), unsigned(limit, 50)))
        .map(Mirror::mirror)
    }

    pub fn verified_branch_links(
        &self,
        names: Vec<String>,
    ) -> std::collections::HashMap<String, PullRequestSummary> {
        let mut links = std::collections::HashMap::new();
        for pull in run(self.git.verified_branch_links(&names)) {
            links.entry(pull.head.to_string()).or_insert(pull);
        }
        links
    }

    pub fn switch(&self, name: String) -> Result<(), String> {
        run(self.git.switch(&name))
    }

    pub fn create_branch(&self, name: String) -> Result<(), String> {
        run(self.git.create_branch(&name))
    }

    pub fn init(&self) -> Result<(), String> {
        run(self.git.init())
    }

    pub fn pull(&self) -> Result<Vec<String>, String> {
        let (title, description) = run(self.git.pull())?;
        Ok(vec![title, description])
    }

    pub fn run(
        &self,
        action: GitAction,
        expected_branch: Option<String>,
        message: Option<String>,
        files: Option<Vec<String>>,
        feature_branch: bool,
        sink: StreamSink<BridgeGitProgress>,
    ) -> Result<(), String> {
        attach_results(sink, |deliver| {
            self.run_with(
                action,
                expected_branch,
                message,
                files,
                feature_branch,
                deliver,
            )
        })
    }

    #[flutter_rust_bridge::frb(ignore)]
    pub fn run_with(
        &self,
        action: GitAction,
        expected_branch: Option<String>,
        message: Option<String>,
        files: Option<Vec<String>>,
        feature_branch: bool,
        mut deliver: impl FnMut(Result<BridgeGitProgress, String>) -> bool + Send + 'static,
    ) -> Result<(), String> {
        let mut progress = run(self.git.run(GitActionRequest {
            action: action.mirror(),
            expected_branch,
            message,
            files,
            feature_branch,
        }))?;
        RUNTIME.spawn(async move {
            while let Some(step) = progress.recv().await.transpose() {
                let failed = step.is_err();
                if !deliver(step.map(Mirror::mirror)) || failed {
                    return;
                }
            }
        });
        Ok(())
    }

    pub fn diff_files(
        &self,
        source: BridgeDiffSource,
        hide_whitespace: bool,
    ) -> Result<BridgeDiffFiles, String> {
        let listed = run(self
            .git
            .diff_files(&convert::diff_source(source.clone())?, hide_whitespace))?;
        Ok(BridgeDiffFiles {
            files: listed.files.into_iter().map(convert::file_change).collect(),
            source: BridgeDiffSource {
                merge_base: listed.merge_base,
                ..source
            },
            incomplete: listed.incomplete,
        })
    }

    pub fn file_patch(
        &self,
        source: BridgeDiffSource,
        file: BridgeFileChange,
        hide_whitespace: bool,
    ) -> Result<BridgeFilePatch, String> {
        run(self.git.file_patch(
            &convert::diff_source(source)?,
            &convert::asked_file(file),
            hide_whitespace,
        ))
        .map(convert::file_patch)
    }

    pub fn branch_commits(&self, base_ref: Option<String>) -> Result<BranchCommits, String> {
        run(self.git.branch_commits(base_ref.as_deref())).map(Mirror::mirror)
    }

    pub fn pull_requests(
        &self,
        filter: BridgePullRequestFilter,
    ) -> Result<BridgePullRequestListing, String> {
        run(self.git.pull_requests(&filter.mirror())).map(Mirror::mirror)
    }

    pub fn issues(&self, query: BridgeIssueQuery) -> Result<BridgeIssueListing, String> {
        run(self.git.issues(&query.mirror())).map(Mirror::mirror)
    }

    pub fn issue(&self, reference: IssueRef) -> Result<BridgeIssueDetail, String> {
        run(self.git.issue(&reference.mirror())).map(Mirror::mirror)
    }

    pub fn issue_comments(
        &self,
        reference: IssueRef,
        cursor: String,
    ) -> Result<BridgeIssueCommentPage, String> {
        run(self.git.issue_comments(&reference.mirror(), &cursor)).map(Mirror::mirror)
    }

    pub fn comment_on_issue(
        &self,
        reference: IssueRef,
        body: String,
        audience: Option<String>,
    ) -> Result<(), String> {
        run(self
            .git
            .comment_on_issue(&reference.mirror(), &body, audience.as_deref()))
    }

    pub fn react_to_issue(
        &self,
        reference: IssueRef,
        subject: Option<String>,
        content: String,
        reacted: bool,
    ) -> Result<(), String> {
        run(self
            .git
            .react_to_issue(&reference.mirror(), subject.as_deref(), &content, reacted))
    }

    pub fn issue_threads(&self, reference: IssueRef) -> Result<Vec<IssueThread>, String> {
        run(self.git.issue_threads(&reference.mirror())).map(Mirror::mirror)
    }

    pub fn update_issue(&self, reference: IssueRef, edit: IssueEdit) -> Result<(), String> {
        run(self.git.update_issue(&reference.mirror(), &edit.mirror()))
    }

    pub fn set_issue_state(&self, reference: IssueRef, state: String) -> Result<(), String> {
        run(self.git.set_issue_state(&reference.mirror(), &state))
    }

    pub fn issue_candidates(
        &self,
        scope: IssueScope,
        query: Option<String>,
    ) -> Result<BridgeIssueCandidates, String> {
        run(self.git.issue_candidates(&scope.mirror(), query.as_deref())).map(Mirror::mirror)
    }

    pub fn pull_request(&self, number: i64) -> Result<BridgePullRequestDetail, String> {
        run(self.git.pull_request(count(number))).map(convert::pull_request_detail)
    }

    pub fn pull_request_files(
        &self,
        number: i64,
        commit: Option<String>,
    ) -> Result<BridgePullRequestDiff, String> {
        run(self
            .git
            .pull_request_files(count(number), commit.as_deref()))
        .map(Mirror::mirror)
    }

    pub fn pull_request_activity(&self, number: i64) -> Result<PullRequestActivity, String> {
        run(self.git.pull_request_activity(count(number))).map(Mirror::mirror)
    }

    pub fn pull_request_artifacts(&self, at: ArtifactPage) -> Result<PullRequestArtifacts, String> {
        let at = at.mirror();
        run(self.git.pull_request_artifacts(&at)).map(Mirror::mirror)
    }

    pub fn pull_request_artifact_html(
        &self,
        at: ArtifactPage,
        artifact: i64,
        updated: String,
    ) -> Result<Option<BridgeArtifactHtml>, String> {
        let at = at.mirror();
        run(self
            .git
            .pull_request_artifact_html(&at, count(artifact), &updated))
        .map(|html| html.map(convert::artifact_html))
    }

    pub fn pull_request_sizes(
        &self,
        pulls: Vec<PullRequestAt>,
    ) -> Result<Vec<Option<LineCount>>, String> {
        let pulls: Vec<PullRequestAt> = pulls.mirror();
        run(self.git.pull_request_sizes(&pulls)).map(Mirror::mirror)
    }

    pub fn forget_pull_request(&self, number: i64) -> Result<(), String> {
        run(self.git.forget_pull_request(count(number)))
    }

    pub fn update_pull_request(&self, number: i64, edit: PullRequestEdit) -> Result<(), String> {
        run(self.git.update_pull_request(count(number), &edit.mirror()))
    }

    pub fn react_to_pull_request(
        &self,
        number: i64,
        subject: Option<String>,
        content: String,
        reacted: bool,
    ) -> Result<(), String> {
        run(self
            .git
            .react_to_pull_request(count(number), subject.as_deref(), &content, reacted))
    }

    pub fn reviewer_candidates(
        &self,
        number: i64,
        query: Option<String>,
    ) -> Result<BridgeReviewerCandidates, String> {
        run(self
            .git
            .reviewer_candidates(count(number), query.as_deref()))
        .map(Mirror::mirror)
    }

    pub fn request_reviewers(
        &self,
        number: i64,
        reviewers: Vec<BridgeReviewer>,
        requested: bool,
    ) -> Result<(), String> {
        let reviewers: Vec<(String, String)> = reviewers
            .into_iter()
            .map(|reviewer| (reviewer.id, reviewer.kind))
            .collect();
        run(self
            .git
            .request_reviewers(count(number), &reviewers, requested))
    }

    pub fn label_candidates(&self, number: i64) -> Result<BridgeLabelCandidates, String> {
        run(self.git.label_candidates(count(number))).map(Mirror::mirror)
    }

    pub fn set_pull_request_labels(
        &self,
        number: i64,
        labels: Vec<String>,
        applied: bool,
    ) -> Result<(), String> {
        run(self
            .git
            .set_pull_request_labels(count(number), &labels, applied))
    }

    pub fn pull_request_stack(&self, number: i64) -> Result<Option<PullRequestStack>, String> {
        run(self.git.pull_request_stack(count(number))).map(Mirror::mirror)
    }

    pub fn submit_pull_request_review(
        &self,
        number: i64,
        verdict: ReviewVerdict,
        body: String,
        comments: Vec<BridgeLineComment>,
        expected_head_sha: Option<String>,
    ) -> Result<(), String> {
        let comments = each(&comments, BridgeLineComment::to_core)?;
        run(self.git.submit_review(
            count(number),
            verdict.mirror(),
            &body,
            &comments,
            expected_head_sha.as_deref(),
        ))
    }

    pub fn pull_request_threads(&self, number: i64) -> Result<Vec<BridgeReviewThread>, String> {
        let threads = run(self.git.pull_request_threads(count(number)))?;
        Ok(threads.into_iter().map(convert::review_thread).collect())
    }

    pub fn pull_request_thread_comments(
        &self,
        number: i64,
        thread: String,
        cursor: String,
    ) -> Result<BridgeThreadPage, String> {
        run(self
            .git
            .pull_request_thread_comments(count(number), &thread, &cursor))
        .map(Mirror::mirror)
    }

    pub fn reply_to_pull_request_thread(
        &self,
        number: i64,
        thread: String,
        body: String,
    ) -> Result<(), String> {
        run(self.git.reply_to_thread(count(number), &thread, &body))
    }

    pub fn resolve_pull_request_thread(
        &self,
        number: i64,
        thread: String,
        resolved: bool,
    ) -> Result<(), String> {
        run(self.git.resolve_thread(count(number), &thread, resolved))
    }

    pub fn update_pull_request_comment(
        &self,
        number: i64,
        comment: String,
        body: String,
    ) -> Result<(), String> {
        run(self
            .git
            .update_comment(count(number), &comment, &from_visible(&body)))
    }

    pub fn review_guide(&self, number: i64) -> Result<BridgeReviewGuide, String> {
        run(self.git.review_guide(count(number))).map(convert::review_guide)
    }

    pub fn generate_review_guide(&self, number: i64) -> Result<(), String> {
        run(self.git.generate_review_guide(count(number)))
    }

    pub fn pull_request_viewed(&self, number: i64) -> Result<Vec<BridgeFileViewed>, String> {
        run(self.git.pull_request_viewed(count(number))).map(Mirror::mirror)
    }

    pub fn set_pull_request_viewed(
        &self,
        number: i64,
        changes: Vec<BridgeViewedChange>,
    ) -> Result<(), String> {
        let files: Vec<_> = changes
            .into_iter()
            .map(|change| (change.key, change.viewed))
            .collect();
        run(self.git.set_pull_request_viewed(count(number), &files))
    }

    pub fn comment_on_pull_request(&self, number: i64, body: String) -> Result<(), String> {
        run(self.git.comment_on_pull_request(count(number), &body))
    }

    pub fn run_pull_request_action(
        &self,
        number: i64,
        action: String,
        merge_method: Option<String>,
        update_method: Option<String>,
        expected_head_sha: Option<String>,
        stack: Option<BridgeStackHeads>,
    ) -> Result<(), String> {
        let action = PullRequestAction {
            action,
            merge_method,
            update_method,
            expected_head_sha,
            stack: stack.mirror(),
        };
        run(self.git.run_pull_request_action(count(number), &action))
    }

    pub fn pull_request_worktree(&self, url: String) -> Result<BridgeCheckedOut, String> {
        run(self.git.pull_request_worktree(&url)).map(Mirror::mirror)
    }

    pub fn resolve_pull_request(&self, reference: String) -> Result<ResolvedPullRequest, String> {
        run(self.git.resolve_pull_request(&reference)).map(Mirror::mirror)
    }

    pub fn check_out_pull_request(
        &self,
        reference: String,
        worktree: bool,
    ) -> Result<BridgeCheckedOut, String> {
        run(self.git.check_out_pull_request(&reference, worktree)).map(Mirror::mirror)
    }

    pub fn publish(
        &self,
        provider: String,
        repository: String,
        public: bool,
    ) -> Result<(), String> {
        run(self.git.publish(&provider, &repository, public))
    }
}

fn unsigned(value: i64, fallback: u64) -> u64 {
    u64::try_from(value).unwrap_or(fallback)
}

fn count(value: i64) -> u64 {
    unsigned(value, 0)
}

pub(crate) fn core_ref(reference: IssueRef) -> IssueRef {
    reference.mirror()
}
