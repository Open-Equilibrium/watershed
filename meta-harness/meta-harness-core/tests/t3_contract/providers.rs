use super::*;
use meta_harness_core::ProviderStatusKey;

#[tokio::test(flavor = "multi_thread")]
async fn the_host_lists_each_provider_instance_with_the_status_t3_shows_for_it() {
    let (_dir, _repo, home) = fixture();
    std::fs::create_dir_all(home.join("t3/userdata")).unwrap();
    std::fs::write(
        home.join("t3/userdata/settings.json"),
        r#"{"providerInstances":{"claudeAgent":{"driver":"claudeAgent","enabled":false}}}"#,
    )
    .unwrap();
    let (service, host) = start_service(&home).await;
    let statuses = host.provider_statuses().await.unwrap();
    let claude = statuses
        .iter()
        .find(|status| status.instance == "claudeAgent")
        .expect("T3 lists the Claude instance, disabled or not");
    assert!(!claude.enabled);
    assert_eq!(claude.status, ProviderStatusKey::Disabled);
    assert_eq!(claude.headline, "Disabled");
    service.stop().await;
}
