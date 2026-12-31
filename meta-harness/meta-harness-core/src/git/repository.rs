use crate::shown::{ShownName, ShownText};
use crate::t3::answer::{each, filled, shown, text};
use serde_json::{Value, json};

use super::read::failure_of;
use crate::host::Host;
use crate::t3::Client;

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ReadProblem {
    SignedOut,
    CliMissing,
    RateLimited,
    NotFound,
    NoAccess,
    Unreachable,
    Other,
}

impl ReadProblem {
    pub(super) fn of(reason: &Value) -> Self {
        match reason.as_str().unwrap_or_default() {
            "missing-tool" | "cli-missing" => Self::CliMissing,
            "unauthenticated" | "cli-unauthenticated" => Self::SignedOut,
            "rate-limited" => Self::RateLimited,
            "not-found" => Self::NotFound,
            "forbidden" => Self::NoAccess,
            "unreachable" => Self::Unreachable,
            _ => Self::Other,
        }
    }

    fn of_lookup(cause: &Value) -> Self {
        match cause["name"].as_str().unwrap_or_default() {
            "GitHubApiRateLimitError" => Self::RateLimited,
            "GitHubApiNotFoundError" => Self::NotFound,
            "GitHubNotSignedInError" | "GitHubApiAuthenticationError" => Self::SignedOut,
            "GitHubCliMissingError" => Self::CliMissing,
            "GitHubApiRequestError" => Self::Unreachable,
            _ if cause["cause"].is_object() => Self::of_lookup(&cause["cause"]),
            _ => Self::Other,
        }
    }
}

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
    pub name_with_owner: ShownName,
    pub url: ShownName,
    pub ssh_url: ShownName,
    pub renamed: bool,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct GitHubRepositoryLookup {
    pub repository: Option<GitHubRepository>,
    pub reason: Option<ReadProblem>,
    pub detail: Option<ShownText>,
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
    let github =
        each(&discovery["sourceControlProviders"]).find(|provider| provider["kind"] == "github");
    Ok(github.map_or(GitHubStatus::Unknown, status_of))
}

fn status_of(provider: &Value) -> GitHubStatus {
    if provider["status"] == "missing" {
        return GitHubStatus::CliMissing;
    }
    let auth = &provider["auth"];
    match auth["status"].as_str() {
        Some("authenticated") => filled(&auth["account"]["value"])
            .filter(|_| auth["account"]["_tag"] == "Some")
            .map_or(GitHubStatus::Unknown, |login| GitHubStatus::SignedIn {
                login,
            }),
        Some("unauthenticated") => GitHubStatus::SignedOut,
        _ => GitHubStatus::Unknown,
    }
}

pub(crate) async fn repository_lookup(
    client: &Client,
    repository: &str,
) -> Result<GitHubRepositoryLookup, String> {
    let requested = repository.trim();
    let payload = json!({"provider": "github", "repository": requested});
    let found = client.call("sourceControl.lookupRepository", payload).await;
    let (repository, failure) = match found {
        Ok(found) => {
            let name = text(&found["nameWithOwner"]);
            let repository = GitHubRepository {
                renamed: !name.eq_ignore_ascii_case(requested),
                url: shown(&found["url"]),
                ssh_url: shown(&found["sshUrl"]),
                name_with_owner: name.into(),
            };
            (Some(repository), Value::Null)
        }
        Err(error) => {
            let failure = failure_of(&error);
            if failure["_tag"] != "SourceControlRepositoryError" {
                return Err(error);
            }
            (None, failure)
        }
    };
    Ok(GitHubRepositoryLookup {
        reason: repository
            .is_none()
            .then(|| ReadProblem::of_lookup(&failure["cause"])),
        detail: filled(&failure["detail"]).map(Into::into),
        repository,
    })
}
