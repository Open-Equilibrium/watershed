use std::path::PathBuf;

use serde_json::{Value, json};

use super::read::{list, number, optional, searched, text, with};
use super::{Git, PullRequestQuery, PullRequestSummary, ReadProblem};

const BRANCH_PULL_REQUEST_PAGES: usize = 10;

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Ref {
    pub name: String,
    pub remote: Option<String>,
    pub current: bool,
    pub default: bool,
    pub worktree: Option<PathBuf>,
    pub upstream: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Refs {
    pub refs: Vec<Ref>,
    pub next: Option<u64>,
    pub total: u64,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct RemoteBranch {
    pub name: String,
    pub remote: String,
    pub default: bool,
    #[serde(default)]
    pub pull_request: Option<PullRequestSummary>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct RemoteBranches {
    pub branches: Vec<RemoteBranch>,
    pub next: Option<u64>,
    pub total: u64,
    #[serde(default)]
    pub problems: Vec<String>,
    #[serde(default)]
    pub reason: Option<ReadProblem>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct BranchPullRequests {
    pub pull_requests: Vec<PullRequestSummary>,
    pub problems: Vec<String>,
    pub reason: Option<ReadProblem>,
}

impl BranchPullRequests {
    pub fn attach(&self, page: &mut RemoteBranches) {
        for branch in &mut page.branches {
            let mut pulls = self.pull_requests.iter();
            branch.pull_request = pulls.find(|pull| pull.head == branch.name).cloned();
        }
        page.problems.clone_from(&self.problems);
        page.reason = self.reason;
    }

    fn keep(&mut self, pull: PullRequestSummary) {
        match self.pull_requests.iter_mut().find(|p| p.head == pull.head) {
            None => self.pull_requests.push(pull),
            Some(known) if pull.state == "open" && known.state != "open" => *known = pull,
            Some(_) => {}
        }
    }
}

impl Git {
    pub async fn refs(&self, query: &str, cursor: u64, limit: u64) -> Result<Refs, String> {
        self.list_refs(query, cursor, limit, json!({})).await
    }

    pub async fn remote_branches(
        &self,
        query: &str,
        cursor: u64,
        limit: u64,
    ) -> Result<RemoteBranches, String> {
        let shell = crate::host::shell_snapshot(&self.client).await?;
        let project = self.project_in(&shell).unwrap_or(&Value::Null);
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
        let mut query = PullRequestQuery {
            state: "all".to_owned(),
            involvement: "all".to_owned(),
            ..PullRequestQuery::default()
        };
        for _ in 0..BRANCH_PULL_REQUEST_PAGES {
            let listed = match self.pull_requests_in(&shell, &query).await {
                Ok(listed) => listed,
                Err(error) => {
                    read.problems.push(error);
                    break;
                }
            };
            for pull in listed.pull_requests {
                read.keep(pull);
            }
            for problem in listed.problems {
                if !read.problems.contains(&problem) {
                    read.problems.push(problem);
                }
            }
            read.reason = read.reason.or(listed.reason);
            query.cursors = listed.next_cursors;
            if query.cursors.is_empty() {
                break;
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
        Ok(Refs {
            refs: list(&result["refs"], |r| Ref {
                name: text(&r["name"]),
                remote: (r["isRemote"] == true).then(|| text(&r["remoteName"])),
                current: r["current"] == true,
                default: r["isDefault"] == true,
                worktree: r["worktreePath"].as_str().map(PathBuf::from),
                upstream: optional(&r["upstreamRef"]),
            }),
            next: result["nextCursor"].as_u64(),
            total: number(&result["totalCount"]),
        })
    }

    pub async fn switch(&self, name: &str) -> Result<(), String> {
        let fields = json!({"refName": name});
        self.call("vcs.switchRef", fields).await.map(drop)
    }

    pub async fn create_branch(&self, name: &str) -> Result<(), String> {
        let fields = json!({"refName": name, "switchRef": true});
        self.call("vcs.createRef", fields).await.map(drop)
    }

    pub async fn init(&self) -> Result<(), String> {
        self.call("vcs.init", json!({"kind": "git"}))
            .await
            .map(drop)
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

    pub async fn publish(
        &self,
        provider: &str,
        repository: &str,
        public: bool,
    ) -> Result<(), String> {
        let visibility = if public { "public" } else { "private" };
        let fields =
            json!({"provider": provider, "repository": repository, "visibility": visibility});
        let tag = "sourceControl.publishRepository";
        self.call(tag, fields).await.map(drop)
    }
}
