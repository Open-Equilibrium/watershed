use crate::shown::{ShownLines, ShownName};
use serde_json::{Value, json};

use crate::git::Git;
use crate::git::read::{list, number, optional, shown, with};

const MARKDOWN_CHARS: usize = 65_536;
const HTML_BYTES: usize = 2 * 1024 * 1024;

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct PullRequestArtifact {
    pub number: u64,
    pub name: ShownName,
    pub author: Option<ShownName>,
    pub commit: Option<String>,
    pub markdown: Option<ShownLines>,
    pub html_updated: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct PullRequestArtifacts {
    pub items: Vec<PullRequestArtifact>,
    pub more: bool,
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

impl PullRequestArtifact {
    fn of(item: &Value) -> Self {
        Self {
            number: number(&item["number"]),
            name: shown(&item["name"]),
            author: optional(&item["author"]),
            commit: optional(&item["commitSha"]),
            markdown: item["markdown"]
                .as_str()
                .filter(|markdown| markdown.chars().count() <= MARKDOWN_CHARS)
                .map(Into::into),
            html_updated: optional(&item["htmlUpdatedAt"]),
        }
    }
}

impl Git {
    pub async fn pull_request_artifacts(
        &self,
        at: &ArtifactPage,
    ) -> Result<PullRequestArtifacts, String> {
        let read = self
            .on_pull_request(at.number, "artifacts", at.to_t3())
            .await?;
        Ok(PullRequestArtifacts {
            items: list(&read["items"], PullRequestArtifact::of),
            more: read["hasNextPage"] == true,
        })
    }

    pub async fn pull_request_artifact_html(
        &self,
        at: &ArtifactPage,
        artifact: u64,
        updated: &str,
    ) -> Result<Option<String>, String> {
        let html = json!({"html": {"number": artifact, "updatedAt": updated}});
        let mut read = self
            .on_pull_request(at.number, "artifacts", with(at.to_t3(), html))
            .await?;
        Ok(match read["html"].take() {
            Value::String(html) if html.len() <= HTML_BYTES => Some(html),
            _ => None,
        })
    }
}
