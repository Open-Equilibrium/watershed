use crate::shown::ShownName;
use std::path::PathBuf;

use serde_json::{Value, json};

use super::Git;
use super::project::repository_of;
use super::read::{number, shown, text, with};
use crate::host::{each, shell_snapshot};

mod artifacts;
mod detail;
mod diff;
mod edit;
mod link;
mod listing;
mod prompt;
mod review;
mod stack;

pub use artifacts::{ArtifactPage, PullRequestArtifact, PullRequestArtifacts};
pub use detail::{PullRequestAbilities, PullRequestCheck, PullRequestDetail, PullRequestLabel};
pub(crate) use diff::read_diff;
pub use diff::{PullRequestDiff, PullRequestFile};
pub use edit::{LabelCandidate, PullRequestEdit, ReviewerCandidate};
pub use link::{LinkedPullRequest, PullRequestKey};
pub(crate) use link::{links_of, newest_first};
pub use listing::{PullRequestAt, PullRequestListing, PullRequestQuery, PullRequestSummary};
pub use review::{
    FileViewed, LineComment, PullRequestActivity, ReviewPosition, ReviewThread, ReviewVerdict,
    ThreadComment, TimelineEvent,
};
pub use stack::{PullRequestStack, StackHeads, StackLayer};
#[cfg(test)]
pub(crate) use {diff::files_of, review::timeline_of};

