use crate::shown::{ShownLines, ShownName};
use serde_json::{Value, json};

use crate::git::Git;
use crate::git::read::with;
use crate::t3::answer::{Answer, answers, optional};

const TAG: &str = "pullRequests.artifacts";
const MARKDOWN_CHARS: usize = 65_536;
const HTML_BYTES: usize = 2 * 1024 * 1024;

answers! {
    #[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
    pub struct PullRequestArtifact {
        pub number: u64,
        pub name: ShownName,
        pub author: Option<ShownName>,
        pub commit: Option<String> = "commitSha",
        pub markdown: Option<ShownLines> = "markdown" => readable,
        pub html_updated: Option<String> = "htmlUpdatedAt",
    }

    #[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
    pub struct PullRequestArtifacts of "pullRequests.artifacts" {
        pub items: Vec<PullRequestArtifact>,
        pub more: bool = "hasNextPage",
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ArtifactPage {
    pub number: u64,
    pub head: Option<String>,
    pub page: u32,
}

impl ArtifactPage {
    fn to_t3(&self) -> Value {
        with(json!({"page": self.page}), json!({"headSha": self.head}))
    }
}

fn readable(markdown: &Value) -> Option<ShownLines> {
    optional(markdown).filter(|text: &ShownLines| text.chars().count() <= MARKDOWN_CHARS)
}

impl Git {
    pub async fn pull_request_artifacts(
        &self,
        at: &ArtifactPage,
    ) -> Result<PullRequestArtifacts, String> {
        let read = self.on_pull_request(at.number, TAG, at.to_t3()).await?;
        Ok(Answer::of(&read))
    }

    pub async fn pull_request_artifact_html(
        &self,
        at: &ArtifactPage,
        artifact: u64,
        updated: &str,
    ) -> Result<Option<String>, String> {
        let html = json!({"html": {"number": artifact, "updatedAt": updated}});
        let mut read = self
            .on_pull_request(at.number, TAG, with(at.to_t3(), html))
            .await?;
        Ok(match read["html"].take() {
            Value::String(html) if html.len() <= HTML_BYTES => Some(html),
            _ => None,
        })
    }
}
