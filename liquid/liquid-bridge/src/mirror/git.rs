use std::path::PathBuf;

use meta_harness_core::{
    ArtifactPage, BranchCommit, BranchCommits, FileChange, FileEntry, FileViewed, GitAction,
    GitHubRepository, GitHubRepositoryLookup, GitHubStatus, GitProgress, IssueCandidates,
    IssueComment, IssueDetail, IssueEdit, IssueEvent, IssueLinkedPullRequest, IssueListing,
    IssueQuery, IssueRef, IssueScope, IssueSummary, IssueThread, IssueTracker, LabelCandidate,
    LineComment, LineCount, LinkedIssue, LinkedPullRequest, PullRequestAbilities,
    PullRequestActivity, PullRequestArtifact, PullRequestArtifacts, PullRequestAt, PullRequestDiff,
    PullRequestEdit, PullRequestFile, PullRequestKey, PullRequestLabel, PullRequestListing,
    PullRequestQuery, PullRequestStack, PullRequestSummary, Reaction, ReadProblem, Ref, Refs,
    RemoteBranch, RemoteBranches, ResolvedPullRequest, ReviewPosition, ReviewVerdict,
    ReviewerCandidate, StackHeads, StackLayer, ThreadComment, TimelineEvent,
};

use super::visible::Visible;
use super::{Mirror, fitting, mirrors, same_fields, same_kinds};
use crate::api::events::BridgeChangeStatus;
use crate::api::git::{
    BridgeArtifactPage, BridgeBranchCommit, BridgeBranchCommits, BridgeCheckedOut,
    BridgeFileViewed, BridgeGitAction, BridgeGitProgress, BridgeGitProgressKind,
    BridgeIssueCandidates, BridgeIssueChoice, BridgeIssueComment, BridgeIssueCommentPage,
    BridgeIssueCursor, BridgeIssueDetail, BridgeIssueEdit, BridgeIssueEvent,
    BridgeIssueLinkedPullRequest, BridgeIssueListing, BridgeIssueProject, BridgeIssueQuery,
    BridgeIssueRef, BridgeIssueScope, BridgeIssueSummary, BridgeIssueThread, BridgeIssueTracker,
    BridgeLabelCandidate, BridgeLabelCandidates, BridgeLineComment, BridgeLineCount,
    BridgeLineSide, BridgeLinkedIssue, BridgeLinkedPullRequest, BridgeListCursor, BridgePathEntry,
    BridgePullRequestAbilities, BridgePullRequestActivity, BridgePullRequestArtifact,
    BridgePullRequestArtifacts, BridgePullRequestAt, BridgePullRequestDiff, BridgePullRequestEdit,
    BridgePullRequestFile, BridgePullRequestFilter, BridgePullRequestKey, BridgePullRequestLabel,
    BridgePullRequestListing, BridgePullRequestStack, BridgePullRequestSummary, BridgeReaction,
    BridgeReadProblem, BridgeRef, BridgeRefs, BridgeRemoteBranch, BridgeRemoteBranches,
    BridgeResolvedPullRequest, BridgeReviewPosition, BridgeReviewVerdict, BridgeReviewer,
    BridgeReviewerCandidate, BridgeReviewerCandidates, BridgeStackHeads, BridgeStackLayer,
    BridgeThreadComment, BridgeThreadPage, BridgeTimelineEvent,
};
use crate::api::github::{
    BridgeGitHubRepository, BridgeGitHubRepositoryLookup, BridgeGitHubState, BridgeGitHubStatus,
};
use crate::convert;

same_kinds! {
    BridgeChangeStatus = FileChange { Added, Modified, Deleted, Renamed }
    BridgeReadProblem = ReadProblem {
        SignedOut, CliMissing, RateLimited, NotFound, NoAccess, Unreachable, Other,
    }
    BridgeGitAction = GitAction {
        Commit, Push, CreatePullRequest, CommitPush, CommitPushPullRequest,
    }
    BridgeReviewVerdict = ReviewVerdict { Comment, Approve, RequestChanges }
}

same_fields! {
    BridgeIssueRef = IssueRef { project_id, tracker, host, scope, key }
    BridgeIssueScope = IssueScope { project_id, tracker, host, scope }
}

