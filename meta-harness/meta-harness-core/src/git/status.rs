use crate::shown::ShownName;
use crate::t3::answer::{Answer, answers, optional};
use std::collections::HashSet;

use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::read::with;
use super::{Git, next_event};
use crate::diff::{DiffFile, DiffFiles, DiffSource, FilePatch, known_files, readable};
use crate::t3::millis;

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LineCount {
    pub added: u32,
    pub removed: u32,
}

answers! {
    #[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
    pub struct ChangedFile of "subscribeVcsStatus.local.workingTree.files.[]" {
        pub path: String,
        pub added: u32 = "insertions",
        pub removed: u32 = "deletions",
    }

    #[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
    pub struct BranchChanges of "subscribeVcsStatus.local.branchChanges" {
        pub base: Option<String> = "baseRef",
        pub lines: LineCount => changed_lines,
    }

    #[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
    pub struct BranchPullRequest of "subscribeVcsStatus.remote.pr" {
        pub number: u64,
        pub title: ShownName,
        pub url: String,
        pub state: String,
        pub draft: bool = "isDraft",
        pub base: ShownName = "baseRef",
    }

    #[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
    pub struct BranchCommit {
        pub sha: String,
        pub subject: ShownName,
        pub committed_ms: Option<u64> = "committedAt" => millis,
    }

    #[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
    pub struct BranchCommits {
        pub commits: Vec<BranchCommit>,
        pub truncated: bool,
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct GitStatus {
    pub repository: bool,
    pub branch: Option<String>,
    pub head_sha: Option<String>,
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
    pub(super) fn counted(value: &Value, added: &str, removed: &str) -> Self {
        Self {
            added: Answer::of(&value[added]),
            removed: Answer::of(&value[removed]),
        }
    }
}

impl GitStatus {
    fn of(local: &Value, remote: &Value) -> Self {
        let tree = &local["workingTree"];
        Self {
            repository: local["isRepo"] == true,
            branch: optional(&local["refName"]),
            head_sha: optional(&local["headSha"]),
            default_branch: local["isDefaultRef"] == true,
            remote: local["hasPrimaryRemote"] == true,
            provider: optional(&local["sourceControlProvider"]["name"]),
            changes: Answer::of(&tree["files"]),
            working_tree_lines: changed_lines(tree),
            branch_changes: Answer::of(&local["branchChanges"]),
            upstream: remote["hasUpstream"] == true,
            ahead: Answer::of(&remote["aheadCount"]),
            behind: Answer::of(&remote["behindCount"]),
            ahead_of_default: Answer::of(&remote["aheadOfDefaultCount"]),
            pull_request: Answer::of(&remote["pr"]),
        }
    }
}

fn changed_lines(value: &Value) -> LineCount {
    LineCount::counted(value, "insertions", "deletions")
}

impl Git {
    pub async fn status(&self) -> Result<GitStatus, String> {
        self.refresh_status(json!({})).await
    }

    pub async fn local_status(&self) -> Result<GitStatus, String> {
        self.refresh_status(json!({"localOnly": true})).await
    }

    async fn refresh_status(&self, options: Value) -> Result<GitStatus, String> {
        let result = self.call("vcs.refreshStatus", options).await?;
        Ok(GitStatus::of(&result, &result))
    }

    pub async fn watch(&self) -> Result<mpsc::Receiver<GitStatus>, String> {
        let mut git = self.clone();
        let subscribe = async |git: &Git| {
            let payload = git.payload(json!({"includeRemote": true}));
            git.client.stream("subscribeVcsStatus", payload).await
        };
        let mut stream = subscribe(&git).await?;
        let (sender, receiver) = mpsc::channel(16);
        tokio::spawn(async move {
            let (mut local, mut remote) = (Value::Null, Value::Null);
            loop {
                let moved = async {
                    match &git.follow {
                        Some(thread) => thread.changed_folder(&git.cwd).await,
                        None => std::future::pending().await,
                    }
                };
                let mut event = tokio::select! {
                    biased;
                    cwd = moved => {
                        git.cwd = cwd;
                        let Ok(next) = subscribe(&git).await else { return };
                        stream = next;
                        (local, remote) = (Value::Null, Value::Null);
                        continue;
                    }
                    event = next_event(&mut stream, &sender) => {
                        let Some(event) = event else { return };
                        event
                    }
                };
                match event["_tag"].as_str() {
                    Some("snapshot") => {
                        local = event["local"].take();
                        remote = event["remote"].take();
                    }
                    Some("localUpdated") => {
                        if local["refName"] != event["local"]["refName"] {
                            remote = Value::Null;
                        }
                        local = event["local"].take();
                    }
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
    Answer::of(&preview["files"])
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
