use std::cmp::Reverse;
use std::collections::HashMap;
use std::path::Path;

use serde_json::{Value, json};

use super::Thread;
use crate::host::shell_snapshot;
use crate::t3::Projection;

/// A repository the thread changed, with its Git state as T3's Repositories section shows it.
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

/// One of the project's scripts, as T3's project scripts list shows it.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ProjectScript {
    pub id: String,
    pub name: String,
    pub icon: String,
    /// The shell command T3 runs for the script.
    pub command: String,
}

/// A repository scope of the thread's projection, before its Git state is read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Scope {
    pub name: String,
    pub repository_path: String,
    pub cwd: String,
}

/// The repositories the thread changed, most recently changed first, without its own folder.
/// T3 orders them by name and path, then by the last change of each when there are several.
pub(crate) fn changed(projection: &Projection, folder: &str) -> Vec<Scope> {
    let mut listed: Vec<(&str, Scope)> = projection
        .scopes
        .iter()
        .filter_map(|scope| {
            let cwd = scope["cwd"].as_str()?.to_owned();
            let repository_path = scope["repositoryPath"].as_str()?.to_owned();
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
    listed.sort_by_key(|(_, scope)| (scope.name.to_lowercase(), scope.repository_path.clone()));
    if listed.len() >= 2 {
        let last = last_changes(projection);
        listed.sort_by_key(|(id, _)| Reverse(last.get(id).copied().unwrap_or(-1)));
    }
    listed
        .into_iter()
        .map(|(_, scope)| scope)
        .filter(|scope| scope.repository_path != folder)
        .collect()
}

/// Per scope, the ordinal of its latest checkpoint from a run.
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

/// T3's `resolveProjectScripts`: the project's own override, then the defaults, else the
/// project's scripts when it has any.
pub(crate) fn resolved(settings: &Value, project: &str, own: &Value) -> Value {
    let defaults = settings["defaultProjectScripts"].clone();
    if let Some(list @ Value::Array(_)) = settings["projectSettingsOverrides"]
        .get(project)
        .and_then(|entry| entry.get("defaultProjectScripts"))
    {
        return list.clone();
    }
    if settings["projectSettingsFolded"].as_bool() == Some(true) {
        return defaults;
    }
    match settings["projectScriptOverrides"].get(project) {
        Some(Value::Null) => defaults,
        Some(legacy @ Value::Array(_)) => legacy.clone(),
        _ if own.as_array().is_some_and(|scripts| !scripts.is_empty()) => own.clone(),
        _ => defaults,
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
    /// The repositories this thread changed, each with the Git state T3 shows for it.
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

    /// The scripts of this thread's project, as T3 resolves them. T3 runs them in its terminal.
    pub async fn project_scripts(&self) -> Result<Vec<ProjectScript>, String> {
        let shell = shell_snapshot(&self.client).await?;
        let project = shell["snapshot"]["threads"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|thread| thread["id"].as_str() == Some(self.id.as_str()))
            .and_then(|thread| thread["projectId"].as_str().map(str::to_owned))
            .ok_or("T3 has no project for this thread.")?;
        let own = shell["snapshot"]["projects"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|listed| listed["id"].as_str() == Some(project.as_str()))
            .map_or(Value::Null, |listed| listed["scripts"].clone());
        let config = self.client.call("server.getConfig", json!({})).await?;
        Ok(resolved(&config["settings"], &project, &own)
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(script)
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::script;
    use serde_json::json;

    #[test]
    fn a_project_script_keeps_the_command_t3_runs() {
        let parsed = script(&json!({
            "id": "dev",
            "name": "Dev server",
            "icon": "play",
            "command": "pnpm dev",
        }))
        .expect("a script with an id and a name");
        assert_eq!(parsed.command, "pnpm dev");
    }
}
