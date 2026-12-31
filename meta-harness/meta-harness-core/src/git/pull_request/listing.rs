use crate::shown::ShownName;
use std::collections::{BTreeMap, HashMap};

use serde_json::{Value, json};

use super::is_conflicting;
use crate::git::read::{failure_of, problem_of, searched, with};
use crate::git::{Git, LineCount, ReadProblem};
use crate::host::shell_snapshot;
use crate::t3::answer::{Answer, answers, each, filled, later, names, optional};
use crate::t3::projects::{live_projects, project_at};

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
    pub projects: Vec<String>,
    pub cursors: BTreeMap<String, String>,
}

answers! {
    #[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
    pub struct PullRequestSummary of "pullRequests.list.entries.[]" {
        pub number: u64,
        pub title: ShownName,
        pub url: String,
        pub state: String,
        pub draft: bool = "isDraft",
        pub base: ShownName = "baseBranch",
        pub head: ShownName = "headBranch",
        pub author: Option<ShownName> = "author.login",
        pub updated: String = "updatedAt",
        pub checks_state: Option<String> = "checksState",
        pub review_decision: Option<String> = "reviewDecision",
        pub project: Option<String> => later,
        pub repository: ShownName,
        pub created: String = "createdAt",
        pub labels: Vec<ShownName> = "labels" => names,
        pub review_requested: bool = "viewerReviewRequested",
        pub conflicting: bool => is_conflicting,
        pub authored: bool => later,
        pub lines: Option<LineCount> => measured,
    }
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
    pub(super) fn listed(entry: &Value, viewers: &Value, shell: &Value) -> Self {
        let mut pull = Self::of(entry);
        let viewer = entry["viewer"].as_str();
        let viewer =
            viewer.or_else(|| viewers[entry["host"].as_str().unwrap_or_default()].as_str());
        let lowercase = |login: &str| login.to_lowercase();
        pull.authored =
            pull.author.is_some() && pull.author.as_deref().map(lowercase) == viewer.map(lowercase);
        pull.project = live_projects(shell)
            .find(|project| project["id"] == entry["projectId"])
            .and_then(|project| optional(&project["workspaceRoot"]));
        pull
    }
}

fn measured(entry: &Value) -> Option<LineCount> {
    Some(LineCount::counted(entry, "additions", "deletions"))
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
        self.pull_requests.extend(
            each(&result["entries"])
                .map(|entry| PullRequestSummary::listed(entry, &result["viewers"], shell)),
        );
        self.next_cursors
            .extend(BTreeMap::of(&result["nextCursors"]));
        let failed = Some(&unavailable).filter(|failure| failure.is_object());
        let first = failed.into_iter().chain(each(&result["errors"])).next();
        let reason = first.map(|failure| ReadProblem::of(&failure["reason"]));
        self.reason = self.reason.or(reason);
        if let Some(requirement) = filled(&unavailable["requirement"])
            && !self.problems.contains(&requirement)
        {
            self.problems.push(requirement);
        }
        self.problems
            .extend(each(&result["errors"]).map(problem_of));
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
                (key, LineCount::counted(stat, "additions", "deletions"))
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
