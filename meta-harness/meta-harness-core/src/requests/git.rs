use std::path::PathBuf;

use crate::git::searched;
use crate::requests::Begins::{self, *};
use crate::{
    ArtifactPage, BranchCommits, BranchPullRequests, DiffFile, DiffFiles, DiffSource, FileEntry,
    FilePatch, FileViewed, GitStatus, IssueCandidates, IssueComment, IssueDetail, IssueEdit,
    IssueListing, IssueQuery, IssueRef, IssueScope, IssueThread, LabelCandidate, LineComment,
    LineCount, PullRequestAction, PullRequestActivity, PullRequestArtifacts, PullRequestAt,
    PullRequestDetail, PullRequestDiff, PullRequestEdit, PullRequestListing, PullRequestQuery,
    PullRequestStack, Refs, RemoteBranches, ResolvedPullRequest, ReviewGuideState, ReviewThread,
    ReviewVerdict, ReviewerCandidate, ThreadComment,
};

requests! {
    GitCall of Git answered by crate::Git {
        [Nothing] Status => status -> GitStatus;
        [Nothing] LocalStatus => local_status -> GitStatus;
        [Nothing] Refs { query: String, cursor: u64, limit: u64 } => refs -> Refs;
        [Nothing] RemoteBranches { query: String, cursor: u64, limit: u64 }
            => remote_branch_page -> RemoteBranches;
        [Nothing] BranchPullRequests => branch_pull_requests -> BranchPullRequests;
        [Nothing] SearchEntries { query: String, limit: u64 }
            => search_entries -> Vec<FileEntry>
            = call("projects.searchEntries", {"query": query, "limit": limit}) at "entries";
        [Nothing] Switch(name: String) => switch -> () = call("vcs.switchRef", {"refName": name});
        [Nothing] CreateBranch(name: String) => create_branch -> ()
            = call("vcs.createRef", {"refName": name, "switchRef": true});
        [Nothing] Init => init -> () = call("vcs.init", {"kind": "git"});
        [Nothing] Pull => pull -> (String, String);
        [Nothing] DiffFiles { source: DiffSource, ignore_whitespace: bool }
            => diff_files -> DiffFiles;
        [Nothing] FilePatch { source: DiffSource, file: DiffFile, ignore_whitespace: bool }
            => file_patch -> FilePatch;
        [Nothing] BranchCommits(base_ref: Option<String>) => branch_commits -> BranchCommits
            = call("review.getBranchCommits", {"baseRef": base_ref});
        [Nothing] ResolvePullRequest(reference: String)
            => resolve_pull_request -> ResolvedPullRequest
            = call("git.resolvePullRequest", {"reference": reference}) at "pullRequest";
        [Nothing] CheckOutPullRequest { reference: String, worktree: bool }
            => check_out_pull_request -> (String, Option<PathBuf>);
        [Nothing] Publish { provider: String, repository: String, public: bool } => publish -> ()
            = call("sourceControl.publishRepository", {
                "provider": provider, "repository": repository,
                "visibility": if public { "public" } else { "private" },
            });
        [Nothing] PullRequests(query: PullRequestQuery) => pull_requests -> PullRequestListing;
        [Nothing] PullRequest(number: u64) => pull_request -> PullRequestDetail;
        [Nothing] RunPullRequestAction { number: u64, #[serde(flatten)] action: PullRequestAction }
            => run_pull_request_action -> ();
        [Nothing] PullRequestSizes(pulls: Vec<PullRequestAt>)
            => pull_request_sizes -> Vec<Option<LineCount>>;
        [Nothing] ForgetPullRequest(number: u64) => forget_pull_request -> ();
        [Nothing] UpdatePullRequest { number: u64, edit: PullRequestEdit }
            => update_pull_request -> ()
            = on_pull_request(number, "pullRequests.update", {
                "title": edit.title, "body": edit.body,
                "maintainerCanModify": edit.maintainer_edits,
            });
        [Nothing] ReactToPullRequest {
            number: u64,
            subject: Option<String>,
            content: String,
            reacted: bool,
        } => react_to_pull_request -> ()
            = on_pull_request(number, "pullRequests.setReaction", {
                "subjectId": subject, "content": content, "reacted": reacted,
            });
        [Nothing] ReviewerCandidates { number: u64, query: Option<String> }
            => reviewer_candidates -> (Vec<ReviewerCandidate>, bool)
            = on_pull_request(number, "pullRequests.reviewerCandidates", {
                "query": searched(query),
            }) at "candidates", "truncated";
        [Nothing] RequestReviewers {
            number: u64,
            reviewers: Vec<(String, String)>,
            requested: bool,
        } => request_reviewers -> ();
        [Nothing] LabelCandidates(number: u64) => label_candidates -> (Vec<LabelCandidate>, bool)
            = on_pull_request(number, "pullRequests.labelCandidates", {})
            at "candidates", "truncated";
        [Nothing] SetPullRequestLabels { number: u64, labels: Vec<String>, applied: bool }
            => set_pull_request_labels -> ();
        [Nothing] PullRequestStack(number: u64) => pull_request_stack -> Option<PullRequestStack>
            = on_pull_request(number, "pullRequests.stack", {});
        [Nothing] PullRequestWorktree(reference: String)
            => pull_request_worktree -> (String, Option<PathBuf>)
            = call("git.preparePullRequestThread", {"reference": reference, "mode": "worktree"})
            at "branch", "worktreePath";
        [Nothing] PullRequestFiles { number: u64, commit: Option<String> }
            => pull_request_files -> PullRequestDiff;
        [Nothing] PullRequestActivity(number: u64) => pull_request_activity -> PullRequestActivity
            = on_pull_request(number, "pullRequests.activity", {});
        [Nothing] PullRequestArtifacts(at: ArtifactPage)
            => pull_request_artifacts -> PullRequestArtifacts;
        [Nothing] PullRequestArtifactHtml { at: ArtifactPage, artifact: u64, updated: String }
            => pull_request_artifact_html -> Option<String>;
        [Nothing] SubmitReview {
            number: u64,
            verdict: ReviewVerdict,
            body: String,
            comments: Vec<LineComment>,
            expected_head_sha: Option<String>,
        } => submit_review -> ();
        [Nothing] PullRequestThreads(number: u64) => pull_request_threads -> Vec<ReviewThread>
            = on_pull_request(number, "pullRequests.activity", {}) at "reviewThreads";
        [Nothing] PullRequestThreadComments { number: u64, thread: String, cursor: String }
            => pull_request_thread_comments -> (Vec<ThreadComment>, Option<String>)
            = on_pull_request(number, "pullRequests.threadComments", {
                "threadId": thread, "cursor": cursor,
            }) at "comments", "nextCursor";
        [Nothing] ReplyToThread { number: u64, thread: String, body: String }
            => reply_to_thread -> ()
            = on_pull_request(number, "pullRequests.replyToThread", {
                "threadId": thread, "body": body,
            });
        [Nothing] ResolveThread { number: u64, thread: String, resolved: bool }
            => resolve_thread -> ()
            = on_pull_request(number, "pullRequests.setThreadResolution", {
                "threadId": thread, "resolved": resolved,
            });
        [Nothing] UpdateComment { number: u64, comment: String, body: String }
            => update_comment -> ()
            = on_pull_request(number, "pullRequests.updateComment", {
                "commentId": comment, "kind": "review-comment", "body": body,
            });
        [Nothing] ReviewGuide(number: u64) => review_guide -> ReviewGuideState;
        [Nothing] GenerateReviewGuide(number: u64) => generate_review_guide -> ()
            = on_pull_request(number, "pullRequests.generateReviewGuide", {});
        [Nothing] PullRequestViewed(number: u64) => pull_request_viewed -> Vec<FileViewed>;
        [Nothing] SetPullRequestViewed { number: u64, files: Vec<(String, bool)> }
            => set_pull_request_viewed -> ();
        [Nothing] CommentOnPullRequest { number: u64, body: String }
            => comment_on_pull_request -> ()
            = on_pull_request(number, "pullRequests.comment", {"body": body});
        [Nothing] Issues(query: IssueQuery) => issues -> IssueListing;
        [Nothing] Issue(reference: IssueRef) => issue -> IssueDetail;
        [Nothing] IssueComments { reference: IssueRef, cursor: String }
            => issue_comments -> (Vec<IssueComment>, Option<String>)
            = on_issue(reference, "issues.comments", {"cursor": cursor})
            at "comments", "nextCursor";
        [Nothing] CommentOnIssue { reference: IssueRef, body: String, audience: Option<String> }
            => comment_on_issue -> ()
            = on_issue(reference, "issues.comment", {"body": body, "audience": audience});
        [Nothing] ReactToIssue {
            reference: IssueRef,
            subject: Option<String>,
            content: String,
            reacted: bool,
        } => react_to_issue -> ()
            = on_issue(reference, "issues.react", {
                "subjectId": subject, "content": content, "reacted": reacted,
            });
        [Nothing] IssueThreads(reference: IssueRef) => issue_threads -> Vec<IssueThread>;
        [Nothing] UpdateIssue { reference: IssueRef, edit: IssueEdit } => update_issue -> ()
            = on_issue(reference, "issues.update", edit);
        [Nothing] SetIssueState { reference: IssueRef, state: String } => set_issue_state -> ()
            = on_issue(reference, "issues.setState", {"state": state});
        [Nothing] IssueCandidates { scope: IssueScope, query: Option<String> }
            => issue_candidates -> IssueCandidates;
    }
}
