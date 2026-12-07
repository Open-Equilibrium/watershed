//! A project's own T3 settings that Liquid's Projects page shows: its actions (T3's project
//! scripts), automatic pull, and the `t3.json` its checkout declares (ADR-0350).

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::Host;
use crate::thread::repositories::resolved;

/// T3's `MAX_SCRIPT_ID_LENGTH`.
const MAX_SCRIPT_ID_LENGTH: usize = 24;
/// T3's `ProjectScriptIcon` values.
const ICONS: [&str; 6] = ["play", "test", "lint", "configure", "build", "debug"];

/// One of a project's actions, as T3 saves it. An empty `id` is a new action; T3 names its id
/// from its name when it is saved.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct ProjectScriptConfig {
    pub id: String,
    pub name: String,
    pub command: String,
    pub icon: String,
    pub run_on_worktree_create: bool,
    /// The agent waits for the action to finish (T3's `async: false`).
    pub wait_for_setup: bool,
    pub run_on_settle: bool,
    pub stop_on_settle: bool,
    pub preview_url: Option<String>,
    pub auto_open_preview: bool,
}

/// Whether a checkout's `t3.json` is there and readable.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ProjectFileStatus {
    Missing,
    Invalid,
    Valid,
}

/// The actions a checkout's `t3.json` declares, which T3 imports on request.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ProjectFile {
    pub status: ProjectFileStatus,
    pub scripts: Vec<ProjectScriptConfig>,
}

/// A project's settings as T3 resolves them for it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ProjectSettings {
    pub scripts: Vec<ProjectScriptConfig>,
    pub auto_pull: bool,
    pub file: ProjectFile,
}

/// The project settings to change; a field left `None` keeps T3's value.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectSettingsPatch {
    pub scripts: Option<Vec<ProjectScriptConfig>>,
    pub auto_pull: Option<bool>,
}

impl ProjectScriptConfig {
    /// T3's `ProjectScript` JSON; a missing `id` reads as a new action.
    fn from_t3(value: &Value) -> Option<Self> {
        let run_on_worktree_create = value["runOnWorktreeCreate"].as_bool().unwrap_or(false);
        Some(Self {
            id: value["id"].as_str().unwrap_or_default().to_owned(),
            name: value["name"].as_str().filter(|s| !s.is_empty())?.to_owned(),
            command: value["command"]
                .as_str()
                .filter(|s| !s.is_empty())?
                .to_owned(),
            icon: value["icon"].as_str().unwrap_or("play").to_owned(),
            run_on_worktree_create,
            wait_for_setup: run_on_worktree_create && value["async"] == false,
            run_on_settle: value["runOnSettle"].as_bool().unwrap_or(false),
            stop_on_settle: value["stopOnSettle"].as_bool().unwrap_or(false),
            preview_url: value["previewUrl"]
                .as_str()
                .filter(|url| !url.is_empty())
                .map(str::to_owned),
            auto_open_preview: value["autoOpenPreview"].as_bool().unwrap_or(false),
        })
    }

    /// T3's `buildProjectScript`: the keys T3 writes, and only those a setting is on for.
    fn to_t3(&self) -> Value {
        let mut script = Map::new();
        script.insert("id".to_owned(), json!(self.id));
        script.insert("name".to_owned(), json!(self.name));
        script.insert("command".to_owned(), json!(self.command));
        script.insert("icon".to_owned(), json!(self.icon));
        script.insert(
            "runOnWorktreeCreate".to_owned(),
            json!(self.run_on_worktree_create),
        );
        if self.run_on_worktree_create && self.wait_for_setup {
            script.insert("async".to_owned(), json!(false));
        }
        if self.run_on_settle {
            script.insert("runOnSettle".to_owned(), json!(true));
        }
        if self.stop_on_settle {
            script.insert("stopOnSettle".to_owned(), json!(true));
        }
        if let Some(url) = &self.preview_url {
            script.insert("previewUrl".to_owned(), json!(url));
            script.insert("autoOpenPreview".to_owned(), json!(self.auto_open_preview));
        }
        Value::Object(script)
    }
}

/// T3's `t3.json` as the import reads it: a file whose actions are all valid, or it is invalid.
fn parse_file(contents: Option<&str>) -> ProjectFile {
    let Some(contents) = contents else {
        return ProjectFile {
            status: ProjectFileStatus::Missing,
            scripts: Vec::new(),
        };
    };
    let invalid = ProjectFile {
        status: ProjectFileStatus::Invalid,
        scripts: Vec::new(),
    };
    let Ok(file) = serde_json::from_str::<Value>(contents) else {
        return invalid;
    };
    let mut scripts = Vec::new();
    for script in file["scripts"].as_array().into_iter().flatten() {
        let icon_ok = script["icon"]
            .as_str()
            .is_none_or(|icon| ICONS.contains(&icon));
        match ProjectScriptConfig::from_t3(script) {
            Some(parsed) if icon_ok => scripts.push(parsed),
            _ => return invalid,
        }
    }
    ProjectFile {
        status: ProjectFileStatus::Valid,
        scripts,
    }
}

