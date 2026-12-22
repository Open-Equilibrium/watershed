use std::collections::{BTreeMap, HashMap};

use serde_json::{Value, json};

use crate::git::project::{project_at, projects_of};
use crate::git::read::{
    cursors, failure_of, filled, list, names, number, optional, problem_of, searched, text, with,
};
use crate::git::{Git, LineCount, ReadProblem};
use crate::host::{each, shell_snapshot};

const PROJECT_IDS_PER_LIST: usize = 100;
const PULL_REQUEST_LIST_LIMIT: usize = 50;
const SIZES_PER_CALL: usize = 500;

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct PullRequestQuery {
    pub state: String,
    pub involvement: String,
    pub draft: Option<String>,
    pub review: Option<String>,
    pub checks: Option<String>,
    pub query: Option<String>,
    #[serde(default)]
    pub projects: Vec<String>,
    #[serde(default)]
    pub cursors: BTreeMap<String, String>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct PullRequestSummary {
    pub number: u64,
    pub title: String,
    pub url: String,
    pub state: String,
    pub draft: bool,
    pub base: String,
    pub head: String,
    pub author: Option<String>,
    pub updated: String,
    pub checks_state: Option<String>,
    pub review_decision: Option<String>,
    #[serde(default)]
    pub project: Option<String>,
    pub repository: String,
    pub created: String,
    pub labels: Vec<String>,
    pub review_requested: bool,
    #[serde(default)]
    pub conflicting: bool,
    #[serde(default)]
    pub authored: bool,
    #[serde(default)]
    pub lines: Option<LineCount>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct PullRequestAt {
    pub project: String,
    pub repository: String,
    pub number: u64,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct PullRequestListing {
    pub pull_requests: Vec<PullRequestSummary>,
    pub problems: Vec<String>,
    pub next_cursors: BTreeMap<String, String>,
    pub reason: Option<ReadProblem>,
}

impl PullRequestQuery {
    fn payload(&self) -> Value {
        let filters = json!({"draft": self.draft, "review": self.review, "checks": self.checks});
        json!({
            "state": self.state,
            "involvement": self.involvement,
            "limit": PULL_REQUEST_LIST_LIMIT,
            "filters": with(json!({}), filters),
            "query": searched(self.query.as_deref()),
            "cursors": (!self.cursors.is_empty()).then_some(&self.cursors),
        })
    }
}

impl PullRequestSummary {
    pub(super) fn of(entry: &Value, viewers: &Value, shell: &Value) -> Self {
        let project =
            projects_of(shell).find(|p| p["id"] == entry["projectId"] && p["deletedAt"].is_null());
        let author = optional(&entry["author"]["login"]);
        let host = text(&entry["host"]);
        let viewer = optional(&entry["viewer"]).or_else(|| optional(&viewers[host.as_str()]));
        Self {
            number: number(&entry["number"]),
            title: text(&entry["title"]),
            url: text(&entry["url"]),
            state: text(&entry["state"]),
            draft: entry["isDraft"] == true,
            base: text(&entry["baseBranch"]),
            head: text(&entry["headBranch"]),
            authored: author.is_some()
                && author.as_deref().map(str::to_lowercase)
                    == viewer.as_deref().map(str::to_lowercase),
            author,
            updated: text(&entry["updatedAt"]),
            checks_state: optional(&entry["checksState"]),
            review_decision: optional(&entry["reviewDecision"]),
            project: project.and_then(|p| optional(&p["workspaceRoot"])),
            repository: text(&entry["repository"]),
            created: text(&entry["createdAt"]),
            labels: names(&entry["labels"], "name"),
            review_requested: entry["viewerReviewRequested"] == true,
            conflicting: entry["state"] == "open" && entry["mergeability"] == "conflicting",
            lines: measured(entry),
        }
    }
}

fn measured(entry: &Value) -> Option<LineCount> {
    Some(LineCount::of(entry, "additions", "deletions"))
        .filter(|lines| lines.added > 0 || lines.removed > 0)
}

impl PullRequestListing {
    fn add(&mut self, answer: Result<Value, String>, shell: &Value) -> Result<(), String> {
        let (result, unavailable) = match answer {
            Ok(result) => (result, Value::Null),
            Err(error) => {
                let mut failure = failure_of(&error);
                if failure["_tag"] != "PullRequestUnavailableError"
                    || !failure["listResult"].is_object()
                {
                    return Err(error);
                }
                (failure["listResult"].take(), failure)
            }
        };
        self.pull_requests.extend(list(&result["entries"], |entry| {
            PullRequestSummary::of(entry, &result["viewers"], shell)
        }));
        self.next_cursors.extend(cursors(&result["nextCursors"]));
        let failed = Some(&unavailable).filter(|failure| failure.is_object());
        let first = failed.into_iter().chain(each(&result["errors"])).next();
        let reason = first.map(|failure| ReadProblem::of(&failure["reason"]));
        self.reason = self.reason.or(reason);
        if let Some(requirement) = filled(&unavailable["requirement"])
            && !self.problems.contains(&requirement)
        {
            self.problems.push(requirement);
        }
        self.problems.extend(list(&result["errors"], problem_of));
        Ok(())
    }
}

impl Git {
    pub async fn pull_requests(
        &self,
        query: &PullRequestQuery,
    ) -> Result<PullRequestListing, String> {
        let shell = shell_snapshot(&self.client).await?;
        self.pull_requests_in(&shell, query).await
    }

    pub(in crate::git) async fn pull_requests_in(
        &self,
        shell: &Value,
        query: &PullRequestQuery,
    ) -> Result<PullRequestListing, String> {
        let scopes = if query.projects.is_empty() {
            vec![json!({"projectId": self.pull_request_project(shell)?.0})]
        } else {
            let mut ids: Vec<&Value> = Vec::new();
            for project in query
                .projects
                .iter()
                .filter_map(|root| project_at(shell, root))
            {
                if !ids.contains(&&project["id"]) {
                    ids.push(&project["id"]);
                }
            }
            ids.chunks(PROJECT_IDS_PER_LIST)
                .map(|batch| json!({"projectIds": batch}))
                .collect()
        };
        let batched = scopes.len() > 1;
        let mut listing = PullRequestListing::default();
        for scope in scopes {
            let payload = with(scope, query.payload());
            let answer = self.client.call("pullRequests.list", payload).await;
            listing.add(answer, shell)?;
        }
        if batched {
            listing
                .pull_requests
                .sort_by(|a, b| b.updated.cmp(&a.updated));
        }
        Ok(listing)
    }

    pub async fn pull_request_sizes(
        &self,
        pulls: &[PullRequestAt],
    ) -> Result<Vec<Option<LineCount>>, String> {
        let shell = shell_snapshot(&self.client).await?;
        let ids: Vec<&Value> = pulls
            .iter()
            .map(|pull| project_at(&shell, &pull.project).map_or(&Value::Null, |p| &p["id"]))
            .collect();
        let refs: Vec<Value> = pulls
            .iter()
            .zip(&ids)
            .filter(|(_, id)| !id.is_null())
            .map(|(pull, id)| {
                json!({"projectId": id, "repository": pull.repository, "number": pull.number})
            })
            .collect();
        let mut stats = Vec::new();
        for batch in refs.chunks(SIZES_PER_CALL) {
            let payload = json!({"refs": batch});
            let mut answer = self.client.call("pullRequests.listStats", payload).await?;
            if let Value::Array(read) = answer["stats"].take() {
                stats.extend(read);
            }
        }
        let read: HashMap<_, _> = stats
            .iter()
            .map(|stat| {
                let key = (
                    stat["projectId"].as_str(),
                    stat["repository"].as_str(),
                    stat["number"].as_u64(),
                );
                (key, LineCount::of(stat, "additions", "deletions"))
            })
            .collect();
        let size = |(pull, id): (&PullRequestAt, &&Value)| {
            let project = Some(id.as_str()?);
            read.get(&(project, Some(pull.repository.as_str()), Some(pull.number)))
                .cloned()
        };
        Ok(pulls.iter().zip(&ids).map(size).collect())
    }
}
