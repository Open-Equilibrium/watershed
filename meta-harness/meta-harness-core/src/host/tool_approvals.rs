use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Host;
use crate::ShownName;
use crate::t3::answer::{Answer, answers, each, later, optional, text};
use crate::t3::config::provider_of;

answers! {
    #[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
    pub struct ToolApproval of "server.getConfig.settings.codexMcpToolApprovals.[]" {
        pub project_id: String = "projectId",
        pub instance: String = "instanceId",
        pub server: String,
        pub tool: String,
        pub project: ShownName => later,
        pub provider: ShownName => later,
    }
}

impl Host {
    pub async fn tool_approvals(&self) -> Result<Vec<ToolApproval>, String> {
        let snapshot = super::shell_snapshot(&self.client).await?;
        tool_approvals(&self.config().await?, &snapshot["snapshot"]["projects"])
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
            project: project_label(projects, &approval["projectId"]).into(),
            provider: provider_label(config, &approval["instanceId"]).into(),
            ..ToolApproval::of(approval)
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

fn provider_label(config: &Value, instance: &Value) -> String {
    let id = text(instance);
    let provider = provider_of(config, instance);
    let named = provider.and_then(|provider| optional(&provider["displayName"]));
    named.unwrap_or(if id == "codex" {
        "Codex".to_owned()
    } else {
        id
    })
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
