use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::repository::repository_lookup;
use super::{Git, names, problem_of, text};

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
pub struct IssueScope {
    pub project_id: String,
    pub tracker: String,
    pub host: String,
    pub scope: String,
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
        json!({"projectId": self.project_id, "tracker": self.tracker, "host": self.host,
            "scope": self.scope, "key": self.key})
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
    pub reason: Option<super::ReadProblem>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct IssueReaction {
    pub content: String,
    pub count: u32,
    pub actors: Vec<String>,
    pub mine: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct IssueComment {
    pub id: String,
    pub author: Option<String>,
    pub body: String,
    pub at: String,
    pub internal: bool,
    pub reactions: Vec<IssueReaction>,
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
    pub reactions: Option<Vec<IssueReaction>>,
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

pub(crate) fn payload(query: &IssueQuery) -> Value {
    let mut payload = json!({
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
    if !query.labels.is_empty() {
        payload["labels"] = json!(query.labels);
    }
    if let Some(assignee) = query.assignee.as_deref().filter(|a| !a.is_empty()) {
        payload["assignee"] = json!(assignee);
    }
    if let Some(sort) = query.sort.as_deref() {
        payload["sort"] = json!(sort);
    }
    if !query.hidden_projects.is_empty() {
        payload["excludeProjectIds"] = json!(query.hidden_projects);
    }
    if let Some(host) = query.host.as_deref().filter(|h| !h.is_empty()) {
        payload["host"] = json!(host);
    }
    if !query.cursors.is_empty() {
        payload["cursors"] = json!(query.cursors);
    }
    payload
}

fn summary_of(entry: &Value, project_id: Option<&str>) -> IssueSummary {
    IssueSummary {
        reference: IssueRef {
            project_id: entry["projectId"]
                .as_str()
                .or(project_id)
                .unwrap_or_default()
                .to_owned(),
            tracker: text(&entry["tracker"]),
            host: text(&entry["host"]),
            scope: text(&entry["scope"]),
            key: text(&entry["key"]),
        },
        project_title: text(&entry["projectTitle"]),
        display_key: text(&entry["displayKey"]),
        title: text(&entry["title"]),
        url: text(&entry["url"]),
        state: text(&entry["state"]["category"]),
        state_name: text(&entry["state"]["name"]),
        author: entry["author"]["login"].as_str().map(str::to_owned),
        created: text(&entry["createdAt"]),
        updated: text(&entry["updatedAt"]),
        closed: entry["closedAt"].as_str().map(str::to_owned),
        labels: names(&entry["labels"], "name"),
        assignees: names(&entry["assignees"], "login"),
        comments: u32::try_from(entry["commentCount"].as_u64().unwrap_or_default())
            .unwrap_or(u32::MAX),
    }
}

pub(crate) fn listing_of(result: &Value, projects: Vec<(String, String)>) -> IssueListing {
    let problems = result["errors"]
        .as_array()
        .into_iter()
        .flatten()
        .map(problem_of)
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
            .map(|entry| summary_of(entry, None))
            .collect(),
        problems,
        projects,
        scopes: result["scopes"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|scope| IssueScope {
                project_id: text(&scope["projectId"]),
                tracker: text(&scope["tracker"]),
                host: text(&scope["host"]),
                scope: text(&scope["scope"]),
            })
            .collect(),
        trackers: result["trackers"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|tracker| IssueTracker {
                tracker: text(&tracker["tracker"]),
                host: text(&tracker["host"]),
                projects: u32::try_from(tracker["projectCount"].as_u64().unwrap_or_default())
                    .unwrap_or(u32::MAX),
                configured: tracker["configured"] != false,
                detail: tracker["detail"].as_str().map(str::to_owned),
            })
            .collect(),
        next_cursors: result["nextCursors"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(key, cursor)| Some((key.clone(), cursor.as_str()?.to_owned())))
            .collect(),
        reason: None,
    }
}

fn reactions_of(value: &Value) -> Vec<IssueReaction> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .map(|reaction| IssueReaction {
            content: text(&reaction["content"]),
            count: u32::try_from(reaction["count"].as_u64().unwrap_or_default())
                .unwrap_or(u32::MAX),
            actors: reaction["actors"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|actor| actor.as_str().map(str::to_owned))
                .collect(),
            mine: reaction["viewerHasReacted"] == true,
        })
        .filter(|reaction| reaction.count > 0)
        .collect()
}

fn comment_of(comment: &Value) -> IssueComment {
    IssueComment {
        id: text(&comment["id"]),
        author: comment["author"]["login"].as_str().map(str::to_owned),
        body: text(&comment["body"]),
        at: text(&comment["createdAt"]),
        internal: comment["internal"] == true,
        reactions: reactions_of(&comment["reactions"]),
    }
}

fn comments_of(value: &Value) -> Vec<IssueComment> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .map(comment_of)
        .collect()
}

pub(crate) fn detail_of(issue: &Value, reference: &IssueRef) -> IssueDetail {
    let allowed = |field: &str| {
        issue["writable"] != false
            && issue["capabilities"][field] == true
            && issue["viewerPermissions"][field] != false
    };
    IssueDetail {
        summary: summary_of(issue, Some(&reference.project_id)),
        body: text(&issue["body"]),
        reactions: issue
            .get("reactions")
            .filter(|reactions| reactions.is_array())
            .map(reactions_of),
        comments: comments_of(&issue["comments"]),
        comments_cursor: issue["commentsCursor"].as_str().map(str::to_owned),
        comments_unavailable: issue["commentsUnavailable"] == true,
        comment_audiences: issue["commentAudiences"] == true,
        events: issue["events"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|event| IssueEvent {
                id: text(&event["id"]),
                kind: text(&event["kind"]),
                actor: event["actor"]["login"].as_str().map(str::to_owned),
                at: text(&event["createdAt"]),
                detail: event["detail"].as_str().map(str::to_owned),
                reference_url: event["reference"]["url"].as_str().map(str::to_owned),
            })
            .collect(),
        linked: issue["linkedPullRequests"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|pull| IssueLinkedPullRequest {
                repository: text(&pull["repository"]),
                number: pull["number"].as_u64().unwrap_or_default(),
                title: text(&pull["title"]),
                url: text(&pull["url"]),
                state: text(&pull["state"]),
                draft: pull["isDraft"] == true,
                closes: pull["closesIssue"] == true,
            })
            .collect(),
        states: names(&issue["states"], "name"),
        can: IssueAbilities {
            comment: allowed("comment"),
            edit: allowed("edit"),
            labels: allowed("labels"),
            assignees: allowed("assignees"),
            set_state: issue["writable"] != false
                && issue["viewerPermissions"]["setState"] != false
                && issue["states"].as_array().is_some_and(|s| s.len() > 1),
            react: issue["writable"] != false && issue["capabilities"]["reactions"] == true,
        },
    }
}

fn project_names(shell: &Value) -> Vec<(String, String)> {
    super::projects_of(shell)
        .iter()
        .filter(|project| project["deletedAt"].is_null())
        .filter_map(|project| {
            Some((
                project["id"].as_str()?.to_owned(),
                project["title"].as_str()?.to_owned(),
            ))
        })
        .collect()
}

impl Git {
    pub async fn issues(&self, query: &IssueQuery) -> Result<IssueListing, String> {
        let mut payload = payload(query);
        let shell = match &query.project {
            Some(root) => {
                let shell = crate::host::shell_snapshot(&self.client).await?;
                payload["projectId"] = super::project_at(super::projects_of(&shell), root)
                    .ok_or_else(|| format!("T3 has no project at {root}."))?;
                Ok(shell)
            }
            None if query.cursors.is_empty() => crate::host::shell_snapshot(&self.client).await,
            None => Ok(Value::Null),
        };
        let project = payload["projectId"].clone();
        let result = self.client.call("issues.list", payload).await?;
        if !query.cursors.is_empty() {
            return Ok(listing_of(&result, Vec::new()));
        }
        match shell {
            Ok(shell) => {
                let mut listing = listing_of(&result, project_names(&shell));
                if !project.is_null()
                    && result["errors"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .any(|error| error["projectId"] == project)
                    && let Some(repository) = super::github_repository_of(&shell, &project)
                {
                    listing.reason = repository_lookup(&self.client, &repository)
                        .await
                        .ok()
                        .and_then(|lookup| lookup.reason);
                }
                Ok(listing)
            }
            Err(error) => {
                let mut listing = listing_of(&result, Vec::new());
                listing
                    .problems
                    .push(format!("Could not read the projects: {error}"));
                Ok(listing)
            }
        }
    }

    pub async fn issue(&self, reference: &IssueRef) -> Result<IssueDetail, String> {
        let issue = self
            .client
            .call("issues.detail", reference.payload())
            .await?;
        Ok(detail_of(&issue, reference))
    }

    pub async fn issue_comments(
        &self,
        reference: &IssueRef,
        cursor: &str,
    ) -> Result<(Vec<IssueComment>, Option<String>), String> {
        let mut payload = reference.payload();
        payload["cursor"] = json!(cursor);
        let page = self.client.call("issues.comments", payload).await?;
        Ok((
            comments_of(&page["comments"]),
            page["nextCursor"].as_str().map(str::to_owned),
        ))
    }

    pub async fn comment_on_issue(
        &self,
        reference: &IssueRef,
        body: &str,
        audience: Option<&str>,
    ) -> Result<(), String> {
        let mut payload = reference.payload();
        payload["body"] = json!(body);
        if let Some(audience) = audience {
            payload["audience"] = json!(audience);
        }
        self.client
            .call("issues.comment", payload)
            .await
            .map(|_| ())
    }

    pub async fn update_issue(&self, reference: &IssueRef, edit: &IssueEdit) -> Result<(), String> {
        let mut payload = reference.payload();
        if let Some(title) = &edit.title {
            payload["title"] = json!(title);
        }
        if let Some(body) = &edit.body {
            payload["body"] = json!(body);
        }
        if let Some(labels) = &edit.labels {
            payload["labels"] = json!(labels);
        }
        if let Some(assignees) = &edit.assignees {
            payload["assignees"] = json!(assignees);
        }
        self.client.call("issues.update", payload).await.map(|_| ())
    }

    pub async fn set_issue_state(&self, reference: &IssueRef, state: &str) -> Result<(), String> {
        let mut payload = reference.payload();
        payload["state"] = json!(state);
        self.client
            .call("issues.setState", payload)
            .await
            .map(|_| ())
    }

    pub async fn react_to_issue(
        &self,
        reference: &IssueRef,
        subject: Option<&str>,
        content: &str,
        reacted: bool,
    ) -> Result<(), String> {
        let mut payload = reference.payload();
        if let Some(subject) = subject {
            payload["subjectId"] = json!(subject);
        }
        payload["content"] = json!(content);
        payload["reacted"] = json!(reacted);
        self.client.call("issues.react", payload).await.map(|_| ())
    }

    pub async fn issue_threads(&self, reference: &IssueRef) -> Result<Vec<IssueThread>, String> {
        let result = self
            .client
            .call("issues.linkedThreads", reference.link_fields())
            .await?;
        Ok(result["threads"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|thread| IssueThread {
                id: text(&thread["id"]),
                project_id: text(&thread["projectId"]),
                title: text(&thread["title"]),
                archived: !thread["archivedAt"].is_null(),
                settled: thread["settled"] == true,
            })
            .collect())
    }

    pub async fn issue_candidates(
        &self,
        scope: &IssueScope,
        query: Option<&str>,
    ) -> Result<IssueCandidates, String> {
        let mut payload = scope.payload();
        if let Some(query) = query.filter(|q| !q.is_empty()) {
            payload["query"] = json!(query);
        }
        let result = self.client.call("issues.candidates", payload).await?;
        Ok(IssueCandidates {
            labels: names(&result["labels"], "name"),
            assignees: result["assignees"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|person| (text(&person["id"]), text(&person["login"])))
                .collect(),
            truncated: result["truncated"] == true,
        })
    }
}