/// T3's `normalizeScriptId`, then the first of `name-2`, `name-3`… that no action uses.
fn next_script_id(name: &str, taken: &HashSet<String>) -> String {
    let mut base = String::new();
    for character in name.trim().to_ascii_lowercase().chars() {
        if character.is_ascii_alphanumeric() {
            base.push(character);
        } else if !base.is_empty() && !base.ends_with('-') {
            base.push('-');
        }
    }
    let base = if base.is_empty() {
        "script".to_owned()
    } else {
        base.chars()
            .take(MAX_SCRIPT_ID_LENGTH)
            .collect::<String>()
            .trim_end_matches('-')
            .to_owned()
    };
    if !taken.contains(&base) {
        return base;
    }
    for suffix in 2..10_000 {
        let candidate = format!("{base}-{suffix}");
        let id = if candidate.len() <= MAX_SCRIPT_ID_LENGTH {
            candidate
        } else {
            let keep = MAX_SCRIPT_ID_LENGTH - suffix.to_string().len() - 1;
            format!("{}-{suffix}", &base[..keep.min(base.len())])
        };
        if !taken.contains(&id) {
            return id;
        }
    }
    format!("{base}-{}", crate::store::now_ms())
        .chars()
        .take(MAX_SCRIPT_ID_LENGTH)
        .collect()
}

impl Host {
    /// The T3 project at `root` with its id and the scripts it lists itself.
    async fn project_at(&self, root: &str) -> Result<(String, Value, Value), String> {
        let shell = self
            .client
            .first("orchestration.subscribeShell")
            .await?
            .ok_or("T3 sent no projects")?;
        let projects = shell["snapshot"]["projects"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let project = projects
            .iter()
            .find(|p| p["workspaceRoot"].as_str() == Some(root) && p["deletedAt"].is_null())
            .ok_or_else(|| format!("T3 has no project at {root}."))?;
        let id = project["id"]
            .as_str()
            .ok_or("T3 names no id for the project")?
            .to_owned();
        Ok((id, project["scripts"].clone(), Value::Array(projects)))
    }

    /// The settings of the project at `root`, as T3 resolves them for it.
    pub async fn project_settings(&self, root: &str) -> Result<ProjectSettings, String> {
        let (id, own, _) = self.project_at(root).await?;
        let config = self.config().await?;
        let settings = &config["settings"];
        let scripts = resolved(settings, &id, &own)
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(ProjectScriptConfig::from_t3)
            .collect();
        let auto_pull = settings["projectSettingsOverrides"][&id]["defaultAutoPull"]
            .as_bool()
            .unwrap_or_else(|| settings["defaultAutoPull"].as_bool().unwrap_or(false));
        // T3 reads the file as the checkout's own, and a truncated read counts as missing.
        let file = self
            .client
            .call(
                "projects.readFile",
                json!({"cwd": root, "relativePath": "t3.json", "allowMissing": true}),
            )
            .await?;
        let contents = (file["exists"] != false && file["truncated"] != true)
            .then(|| file["contents"].as_str().unwrap_or_default());
        Ok(ProjectSettings {
            scripts,
            auto_pull,
            file: parse_file(contents),
        })
    }

    /// Saves the project's own settings in T3, leaving its other settings as they are.
    pub async fn update_project_settings(
        &self,
        root: &str,
        patch: &ProjectSettingsPatch,
    ) -> Result<(), String> {
        let (id, _, projects) = self.project_at(root).await?;
        let config = self.config().await?;
        let settings = &config["settings"];
        let mut entry = settings["projectSettingsOverrides"][&id]
            .as_object()
            .cloned()
            .unwrap_or_default();
        if let Some(scripts) = &patch.scripts {
            let mut taken: HashSet<String> = HashSet::new();
            let listed = settings["defaultProjectScripts"]
                .as_array()
                .into_iter()
                .flatten()
                .chain(
                    settings["projectSettingsOverrides"]
                        .as_object()
                        .into_iter()
                        .flat_map(|entries| entries.values())
                        .filter_map(|entry| entry["defaultProjectScripts"].as_array())
                        .flatten(),
                )
                .chain(
                    projects
                        .as_array()
                        .into_iter()
                        .flatten()
                        .flat_map(|p| p["scripts"].as_array().into_iter().flatten()),
                );
            taken.extend(listed.filter_map(|s| s["id"].as_str().map(str::to_owned)));
            let mut saved = Vec::with_capacity(scripts.len());
            for script in scripts {
                let mut script = script.clone();
                if script.id.is_empty() {
                    script.id = next_script_id(&script.name, &taken);
                }
                taken.insert(script.id.clone());
                saved.push(script.to_t3());
            }
            entry.insert("defaultProjectScripts".to_owned(), Value::Array(saved));
        }
        if let Some(on) = patch.auto_pull {
            entry.insert("defaultAutoPull".to_owned(), json!(on));
        }
        let mut overrides = Map::new();
        overrides.insert(id, Value::Object(entry));
        self.update_settings(json!({"projectSettingsOverrides": overrides}))
            .await
    }
}
