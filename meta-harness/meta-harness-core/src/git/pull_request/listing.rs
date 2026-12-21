use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::git::project::{project_at, projects_of};
use crate::git::read::{
    cursors, failure_of, filled, list, names, number, optional, problem_of, searched, text, with,
};
use crate::git::{Git, ReadProblem};
use crate::host::{each, shell_snapshot};

const PROJECT_IDS_PER_LIST: usize = 100;
const PULL_REQUEST_LIST_LIMIT: usize = 50;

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
    fn of(entry: &Value, shell: &Value) -> Self {
        let project =
            projects_of(shell).find(|p| p["id"] == entry["projectId"] && p["deletedAt"].is_null());
        Self {
            number: number(&entry["number"]),
            title: text(&entry["title"]),
            url: text(&entry["url"]),
            state: text(&entry["state"]),
            draft: entry["isDraft"] == true,
            base: text(&entry["baseBranch"]),
            head: text(&entry["headBranch"]),
            author: optional(&entry["author"]["login"]),
            updated: text(&entry["updatedAt"]),
            checks_state: optional(&entry["checksState"]),
            review_decision: optional(&entry["reviewDecision"]),
            project: project.and_then(|p| optional(&p["workspaceRoot"])),
            repository: text(&entry["repository"]),
            created: text(&entry["createdAt"]),
            labels: names(&entry["labels"], "name"),
            review_requested: entry["viewerReviewRequested"] == true,
        }
    }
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
            PullRequestSummary::of(entry, shell)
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
            let pulls = &mut listing.pull_requests;
            pulls.sort_by(|a, b| b.updated.cmp(&a.updated));
            pulls.truncate(PULL_REQUEST_LIST_LIMIT);
        }
        Ok(listing)
    }
}
