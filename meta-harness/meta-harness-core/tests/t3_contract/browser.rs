use super::*;
use meta_harness_core::BrowserViewItem;

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_lists_its_server_browser_tabs_and_a_view_of_a_tab_t3_lacks_ends_as_t3_closes_it()
{
    let (_dir, repo, home) = fixture();
    let (service, host) = start_service(&home).await;
    let thread = host
        .project(&repo)
        .await
        .unwrap()
        .start(start("Browse", worktree(), Permissions::FullAccess))
        .await
        .unwrap();

    let tabs = thread.browser_tabs().await.unwrap();
    assert_eq!(tabs.current(), Vec::new());

    let mut view = thread
        .browser_view("viewer-1", "missing-tab", 800, 600)
        .await
        .unwrap();
    let ended = tokio::time::timeout(Duration::from_secs(30), view.recv())
        .await
        .expect("T3 answers a view of a tab it lacks")
        .unwrap();
    assert!(
        matches!(ended, Some(BrowserViewItem::Closed { code: 4404, .. })),
        "{ended:?}"
    );
    let closed = thread
        .browser_input("viewer-1", json!({"type": "takeControl"}))
        .await
        .expect_err("input to an ended view is refused");
    assert!(closed.contains("closed"), "{closed}");
    service.stop().await;
}
