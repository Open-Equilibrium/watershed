use serde_json::Value;

use super::Git;
use crate::t3::answer::optional;
use crate::t3::projects::{project_at, project_of_thread};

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
            Some(thread) => project_of_thread(shell, thread),
        };
        let now = project.map(|p| &p["repositoryIdentity"]["locator"]["remoteUrl"]);
        match &self.remote {
            Some(listed) if now.is_none_or(|now| now != listed) => Err(MOVED.to_owned()),
            _ => Ok(project),
        }
    }
}
