use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::t3::{Client, Subscription};

mod action;
mod branches;
pub(crate) mod issue;
mod project;
pub(crate) mod pull_request;
mod reaction;
mod read;
pub(crate) mod repository;
mod review_guide;
mod status;

pub use action::{GitAction, GitActionRequest, GitProgress};
pub use branches::{BranchPullRequests, Ref, Refs, RemoteBranch, RemoteBranches};
pub use issue::{
    IssueAbilities, IssueCandidates, IssueComment, IssueDetail, IssueEdit, IssueEvent,
    IssueLinkedPullRequest, IssueListing, IssueQuery, IssueRef, IssueScope, IssueSummary,
    IssueThread, IssueTracker, LinkedIssue,
};
pub use pull_request::{
    ArtifactPage, ChecksState, FileViewed, LabelCandidate, LineComment, LinkedPullRequest,
    PullRequestAbilities, PullRequestAction, PullRequestActivity, PullRequestArtifact,
    PullRequestArtifacts, PullRequestAt, PullRequestCheck, PullRequestDetail, PullRequestDiff,
    PullRequestEdit, PullRequestFile, PullRequestKey, PullRequestLabel, PullRequestListing,
    PullRequestQuery, PullRequestStack, PullRequestState, PullRequestSummary, ResolvedPullRequest,
    ReviewPosition, ReviewThread, ReviewVerdict, ReviewerCandidate, StackHeads, StackLayer,
    ThreadComment, ThreadPullRequest, TimelineEvent,
};
pub use reaction::Reaction;
pub(crate) use read::{count, filled, optional, shown, text, trimmed};
pub use repository::{GitHubRepository, GitHubRepositoryLookup, GitHubStatus, ReadProblem};
pub use review_guide::{
    GuideAttention, GuideExcerpt, GuideFile, GuideNote, GuideRun, GuideStop, ReviewGuide,
    ReviewGuideState,
};
pub use status::{
    BranchChanges, BranchCommit, BranchCommits, BranchPullRequest, ChangedFile, GitStatus,
    LineCount,
};

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    pub path: String,
    pub directory: bool,
    pub ignored: bool,
}

#[derive(Clone)]
pub struct Git {
    client: Client,
    cwd: String,
    thread: Option<String>,
    remote: Option<String>,
}

impl Git {
    pub(crate) fn new(client: Client, cwd: String, thread: Option<String>) -> Self {
        Self {
            client,
            cwd,
            thread,
            remote: None,
        }
    }

    pub(crate) fn listed(self, remote: String) -> Self {
        Self {
            remote: Some(remote),
            ..self
        }
    }

    pub async fn search_entries(&self, query: &str, limit: u64) -> Result<Vec<FileEntry>, String> {
        let fields = json!({"query": query, "limit": limit});
        let result = self.call("projects.searchEntries", fields).await?;
        Ok(read::list(&result["entries"], |entry| FileEntry {
            path: text(&entry["path"]),
            directory: entry["kind"] == "directory",
            ignored: entry["ignored"] == true,
        }))
    }

    fn payload(&self, fields: Value) -> Value {
        read::with(json!({"cwd": self.cwd}), fields)
    }

    async fn call(&self, tag: &str, fields: Value) -> Result<Value, String> {
        if self.remote.is_some() {
            self.project_in(&*crate::host::shell_snapshot(&self.client).await?)?;
        }
        self.client.call(tag, self.payload(fields)).await
    }
}

async fn next_event<T>(stream: &mut Subscription, listener: &mpsc::Sender<T>) -> Option<Value> {
    tokio::select! {
        event = stream.recv() => event,
        () = listener.closed() => None,
    }
}
