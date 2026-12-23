use serde_json::{Value, json};

use super::PullRequestSummary;
use crate::git::read::{number, text, with};
use crate::host::each;

const PULL_REQUEST_PATHS: [&str; 5] = [
    "/pull/",
    "/pulls/",
    "/pull-requests/",
    "/pullrequest/",
    "/-/merge_requests/",
];

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct PullRequestKey {
    pub host: String,
    pub repository: String,
    pub number: u64,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct LinkedPullRequest {
    pub key: PullRequestKey,
    pub source: String,
    pub read: bool,
    pub pull_request: PullRequestSummary,
    #[serde(default)]
    pub watching: bool,
}

impl PullRequestKey {
    pub fn of_url(url: &str) -> Option<Self> {
        let (host, path) = url.trim().split_once("://")?.1.split_once('/')?;
        let path = format!("/{}", path.split(['?', '#']).next()?);
        let named = |(at, marker): (usize, &str)| {
            let repository = path[..at].trim_matches('/');
            let number = path[at + marker.len()..].split('/').next()?.parse().ok()?;
            (repository.contains('/') && !host.is_empty() && number > 0).then(|| Self {
                host: host.to_lowercase(),
                repository: repository.to_owned(),
                number,
            })
        };
        PULL_REQUEST_PATHS
            .iter()
            .flat_map(|marker| path.match_indices(marker))
            .filter_map(named)
            .max_by_key(|key| key.repository.len())
    }

    pub(crate) fn link_fields(&self) -> Value {
        json!({"host": self.host, "repository": self.repository, "number": self.number})
    }
}

pub(crate) fn links_of(thread: &Value) -> Vec<LinkedPullRequest> {
    newest_first(&thread["pullRequests"])
        .into_iter()
        .filter(|link| link["source"] != "stack-dismissed")
        .map(LinkedPullRequest::of)
        .collect()
}

pub(crate) fn newest_first(links: &Value) -> Vec<&Value> {
    let mut links: Vec<&Value> = each(links).collect();
    links.sort_by_key(|link| std::cmp::Reverse(crate::t3::millis(&link["linkedAt"])));
    links
}

impl LinkedPullRequest {
    fn of(link: &Value) -> Self {
        let snapshot = &link["snapshot"];
        let named = json!({"number": link["number"], "url": link["url"],
            "repository": link["repository"], "state": "open"});
        let entry = with(named, snapshot.clone());
        Self {
            key: PullRequestKey {
                host: text(&link["host"]),
                repository: text(&link["repository"]),
                number: number(&link["number"]),
            },
            source: text(&link["source"]),
            read: snapshot.is_object(),
            pull_request: PullRequestSummary::of(&entry, &Value::Null, &Value::Null),
            watching: link["watch"].is_object(),
        }
    }
}