const MOVED: &str = "The Git remote of this project changed since the pull request was listed. Refresh the list and open the pull request again.";

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PullRequestState {
    Open,
    Draft,
    Merged,
    Closed,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ChecksState {
    Passing,
    Failing,
    Running,
    None,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ThreadPullRequest {
    pub number: u64,
    pub state: PullRequestState,
    pub checks: ChecksState,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ResolvedPullRequest {
    pub number: u64,
    pub title: ShownName,
    pub url: String,
    pub base: ShownName,
    pub head: ShownName,
    pub state: String,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct PullRequestAction {
    pub action: String,
    pub merge_method: Option<String>,
    pub update_method: Option<String>,
    pub expected_head_sha: Option<String>,
    pub stack: Option<StackHeads>,
}

pub(crate) fn of_thread(thread: &Value) -> Option<ThreadPullRequest> {
    let branch = thread["branch"].as_str()?;
    let linked = each(&thread["pullRequests"])
        .filter(|pull| pull["source"] != "stack-dismissed")
        .filter(|pull| pull["snapshot"]["headBranch"] == branch)
        .max_by_key(|pull| crate::t3::millis(&pull["linkedAt"]))?;
    let snapshot = &linked["snapshot"];
    Some(ThreadPullRequest {
        number: linked["number"].as_u64()?,
        state: match snapshot["state"].as_str() {
            Some("merged") => PullRequestState::Merged,
            Some("closed") => PullRequestState::Closed,
            _ if snapshot["isDraft"] == true => PullRequestState::Draft,
            _ => PullRequestState::Open,
        },
        checks: match snapshot["checksState"].as_str() {
            Some("passing") => ChecksState::Passing,
            Some("failing") => ChecksState::Failing,
            Some("pending") => ChecksState::Running,
            _ => ChecksState::None,
        },
    })
}

fn default_merge_method(settings: &Value, project: &str) -> Option<String> {
    let own = &settings["projectSettingsOverrides"][project];
    let set = own.get("pullRequestMergeMethod");
    set.unwrap_or(&settings["pullRequestMergeMethod"])
        .as_str()
        .map(str::to_owned)
}

impl Git {
    pub async fn pull_request(&self, number: u64) -> Result<PullRequestDetail, String> {
        let reference = self.pull_request_reference(number).await?;
        let fresh = with(reference.clone(), json!({"allowStale": false}));
        let pull = self.client.call("pullRequests.detail", fresh).await?;
        let checks = self
            .client
            .call("pullRequests.checks", reference.clone())
            .await?;
        let mut detail = PullRequestDetail::of(&pull, &checks);
        let config = self.client.call("server.getConfig", json!({})).await;
        detail.default_merge_method = config.ok().and_then(|config| {
            default_merge_method(&config["settings"], reference["projectId"].as_str()?)
        });
        Ok(detail)
    }

    pub async fn pull_request_files(
        &self,
        number: u64,
        commit: Option<&str>,
    ) -> Result<PullRequestDiff, String> {
        let reference = self.pull_request_reference(number).await?;
        read_diff(|cursor| {
            let fields = json!({"commit": commit, "cursor": cursor});
            let page = with(reference.clone(), fields);
            async move { self.client.post("/api/pull-requests/diff", &page).await }
        })
        .await
    }

    pub async fn forget_pull_request(&self, number: u64) -> Result<(), String> {
        let reference = self.pull_request_reference(number).await?;
        let payload = json!({"reference": reference});
        let sent = self.client.call("pullRequests.invalidate", payload).await;
        sent.map(drop)
    }

    pub async fn run_pull_request_action(
        &self,
        number: u64,
        action: &PullRequestAction,
    ) -> Result<(), String> {
        let stack = action.stack.as_ref();
        let fields = json!({
            "action": action.action,
            "mergeMethod": action.merge_method,
            "updateMethod": action.update_method,
            "expectedHeadSha": action.expected_head_sha,
            "stackNumber": stack.map(|stack| stack.number),
            "expectedStackHeads": stack.map(StackHeads::to_t3),
        });
        self.act_on_pull_request(number, "runAction", fields).await
    }

    pub async fn resolve_pull_request(
        &self,
        reference: &str,
    ) -> Result<ResolvedPullRequest, String> {
        let fields = json!({"reference": reference});
        let result = self.call("git.resolvePullRequest", fields).await?;
        let pull = &result["pullRequest"];
        Ok(ResolvedPullRequest {
            number: number(&pull["number"]),
            title: shown(&pull["title"]),
            url: text(&pull["url"]),
            base: shown(&pull["baseBranch"]),
            head: shown(&pull["headBranch"]),
            state: text(&pull["state"]),
        })
    }

    pub async fn check_out_pull_request(
        &self,
        reference: &str,
        worktree: bool,
    ) -> Result<(String, Option<PathBuf>), String> {
        let (mode, thread) = match worktree {
            true => ("worktree", self.thread.as_deref()),
            false => ("local", None),
        };
        self.prepare_pull_request(reference, mode, thread).await
    }

    pub async fn pull_request_worktree(
        &self,
        reference: &str,
    ) -> Result<(String, Option<PathBuf>), String> {
        self.prepare_pull_request(reference, "worktree", None).await
    }

    async fn prepare_pull_request(
        &self,
        reference: &str,
        mode: &str,
        thread: Option<&str>,
    ) -> Result<(String, Option<PathBuf>), String> {
        let fields = json!({"reference": reference, "mode": mode, "threadId": thread});
        let result = self.call("git.preparePullRequestThread", fields).await?;
        let worktree = result["worktreePath"].as_str().map(PathBuf::from);
        Ok((text(&result["branch"]), worktree))
    }

    async fn on_pull_request(
        &self,
        number: u64,
        call: &str,
        fields: Value,
    ) -> Result<Value, String> {
        let payload = with(self.pull_request_reference(number).await?, fields);
        let tag = format!("pullRequests.{call}");
        self.client.call(&tag, payload).await
    }

    async fn act_on_pull_request(
        &self,
        number: u64,
        call: &str,
        fields: Value,
    ) -> Result<(), String> {
        let payload = with(self.pull_request_to_change(number).await?, fields);
        let tag = format!("pullRequests.{call}");
        self.client.call(&tag, payload).await.map(drop)
    }

    async fn pull_request_reference(&self, number: u64) -> Result<Value, String> {
        self.pull_request_in(&*shell_snapshot(&self.client).await?, number)
    }

    async fn pull_request_to_change(&self, number: u64) -> Result<Value, String> {
        let shell = shell_snapshot(&self.client).await?;
        let project = self.project_in(&shell).unwrap_or(&Value::Null);
        let now = &project["repositoryIdentity"]["locator"]["remoteUrl"];
        if self.remote.as_ref().is_some_and(|listed| now != listed) {
            return Err(MOVED.to_owned());
        }
        self.pull_request_in(&shell, number)
    }

    fn pull_request_in(&self, shell: &Value, number: u64) -> Result<Value, String> {
        let (project, repository) = self.pull_request_project(shell)?;
        Ok(json!({"projectId": project, "repository": repository, "number": number}))
    }

    fn pull_request_project<'a>(&self, shell: &'a Value) -> Result<(&'a Value, String), String> {
        let project = self
            .project_in(shell)
            .ok_or("T3 has no project for this checkout")?;
        let repository =
            repository_of(project).ok_or("T3 knows no repository for this checkout's project")?;
        Ok((&project["id"], repository))
    }
}