struct Choice(String);

type Cursor = (String, String);

mirrors! {
    (choice: Choice) -> BridgeIssueChoice { shown: choice.0.clone().name(), value: choice.0 }
    (page: Cursor) -> BridgeIssueCursor { key: page.0, cursor: page.1 }
    (page: Cursor) -> BridgeListCursor { key: page.0, cursor: page.1 }
    (project: Cursor) -> BridgeIssueProject { id: project.0, title: project.1.name() }
    (entry: FileEntry) -> BridgePathEntry { path, directory, ignored }
    (found: Ref) -> BridgeRef {
        shown: found.name.clone().name(), name, remote, current, default, worktree,
    }
    (commit: BranchCommit) -> BridgeBranchCommit {
        sha, subject: commit.subject.name(), committed_ms,
    }
    (listed: BranchCommits) -> BridgeBranchCommits { commits, truncated }
    (page: Refs) -> BridgeRefs { refs, next: fitting(page.next), total }
    (branch: RemoteBranch) -> BridgeRemoteBranch {
        shown: branch.name.clone().name(), name, remote, default, pull_request,
    }
    (page: RemoteBranches) -> BridgeRemoteBranches {
        branches, next: fitting(page.next), total, problems: page.problems.text(), reason,
    }
    (listed: PullRequestListing) -> BridgePullRequestListing {
        pull_requests,
        problems: listed.problems.text(),
        next_cursors: Some(listed.next_cursors.mirror()),
        reason,
    }
    (listed: IssueListing) -> BridgeIssueListing {
        issues, problems: listed.problems.text(), projects, scopes, trackers, next_cursors, reason,
    }
    (tracker: IssueTracker) -> BridgeIssueTracker {
        tracker, host, projects, configured, detail: tracker.detail.text(),
    }
    (reaction: Reaction) -> BridgeReaction {
        content, count, actors: reaction.actors.name(), mine,
    }
    (lines: LineCount) -> BridgeLineCount { added, removed }
    (pull: BridgePullRequestAt) -> PullRequestAt { project, repository, number: unsigned(pull.number) }
    (key: PullRequestKey) -> BridgePullRequestKey { host, repository, number }
    (key: BridgePullRequestKey) -> PullRequestKey { host, repository, number: unsigned(key.number) }
    (link: LinkedIssue) -> BridgeLinkedIssue {
        reference, source, url: link.url.name(), display_key: link.display_key.name(),
        title: link.title.name(),
    }
    (link: LinkedPullRequest) -> BridgeLinkedPullRequest {
        key, source, read, pull_request, watching,
    }
    (label: PullRequestLabel) -> BridgePullRequestLabel {
        name: label.name.name(), color,
    }
    (can: PullRequestAbilities) -> BridgePullRequestAbilities {
        edit, maintainer_edits, label, request_reviewers, search_reviewers, react, comment,
        verdicts, approval_advisory, workflow_approvals, stacks, stack_actions, stack_auto_merge,
        stack_rebase, artifacts,
    }
    (artifact: PullRequestArtifact) -> BridgePullRequestArtifact {
        number, name: artifact.name.name(), author: artifact.author.name(), commit,
        markdown: artifact.markdown.lines(), html_updated,
    }
    (read: PullRequestArtifacts) -> BridgePullRequestArtifacts { items, more }
    (at: BridgeArtifactPage) -> ArtifactPage {
        number: unsigned(at.number), head,
        page: u32::try_from(at.page).unwrap_or(1),
    }
    (edit: BridgePullRequestEdit) -> PullRequestEdit { title, body, maintainer_edits }
    (person: ReviewerCandidate) -> BridgeReviewerCandidate {
        reviewer: BridgeReviewer { id: person.id, kind: person.kind },
        login: person.login.name(), name: person.name.name(), requested,
    }
    (found: (Vec<ReviewerCandidate>, bool)) -> BridgeReviewerCandidates {
        candidates: found.0.mirror(), truncated: found.1,
    }
    (label: LabelCandidate) -> BridgeLabelCandidate {
        shown: label.name.clone().name(), name, color, description: label.description.name(),
        applied,
    }
    (found: (Vec<LabelCandidate>, bool)) -> BridgeLabelCandidates {
        candidates: found.0.mirror(), truncated: found.1,
    }
    (stack: PullRequestStack) -> BridgePullRequestStack {
        number, base: stack.base.name(), layers,
    }
    (layer: StackLayer) -> BridgeStackLayer {
        number, title: layer.title.name(), head: layer.head.name(), head_sha, state, draft,
    }
    (stack: BridgeStackHeads) -> StackHeads {
        number: unsigned(stack.number),
        heads: stack.heads.into_iter().map(|h| (unsigned(h.number), h.head_sha)).collect(),
    }
    (read: PullRequestActivity) -> BridgePullRequestActivity { events, reactions, truncated }
    (comment: IssueComment) -> BridgeIssueComment {
        id, author: comment.author.name(), body: comment.body.lines(), at, internal, reactions,
    }
    (page: (Vec<IssueComment>, Option<String>)) -> BridgeIssueCommentPage {
        comments: page.0.mirror(), more: page.1,
    }
    (event: IssueEvent) -> BridgeIssueEvent {
        id, kind, actor: event.actor.name(), at, detail: event.detail.name(), reference_url,
    }
    (pull: IssueLinkedPullRequest) -> BridgeIssueLinkedPullRequest {
        repository: pull.repository.name(),
        number: i64::try_from(pull.number).unwrap_or_default(),
        title: pull.title.name(), url, state, draft, closes,
    }
    (issue: IssueSummary) -> BridgeIssueSummary {
        reference,
        project_title: issue.project_title.name(),
        display_key: issue.display_key.name(),
        title: issue.title.text(),
        url: issue.url.name(),
        state: issue.state.name(),
        state_name: issue.state_name.name(),
        author: issue.author.name(),
        created: Some(issue.created.name()),
        updated: issue.updated.name(),
        closed: issue.closed.name(),
        labels: issue.labels.name(),
        assignees: issue.assignees.name(),
        comments,
    }
    (detail: IssueDetail) -> BridgeIssueDetail {
        raw_title: detail.summary.title.clone(),
        labels: choices(detail.summary.labels.clone()),
        assignees: choices(detail.summary.assignees.clone()),
        summary,
        raw_body: detail.body.clone(),
        body: detail.body.lines(),
        reactions, comments, comments_cursor, comments_unavailable, comment_audiences, events,
        linked,
        states: choices(detail.states),
        can_comment: detail.can.comment,
        can_edit: detail.can.edit,
        can_label: detail.can.labels,
        can_assign: detail.can.assignees,
        can_set_state: detail.can.set_state,
        can_react: detail.can.react,
    }
    (thread: IssueThread) -> BridgeIssueThread {
        id, project_id, title: thread.title.name(), archived, settled,
    }
    (found: IssueCandidates) -> BridgeIssueCandidates {
        labels: choices(found.labels),
        assignees: choices(found.assignees.into_iter().map(|(_, login)| login).collect()),
        truncated,
    }
    (query: BridgeIssueQuery) -> IssueQuery {
        state, involvement, query, labels, assignee, sort, hidden_projects, host, cursors, project,
    }
    (edit: BridgeIssueEdit) -> IssueEdit { title, body, labels, assignees }
    (filter: BridgePullRequestFilter) -> PullRequestQuery {
        state, involvement, draft, review, checks, query, projects,
        cursors: filter.cursors.unwrap_or_default().mirror(),
    }
    (diff: PullRequestDiff) -> BridgePullRequestDiff { files, more }
    (page: (Vec<ThreadComment>, Option<String>)) -> BridgeThreadPage {
        comments: page.0.mirror(), more: page.1,
    }
    (file: FileViewed) -> BridgeFileViewed { key: file.path, state }
    (checked: (String, Option<PathBuf>)) -> BridgeCheckedOut {
        branch: checked.0, worktree: checked.1.mirror(),
    }
    (pull: ResolvedPullRequest) -> BridgeResolvedPullRequest {
        number, title: pull.title.name(), url, base: pull.base.name(), head: pull.head.name(),
        state,
    }
    (repository: GitHubRepository) -> BridgeGitHubRepository {
        name_with_owner: repository.name_with_owner.name(),
        url: repository.url.name(),
        ssh_url: repository.ssh_url.name(),
        renamed,
    }
    (lookup: GitHubRepositoryLookup) -> BridgeGitHubRepositoryLookup {
        repository, reason, detail: lookup.detail.text(),
    }
}

