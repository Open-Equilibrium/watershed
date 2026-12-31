use serde_json::{Value, json};

use crate::git::Git;
use crate::t3::answer::answers;

const CHANGES_PER_CALL: usize = 25;

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct PullRequestEdit {
    pub title: Option<String>,
    pub body: Option<String>,
    pub maintainer_edits: Option<bool>,
}

answers! {
    #[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
    pub struct ReviewerCandidate {
        pub id: String,
        pub kind: String,
        pub login: String,
        pub name: Option<String>,
        pub requested: bool = "isRequested",
    }

    #[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
    pub struct LabelCandidate {
        pub name: String,
        pub color: Option<String>,
        pub description: Option<String>,
        pub applied: bool = "isApplied",
    }
}

impl Git {
    pub async fn request_reviewers(
        &self,
        number: u64,
        reviewers: &[(String, String)],
        requested: bool,
    ) -> Result<(), String> {
        for batch in reviewers.chunks(CHANGES_PER_CALL) {
            let people: Value = batch
                .iter()
                .map(|(id, kind)| json!({"id": id, "kind": kind}))
                .collect();
            let fields = json!({"reviewers": people, "requested": requested});
            let tag = "pullRequests.requestReviewers";
            self.on_pull_request(number, tag, fields).await?;
        }
        Ok(())
    }

    pub async fn set_pull_request_labels(
        &self,
        number: u64,
        labels: &[String],
        applied: bool,
    ) -> Result<(), String> {
        for batch in labels.chunks(CHANGES_PER_CALL) {
            let fields = json!({"labels": batch, "applied": applied});
            let tag = "pullRequests.setLabels";
            self.on_pull_request(number, tag, fields).await?;
        }
        Ok(())
    }
}
