use std::path::PathBuf;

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
        [Nothing] Refs { query: String, cursor: u64, limit: u64 } => refs -> Refs;
        [Nothing] RemoteBranches { query: String, cursor: u64, limit: u64 }
            => remote_branch_page -> RemoteBranches;
        [Nothing] BranchPullRequests => branch_pull_requests -> BranchPullRequests;
        [Nothing] SearchEntries { query: String, limit: u64 } => search_entries -> Vec<FileEntry>;
        [Nothing] Switch(name: String) => switch -> ();
        [Nothing] CreateBranch(name: String) => create_branch -> ();
        [Nothing] Init => init -> ();
        [Nothing] Pull => pull -> (String, String);
        [Nothing] DiffFiles { source: DiffSource, ignore_whitespace: bool }
            => diff_files -> DiffFiles;
        [Nothing] FilePatch { source: DiffSource, file: DiffFile, ignore_whitespace: bool }
            => file_patch -> FilePatch;
        [Nothing] BranchCommits(base_ref: Option<String>) => branch_commits -> BranchCommits;
        [Nothing] ResolvePullRequest(reference: String)
            => resolve_pull_request -> ResolvedPullRequest;
        [Nothing] CheckOutPullRequest { reference: String, worktree: bool }
            => check_out_pull_request -> (String, Option<PathBuf>);
        [Nothing] Publish { provider: String, repository: String, public: bool } => publish -> ();
        [Nothing] PullRequests(query: PullRequestQuery) => pull_requests -> PullRequestListing;
        [Nothing] PullRequest(number: u64) => pull_request -> PullRequestDetail;
        [Nothing] RunPullRequestAction { number: u64, #[serde(flatten)] action: PullRequestAction }
            => run_pull_request_action -> ();
        [Nothing] PullRequestSizes(pulls: Vec<PullRequestAt>)
            => pull_request_sizes -> Vec<Option<LineCount>>;
        [Nothing] ForgetPullRequest(number: u64) => forget_pull_request -> ();
        [Nothing] UpdatePullRequest { number: u64, edit: PullRequestEdit }
            => update_pull_request -> ();
        [Nothing] ReactToPullRequest {
            number: u64,
            subject: Option<String>,
            content: String,
            reacted: bool,
        } => react_to_pull_request -> ();
        [Nothing] ReviewerCandidates { number: u64, query: Option<String> }
            => reviewer_candidates -> (Vec<ReviewerCandidate>, bool);
        [Nothing] RequestReviewers {
            number: u64,
            reviewers: Vec<(String, String)>,
            requested: bool,
        } => request_reviewers -> ();
        [Nothing] LabelCandidates(number: u64) => label_candidates -> (Vec<LabelCandidate>, bool);
        [Nothing] SetPullRequestLabels { number: u64, labels: Vec<String>, applied: bool }
            => set_pull_request_labels -> ();
        [Nothing] PullRequestStack(number: u64) => pull_request_stack -> Option<PullRequestStack>;
        [Nothing] PullRequestWorktree(reference: String)
            => pull_request_worktree -> (String, Option<PathBuf>);
        [Nothing] PullRequestFiles { number: u64, commit: Option<String> }
            => pull_request_files -> PullRequestDiff;
        [Nothing] PullRequestActivity(number: u64) => pull_request_activity -> PullRequestActivity;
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
        [Nothing] PullRequestThreads(number: u64) => pull_request_threads -> Vec<ReviewThread>;
        [Nothing] PullRequestThreadComments { number: u64, thread: String, cursor: String }
            => pull_request_thread_comments -> (Vec<ThreadComment>, Option<String>);
        [Nothing] ReplyToThread { number: u64, thread: String, body: String }
            => reply_to_thread -> ();
        [Nothing] ResolveThread { number: u64, thread: String, resolved: bool }
            => resolve_thread -> ();
        [Nothing] UpdateComment { number: u64, comment: String, body: String }
            => update_comment -> ();
        [Nothing] ReviewGuide(number: u64) => review_guide -> ReviewGuideState;
        [Nothing] GenerateReviewGuide(number: u64) => generate_review_guide -> ();
        [Nothing] PullRequestViewed(number: u64) => pull_request_viewed -> Vec<FileViewed>;
        [Nothing] SetPullRequestViewed { number: u64, files: Vec<(String, bool)> }
            => set_pull_request_viewed -> ();
        [Nothing] CommentOnPullRequest { number: u64, body: String }
            => comment_on_pull_request -> ();
        [Nothing] Issues(query: IssueQuery) => issues -> IssueListing;
        [Nothing] Issue(reference: IssueRef) => issue -> IssueDetail;
        [Nothing] IssueComments { reference: IssueRef, cursor: String }
            => issue_comments -> (Vec<IssueComment>, Option<String>);
        [Nothing] CommentOnIssue { reference: IssueRef, body: String, audience: Option<String> }
            => comment_on_issue -> ();
        [Nothing] ReactToIssue {
            reference: IssueRef,
            subject: Option<String>,
            content: String,
            reacted: bool,
        } => react_to_issue -> ();
        [Nothing] IssueThreads(reference: IssueRef) => issue_threads -> Vec<IssueThread>;
        [Nothing] UpdateIssue { reference: IssueRef, edit: IssueEdit } => update_issue -> ();
        [Nothing] SetIssueState { reference: IssueRef, state: String } => set_issue_state -> ();
        [Nothing] IssueCandidates { scope: IssueScope, query: Option<String> }
            => issue_candidates -> IssueCandidates;
    }
}
