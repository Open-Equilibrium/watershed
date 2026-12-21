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

impl Git {
    pub(super) fn project_in<'a>(&self, shell: &'a Value) -> Option<&'a Value> {
        let Some(thread) = &self.thread else {
            return project_at(shell, &self.cwd);
        };
        let thread = each(&shell["snapshot"]["threads"]).find(|t| t["id"] == thread.as_str())?;
        projects_of(shell).find(|p| p["id"] == thread["projectId"])
    }
}
