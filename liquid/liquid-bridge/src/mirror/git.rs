use std::path::PathBuf;

use meta_harness_core::shared_types::*;
use meta_harness_core::{
    FileChange, FileViewed, GitHubStatus, GitProgress, IssueCandidates, IssueDetail, IssueListing,
    IssueQuery, LabelCandidate, LineComment, PullRequestDiff, PullRequestFile, PullRequestListing,
    PullRequestQuery, Ref, Refs, RemoteBranch, RemoteBranches, ReviewPosition, ReviewerCandidate,
    StackHeads,
};

use super::visible::Visible;
use super::{Mirror, fitting, mirrors, same_kinds};
use crate::api::events::BridgeChangeStatus;
use crate::api::git::{
    BridgeCheckedOut, BridgeFileViewed, BridgeGitProgress, BridgeGitProgressKind,
    BridgeIssueCandidates, BridgeIssueChoice, BridgeIssueCommentPage, BridgeIssueCursor,
    BridgeIssueDetail, BridgeIssueListing, BridgeIssueProject, BridgeIssueQuery,
    BridgeLabelCandidate, BridgeLabelCandidates, BridgeLineComment, BridgeLineSide,
    BridgeListCursor, BridgePullRequestDiff, BridgePullRequestFile, BridgePullRequestFilter,
    BridgePullRequestListing, BridgeRef, BridgeRefs, BridgeRemoteBranch, BridgeRemoteBranches,
    BridgeReviewPosition, BridgeReviewer, BridgeReviewerCandidate, BridgeReviewerCandidates,
    BridgeStackHeads, BridgeThreadPage,
};
use crate::api::github::{BridgeGitHubState, BridgeGitHubStatus};
use crate::convert;

same_kinds! {
    BridgeChangeStatus = FileChange { Added, Modified, Deleted, Renamed }
}

struct Choice(String);

type Cursor = (String, String);

mirrors! {
    (choice: Choice) -> BridgeIssueChoice { shown: choice.0.clone().name(), value: choice.0 }
    (page: Cursor) -> BridgeIssueCursor { key: page.0, cursor: page.1 }
    (page: Cursor) -> BridgeListCursor { key: page.0, cursor: page.1 }
    (project: Cursor) -> BridgeIssueProject { id: project.0, title: project.1.name() }
    (found: Ref) -> BridgeRef {
        shown: found.name.clone().name(), name, remote, current, default, worktree,
    }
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
    (stack: BridgeStackHeads) -> StackHeads {
        number: unsigned(stack.number),
        heads: stack.heads.into_iter().map(|h| (unsigned(h.number), h.head_sha)).collect(),
    }
    (page: (Vec<IssueComment>, Option<String>)) -> BridgeIssueCommentPage {
        comments: page.0.mirror(), more: page.1,
    }
    (detail: IssueDetail) -> BridgeIssueDetail {
        raw_title: detail.summary.title.clone().into(),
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
    (found: IssueCandidates) -> BridgeIssueCandidates {
        labels: choices(found.labels),
        assignees: choices(found.assignees.into_iter().map(|(_, login)| login).collect()),
        truncated,
    }
    (query: BridgeIssueQuery) -> IssueQuery {
        state, involvement, query, labels, assignee, sort, hidden_projects, host, cursors, project,
    }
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
}

fn unsigned(value: i64) -> u64 {
    u64::try_from(value).unwrap_or_default()
}

fn choices(values: Vec<impl Into<String>>) -> Vec<BridgeIssueChoice> {
    values
        .into_iter()
        .map(|value| Choice(value.into()))
        .map(Mirror::mirror)
        .collect()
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

impl Mirror<BridgePullRequestFile> for PullRequestFile {
    fn mirror(self) -> BridgePullRequestFile {
        convert::pull_request_file(self)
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
