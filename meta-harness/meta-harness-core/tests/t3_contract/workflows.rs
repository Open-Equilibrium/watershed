use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn the_workflow_runs_reach_the_pinned_t3_which_lists_none_on_a_fresh_home() {
    let (_dir, _repo, home) = fixture();
    let (service, host) = start_service(&home).await;
    let runs = host.workflow_runs().await.unwrap();
    assert!(runs.is_empty());
    service.stop().await;
}
