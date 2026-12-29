use serde_json::Value;

use super::Git;
use super::read::optional;
use crate::host::each;

pub(super) fn projects_of(shell: &Value) -> impl Iterator<Item = &Value> {
    each(&shell["snapshot"]["projects"])
}

pub(super) fn project_at<'a>(shell: &'a Value, root: &str) -> Option<&'a Value> {
    projects_of(shell).find(|p| p["workspaceRoot"] == root && p["deletedAt"].is_null())
}

pub(super) fn repository_of(project: &Value) -> Option<String> {
    let identity = &project["repositoryIdentity"];
    optional(&identity["displayName"]).or_else(|| {
        let (owner, name) = (identity["owner"].as_str()?, identity["name"].as_str()?);
        Some(format!("{owner}/{name}"))
    })
}

pub(super) fn github_repository_of(project: &Value) -> Option<String> {
    project["repositoryIdentity"]["canonicalKey"]
        .as_str()
        .filter(|key| key.starts_with("github.com/"))
        .and_then(|_| repository_of(project))
}

const MOVED: &str = "The Git remote of this project changed since the list was read. Refresh the list and try again.";

impl Git {
    pub(super) fn project_in<'a>(&self, shell: &'a Value) -> Result<Option<&'a Value>, String> {
        let project = match &self.thread {
            None => project_at(shell, &self.cwd),
            Some(thread) => each(&shell["snapshot"]["threads"])
                .find(|t| t["id"] == thread.as_str())
                .and_then(|t| projects_of(shell).find(|p| p["id"] == t["projectId"])),
        };
        let now = project.map(|p| &p["repositoryIdentity"]["locator"]["remoteUrl"]);
        match &self.remote {
            Some(listed) if now.is_none_or(|now| now != listed) => Err(MOVED.to_owned()),
            _ => Ok(project),
        }
    }
}
