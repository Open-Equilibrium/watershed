use std::collections::BTreeMap;
use std::path::PathBuf;

use serde_json::{Value, json};

use super::read::{searched, with};
use super::{Git, PullRequestQuery, PullRequestSummary, ReadProblem};
use crate::t3::answer::{Answer, answers, text};

const BRANCH_PULL_REQUEST_PAGES: usize = 10;

answers! {
    #[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
    pub struct Ref {
        pub name: String,
        pub remote: Option<String>
            => |found| (found["isRemote"] == true).then(|| text(&found["remoteName"])),
        pub current: bool,
        pub default: bool = "isDefault",
        pub worktree: Option<PathBuf> = "worktreePath",
        pub upstream: Option<String> = "upstreamRef",
    }

    #[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
    pub struct Refs of "vcs.listRefs" {
        pub refs: Vec<Ref>,
        pub next: Option<u64> = "nextCursor",
        pub total: u64 = "totalCount",
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct RemoteBranch {
    pub name: String,
    pub remote: String,
    pub default: bool,
    pub pull_request: Option<PullRequestSummary>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct RemoteBranches {
    pub branches: Vec<RemoteBranch>,
    pub next: Option<u64>,
    pub total: u64,
    pub problems: Vec<String>,
    pub reason: Option<ReadProblem>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct BranchPullRequests {
    pub pull_requests: Vec<PullRequestSummary>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ambiguous: Vec<PullRequestSummary>,
    pub problems: Vec<String>,
    pub reason: Option<ReadProblem>,
}

impl BranchPullRequests {
    pub(crate) fn ambiguous_on(&self, names: &[String]) -> Vec<PullRequestSummary> {
        self.ambiguous
            .iter()
            .filter(|pull| names.iter().any(|name| pull.head == **name))
            .cloned()
            .collect()
    }

    pub fn attach(&self, page: &mut RemoteBranches) {
        for branch in &mut page.branches {
            let mut pulls = self.pull_requests.iter();
            branch.pull_request = pulls.find(|pull| pull.head == *branch.name).cloned();
        }
        page.problems.clone_from(&self.problems);
        page.reason = self.reason;
    }
}

impl Git {
    pub async fn refs(&self, query: &str, cursor: u64, limit: u64) -> Result<Refs, String> {
        self.list_refs(query, cursor, limit, json!({})).await
    }

    pub async fn remote_branch_page(
        &self,
        query: &str,
        cursor: u64,
        limit: u64,
    ) -> Result<RemoteBranches, String> {
        let shell = crate::host::shell_snapshot(&self.client).await?;
        let project = self.project_in(&shell)?.unwrap_or(&Value::Null);
        let wanted = project["repositoryIdentity"]["locator"]["remoteName"].as_str();
        let remote = json!({"refKind": "remote", "includeMatchingRemoteRefs": true});
        let page = self.list_refs(query, cursor, limit, remote).await?;
        let branch = |found: Ref| {
            let remote = found
                .remote
                .filter(|remote| wanted.is_none_or(|w| w == remote))?;
            let name = found.name.strip_prefix(&format!("{remote}/"));
            Some(RemoteBranch {
                name: name.unwrap_or(&found.name).to_owned(),
                remote,
                default: found.default,
                pull_request: None,
            })
        };
        Ok(RemoteBranches {
            branches: page.refs.into_iter().filter_map(branch).collect(),
            next: page.next,
            total: page.total,
            problems: Vec::new(),
            reason: None,
        })
    }

    pub async fn branch_pull_requests(&self) -> Result<BranchPullRequests, String> {
        let shell = crate::host::shell_snapshot(&self.client).await?;
        let mut read = BranchPullRequests::default();
        let mut candidates = Vec::new();
        let mut query = PullRequestQuery {
            state: "all".to_owned(),
            involvement: "all".to_owned(),
            ..PullRequestQuery::default()
        };
        for page in 0..BRANCH_PULL_REQUEST_PAGES {
            let listed = match self.pull_requests_in(&shell, &query).await {
                Ok(listed) => listed,
                Err(error) => {
                    if page == 0 {
                        read.problems.push(error);
                    }
                    break;
                }
            };
            candidates.extend(listed.pull_requests);
            if !listed.problems.is_empty() || listed.reason.is_some() {
                if page == 0 {
                    read.problems = listed.problems;
                    read.reason = listed.reason;
                }
                break;
            }
            query.cursors = listed.next_cursors;
            if query.cursors.is_empty() {
                break;
            }
        }
        if candidates.is_empty() {
            return Ok(read);
        }
        let (_, repository) = self.pull_request_project(&shell)?;
        let mut branches = BTreeMap::<_, Vec<_>>::new();
        for pull in candidates {
            if pull.repository.eq_ignore_ascii_case(&repository) {
                branches.entry(pull.head.clone()).or_default().push(pull);
            }
        }
        let project = self.project_in(&shell)?.unwrap_or(&Value::Null);
        let provider = &project["repositoryIdentity"]["provider"];
        for mut pulls in branches.into_values() {
            if pulls.len() == 1 {
                read.pull_requests.extend(pulls);
            } else if provider == "github" {
                pulls.sort_by_key(|pull| pull.state != "open");
                read.ambiguous.extend(pulls);
            }
        }
        Ok(read)
    }

    async fn list_refs(
        &self,
        query: &str,
        cursor: u64,
        limit: u64,
        kind: Value,
    ) -> Result<Refs, String> {
        let page = json!({"cursor": cursor, "limit": limit, "query": searched(Some(query))});
        let result = self.call("vcs.listRefs", with(page, kind)).await?;
        Ok(Refs::of(&result))
    }

    pub async fn pull(&self) -> Result<(String, String), String> {
        let result = self.call("vcs.pull", json!({})).await?;
        let branch = text(&result["refName"]);
        let (title, detail) = if result["status"] == "pulled" {
            let from = result["upstreamRef"].as_str().unwrap_or("its upstream");
            ("Pulled", format!("Updated {branch} from {from}"))
        } else {
            let detail = format!("{branch} is already synchronized.");
            ("Already up to date", detail)
        };
        Ok((title.to_owned(), detail))
    }
}
