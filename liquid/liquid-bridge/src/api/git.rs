use meta_harness_core::remote::Git;
use meta_harness_core::{
    GitAction, GitActionRequest, GitProgress, IssueComment, IssueDetail, IssueEdit, IssueQuery,
    IssueReaction, IssueRef, IssueScope, IssueSummary, LineComment, PullRequestQuery, ReadProblem,
    ReviewPosition, ReviewVerdict, from_visible, visible, visible_lines, visible_name,
};

use crate::api::events::BridgeFileChange;
use crate::api::session::{RUNTIME, run};
use crate::convert;
use crate::frb_generated::StreamSink;
use crate::stream::{Generation, attach_results, next_item};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeBranchPullRequest {
    pub number: i64,
    pub title: String,
    pub url: String,
    pub state: String,
    pub draft: bool,
    pub base: String,
}

fn issue_ref(reference: IssueRef) -> BridgeIssueRef {
    BridgeIssueRef {
        project_id: reference.project_id,
        tracker: reference.tracker,
        host: reference.host,
        scope: reference.scope,
        key: reference.key,
    }
}

pub(crate) fn read_problem(problem: ReadProblem) -> BridgeReadProblem {
    match problem {
        ReadProblem::SignedOut => BridgeReadProblem::SignedOut,
        ReadProblem::CliMissing => BridgeReadProblem::CliMissing,
        ReadProblem::RateLimited => BridgeReadProblem::RateLimited,
        ReadProblem::NotFound => BridgeReadProblem::NotFound,
        ReadProblem::NoAccess => BridgeReadProblem::NoAccess,
        ReadProblem::Unreachable => BridgeReadProblem::Unreachable,
        ReadProblem::Other => BridgeReadProblem::Other,
    }
}

pub(crate) fn core_ref(reference: BridgeIssueRef) -> IssueRef {
    IssueRef {
        project_id: reference.project_id,
        tracker: reference.tracker,
        host: reference.host,
        scope: reference.scope,
        key: reference.key,
    }
}

fn issue_comment(comment: IssueComment) -> BridgeIssueComment {
    BridgeIssueComment {
        id: comment.id,
        author: comment.author.as_deref().map(visible_name),
        body: visible_lines(&comment.body),
        at: comment.at,
        internal: comment.internal,
        reactions: reactions(comment.reactions),
    }
}

fn reactions(reactions: Vec<IssueReaction>) -> Vec<BridgeIssueReaction> {
    reactions
        .into_iter()
        .map(|reaction| BridgeIssueReaction {
            content: reaction.content,
            count: i64::from(reaction.count),
            actors: reaction
                .actors
                .iter()
                .map(|actor| visible_name(actor))
                .collect(),
            mine: reaction.mine,
        })
        .collect()
}

pub(crate) fn assignee_choice((_, login): (String, String)) -> BridgeIssueChoice {
    choice(login)
}

fn choice(value: String) -> BridgeIssueChoice {
    BridgeIssueChoice {
        shown: visible_name(&value),
        value,
    }
}

pub(crate) fn issue_detail(detail: IssueDetail) -> BridgeIssueDetail {
    let raw_title = detail.summary.title.clone();
    let labels = detail.summary.labels.clone();
    let assignees = detail.summary.assignees.clone();
    BridgeIssueDetail {
        summary: issue_summary(detail.summary),
        body: visible_lines(&detail.body),
        raw_title,
        raw_body: detail.body,
        labels: labels.into_iter().map(choice).collect(),
        assignees: assignees.into_iter().map(choice).collect(),
        reactions: detail.reactions.map(reactions),
        comments: detail.comments.into_iter().map(issue_comment).collect(),
        comments_cursor: detail.comments_cursor,
        comments_unavailable: detail.comments_unavailable,
        comment_audiences: detail.comment_audiences,
        events: detail
            .events
            .into_iter()
            .map(|event| BridgeIssueEvent {
                id: event.id,
                kind: event.kind,
                actor: event.actor.as_deref().map(visible_name),
                at: event.at,
                detail: event.detail.as_deref().map(visible_name),
                reference_url: event.reference_url,
            })
            .collect(),
        linked: detail
            .linked
            .into_iter()
            .map(|pull| BridgeIssueLinkedPullRequest {
                repository: visible_name(&pull.repository),
                number: i64::try_from(pull.number).unwrap_or_default(),
                title: visible_name(&pull.title),
                url: pull.url,
                state: pull.state,
                draft: pull.draft,
                closes: pull.closes,
            })
            .collect(),
        states: detail.states.into_iter().map(choice).collect(),
        can_comment: detail.can.comment,
        can_edit: detail.can.edit,
        can_label: detail.can.labels,
        can_assign: detail.can.assignees,
        can_set_state: detail.can.set_state,
        can_react: detail.can.react,
    }
}

