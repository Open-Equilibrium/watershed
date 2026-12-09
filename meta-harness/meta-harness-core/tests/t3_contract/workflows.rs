use super::*;
use meta_harness_core::HostSettingsPatch;

#[tokio::test(flavor = "multi_thread")]
async fn the_workflow_runs_reach_the_pinned_t3_which_lists_none_on_a_fresh_home() {
    let (_dir, _repo, home) = fixture();
    let (service, host) = start_service(&home).await;
    let inbox = host.workflow_runs().await.unwrap();
    assert!(inbox.runs.is_empty());
    assert!(inbox.questions.is_empty());
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_saved_workflow_file_is_listed_by_the_pinned_t3_until_it_is_deleted() {
    let (_dir, _repo, home) = fixture();
    let (service, host) = start_service(&home).await;
    host.update_host_settings(&HostSettingsPatch {
        workflows: Some(true),
        ..HostSettingsPatch::default()
    })
    .await
    .unwrap();
    assert!(host.host_settings().await.unwrap().workflows);
    let saved = host
        .save_workflow_definition("liquid-check.ts", "export const notAWorkflow = 1;\n")
        .await
        .unwrap();
    let listed = host.workflow_definitions().await.unwrap();
    let file = listed
        .files
        .iter()
        .find(|file| file.name == "liquid-check.ts")
        .unwrap_or_else(|| panic!("saved file missing: {listed:?} {saved:?}"));
    assert!(saved.changed);
    assert_eq!(file.source, "export const notAWorkflow = 1;\n");
    let deleted = host
        .delete_workflow_definition("liquid-check.ts")
        .await
        .unwrap();
    assert!(deleted.changed);
    let after = host.workflow_definitions().await.unwrap();
    assert!(
        after
            .files
            .iter()
            .all(|file| file.name != "liquid-check.ts")
    );
    service.stop().await;
}
