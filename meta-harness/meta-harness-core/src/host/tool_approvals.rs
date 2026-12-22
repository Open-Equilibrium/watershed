use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Host, each, text};

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ToolApproval {
    pub project_id: String,
    pub instance: String,
    pub server: String,
    pub tool: String,
    #[serde(default)]
    pub project: String,
    #[serde(default)]
    pub provider: String,
}

impl Host {
    pub async fn tool_approvals(&self) -> Result<Vec<ToolApproval>, String> {
        let snapshot = super::shell_snapshot(&self.client).await?;
        tool_approvals(&self.config().await?, &snapshot["snapshot"]["projects"])
    }

    pub async fn revoke_tool_approvals(&self, approvals: &[ToolApproval]) -> Result<(), String> {
        self.update_settings(revocation(approvals)).await
    }
}

pub(crate) fn tool_approvals(
    config: &Value,
    projects: &Value,
) -> Result<Vec<ToolApproval>, String> {
    let saved = &config["settings"]["codexMcpToolApprovals"];
    if !saved.is_array() {
        return Err("T3 did not send its tool approvals.".to_owned());
    }
    Ok(each(saved)
        .map(|approval| ToolApproval {
            project_id: text(&approval["projectId"]),
            instance: text(&approval["instanceId"]),
            server: text(&approval["server"]),
            tool: text(&approval["tool"]),
            project: project_label(projects, &approval["projectId"]),
            provider: provider_label(&config["providers"], &approval["instanceId"]),
        })
        .collect())
}

fn project_label(projects: &Value, id: &Value) -> String {
    let Some(project) = each(projects).find(|project| &project["id"] == id) else {
        return text(id);
    };
    let same_title = each(projects)
        .filter(|other| other["deletedAt"].is_null() && other["title"] == project["title"])
        .count();
    text(
        &project[if same_title > 1 {
            "workspaceRoot"
        } else {
            "title"
        }],
    )
}

fn provider_label(providers: &Value, instance: &Value) -> String {
    each(providers)
        .find(|provider| &provider["instanceId"] == instance)
        .and_then(|provider| provider["displayName"].as_str())
        .map_or_else(
            || match instance.as_str() {
                Some("codex") => "Codex".to_owned(),
                _ => text(instance),
            },
            str::to_owned,
        )
}

pub(crate) fn revocation(approvals: &[ToolApproval]) -> Value {
    let revoked: Vec<Value> = approvals
        .iter()
        .map(|approval| {
            json!({
                "projectId": approval.project_id,
                "instanceId": approval.instance,
                "server": approval.server,
                "tool": approval.tool,
            })
        })
        .collect();
    json!({"revokeCodexMcpToolApprovals": revoked})
}
