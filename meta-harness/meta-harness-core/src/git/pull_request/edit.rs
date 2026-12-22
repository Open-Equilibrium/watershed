use serde_json::{Value, json};

use crate::git::Git;
use crate::git::read::{list, optional, searched, text};

const CHANGES_PER_CALL: usize = 25;

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct PullRequestEdit {
    pub title: Option<String>,
    pub body: Option<String>,
    pub maintainer_edits: Option<bool>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ReviewerCandidate {
    pub id: String,
    pub kind: String,
    pub login: String,
    pub name: Option<String>,
    pub requested: bool,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct LabelCandidate {
    pub name: String,
    pub color: Option<String>,
    pub description: Option<String>,
    pub applied: bool,
}

impl Git {
    pub async fn update_pull_request(
        &self,
        number: u64,
        edit: &PullRequestEdit,
    ) -> Result<(), String> {
        let fields = json!({"title": edit.title, "body": edit.body,
            "maintainerCanModify": edit.maintainer_edits});
        self.act_on_pull_request(number, "update", fields).await
    }

    pub async fn react_to_pull_request(
        &self,
        number: u64,
        subject: Option<&str>,
        content: &str,
        reacted: bool,
    ) -> Result<(), String> {
        let fields = json!({"subjectId": subject, "content": content, "reacted": reacted});
        self.act_on_pull_request(number, "setReaction", fields)
            .await
    }

    pub async fn reviewer_candidates(
        &self,
        number: u64,
        query: Option<&str>,
    ) -> Result<(Vec<ReviewerCandidate>, bool), String> {
        let fields = json!({"query": searched(query)});
        let found = self
            .on_pull_request(number, "reviewerCandidates", fields)
            .await?;
        let candidates = list(&found["candidates"], |person| ReviewerCandidate {
            id: text(&person["id"]),
            kind: text(&person["kind"]),
            login: text(&person["login"]),
            name: optional(&person["name"]),
            requested: person["isRequested"] == true,
        });
        Ok((candidates, found["truncated"] == true))
    }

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
            self.act_on_pull_request(number, "requestReviewers", fields)
                .await?;
        }
        Ok(())
    }

    pub async fn label_candidates(
        &self,
        number: u64,
    ) -> Result<(Vec<LabelCandidate>, bool), String> {
        let found = self
            .on_pull_request(number, "labelCandidates", json!({}))
            .await?;
        let candidates = list(&found["candidates"], |label| LabelCandidate {
            name: text(&label["name"]),
            color: optional(&label["color"]),
            description: optional(&label["description"]),
            applied: label["isApplied"] == true,
        });
        Ok((candidates, found["truncated"] == true))
    }

    pub async fn set_pull_request_labels(
        &self,
        number: u64,
        labels: &[String],
        applied: bool,
    ) -> Result<(), String> {
        for batch in labels.chunks(CHANGES_PER_CALL) {
            let fields = json!({"labels": batch, "applied": applied});
            self.act_on_pull_request(number, "setLabels", fields)
                .await?;
        }
        Ok(())
    }
}
