use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::read::{count, list, number, optional, optional_count, text, with};
use super::{Git, next_event};
use crate::host::each;

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LineCount {
    pub added: u32,
    pub removed: u32,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ChangedFile {
    pub path: String,
    pub added: u32,
    pub removed: u32,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct BranchChanges {
    pub base: Option<String>,
    pub lines: LineCount,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct BranchPullRequest {
    pub number: u64,
    pub title: String,
    pub url: String,
    pub state: String,
    pub draft: bool,
    pub base: String,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct GitStatus {
    pub repository: bool,
    pub branch: Option<String>,
    pub default_branch: bool,
    pub remote: bool,
    pub provider: Option<String>,
    pub changes: Vec<ChangedFile>,
    pub working_tree_lines: LineCount,
    pub branch_changes: Option<BranchChanges>,
    pub upstream: bool,
    pub ahead: u32,
    pub behind: u32,
    pub ahead_of_default: Option<u32>,
    pub pull_request: Option<BranchPullRequest>,
}

impl LineCount {
    pub(super) fn of(value: &Value, added: &str, removed: &str) -> Self {
        Self {
            added: count(&value[added]),
            removed: count(&value[removed]),
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct BranchCommit {
    pub sha: String,
    pub subject: String,
    pub committed_ms: Option<u64>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct BranchCommits {
    pub commits: Vec<BranchCommit>,
    pub truncated: bool,
}

impl GitStatus {
    fn of(local: &Value, remote: &Value) -> Self {
        let (tree, branch, pull) = (
            &local["workingTree"],
            &local["branchChanges"],
            &remote["pr"],
        );
        let lines = |value| LineCount::of(value, "insertions", "deletions");
        Self {
            repository: local["isRepo"] == true,
            branch: optional(&local["refName"]),
            default_branch: local["isDefaultRef"] == true,
            remote: local["hasPrimaryRemote"] == true,
            provider: optional(&local["sourceControlProvider"]["name"]),
            changes: list(&tree["files"], |file| ChangedFile {
                path: text(&file["path"]),
                added: count(&file["insertions"]),
                removed: count(&file["deletions"]),
            }),
            working_tree_lines: lines(tree),
            branch_changes: branch.is_object().then(|| BranchChanges {
                base: optional(&branch["baseRef"]),
                lines: lines(branch),
            }),
            upstream: remote["hasUpstream"] == true,
            ahead: count(&remote["aheadCount"]),
            behind: count(&remote["behindCount"]),
            ahead_of_default: optional_count(&remote["aheadOfDefaultCount"]),
            pull_request: pull.is_object().then(|| BranchPullRequest {
                number: number(&pull["number"]),
                title: text(&pull["title"]),
                url: text(&pull["url"]),
                state: text(&pull["state"]),
                draft: pull["isDraft"] == true,
                base: text(&pull["baseRef"]),
            }),
        }
    }
}

impl Git {
    pub async fn status(&self) -> Result<GitStatus, String> {
        let result = self.call("vcs.refreshStatus", json!({})).await?;
        Ok(GitStatus::of(&result, &result))
    }

    pub async fn watch(&self) -> Result<mpsc::Receiver<GitStatus>, String> {
        let payload = self.payload(json!({"includeRemote": true}));
        let mut stream = self.client.stream("subscribeVcsStatus", payload).await?;
        let (sender, receiver) = mpsc::channel(16);
        tokio::spawn(async move {
            let (mut local, mut remote) = (Value::Null, Value::Null);
            while let Some(mut event) = next_event(&mut stream, &sender).await {
                match event["_tag"].as_str() {
                    Some("snapshot") => {
                        local = event["local"].take();
                        remote = event["remote"].take();
                    }
                    Some("localUpdated") => local = event["local"].take(),
                    Some("remoteUpdated") => remote = event["remote"].take(),
                    _ => continue,
                }
                if sender.send(GitStatus::of(&local, &remote)).await.is_err() {
                    return;
                }
            }
        });
        Ok(receiver)
    }

    pub async fn branch_diff(
        &self,
        ignore_whitespace: bool,
        base_ref: Option<&str>,
    ) -> Result<String, String> {
        let source = json!({"sourceKind": "branch-range", "baseRef": base_ref});
        self.review_diff(source, ignore_whitespace).await
    }

    pub async fn uncommitted_diff(&self, ignore_whitespace: bool) -> Result<String, String> {
        let source = json!({"sourceKind": "working-tree"});
        self.review_diff(source, ignore_whitespace).await
    }

    pub async fn commit_diff(
        &self,
        ignore_whitespace: bool,
        commit: &str,
    ) -> Result<String, String> {
        if !matches!(commit.len(), 7..=64) || !commit.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("This is not the ID of a commit.".to_owned());
        }
        self.review_diff(json!({"commitSha": commit}), ignore_whitespace)
            .await
    }

    pub async fn branch_commits(&self, base_ref: Option<&str>) -> Result<BranchCommits, String> {
        let result = self
            .call("review.getBranchCommits", json!({"baseRef": base_ref}))
            .await?;
        Ok(BranchCommits {
            commits: list(&result["commits"], |commit| BranchCommit {
                sha: text(&commit["sha"]),
                subject: text(&commit["subject"]),
                committed_ms: crate::t3::millis(&commit["committedAt"]),
            }),
            truncated: result["truncated"] == true,
        })
    }

    async fn review_diff(&self, source: Value, ignore_whitespace: bool) -> Result<String, String> {
        let fields = with(source, json!({"ignoreWhitespace": ignore_whitespace}));
        let result = self.call("review.getDiffPreview", fields).await?;
        Ok(each(&result["sources"])
            .filter_map(|source| source["diff"].as_str())
            .collect())
    }
}
