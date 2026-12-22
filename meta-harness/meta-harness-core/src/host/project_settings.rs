use crate::host::each;
use std::collections::HashSet;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::Host;
use crate::thread::repositories::resolved;

const MAX_SCRIPT_ID_LENGTH: usize = 24;
const ICONS: [&str; 6] = ["play", "test", "lint", "configure", "build", "debug"];

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct ProjectScriptConfig {
    pub id: String,
    pub name: String,
    pub command: String,
    pub icon: String,
    pub run_on_worktree_create: bool,
    pub wait_for_setup: bool,
    pub run_on_settle: bool,
    pub stop_on_settle: bool,
    pub preview_url: Option<String>,
    pub auto_open_preview: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ProjectFileStatus {
    Missing,
    Invalid,
    Valid,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ProjectFile {
    pub status: ProjectFileStatus,
    pub scripts: Vec<ProjectScriptConfig>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ProjectSettings {
    pub scripts: Vec<ProjectScriptConfig>,
    pub auto_pull: bool,
    pub file: ProjectFile,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectSettingsPatch {
    pub scripts: Option<Vec<ProjectScriptConfig>>,
    pub auto_pull: Option<bool>,
}

impl ProjectScriptConfig {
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
    let Ok(Value::Object(file)) = serde_json::from_str::<Value>(contents) else {
        return invalid;
    };
    let listed = match file.get("scripts") {
        None => &Vec::new(),
        Some(Value::Array(listed)) => listed,
        Some(_) => return invalid,
    };
    let mut scripts = Vec::new();
    for script in listed {
        let icon = &script["icon"];
        let icon_ok = icon.is_null() || icon.as_str().is_some_and(|icon| ICONS.contains(&icon));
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

fn read_file(file: &Value) -> ProjectFile {
    if file["exists"] == false {
        parse_file(None)
    } else if file["truncated"] == true {
        parse_file(Some(""))
    } else {
        parse_file(file["contents"].as_str().or(Some("")))
    }
}

fn with_ids(
    scripts: &[ProjectScriptConfig],
    mut taken: HashSet<String>,
) -> Vec<ProjectScriptConfig> {
    taken.extend(scripts.iter().map(|script| script.id.clone()));
    let mut named = Vec::with_capacity(scripts.len());
    for script in scripts {
        let mut script = script.clone();
        if script.id.is_empty() {
            script.id = next_script_id(&script.name, &taken);
            taken.insert(script.id.clone());
        }
        named.push(script);
    }
    named
}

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

pub(crate) fn is_at(project: &Value, root: &str) -> bool {
    let found = project["workspaceRoot"].as_str();
    found.is_some_and(|found| Path::new(found) == Path::new(root))
}

impl Host {
    async fn project_at(&self, root: &str) -> Result<(String, Value, Value), String> {
        self.project_found(root)
            .await?
            .ok_or_else(|| format!("T3 has no project at {root}."))
    }

    pub(super) async fn project_found(
        &self,
        root: &str,
    ) -> Result<Option<(String, Value, Value)>, String> {
        let mut shell = self
            .client
            .first("orchestration.subscribeShell")
            .await?
            .ok_or("T3 sent no projects")?;
        let projects = shell
            .pointer_mut("/snapshot/projects")
            .map(Value::take)
            .unwrap_or_default();
        let Some(project) =
            each(&projects).find(|project| is_at(project, root) && project["deletedAt"].is_null())
        else {
            return Ok(None);
        };
        let id = project["id"]
            .as_str()
            .ok_or("T3 names no id for the project")?
            .to_owned();
        Ok(Some((id, project["scripts"].clone(), projects)))
    }

    pub async fn project_settings(&self, root: &str) -> Result<ProjectSettings, String> {
        let (id, own, _) = self.project_at(root).await?;
        let config = self.config().await?;
        let settings = &config["settings"];
        let scripts = each(&resolved(settings, &id, &own))
            .filter_map(ProjectScriptConfig::from_t3)
            .collect();
        let auto_pull = settings["projectSettingsOverrides"][&id]["defaultAutoPull"]
            .as_bool()
            .unwrap_or_else(|| settings["defaultAutoPull"].as_bool().unwrap_or(false));
        let file = self
            .client
            .call(
                "projects.readFile",
                json!({"cwd": root, "relativePath": "t3.json", "allowMissing": true}),
            )
            .await?;
        Ok(ProjectSettings {
            scripts,
            auto_pull,
            file: read_file(&file),
        })
    }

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
            let listed = each(&settings["defaultProjectScripts"])
                .chain(
                    settings["projectSettingsOverrides"]
                        .as_object()
                        .into_iter()
                        .flat_map(|entries| entries.values())
                        .filter_map(|entry| entry["defaultProjectScripts"].as_array())
                        .flatten(),
                )
                .chain(each(&projects).flat_map(|p| each(&p["scripts"])));
            taken.extend(listed.filter_map(|s| s["id"].as_str().map(str::to_owned)));
            let saved = with_ids(scripts, taken)
                .iter()
                .map(ProjectScriptConfig::to_t3)
                .collect();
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

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use serde_json::json;

    use super::{
        ProjectFileStatus, ProjectScriptConfig, next_script_id, parse_file, read_file, with_ids,
    };

    #[test]
    fn a_project_file_holds_scripts_that_survive_their_trip_to_t3() {
        assert_eq!(parse_file(None).status, ProjectFileStatus::Missing);
        for contents in [
            "not json",
            "[]",
            r#"{"scripts":{}}"#,
            r#"{"scripts":[{"name":"","command":"make"}]}"#,
            r#"{"scripts":[{"name":"Run","command":"make","icon":7}]}"#,
            r#"{"scripts":[{"name":"Run","command":"make","icon":"rocket"}]}"#,
        ] {
            let status = parse_file(Some(contents)).status;
            assert_eq!(status, ProjectFileStatus::Invalid, "{contents}");
        }
        let cut = json!({"exists": true, "truncated": true, "contents": "{}"});
        assert_eq!(read_file(&cut).status, ProjectFileStatus::Invalid);
        let valid = parse_file(Some(
            r#"{"scripts":[{"id":"build","name":"Build","command":"make","icon":"build","runOnWorktreeCreate":true,"async":false,"previewUrl":"http://localhost:3000"}]}"#,
        ));
        assert_eq!(valid.status, ProjectFileStatus::Valid);
        let build = valid.scripts[0].clone();
        assert!(build.wait_for_setup && build.preview_url.is_some());
        assert_eq!(
            ProjectScriptConfig::from_t3(&build.to_t3()),
            Some(build.clone())
        );
        let taken = HashSet::from(["run-tests".to_owned()]);
        assert_eq!(next_script_id("Run Tests!", &taken), "run-tests-2");
        assert_eq!(next_script_id("  ", &taken), "script");
        let unnamed = ProjectScriptConfig {
            id: String::new(),
            ..build.clone()
        };
        let ids: Vec<_> = with_ids(&[unnamed, build], HashSet::new())
            .into_iter()
            .map(|s| s.id)
            .collect();
        assert_eq!(ids, ["build-2", "build"]);
    }
}
