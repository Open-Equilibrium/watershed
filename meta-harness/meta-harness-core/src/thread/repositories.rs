use std::cmp::Reverse;
use std::collections::HashMap;
use std::path::Path;

use serde_json::{Value, json};

use super::Thread;
use crate::host::shell_snapshot;
use crate::t3::Projection;

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Repository {
    pub name: String,
    pub repository_path: String,
    pub cwd: String,
    pub branch: Option<String>,
    pub is_repository: bool,
    pub changed_files: u32,
    pub insertions: u32,
    pub deletions: u32,
    pub pull_request: Option<u64>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ProjectScript {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub command: String,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct TurnDiff {
    pub diff: String,
    #[serde(default)]
    pub repositories: Vec<RepositoryDiff>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct RepositoryDiff {
    pub name: String,
    pub repository_path: String,
    pub relative_path: String,
    pub diff: String,
}

pub(super) fn turn_diff(result: &Value) -> TurnDiff {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    TurnDiff {
        diff: text(&result["diff"]),
        repositories: result["repositories"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|repository| RepositoryDiff {
                name: text(&repository["name"]),
                repository_path: text(&repository["repositoryPath"]),
                relative_path: text(&repository["relativePath"]),
                diff: text(&repository["diff"]),
            })
            .collect(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Scope {
    pub name: String,
    pub repository_path: String,
    pub cwd: String,
}

pub(crate) fn changed(projection: &Projection, folder: &str) -> Vec<Scope> {
    let last = last_changes(projection);
    let mut listed: Vec<(&str, Scope)> = projection
        .scopes
        .iter()
        .filter_map(|scope| {
            let cwd = scope["cwd"].as_str()?.to_owned();
            let repository_path = scope["repositoryPath"].as_str()?.to_owned();
            if repository_path == folder {
                return None;
            }
            let name = scope["label"].as_str().map_or_else(
                || {
                    Path::new(&cwd)
                        .file_name()
                        .map_or_else(|| cwd.clone(), |name| name.to_string_lossy().into_owned())
                },
                str::to_owned,
            );
            Some((
                scope["id"].as_str()?,
                Scope {
                    name,
                    repository_path,
                    cwd,
                },
            ))
        })
        .collect();
    listed.sort_by_cached_key(|(id, scope)| {
        (
            Reverse(last.get(id).copied().unwrap_or(-1)),
            scope.name.to_lowercase(),
            scope.repository_path.clone(),
        )
    });
    listed.into_iter().map(|(_, scope)| scope).collect()
}

fn last_changes(projection: &Projection) -> HashMap<&str, i64> {
    let mut last = HashMap::new();
    for checkpoint in projection
        .checkpoints
        .iter()
        .filter(|checkpoint| !checkpoint["runId"].is_null())
    {
        if let (Some(id), Some(ordinal)) = (
            checkpoint["scopeId"].as_str(),
            checkpoint["ordinalWithinScope"].as_i64(),
        ) {
            let latest = last.entry(id).or_insert(-1);
            *latest = (*latest).max(ordinal);
        }
    }
    last
}

pub(crate) fn resolved(settings: &Value, project: &str, own: &Value) -> Value {
    let defaults = &settings["defaultProjectScripts"];
    if let Some(list @ Value::Array(_)) = settings["projectSettingsOverrides"]
        .get(project)
        .and_then(|entry| entry.get("defaultProjectScripts"))
    {
        return list.clone();
    }
    if settings["projectSettingsFolded"].as_bool() == Some(true) {
        return defaults.clone();
    }
    match settings["projectScriptOverrides"].get(project) {
        Some(Value::Null) => defaults.clone(),
        Some(legacy @ Value::Array(_)) => legacy.clone(),
        _ if own.as_array().is_some_and(|scripts| !scripts.is_empty()) => own.clone(),
        _ => defaults.clone(),
    }
}

fn script(value: &Value) -> Option<ProjectScript> {
    Some(ProjectScript {
        id: value["id"].as_str()?.to_owned(),
        name: value["name"].as_str()?.to_owned(),
        icon: value["icon"].as_str().unwrap_or("play").to_owned(),
        command: value["command"].as_str().unwrap_or_default().to_owned(),
    })
}

impl Thread {
    pub fn repository_git(&self, repository: &str) -> Result<crate::Git, String> {
        let folder = self.folder();
        changed(&self.state().projection, &folder)
            .into_iter()
            .find(|scope| scope.repository_path == repository)
            .map(|scope| crate::Git::new(self.client.clone(), scope.cwd, None))
            .ok_or_else(|| "This thread has not changed that repository.".to_owned())
    }

    pub async fn repositories(&self) -> Result<Vec<Repository>, String> {
        let folder = self.folder();
        let scopes = changed(&self.state().projection, &folder);
        let mut rows = Vec::with_capacity(scopes.len());
        for scope in scopes {
            let status = crate::Git::new(self.client.clone(), scope.cwd.clone(), None)
                .status()
                .await?;
            rows.push(Repository {
                name: scope.name,
                repository_path: scope.repository_path,
                cwd: scope.cwd,
                branch: status.branch,
                is_repository: status.repository,
                changed_files: u32::try_from(status.changes.len()).unwrap_or(u32::MAX),
                insertions: status.working_tree_lines.added,
                deletions: status.working_tree_lines.removed,
                pull_request: status.pull_request.map(|pr| pr.number),
            });
        }
        Ok(rows)
    }

    pub async fn project_scripts(&self) -> Result<Vec<ProjectScript>, String> {
        let shell = shell_snapshot(&self.client).await?;
        let project = shell["snapshot"]["threads"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|thread| thread["id"].as_str() == Some(self.id.as_str()))
            .and_then(|thread| thread["projectId"].as_str())
            .ok_or("T3 has no project for this thread.")?;
        let own = shell["snapshot"]["projects"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|listed| listed["id"].as_str() == Some(project))
            .map_or(&Value::Null, |listed| &listed["scripts"]);
        let config = self.client.call("server.getConfig", json!({})).await?;
        Ok(resolved(&config["settings"], project, own)
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(script)
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::resolved;
    use serde_json::json;

    #[test]
    fn a_projects_scripts_follow_the_overrides_t3_applies_in_order() {
        let own = json!([{"id": "own"}]);
        let defaults = json!([{"id": "default"}]);
        let chosen = json!([{"id": "chosen"}]);
        let overridden = json!({
            "defaultProjectScripts": defaults.clone(),
            "projectSettingsOverrides": {"p": {"defaultProjectScripts": chosen.clone()}},
        });
        assert_eq!(resolved(&overridden, "p", &own), chosen);
        let folded = json!({
            "defaultProjectScripts": defaults.clone(),
            "projectSettingsFolded": true,
        });
        assert_eq!(resolved(&folded, "p", &own), defaults);
        let cleared = json!({
            "defaultProjectScripts": defaults.clone(),
            "projectScriptOverrides": {"p": null},
        });
        assert_eq!(resolved(&cleared, "p", &own), defaults);
        let legacy = json!({
            "defaultProjectScripts": defaults.clone(),
            "projectScriptOverrides": {"p": [{"id": "legacy"}]},
        });
        assert_eq!(resolved(&legacy, "p", &own), json!([{"id": "legacy"}]));
        let plain = json!({"defaultProjectScripts": defaults.clone()});
        assert_eq!(resolved(&plain, "p", &own), own);
        assert_eq!(resolved(&plain, "p", &json!([])), defaults);
    }
}