fn unsigned(value: i64) -> u64 {
    u64::try_from(value).unwrap_or_default()
}

impl Mirror<BridgeTimelineEvent> for TimelineEvent {
    fn mirror(self) -> BridgeTimelineEvent {
        convert::timeline_event(self)
    }
}

fn choices(values: Vec<String>) -> Vec<BridgeIssueChoice> {
    values.into_iter().map(Choice).map(Mirror::mirror).collect()
}

impl Mirror<Cursor> for BridgeIssueCursor {
    fn mirror(self) -> Cursor {
        (self.key, self.cursor)
    }
}

impl Mirror<Cursor> for BridgeListCursor {
    fn mirror(self) -> Cursor {
        (self.key, self.cursor)
    }
}

impl Mirror<BridgePullRequestSummary> for PullRequestSummary {
    fn mirror(self) -> BridgePullRequestSummary {
        convert::pull_request_summary(self)
    }
}

impl Mirror<BridgePullRequestFile> for PullRequestFile {
    fn mirror(self) -> BridgePullRequestFile {
        convert::pull_request_file(self)
    }
}

impl Mirror<BridgeThreadComment> for ThreadComment {
    fn mirror(self) -> BridgeThreadComment {
        convert::thread_comment(self)
    }
}

impl Mirror<BridgeGitHubStatus> for GitHubStatus {
    fn mirror(self) -> BridgeGitHubStatus {
        let (state, login) = match self {
            Self::SignedIn { login } => (BridgeGitHubState::SignedIn, Some(login.name())),
            Self::SignedOut => (BridgeGitHubState::SignedOut, None),
            Self::CliMissing => (BridgeGitHubState::CliMissing, None),
            Self::Unknown => (BridgeGitHubState::Unknown, None),
        };
        BridgeGitHubStatus { state, login }
    }
}

