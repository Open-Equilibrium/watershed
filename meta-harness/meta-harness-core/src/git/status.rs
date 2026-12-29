use crate::shown::ShownName;
use std::collections::HashSet;

use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::read::{count, list, number, optional, optional_count, shown, text, with};
use super::{Git, next_event};
use crate::diff::{DiffFile, DiffFiles, DiffSource, FileChange, FilePatch, known_files, readable};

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
    pub title: ShownName,
    pub url: String,
    pub state: String,
    pub draft: bool,
    pub base: ShownName,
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
    pub subject: ShownName,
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
                title: shown(&pull["title"]),
                url: text(&pull["url"]),
                state: text(&pull["state"]),
                draft: pull["isDraft"] == true,
                base: shown(&pull["baseRef"]),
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

    pub async fn diff_files(
        &self,
        source: &DiffSource,
        ignore_whitespace: bool,
    ) -> Result<DiffFiles, String> {
        let listed = with(asked(source)?, json!({"metadataOnly": true}));
        let tracked = with(listed.clone(), json!({"trackedOnly": true}));
        let mut whole = self.review(listed.clone(), ignore_whitespace).await?;
        let mut left = READINGS;
        let files = loop {
            if !shown_only_in_part(&whole) {
                break files(&whole);
            }
            let shown = known_files(whole["diff"].as_str().unwrap_or_default());
            let shown = shown.into_iter().map(|(file, _)| file);
            if left == 0 {
                break shown.collect();
            }
            left -= 1;
            let found = files(&self.review(tracked.clone(), ignore_whitespace).await?);
            if !matches!(source, DiffSource::Commit(_)) {
                let again = self.review(listed.clone(), ignore_whitespace).await?;
                if again["diff"] != whole["diff"] {
                    whole = again;
                    continue;
                }
            }
            let known: HashSet<String> = found.iter().map(|file| file.path.clone()).collect();
            let new = shown.filter(|file| !known.contains(&file.path));
            break found.iter().cloned().chain(new).collect();
        };
        Ok(DiffFiles {
            files,
            merge_base: optional(&whole["mergeBase"]),
            incomplete: shown_only_in_part(&whole),
        })
    }

    pub async fn file_patch(
        &self,
        source: &DiffSource,
        file: &DiffFile,
        ignore_whitespace: bool,
    ) -> Result<FilePatch, String> {
        readable(&file.path)?;
        file.previous_path.as_deref().map_or(Ok(()), readable)?;
        let kind = match source {
            DiffSource::WorkingTree => "working-tree",
            DiffSource::Branch { .. } => "branch-range",
            DiffSource::Commit(_) => "commit",
        };
        let one = with(asked(source)?, json!({"file": file.asked(kind)}));
        let read = self.review(one, ignore_whitespace).await?;
        Ok(FilePatch::of(
            read["diff"].as_str().unwrap_or_default(),
            read["truncated"] == true,
        ))
    }

    pub async fn branch_commits(&self, base_ref: Option<&str>) -> Result<BranchCommits, String> {
        let result = self
            .call("review.getBranchCommits", json!({"baseRef": base_ref}))
            .await?;
        Ok(BranchCommits {
            commits: list(&result["commits"], |commit| BranchCommit {
                sha: text(&commit["sha"]),
                subject: shown(&commit["subject"]),
                committed_ms: crate::t3::millis(&commit["committedAt"]),
            }),
            truncated: result["truncated"] == true,
        })
    }

    async fn review(&self, source: Value, ignore_whitespace: bool) -> Result<Value, String> {
        let fields = with(source, json!({"ignoreWhitespace": ignore_whitespace}));
        let mut result = self.call("review.getDiffPreview", fields).await?;
        Ok(result["sources"]
            .get_mut(0)
            .map_or(Value::Null, Value::take))
    }
}

const READINGS: usize = 3;

fn shown_only_in_part(preview: &Value) -> bool {
    preview["diff"].is_string() && !preview["files"].is_array()
}

fn files(preview: &Value) -> Vec<DiffFile> {
    list(&preview["files"], |file| DiffFile {
        path: text(&file["path"]),
        previous_path: optional(&file["previousPath"]),
        change: FileChange::of(&file["changeType"]),
        added: count(&file["additions"]),
        removed: count(&file["deletions"]),
    })
}

fn asked(source: &DiffSource) -> Result<Value, String> {
    Ok(match source {
        DiffSource::WorkingTree => json!({"sourceKind": "working-tree"}),
        DiffSource::Branch { base, merge_base } => {
            let mut asked = json!({"sourceKind": "branch-range", "baseRef": base});
            if let Some(merge_base) = merge_base {
                asked["mergeBase"] = json!(merge_base);
            }
            asked
        }
        DiffSource::Commit(commit) => {
            if !matches!(commit.len(), 7..=64) || !commit.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err("This is not the ID of a commit.".to_owned());
            }
            json!({"commitSha": commit})
        }
    })
}
