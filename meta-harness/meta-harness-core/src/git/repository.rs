use serde_json::{Value, json};

use super::{ReadProblem, text};
use crate::host::Host;
use crate::t3::Client;

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum GitHubStatus {
    SignedIn { login: String },
    SignedOut,
    CliMissing,
    Unknown,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct GitHubRepository {
    pub name_with_owner: String,
    pub url: String,
    pub ssh_url: String,
    pub renamed: bool,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct GitHubRepositoryLookup {
    pub repository: Option<GitHubRepository>,
    pub reason: Option<ReadProblem>,
    pub detail: Option<String>,
}

impl Host {
    pub async fn github_status(&self) -> Result<GitHubStatus, String> {
        source_control_status(&self.client).await
    }

    pub async fn lookup_repository(
        &self,
        repository: &str,
    ) -> Result<GitHubRepositoryLookup, String> {
        repository_lookup(&self.client, repository).await
    }
}

pub(crate) async fn source_control_status(client: &Client) -> Result<GitHubStatus, String> {
    let discovery = client
        .call("server.discoverSourceControl", json!({}))
        .await?;
    Ok(discovery["sourceControlProviders"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|provider| provider["kind"] == "github")
        .map_or(GitHubStatus::Unknown, status_of))
}

fn status_of(provider: &Value) -> GitHubStatus {
    if provider["status"] == "missing" {
        return GitHubStatus::CliMissing;
    }
    match provider["auth"]["status"].as_str() {
        Some("authenticated") => match some_text(&provider["auth"]["account"]) {
            Some(login) => GitHubStatus::SignedIn { login },
            None => GitHubStatus::Unknown,
        },
        Some("unauthenticated") => GitHubStatus::SignedOut,
        _ => GitHubStatus::Unknown,
    }
}

pub(crate) async fn repository_lookup(
    client: &Client,
    repository: &str,
) -> Result<GitHubRepositoryLookup, String> {
    let requested = repository.trim();
    match client
        .call(
            "sourceControl.lookupRepository",
            json!({"provider": "github", "repository": requested}),
        )
        .await
    {
        Ok(found) => {
            let name = text(&found["nameWithOwner"]);
            Ok(GitHubRepositoryLookup {
                repository: Some(GitHubRepository {
                    renamed: !name.eq_ignore_ascii_case(requested),
                    url: text(&found["url"]),
                    ssh_url: text(&found["sshUrl"]),
                    name_with_owner: name,
                }),
                reason: None,
                detail: None,
            })
        }
        Err(error) => {
            let cause: Value = serde_json::from_str(&error).unwrap_or_default();
            let failure = &cause[0]["error"];
            if failure["_tag"] != "SourceControlRepositoryError" {
                return Err(error);
            }
            Ok(GitHubRepositoryLookup {
                repository: None,
                reason: Some(lookup_problem(&failure["cause"])),
                detail: Some(text(&failure["detail"])).filter(|detail| !detail.is_empty()),
            })
        }
    }
}

fn lookup_problem(cause: &Value) -> ReadProblem {
    let problem = match text(&cause["name"]).as_str() {
        "GitHubApiRateLimitError" => Some(ReadProblem::RateLimited),
        "GitHubApiNotFoundError" => Some(ReadProblem::NotFound),
        "GitHubNotSignedInError" | "GitHubApiAuthenticationError" => Some(ReadProblem::SignedOut),
        "GitHubCliMissingError" => Some(ReadProblem::CliMissing),
        "GitHubApiRequestError" => Some(ReadProblem::Unreachable),
        _ => None,
    };
    match problem {
        Some(problem) => problem,
        None if cause["cause"].is_object() => lookup_problem(&cause["cause"]),
        None => ReadProblem::Other,
    }
}

fn some_text(option: &Value) -> Option<String> {
    (option["_tag"] == "Some")
        .then(|| text(&option["value"]))
        .filter(|value| !value.is_empty())
}
