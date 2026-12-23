use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::project::{github_repository_of, project_at};
use super::reaction::Reaction;
use super::read::{list, names, optional, searched, text, with};
use super::repository::repository_lookup;
use super::{Git, ReadProblem};
use crate::host::{each, shell_snapshot};

mod record;

const ISSUE_LIST_LIMIT: usize = 50;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct IssueQuery {
    pub state: String,
    pub involvement: String,
    pub query: Option<String>,
    #[serde(default)]
    pub labels: Vec<String>,
    #[serde(default)]
    pub assignee: Option<String>,
    #[serde(default)]
    pub sort: Option<String>,
    #[serde(default)]
    pub hidden_projects: Vec<String>,
    #[serde(default)]
    pub host: Option<String>,
    #[serde(default)]
    pub cursors: BTreeMap<String, String>,
    #[serde(default)]
    pub project: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct IssueRef {
    pub project_id: String,
    pub tracker: String,
    pub host: String,
    pub scope: String,
    pub key: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct LinkedIssue {
    pub reference: IssueRef,
    pub source: String,
    pub url: String,
    pub display_key: String,
    pub title: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct IssueScope {
    pub project_id: String,
    pub tracker: String,
    pub host: String,
    pub scope: String,
}

pub(crate) fn linked_to(thread: &Value) -> Vec<LinkedIssue> {
    super::pull_request::newest_first(&thread["issues"])
        .into_iter()
        .map(|link| LinkedIssue {
            reference: IssueRef {
                project_id: text(&link["projectId"]),
                tracker: text(&link["tracker"]),
                host: text(&link["host"]),
                scope: text(&link["scope"]),
                key: text(&link["key"]),
            },
            source: text(&link["source"]),
            url: text(&link["url"]),
            display_key: text(&link["displayKey"]),
            title: text(&link["title"]),
        })
        .collect()
}

impl IssueRef {
    pub fn scope_ref(&self) -> IssueScope {
        IssueScope {
            project_id: self.project_id.clone(),
            tracker: self.tracker.clone(),
            host: self.host.clone(),
            scope: self.scope.clone(),
        }
    }

    fn payload(&self) -> Value {
        with(self.link_fields(), json!({"projectId": self.project_id}))
    }

    pub(crate) fn link_fields(&self) -> Value {
        json!({"tracker": self.tracker, "host": self.host, "scope": self.scope, "key": self.key})
    }
}

impl IssueScope {
    fn payload(&self) -> Value {
        json!({"projectId": self.project_id, "tracker": self.tracker, "host": self.host,
            "scope": self.scope})
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct IssueSummary {
    pub reference: IssueRef,
    pub project_title: String,
    pub display_key: String,
    pub title: String,
    pub url: String,
    pub state: String,
    pub state_name: String,
    pub author: Option<String>,
    pub created: String,
    pub updated: String,
    pub closed: Option<String>,
    pub labels: Vec<String>,
    pub assignees: Vec<String>,
    pub comments: u32,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct IssueTracker {
    pub tracker: String,
    pub host: String,
    pub projects: u32,
    pub configured: bool,
    pub detail: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct IssueListing {
    pub issues: Vec<IssueSummary>,
    pub problems: Vec<String>,
    pub projects: Vec<(String, String)>,
    pub scopes: Vec<IssueScope>,
    pub trackers: Vec<IssueTracker>,
    pub next_cursors: BTreeMap<String, String>,
    #[serde(default)]
    pub reason: Option<ReadProblem>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct IssueComment {
    pub id: String,
    pub author: Option<String>,
    pub body: String,
    pub at: String,
    pub internal: bool,
    pub reactions: Vec<Reaction>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct IssueThread {
    pub id: String,
    pub project_id: String,
    pub title: String,
    pub archived: bool,
    pub settled: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct IssueEvent {
    pub id: String,
    pub kind: String,
    pub actor: Option<String>,
    pub at: String,
    pub detail: Option<String>,
    pub reference_url: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct IssueLinkedPullRequest {
    pub repository: String,
    pub number: u64,
    pub title: String,
    pub url: String,
    pub state: String,
    pub draft: bool,
    pub closes: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct IssueAbilities {
    pub comment: bool,
    pub edit: bool,
    pub labels: bool,
    pub assignees: bool,
    pub set_state: bool,
    pub react: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct IssueDetail {
    pub summary: IssueSummary,
    pub body: String,
    pub reactions: Option<Vec<Reaction>>,
    pub comments: Vec<IssueComment>,
    pub comments_cursor: Option<String>,
    pub comments_unavailable: bool,
    pub comment_audiences: bool,
    pub events: Vec<IssueEvent>,
    pub linked: Vec<IssueLinkedPullRequest>,
    pub states: Vec<String>,
    pub can: IssueAbilities,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct IssueEdit {
    pub title: Option<String>,
    pub body: Option<String>,
    pub labels: Option<Vec<String>>,
    pub assignees: Option<Vec<String>>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct IssueCandidates {
    pub labels: Vec<String>,
    pub assignees: Vec<(String, String)>,
    pub truncated: bool,
}

impl IssueQuery {
    fn payload(&self) -> Value {
        let some = |names: &[String]| (!names.is_empty()).then(|| json!(names));
        let given = |field: &Option<String>| field.clone().filter(|text| !text.is_empty());
        let fields = json!({
            "state": self.state,
            "involvement": self.involvement,
            "limit": ISSUE_LIST_LIMIT,
            "query": searched(self.query.as_deref()),
            "labels": some(&self.labels),
            "assignee": given(&self.assignee),
            "sort": self.sort,
            "excludeProjectIds": some(&self.hidden_projects),
            "host": given(&self.host),
            "cursors": (!self.cursors.is_empty()).then_some(&self.cursors),
        });
        with(json!({}), fields)
    }
}

impl Git {
    pub async fn issues(&self, query: &IssueQuery) -> Result<IssueListing, String> {
        let first_page = query.cursors.is_empty();
        let shell = if first_page || query.project.is_some() {
            shell_snapshot(&self.client).await
        } else {
            Ok(Default::default())
        };
        let project = match (&query.project, &shell) {
            (None, _) => &Value::Null,
            (Some(_), Err(error)) => return Err(error.clone()),
            (Some(root), Ok(shell)) => {
                project_at(shell, root).ok_or_else(|| format!("T3 has no project at {root}."))?
            }
        };
        let payload = with(query.payload(), json!({"projectId": project["id"]}));
        let result = self.client.call("issues.list", payload).await?;
        let mut listing = IssueListing::of(&result);
        if !first_page {
            return Ok(listing);
        }
        match &shell {
            Ok(shell) => listing.projects = record::project_names(shell),
            Err(error) => {
                let problem = format!("Could not read the projects: {error}");
                listing.problems.push(problem);
            }
        }
        if each(&result["errors"]).any(|error| error["projectId"] == project["id"])
            && let Some(repository) = github_repository_of(project)
        {
            let lookup = repository_lookup(&self.client, &repository).await;
            listing.reason = lookup.ok().and_then(|lookup| lookup.reason);
        }
        Ok(listing)
    }

    async fn on_issue(
        &self,
        reference: &IssueRef,
        tag: &str,
        fields: Value,
    ) -> Result<Value, String> {
        let payload = with(reference.payload(), fields);
        self.client.call(tag, payload).await
    }

    pub async fn issue(&self, reference: &IssueRef) -> Result<IssueDetail, String> {
        let issue = self.on_issue(reference, "issues.detail", json!({})).await?;
        Ok(IssueDetail::of(&issue, reference))
    }

    pub async fn issue_comments(
        &self,
        reference: &IssueRef,
        cursor: &str,
    ) -> Result<(Vec<IssueComment>, Option<String>), String> {
        let fields = json!({"cursor": cursor});
        let page = self.on_issue(reference, "issues.comments", fields).await?;
        let comments = list(&page["comments"], IssueComment::of);
        Ok((comments, optional(&page["nextCursor"])))
    }

    pub async fn comment_on_issue(
        &self,
        reference: &IssueRef,
        body: &str,
        audience: Option<&str>,
    ) -> Result<(), String> {
        let fields = json!({"body": body, "audience": audience});
        let sent = self.on_issue(reference, "issues.comment", fields).await;
        sent.map(drop)
    }

    pub async fn update_issue(&self, reference: &IssueRef, edit: &IssueEdit) -> Result<(), String> {
        let sent = self.on_issue(reference, "issues.update", json!(edit)).await;
        sent.map(drop)
    }

    pub async fn set_issue_state(&self, reference: &IssueRef, state: &str) -> Result<(), String> {
        let fields = json!({"state": state});
        let sent = self.on_issue(reference, "issues.setState", fields).await;
        sent.map(drop)
    }

    pub async fn react_to_issue(
        &self,
        reference: &IssueRef,
        subject: Option<&str>,
        content: &str,
        reacted: bool,
    ) -> Result<(), String> {
        let fields = json!({"subjectId": subject, "content": content, "reacted": reacted});
        let sent = self.on_issue(reference, "issues.react", fields).await;
        sent.map(drop)
    }

    pub async fn issue_threads(&self, reference: &IssueRef) -> Result<Vec<IssueThread>, String> {
        let result = self
            .client
            .call("issues.linkedThreads", reference.link_fields())
            .await?;
        Ok(list(&result["threads"], |thread| IssueThread {
            id: text(&thread["id"]),
            project_id: text(&thread["projectId"]),
            title: text(&thread["title"]),
            archived: !thread["archivedAt"].is_null(),
            settled: thread["settled"] == true,
        }))
    }

    pub async fn issue_candidates(
        &self,
        scope: &IssueScope,
        query: Option<&str>,
    ) -> Result<IssueCandidates, String> {
        let query = query.filter(|query| !query.is_empty());
        let payload = with(scope.payload(), json!({"query": query}));
        let result = self.client.call("issues.candidates", payload).await?;
        Ok(IssueCandidates {
            labels: names(&result["labels"], "name"),
            assignees: list(&result["assignees"], |person| {
                (text(&person["id"]), text(&person["login"]))
            }),
            truncated: result["truncated"] == true,
        })
    }
}