impl Mirror<BridgeGitProgress> for GitProgress {
    fn mirror(self) -> BridgeGitProgress {
        let (kind, text, description, pull_request) = match self {
            Self::Phase(label) => (BridgeGitProgressKind::Phase, label, None, None),
            Self::Hook(name) => (BridgeGitProgressKind::Hook, name.name(), None, None),
            Self::Output(line) => (BridgeGitProgressKind::Output, line.name(), None, None),
            Self::Finished {
                title,
                description,
                pull_request,
            } => (
                BridgeGitProgressKind::Finished,
                title,
                description,
                pull_request,
            ),
            Self::Failed(message) => (BridgeGitProgressKind::Failed, message, None, None),
        };
        BridgeGitProgress {
            kind,
            text,
            description,
            pull_request,
        }
    }
}

fn line(value: Option<i64>) -> Result<u32, String> {
    value
        .and_then(|line| u32::try_from(line).ok())
        .filter(|line| *line > 0)
        .ok_or_else(|| "A review comment needs a line number above zero.".to_owned())
}

impl BridgeReviewPosition {
    pub(crate) fn to_core(&self) -> Result<ReviewPosition, String> {
        Ok(match self.side {
            BridgeLineSide::Added => ReviewPosition::Added {
                new_line: line(self.new_line)?,
            },
            BridgeLineSide::Deleted => ReviewPosition::Deleted {
                old_line: line(self.old_line)?,
            },
            BridgeLineSide::Context => ReviewPosition::Context {
                old_line: line(self.old_line)?,
                new_line: line(self.new_line)?,
                side: "right".to_owned(),
            },
        })
    }
}

impl BridgeLineComment {
    pub(crate) fn to_core(&self) -> Result<LineComment, String> {
        let start = self.start.as_ref();
        Ok(LineComment {
            path: self.key.clone(),
            position: self.position.to_core()?,
            start: start.map(BridgeReviewPosition::to_core).transpose()?,
            body: self.body.clone(),
        })
    }
}
