use serde_json::json;

use crate::host::tool_approvals::{revocation, tool_approvals};

#[test]
fn a_tool_approval_names_its_project_and_provider_and_revoking_sends_only_its_key() {
    let approval = |project: &str, instance: &str| json!({"projectId": project, "instanceId": instance, "server": "t3-code", "tool": "list"});
    let config = json!({
        "providers": [{"instanceId": "work", "displayName": "Codex Work"}, {"instanceId":"", "displayName":"Other"}],
        "settings": {"codexMcpToolApprovals": [
            approval("p1", "codex"), approval("p2", "work"), approval("gone", "codex"), {"projectId":"p1"},
        ]},
    });
    let projects = json!([
        {"id": "p1", "title": "app", "workspaceRoot": "/a/app"},
        {"id": "p2", "title": "site", "workspaceRoot": "/a/site"},
        {"id": "p3", "title": "site", "workspaceRoot": "/b/site"},
    ]);
    let found = tool_approvals(&config, &projects).unwrap();
    let shown: Vec<_> = found
        .iter()
        .map(|approval| (&*approval.project, &*approval.provider))
        .collect();
    assert_eq!(
        shown,
        [
            ("app", "Codex"),
            ("/a/site", "Codex Work"),
            ("gone", "Codex"),
            ("app", "")
        ]
    );
    assert_eq!(
        revocation(&found[..1]),
        json!({"revokeCodexMcpToolApprovals": [approval("p1", "codex")]})
    );
}

#[test]
fn a_config_without_the_list_is_a_failure_and_no_empty_list() {
    assert!(tool_approvals(&json!({"settings": {}}), &json!([])).is_err());
    let none = json!({"settings": {"codexMcpToolApprovals": []}});
    assert_eq!(tool_approvals(&none, &json!([])), Ok(Vec::new()));
}
