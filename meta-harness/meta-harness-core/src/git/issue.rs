use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Git, text};

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct IssueQuery {
    pub state: String,
    pub involvement: String,
    pub query: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct IssueRef {
    pub tracker: String,
    pub host: String,
    pub scope: String,
    pub key: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct IssueSummary {
    pub reference: IssueRef,
    pub display_key: String,
    pub title: String,
    pub url: String,
    pub state: String,
    pub state_name: String,
    pub author: Option<String>,
    pub updated: String,
    pub labels: Vec<String>,
    pub assignees: Vec<String>,
    pub comments: u32,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct IssueListing {
    pub issues: Vec<IssueSummary>,
    pub problems: Vec<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct IssueDetail {
    pub summary: IssueSummary,
    pub body: String,
}

pub(crate) fn payload(project_id: Value, query: &IssueQuery) -> Value {
    let mut payload = json!({
        "projectId": project_id,
        "state": query.state,
        "involvement": query.involvement,
        "limit": 50,
    });
    if let Some(search) = query
        .query
        .as_deref()
        .map(str::trim)
        .filter(|q| !q.is_empty())
    {
        payload["query"] = json!(search);
    }
    payload
}

fn names(value: &Value, field: &str) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .map(|item| text(&item[field]))
        .collect()
}

fn summary_of(entry: &Value) -> IssueSummary {
    IssueSummary {
        reference: IssueRef {
            tracker: text(&entry["tracker"]),
            host: text(&entry["host"]),
            scope: text(&entry["scope"]),
            key: text(&entry["key"]),
        },
        display_key: text(&entry["displayKey"]),
        title: text(&entry["title"]),
        url: text(&entry["url"]),
        state: text(&entry["state"]["category"]),
        state_name: text(&entry["state"]["name"]),
        author: entry["author"]["login"].as_str().map(str::to_owned),
        updated: text(&entry["updatedAt"]),
        labels: names(&entry["labels"], "name"),
        assignees: names(&entry["assignees"], "login"),
        comments: u32::try_from(entry["commentCount"].as_u64().unwrap_or_default())
            .unwrap_or(u32::MAX),
    }
}

pub(crate) fn listing_of(result: &Value) -> IssueListing {
    let problems = result["errors"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|error| text(&error["message"]))
        .chain(
            result["trackers"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|tracker| tracker["configured"] == false)
                .filter_map(|tracker| tracker["detail"].as_str().map(str::to_owned)),
        )
        .collect();
    IssueListing {
        issues: result["entries"]
            .as_array()
            .into_iter()
            .flatten()
            .map(summary_of)
            .collect(),
        problems,
    }
}

pub(crate) fn detail_of(issue: &Value) -> IssueDetail {
    IssueDetail {
        summary: summary_of(issue),
        body: text(&issue["body"]),
    }
}

impl Git {
    pub async fn issues(&self, query: &IssueQuery) -> Result<IssueListing, String> {
        let (project_id, _) = self.pull_request_project().await?;
        let result = self
            .client
            .call("issues.list", payload(project_id, query))
            .await?;
        Ok(listing_of(&result))
    }

    pub async fn issue(&self, reference: &IssueRef) -> Result<IssueDetail, String> {
        let (project_id, _) = self.pull_request_project().await?;
        let issue = self
            .client
            .call(
                "issues.detail",
                json!({
                    "projectId": project_id,
                    "tracker": reference.tracker,
                    "host": reference.host,
                    "scope": reference.scope,
                    "key": reference.key,
                }),
            )
            .await?;
        Ok(detail_of(&issue))
    }
}
