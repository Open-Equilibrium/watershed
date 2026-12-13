use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn usage_asks_the_pinned_t3_for_the_window_and_reports_what_it_answers() {
    let (_dir, _repo, home) = fixture();
    let (service, host) = start_service(&home).await;
    let report = host
        .usage(30, &meta_harness_core::local_time_zone())
        .await
        .unwrap();
    assert_eq!(report.cost_usd, 0.0);
    assert_eq!(report.total_tokens, 0);
    assert!(report.providers.is_empty());
    for fresh in [false, true] {
        let limits = host.usage_limits(fresh).await.unwrap();
        assert!(
            limits.iter().all(|provider| !provider.provider.is_empty()),
            "{limits:?}"
        );
    }
    drop(service);
}
