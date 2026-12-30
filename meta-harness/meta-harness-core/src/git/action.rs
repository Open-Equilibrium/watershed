use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::{Git, next_event};
use crate::t3::answer::{optional, text};
use crate::t3::{Failure, fresh_id};

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitAction {
    Commit,
    Push,
    CreatePullRequest,
    CommitPush,
    CommitPushPullRequest,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct GitActionRequest {
    pub action: GitAction,
    pub message: Option<String>,
    pub files: Option<Vec<String>>,
    pub feature_branch: bool,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub enum GitProgress {
    Phase(String),
    Hook(String),
    Output(String),
    Finished {
        title: String,
        description: Option<String>,
        pull_request: Option<String>,
    },
    Failed(String),
}

impl GitAction {
    fn t3(self) -> &'static str {
        match self {
            Self::Commit => "commit",
            Self::Push => "push",
            Self::CreatePullRequest => "create_pr",
            Self::CommitPush => "commit_push",
            Self::CommitPushPullRequest => "commit_push_pr",
        }
    }
}

impl GitProgress {
    fn of(event: &Value) -> Option<Self> {
        Some(match event["kind"].as_str()? {
            "phase_started" => Self::Phase(text(&event["label"])),
            "hook_started" => Self::Hook(text(&event["hookName"])),
            "hook_output" => {
                let last = event["text"].as_str().and_then(|text| text.lines().last());
                Self::Output(last.unwrap_or_default().to_owned())
            }
            "action_finished" => {
                let result = &event["result"];
                Self::Finished {
                    title: text(&result["toast"]["title"]),
                    description: optional(&result["toast"]["description"]),
                    pull_request: optional(&result["pr"]["url"]),
                }
            }
            "action_failed" => Self::Failed(text(&event["message"])),
            _ => return None,
        })
    }

    fn of_failure(failure: Option<Failure>) -> Self {
        Self::Failed(match failure {
            Some(Failure::Refused(cause, _)) => format!("T3 failed the action: {cause}"),
            Some(Failure::ConnectionLost) | None => "T3 closed the connection before the action \
                 finished. Check the branch before running it again."
                .to_owned(),
        })
    }
}

impl Git {
    pub async fn run(
        &self,
        request: GitActionRequest,
    ) -> Result<mpsc::Receiver<GitProgress>, String> {
        let payload = self.payload(json!({
            "actionId": fresh_id("action"),
            "action": request.action.t3(),
            "commitMessage": request.message.filter(|message| !message.trim().is_empty()),
            "filePaths": request.files,
            "featureBranch": request.feature_branch.then_some(true),
            "threadId": self.thread,
        }));
        let mut stream = self.client.action("git.runStackedAction", payload).await?;
        let (sender, receiver) = mpsc::channel(64);
        tokio::spawn(async move {
            while let Some(event) = next_event(&mut stream, &sender).await {
                let Some(progress) = GitProgress::of(&event) else {
                    continue;
                };
                let last = matches!(
                    progress,
                    GitProgress::Finished { .. } | GitProgress::Failed(_)
                );
                if sender.send(progress).await.is_err() || last {
                    return;
                }
            }
            let failed = GitProgress::of_failure(stream.failure());
            let _ = sender.send(failed).await;
        });
        Ok(receiver)
    }
}
