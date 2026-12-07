use super::*;
use meta_harness_core::{ProjectScriptConfig, ProjectSettingsPatch};

fn test_action(name: &str, command: &str) -> ProjectScriptConfig {
    ProjectScriptConfig {
        name: name.to_owned(),
        command: command.to_owned(),
        icon: "test".to_owned(),
        run_on_worktree_create: true,
        wait_for_setup: true,
        ..ProjectScriptConfig::default()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_host_saves_a_projects_actions_and_automatic_pull_into_t3() {
    let (_dir, repo, home) = fixture();
    let (service, host) = start_service(&home).await;
    let root = repo.to_string_lossy().into_owned();
    host.project(&repo).await.unwrap();
    let patch = ProjectSettingsPatch {
        scripts: Some(vec![test_action("Unit tests", "cargo test")]),
        auto_pull: Some(true),
    };
    host.update_project_settings(&root, &patch).await.unwrap();
    let settings = host.project_settings(&root).await.unwrap();
    assert!(settings.auto_pull);
    assert_eq!(
        settings.scripts,
        vec![ProjectScriptConfig {
            id: "unit-tests".to_owned(),
            ..test_action("Unit tests", "cargo test")
        }],
        "T3 names an action from its name when it is saved"
    );
    let saved = json_file(&home.join("t3/userdata/settings.json"));
    let entry = &saved["projectSettingsOverrides"];
    let project = entry.as_object().unwrap().values().next().unwrap();
    assert_eq!(project["defaultAutoPull"], true);
    assert_eq!(project["defaultProjectScripts"][0]["icon"], "test");
    assert_eq!(project["defaultProjectScripts"][0]["async"], false);
    service.stop().await;
}
