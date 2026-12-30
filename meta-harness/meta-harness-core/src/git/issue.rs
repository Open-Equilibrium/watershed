use crate::shown::{ShownLines, ShownName, ShownText};
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::project::github_repository_of;
use super::reaction::{Reaction, reactions_of};
use super::read::{problem_of, searched, with};
use super::repository::repository_lookup;
use super::{Git, ReadProblem};
use crate::host::shell_snapshot;
use crate::t3::SAFE_INTEGER_MAX;
use crate::t3::answer::{
    Answer, answers, each, given, later, logins, names, optional, text, unless_refused,
};
use crate::t3::projects::{live_projects, project_at};

const ISSUE_LIST_LIMIT: usize = 50;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct IssueQuery {
    pub state: String,
    pub involvement: String,
    pub query: Option<String>,
    pub labels: Vec<String>,
    pub assignee: Option<String>,
    pub sort: Option<String>,
    pub hidden_projects: Vec<String>,
    pub host: Option<String>,
    pub cursors: BTreeMap<String, String>,
    pub project: Option<String>,
}

answers! {
    #[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
    pub struct IssueRef {
        pub project_id: String = "projectId",
        pub tracker: String,
        pub host: String,
        pub scope: String,
        pub key: String,
    }

    #[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
    pub struct LinkedIssue of "orchestration.subscribeShell.snapshot.threads.[].issues.[]" {
        pub reference: IssueRef => Answer::of,
        pub source: String,
        pub url: ShownName,
        pub display_key: ShownName = "displayKey",
        pub title: ShownName,
    }

    #[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
    pub struct IssueScope {
        pub project_id: String = "projectId",
        pub tracker: String,
        pub host: String,
        pub scope: String,
    }

    #[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
    pub struct IssueSummary {
        pub reference: IssueRef => Answer::of,
        pub project_title: ShownName = "projectTitle",
        pub display_key: ShownName = "displayKey",
        pub title: ShownText,
        pub url: ShownName,
        pub state: ShownName = "state.category",
        pub state_name: ShownName = "state.name",
        pub author: Option<ShownName> = "author.login",
        pub created: ShownName = "createdAt",
        pub updated: ShownName = "updatedAt",
        pub closed: Option<ShownName> = "closedAt",
        pub labels: Vec<ShownName> = "labels" => names,
        pub assignees: Vec<ShownName> = "assignees" => logins,
        pub comments: u32 = "commentCount",
    }

    #[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
    pub struct IssueTracker {
        pub tracker: String,
        pub host: String,
        pub projects: u32 = "projectCount",
        pub configured: bool = "configured" => unless_refused,
        pub detail: Option<ShownText>,
    }

    #[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
    pub struct IssueListing of "issues.list" {
        pub issues: Vec<IssueSummary> = "entries",
        pub problems: Vec<String> => problems_of,
        pub projects: Vec<(String, String)> => later,
        pub scopes: Vec<IssueScope>,
        pub trackers: Vec<IssueTracker>,
        pub next_cursors: BTreeMap<String, String> = "nextCursors",
        pub reason: Option<ReadProblem> => later,
    }

    #[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
    pub struct IssueComment {
        pub id: String,
        pub author: Option<ShownName> = "author.login",
        pub body: ShownLines,
        pub at: String = "createdAt",
        pub internal: bool,
        pub reactions: Vec<Reaction> = "reactions" => reactions_of,
    }

    #[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
    pub struct IssueThread of "issues.linkedThreads.threads.[]" {
        pub id: String,
        pub project_id: String = "projectId",
        pub title: ShownName,
        pub archived: bool = "archivedAt" => given,
        pub settled: bool,
    }

    #[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
    pub struct IssueEvent {
        pub id: String,
        pub kind: String,
        pub actor: Option<ShownName> = "actor.login",
        pub at: String = "createdAt",
        pub detail: Option<ShownName>,
        pub reference_url: Option<String> = "reference.url",
    }

    #[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
    pub struct IssueLinkedPullRequest {
        pub repository: ShownName,
        pub number: u64,
        pub title: ShownName,
        pub url: String,
        pub state: String,
        pub draft: bool = "isDraft",
        pub closes: bool = "closesIssue",
    }

    #[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
    pub struct IssueDetail of "issues.detail" {
        pub summary: IssueSummary => Answer::of,
        pub body: String,
        pub reactions: Option<Vec<Reaction>> = "reactions"
            => |reactions| reactions.is_array().then(|| reactions_of(reactions)),
        pub comments: Vec<IssueComment>,
        pub comments_cursor: Option<String> = "commentsCursor",
        pub comments_unavailable: bool = "commentsUnavailable",
        pub comment_audiences: bool = "commentAudiences",
        pub events: Vec<IssueEvent>,
        pub linked: Vec<IssueLinkedPullRequest> = "linkedPullRequests" => numbered,
        pub states: Vec<String> = "states" => names,
        pub can: IssueAbilities => IssueAbilities::of,
    }

    #[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
    pub struct IssueCandidates of "issues.candidates" {
        pub labels: Vec<String> = "labels" => names,
        pub assignees: Vec<(String, String)> = "assignees" => |people| {
            each(people).map(|person| (text(&person["id"]), text(&person["login"]))).collect()
        },
        pub truncated: bool,
    }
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

impl IssueAbilities {
    fn of(issue: &Value) -> Self {
        let (offered, viewer) = (&issue["capabilities"], &issue["viewerPermissions"]);
        let writable = issue["writable"] != false;
        let allowed = |field: &str| writable && offered[field] == true && viewer[field] != false;
        Self {
            comment: allowed("comment"),
            edit: allowed("edit"),
            labels: allowed("labels"),
            assignees: allowed("assignees"),
            set_state: writable
                && viewer["setState"] != false
                && each(&issue["states"]).count() > 1,
            react: writable && offered["reactions"] == true,
        }
    }
}

fn numbered(pulls: &Value) -> Vec<IssueLinkedPullRequest> {
    let mut pulls: Vec<IssueLinkedPullRequest> = Answer::of(pulls);
    pulls.retain(|pull| (1..=SAFE_INTEGER_MAX).contains(&pull.number));
    pulls
}

fn problems_of(listing: &Value) -> Vec<String> {
    let unconfigured = each(&listing["trackers"])
        .filter(|tracker| tracker["configured"] == false)
        .filter_map(|tracker| optional(&tracker["detail"]));
    each(&listing["errors"])
        .map(problem_of)
        .chain(unconfigured)
        .collect()
}

pub(crate) fn linked_to(thread: &Value) -> Vec<LinkedIssue> {
    super::pull_request::newest_first(&thread["issues"])
        .into_iter()
        .map(Answer::of)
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

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct IssueEdit {
    pub title: Option<String>,
    pub body: Option<String>,
    pub labels: Option<Vec<String>>,
    pub assignees: Option<Vec<String>>,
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
            Ok(shell) => listing.projects = project_names(shell),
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

    pub(crate) async fn on_issue(
        &self,
        reference: &IssueRef,
        tag: &str,
        fields: Value,
    ) -> Result<Value, String> {
        let payload = with(reference.payload(), fields);
        self.client.call(tag, payload).await
    }

    pub async fn issue(&self, reference: &IssueRef) -> Result<IssueDetail, String> {
        let read = self.on_issue(reference, "issues.detail", json!({})).await?;
        let mut issue = IssueDetail::of(&read);
        if !read["projectId"].is_string() {
            let known = &reference.project_id;
            issue.summary.reference.project_id.clone_from(known);
        }
        Ok(issue)
    }

    pub async fn issue_threads(&self, reference: &IssueRef) -> Result<Vec<IssueThread>, String> {
        let tag = "issues.linkedThreads";
        let found = self.client.call(tag, reference.link_fields()).await?;
        Ok(Answer::of(&found["threads"]))
    }

    pub async fn issue_candidates(
        &self,
        scope: &IssueScope,
        query: Option<&str>,
    ) -> Result<IssueCandidates, String> {
        let query = query.filter(|query| !query.is_empty());
        let payload = with(scope.payload(), json!({"query": query}));
        let found = self.client.call("issues.candidates", payload).await?;
        Ok(Answer::of(&found))
    }
}

fn project_names(shell: &Value) -> Vec<(String, String)> {
    live_projects(shell)
        .filter_map(|project| Some((optional(&project["id"])?, optional(&project["title"])?)))
        .collect()
}