pub(crate) fn issue_summary(issue: IssueSummary) -> BridgeIssueSummary {
    BridgeIssueSummary {
        reference: issue_ref(issue.reference),
        project_title: visible_name(&issue.project_title),
        display_key: visible_name(&issue.display_key),
        title: visible(&issue.title),
        url: visible_name(&issue.url),
        state: visible_name(&issue.state),
        state_name: visible_name(&issue.state_name),
        author: issue.author.as_deref().map(visible_name),
        created: Some(visible_name(&issue.created)),
        updated: visible_name(&issue.updated),
        closed: issue.closed.as_deref().map(visible_name),
        labels: issue
            .labels
            .iter()
            .map(|label| visible_name(label))
            .collect(),
        assignees: issue
            .assignees
            .iter()
            .map(|login| visible_name(login))
            .collect(),
        comments: i64::from(issue.comments),
    }
}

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
pub struct BridgeIssueTracker {
    pub tracker: String,
    pub host: String,
    pub projects: i64,
    pub configured: bool,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeIssueReaction {
    pub content: String,
    pub count: i64,
    pub actors: Vec<String>,
    pub mine: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeIssueThread {
    pub id: String,
    pub project_id: String,
    pub title: String,
    pub archived: bool,
    pub settled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeIssueScope {
    pub project_id: String,
    pub tracker: String,
    pub host: String,
    pub scope: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeIssueProject {
    pub id: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeIssueComment {
    pub id: String,
    pub author: Option<String>,
    pub body: String,
    pub at: String,
    pub internal: bool,
    pub reactions: Vec<BridgeIssueReaction>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeIssueCommentPage {
    pub comments: Vec<BridgeIssueComment>,
    pub more: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeIssueEvent {
    pub id: String,
    pub kind: String,
    pub actor: Option<String>,
    pub at: String,
    pub detail: Option<String>,
    pub reference_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeIssueLinkedPullRequest {
    pub repository: String,
    pub number: i64,
    pub title: String,
    pub url: String,
    pub state: String,
    pub draft: bool,
    pub closes: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeIssueEdit {
    pub title: Option<String>,
    pub body: Option<String>,
    pub labels: Option<Vec<String>>,
    pub assignees: Option<Vec<String>>,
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
pub struct BridgeIssueRef {
    pub project_id: String,
    pub tracker: String,
    pub host: String,
    pub scope: String,
    pub key: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeIssueSummary {
    pub reference: BridgeIssueRef,
    pub project_title: String,
    pub display_key: String,
    pub title: String,
    pub url: String,
    pub state: String,
    pub state_name: String,
    pub author: Option<String>,
    pub created: Option<String>,
    pub updated: String,
    pub closed: Option<String>,
    pub labels: Vec<String>,
    pub assignees: Vec<String>,
    pub comments: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeIssueListing {
    pub issues: Vec<BridgeIssueSummary>,
    pub problems: Vec<String>,
    pub projects: Vec<BridgeIssueProject>,
    pub scopes: Vec<BridgeIssueScope>,
    pub trackers: Vec<BridgeIssueTracker>,
    pub next_cursors: Vec<BridgeIssueCursor>,
    pub reason: Option<BridgeReadProblem>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeIssueDetail {
    pub summary: BridgeIssueSummary,
    pub body: String,
    pub reactions: Option<Vec<BridgeIssueReaction>>,
    pub comments: Vec<BridgeIssueComment>,
    pub comments_cursor: Option<String>,
    pub comments_unavailable: bool,
    pub comment_audiences: bool,
    pub events: Vec<BridgeIssueEvent>,
    pub linked: Vec<BridgeIssueLinkedPullRequest>,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeReadProblem {
    SignedOut,
    CliMissing,
    RateLimited,
    NotFound,
    NoAccess,
    Unreachable,
    Other,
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
pub struct BridgePullRequestSummary {
    pub number: i64,
    pub title: String,
    pub url: String,
    pub state: String,
    pub draft: bool,
    pub base: String,
    pub head: String,
    pub author: Option<String>,
    pub updated: String,
    pub checks_state: Option<String>,
    pub review_decision: Option<String>,
    pub project: Option<String>,
    pub repository: Option<String>,
    pub created: Option<String>,
    pub labels: Option<Vec<String>>,
    pub review_requested: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgePullRequestListing {
    pub pull_requests: Vec<BridgePullRequestSummary>,
    pub problems: Vec<String>,
    pub next_cursors: Option<Vec<BridgeListCursor>>,
    pub reason: Option<BridgeReadProblem>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeGitStatus {
    pub repository: bool,
    pub branch: Option<String>,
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
    pub pull_request: Option<BridgeBranchPullRequest>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgePullRequestCheck {
    pub name: String,
    pub status: String,
    pub description: Option<String>,
    pub url: Option<String>,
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
    pub checks: Vec<BridgePullRequestCheck>,
    pub checks_state: String,
    pub checks_summary: String,
    pub action: Option<String>,
    pub merge_method: String,
    pub merge_methods: Vec<String>,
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
pub struct BridgeThreadComment {
    pub id: String,
    pub author: Option<String>,
    pub body: String,
    pub at: String,
    pub can_edit: bool,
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
    pub comments: Vec<BridgeThreadComment>,
    pub comment_count: i64,
    pub more: Option<String>,
    pub can_resolve: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeThreadPage {
    pub comments: Vec<BridgeThreadComment>,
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
    pub key: String,
    pub path: String,
    pub added: i64,
    pub removed: i64,
    pub patch: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgePullRequestDiff {
    pub files: Vec<BridgePullRequestFile>,
    pub more: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeTimelineEvent {
    pub oid: Option<String>,
    pub at: String,
    pub kind: String,
    pub author: Option<String>,
    pub text: String,
    pub state: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeReviewVerdict {
    Comment,
    Approve,
    RequestChanges,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeGitAction {
    Commit,
    Push,
    CreatePullRequest,
    CommitPush,
    CommitPushPullRequest,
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
    pub pull_request: Option<BridgePullRequestSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeRemoteBranches {
    pub branches: Vec<BridgeRemoteBranch>,
    pub next: Option<i64>,
    pub total: i64,
    pub problems: Vec<String>,
    pub reason: Option<BridgeReadProblem>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgePathEntry {
    pub path: String,
    pub directory: bool,
    pub ignored: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeResolvedPullRequest {
    pub number: i64,
    pub title: String,
    pub url: String,
    pub base: String,
    pub head: String,
    pub state: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeCheckedOut {
    pub branch: String,
    pub worktree: Option<String>,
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

    pub fn status(&self) -> Result<BridgeGitStatus, String> {
        run(self.git.status()).map(convert::git_status)
    }

    pub fn watch(&self, sink: StreamSink<BridgeGitStatus>) -> Result<(), String> {
        attach_results(sink, |deliver| self.watch_with(deliver))
    }

    #[flutter_rust_bridge::frb(ignore)]
    pub fn watch_with(
        &self,
        mut deliver: impl FnMut(Result<BridgeGitStatus, String>) -> bool + Send + 'static,
    ) -> Result<(), String> {
        let mut statuses = run(self.git.watch())?;
        let mut ended = self.status.replace();
        RUNTIME.spawn(async move {
            while let Some(status) = next_item(&mut ended, statuses.recv()).await {
                if !deliver(status.map(convert::git_status)) {
                    return;
                }
            }
        });
        Ok(())
    }

    pub fn watch_stop(&self) {
        self.status.stop();
    }

    pub fn search_entries(
        &self,
        query: String,
        limit: i64,
    ) -> Result<Vec<BridgePathEntry>, String> {
        let entries = run(self
            .git
            .search_entries(&query, u64::try_from(limit).unwrap_or(8)))?;
        Ok(entries
            .into_iter()
            .map(|entry| BridgePathEntry {
                path: entry.path,
                directory: entry.directory,
                ignored: entry.ignored,
            })
            .collect())
    }

    pub fn refs(&self, query: String, cursor: i64, limit: i64) -> Result<BridgeRefs, String> {
        let page = run(self.git.refs(
            &query,
            u64::try_from(cursor).unwrap_or(0),
            u64::try_from(limit).unwrap_or(50),
        ))?;
        Ok(BridgeRefs {
            refs: page
                .refs
                .into_iter()
                .map(|r| BridgeRef {
                    shown: visible_name(&r.name),
                    name: r.name,
                    remote: r.remote,
                    current: r.current,
                    default: r.default,
                    worktree: r.worktree.map(|p| p.to_string_lossy().into_owned()),
                })
                .collect(),
            next: page.next.and_then(|n| i64::try_from(n).ok()),
            total: i64::try_from(page.total).unwrap_or(i64::MAX),
        })
    }

    pub fn remote_branches(
        &self,
        query: String,
        cursor: i64,
        limit: i64,
    ) -> Result<BridgeRemoteBranches, String> {
        let page = run(self.git.remote_branches(
            &query,
            u64::try_from(cursor).unwrap_or(0),
            u64::try_from(limit).unwrap_or(50),
        ))?;
        Ok(BridgeRemoteBranches {
            branches: page
                .branches
                .into_iter()
                .map(|branch| BridgeRemoteBranch {
                    shown: visible_name(&branch.name),
                    name: branch.name,
                    remote: branch.remote,
                    default: branch.default,
                    pull_request: branch.pull_request.map(convert::pull_request_summary),
                })
                .collect(),
            next: page.next.and_then(|n| i64::try_from(n).ok()),
            total: i64::try_from(page.total).unwrap_or(i64::MAX),
            problems: page.problems.iter().map(|text| visible(text)).collect(),
            reason: page.reason.map(read_problem),
        })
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
        action: BridgeGitAction,
        message: Option<String>,
        files: Option<Vec<String>>,
        feature_branch: bool,
        sink: StreamSink<BridgeGitProgress>,
    ) -> Result<(), String> {
        attach_results(sink, |deliver| {
            self.run_with(action, message, files, feature_branch, deliver)
        })
    }

    #[flutter_rust_bridge::frb(ignore)]
    pub fn run_with(
        &self,
        action: BridgeGitAction,
        message: Option<String>,
        files: Option<Vec<String>>,
        feature_branch: bool,
        mut deliver: impl FnMut(Result<BridgeGitProgress, String>) -> bool + Send + 'static,
    ) -> Result<(), String> {
        let action = match action {
            BridgeGitAction::Commit => GitAction::Commit,
            BridgeGitAction::Push => GitAction::Push,
            BridgeGitAction::CreatePullRequest => GitAction::CreatePullRequest,
            BridgeGitAction::CommitPush => GitAction::CommitPush,
            BridgeGitAction::CommitPushPullRequest => GitAction::CommitPushPullRequest,
        };
        let mut progress = run(self.git.run(GitActionRequest {
            action,
            message,
            files,
            feature_branch,
        }))?;
        RUNTIME.spawn(async move {
            while let Some(next) = progress.recv().await.transpose() {
                let step = match next {
                    Ok(step) => step,
                    Err(error) => {
                        deliver(Err(error));
                        return;
                    }
                };
                let plain = |kind, text: String| BridgeGitProgress {
                    kind,
                    text,
                    description: None,
                    pull_request: None,
                };
                let step = match step {
                    GitProgress::Phase(label) => plain(BridgeGitProgressKind::Phase, label),
                    GitProgress::Hook(name) => {
                        plain(BridgeGitProgressKind::Hook, visible_name(&name))
                    }
                    GitProgress::Output(line) => {
                        plain(BridgeGitProgressKind::Output, visible_name(&line))
                    }
                    GitProgress::Finished {
                        title,
                        description,
                        pull_request,
                    } => BridgeGitProgress {
                        kind: BridgeGitProgressKind::Finished,
                        text: title,
                        description,
                        pull_request,
                    },
                    GitProgress::Failed(message) => plain(BridgeGitProgressKind::Failed, message),
                };
                if !deliver(Ok(step)) {
                    return;
                }
            }
        });
        Ok(())
    }

    pub fn uncommitted_changes(
        &self,
        hide_whitespace: bool,
    ) -> Result<Vec<BridgeFileChange>, String> {
        let diff = run(self.git.uncommitted_diff(hide_whitespace))?;
        Ok(changed_files(&diff))
    }

    pub fn uncommitted_patch(&self, path: String, hide_whitespace: bool) -> Result<String, String> {
        let diff = run(self.git.uncommitted_diff(hide_whitespace))?;
        Ok(file_patch(&diff, &path))
    }

    pub fn branch_files(
        &self,
        hide_whitespace: bool,
        base_ref: Option<String>,
    ) -> Result<Vec<BridgeFileChange>, String> {
        let diff = run(self.git.branch_diff(hide_whitespace, base_ref.as_deref()))?;
        Ok(changed_files(&diff))
    }

    pub fn branch_patch(
        &self,
        path: String,
        hide_whitespace: bool,
        base_ref: Option<String>,
    ) -> Result<String, String> {
        let diff = run(self.git.branch_diff(hide_whitespace, base_ref.as_deref()))?;
        Ok(file_patch(&diff, &path))
    }

    pub fn pull_requests(
        &self,
        filter: BridgePullRequestFilter,
    ) -> Result<BridgePullRequestListing, String> {
        let listed = run(self.git.pull_requests(&PullRequestQuery {
            state: filter.state,
            involvement: filter.involvement,
            draft: filter.draft,
            review: filter.review,
            checks: filter.checks,
            query: filter.query,
            projects: filter.projects,
            cursors: filter
                .cursors
                .unwrap_or_default()
                .into_iter()
                .map(|page| (page.key, page.cursor))
                .collect(),
        }))?;
        Ok(BridgePullRequestListing {
            pull_requests: listed
                .pull_requests
                .into_iter()
                .map(convert::pull_request_summary)
                .collect(),
            problems: listed.problems.iter().map(|text| visible(text)).collect(),
            next_cursors: Some(
                listed
                    .next_cursors
                    .into_iter()
                    .map(|(key, cursor)| BridgeListCursor { key, cursor })
                    .collect(),
            ),
            reason: listed.reason.map(read_problem),
        })
    }

    pub fn issues(&self, query: BridgeIssueQuery) -> Result<BridgeIssueListing, String> {
        let listed = run(self.git.issues(&IssueQuery {
            state: query.state,
            involvement: query.involvement,
            query: query.query,
            labels: query.labels,
            assignee: query.assignee,
            sort: query.sort,
            hidden_projects: query.hidden_projects,
            host: query.host,
            cursors: query
                .cursors
                .into_iter()
                .map(|page| (page.key, page.cursor))
                .collect(),
            project: query.project,
        }))?;
        Ok(BridgeIssueListing {
            issues: listed.issues.into_iter().map(issue_summary).collect(),
            problems: listed.problems.iter().map(|text| visible(text)).collect(),
            projects: listed
                .projects
                .into_iter()
                .map(|(id, title)| BridgeIssueProject {
                    id,
                    title: visible_name(&title),
                })
                .collect(),
            scopes: listed
                .scopes
                .into_iter()
                .map(|scope| BridgeIssueScope {
                    project_id: scope.project_id,
                    tracker: scope.tracker,
                    host: scope.host,
                    scope: scope.scope,
                })
                .collect(),
            trackers: listed
                .trackers
                .into_iter()
                .map(|tracker| BridgeIssueTracker {
                    tracker: tracker.tracker,
                    host: tracker.host,
                    projects: i64::from(tracker.projects),
                    configured: tracker.configured,
                    detail: tracker.detail.as_deref().map(visible),
                })
                .collect(),
            next_cursors: listed
                .next_cursors
                .into_iter()
                .map(|(key, cursor)| BridgeIssueCursor { key, cursor })
                .collect(),
            reason: listed.reason.map(read_problem),
        })
    }

    pub fn issue(&self, reference: BridgeIssueRef) -> Result<BridgeIssueDetail, String> {
        Ok(issue_detail(run(self.git.issue(&core_ref(reference)))?))
    }

    pub fn issue_comments(
        &self,
        reference: BridgeIssueRef,
        cursor: String,
    ) -> Result<BridgeIssueCommentPage, String> {
        let (comments, more) = run(self.git.issue_comments(&core_ref(reference), &cursor))?;
        Ok(BridgeIssueCommentPage {
            comments: comments.into_iter().map(issue_comment).collect(),
            more,
        })
    }

    pub fn comment_on_issue(
        &self,
        reference: BridgeIssueRef,
        body: String,
        audience: Option<String>,
    ) -> Result<(), String> {
        run(self
            .git
            .comment_on_issue(&core_ref(reference), &body, audience.as_deref()))
    }

    pub fn react_to_issue(
        &self,
        reference: BridgeIssueRef,
        subject: Option<String>,
        content: String,
        reacted: bool,
    ) -> Result<(), String> {
        run(self
            .git
            .react_to_issue(&core_ref(reference), subject.as_deref(), &content, reacted))
    }

    pub fn issue_threads(
        &self,
        reference: BridgeIssueRef,
    ) -> Result<Vec<BridgeIssueThread>, String> {
        Ok(run(self.git.issue_threads(&core_ref(reference)))?
            .into_iter()
            .map(|thread| BridgeIssueThread {
                id: thread.id,
                project_id: thread.project_id,
                title: visible_name(&thread.title),
                archived: thread.archived,
                settled: thread.settled,
            })
            .collect())
    }

    pub fn update_issue(
        &self,
        reference: BridgeIssueRef,
        edit: BridgeIssueEdit,
    ) -> Result<(), String> {
        run(self.git.update_issue(
            &core_ref(reference),
            &IssueEdit {
                title: edit.title,
                body: edit.body,
                labels: edit.labels,
                assignees: edit.assignees,
            },
        ))
    }

    pub fn set_issue_state(&self, reference: BridgeIssueRef, state: String) -> Result<(), String> {
        run(self.git.set_issue_state(&core_ref(reference), &state))
    }

    pub fn issue_candidates(
        &self,
        scope: BridgeIssueScope,
        query: Option<String>,
    ) -> Result<BridgeIssueCandidates, String> {
        let found = run(self.git.issue_candidates(
            &IssueScope {
                project_id: scope.project_id,
                tracker: scope.tracker,
                host: scope.host,
                scope: scope.scope,
            },
            query.as_deref(),
        ))?;
        Ok(BridgeIssueCandidates {
            labels: found.labels.into_iter().map(choice).collect(),
            assignees: found.assignees.into_iter().map(assignee_choice).collect(),
            truncated: found.truncated,
        })
    }

    pub fn pull_request(&self, number: i64) -> Result<BridgePullRequestDetail, String> {
        let detail = run(self
            .git
            .pull_request(u64::try_from(number).unwrap_or_default()))?;
        Ok(convert::pull_request_detail(detail))
    }

    pub fn pull_request_files(
        &self,
        number: i64,
        commit: Option<String>,
    ) -> Result<BridgePullRequestDiff, String> {
        let diff = run(self
            .git
            .pull_request_files(u64::try_from(number).unwrap_or_default(), commit.as_deref()))?;
        Ok(BridgePullRequestDiff {
            files: diff
                .files
                .into_iter()
                .map(convert::pull_request_file)
                .collect(),
            more: diff.more,
        })
    }

    pub fn pull_request_timeline(&self, number: i64) -> Result<Vec<BridgeTimelineEvent>, String> {
        let events = run(self
            .git
            .pull_request_timeline(u64::try_from(number).unwrap_or_default()))?;
        Ok(events.into_iter().map(convert::timeline_event).collect())
    }

    pub fn submit_pull_request_review(
        &self,
        number: i64,
        verdict: BridgeReviewVerdict,
        body: String,
        comments: Vec<BridgeLineComment>,
    ) -> Result<(), String> {
        let verdict = match verdict {
            BridgeReviewVerdict::Comment => ReviewVerdict::Comment,
            BridgeReviewVerdict::Approve => ReviewVerdict::Approve,
            BridgeReviewVerdict::RequestChanges => ReviewVerdict::RequestChanges,
        };
        let comments = comments
            .into_iter()
            .map(line_comment)
            .collect::<Result<Vec<_>, _>>()?;
        run(self.git.submit_review(
            u64::try_from(number).unwrap_or_default(),
            verdict,
            &body,
            &comments,
        ))
    }

    pub fn pull_request_threads(&self, number: i64) -> Result<Vec<BridgeReviewThread>, String> {
        let threads = run(self
            .git
            .pull_request_threads(u64::try_from(number).unwrap_or_default()))?;
        Ok(threads.into_iter().map(convert::review_thread).collect())
    }

    pub fn pull_request_thread_comments(
        &self,
        number: i64,
        thread: String,
        cursor: String,
    ) -> Result<BridgeThreadPage, String> {
        let (comments, more) = run(self.git.pull_request_thread_comments(
            u64::try_from(number).unwrap_or_default(),
            &thread,
            &cursor,
        ))?;
        Ok(BridgeThreadPage {
            comments: comments.into_iter().map(convert::thread_comment).collect(),
            more,
        })
    }

    pub fn reply_to_pull_request_thread(
        &self,
        number: i64,
        thread: String,
        body: String,
    ) -> Result<(), String> {
        run(self
            .git
            .reply_to_thread(u64::try_from(number).unwrap_or_default(), &thread, &body))
    }

    pub fn resolve_pull_request_thread(
        &self,
        number: i64,
        thread: String,
        resolved: bool,
    ) -> Result<(), String> {
        run(self
            .git
            .resolve_thread(u64::try_from(number).unwrap_or_default(), &thread, resolved))
    }

    pub fn update_pull_request_comment(
        &self,
        number: i64,
        comment: String,
        body: String,
    ) -> Result<(), String> {
        run(self.git.update_comment(
            u64::try_from(number).unwrap_or_default(),
            &comment,
            &from_visible(&body),
        ))
    }

    pub fn review_guide(&self, number: i64) -> Result<BridgeReviewGuide, String> {
        let guide = run(self
            .git
            .review_guide(u64::try_from(number).unwrap_or_default()))?;
        Ok(convert::review_guide(guide))
    }

    pub fn generate_review_guide(&self, number: i64) -> Result<(), String> {
        run(self
            .git
            .generate_review_guide(u64::try_from(number).unwrap_or_default()))
    }

    pub fn pull_request_viewed(&self, number: i64) -> Result<Vec<BridgeFileViewed>, String> {
        let files = run(self
            .git
            .pull_request_viewed(u64::try_from(number).unwrap_or_default()))?;
        Ok(files
            .into_iter()
            .map(|file| BridgeFileViewed {
                key: file.path,
                state: file.state,
            })
            .collect())
    }

    pub fn set_pull_request_viewed(
        &self,
        number: i64,
        changes: Vec<BridgeViewedChange>,
    ) -> Result<(), String> {
        run(self.git.set_pull_request_viewed(
            u64::try_from(number).unwrap_or_default(),
            changes
                .into_iter()
                .map(|change| (change.key, change.viewed))
                .collect(),
        ))
    }

    pub fn comment_on_pull_request(&self, number: i64, body: String) -> Result<(), String> {
        run(self
            .git
            .comment_on_pull_request(u64::try_from(number).unwrap_or_default(), &body))
    }

    pub fn run_pull_request_action(
        &self,
        number: i64,
        action: String,
        merge_method: Option<String>,
        update_method: Option<String>,
        expected_head_sha: Option<String>,
    ) -> Result<(), String> {
        run(self.git.run_pull_request_action(
            u64::try_from(number).unwrap_or_default(),
            &action,
            merge_method.as_deref(),
            update_method.as_deref(),
            expected_head_sha.as_deref(),
        ))
    }

    pub fn pull_request_worktree(&self, url: String) -> Result<BridgeCheckedOut, String> {
        let (branch, path) = run(self.git.pull_request_worktree(&url))?;
        Ok(BridgeCheckedOut {
            branch,
            worktree: path.map(|p| p.to_string_lossy().into_owned()),
        })
    }

    pub fn resolve_pull_request(
        &self,
        reference: String,
    ) -> Result<BridgeResolvedPullRequest, String> {
        let pull = run(self.git.resolve_pull_request(&reference))?;
        Ok(BridgeResolvedPullRequest {
            number: i64::try_from(pull.number).unwrap_or(i64::MAX),
            title: visible_name(&pull.title),
            url: pull.url,
            base: visible_name(&pull.base),
            head: visible_name(&pull.head),
            state: pull.state,
        })
    }

    pub fn check_out_pull_request(
        &self,
        reference: String,
        worktree: bool,
    ) -> Result<BridgeCheckedOut, String> {
        let (branch, path) = run(self.git.check_out_pull_request(&reference, worktree))?;
        Ok(BridgeCheckedOut {
            branch,
            worktree: path.map(|p| p.to_string_lossy().into_owned()),
        })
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

fn changed_files(diff: &str) -> Vec<BridgeFileChange> {
    convert::diff_files(diff)
        .into_iter()
        .map(|(file, _)| file)
        .collect()
}

fn file_patch(diff: &str, path: &str) -> String {
    convert::diff_files(diff)
        .into_iter()
        .find(|(file, _)| file.path == path)
        .map(|(_, patch)| patch)
        .unwrap_or_default()
}

fn line(value: Option<i64>) -> Result<u32, String> {
    value
        .and_then(|line| u32::try_from(line).ok())
        .filter(|line| *line > 0)
        .ok_or_else(|| "A review comment needs a line number above zero.".to_owned())
}

pub(crate) fn review_position(position: BridgeReviewPosition) -> Result<ReviewPosition, String> {
    Ok(match position.side {
        BridgeLineSide::Added => ReviewPosition::Added {
            new_line: line(position.new_line)?,
        },
        BridgeLineSide::Deleted => ReviewPosition::Deleted {
            old_line: line(position.old_line)?,
        },
        BridgeLineSide::Context => ReviewPosition::Context {
            old_line: line(position.old_line)?,
            new_line: line(position.new_line)?,
            side: "right".to_owned(),
        },
    })
}

pub(crate) fn line_comment(comment: BridgeLineComment) -> Result<LineComment, String> {
    Ok(LineComment {
        path: comment.key,
        position: review_position(comment.position)?,
        start: comment.start.map(review_position).transpose()?,
        body: comment.body,
    })
}
