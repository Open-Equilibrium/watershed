use super::*;
use meta_harness_core::BrowserViewItem;

#[tokio::test(flavor = "multi_thread")]
async fn a_paired_device_reaches_the_browser_of_the_host() {
    let (_dir, repo, home) = fixture();
    let (_, local) = &start_service(&home).await;
    let port = remote_on_free(local).await;
    let url = format!("ws://127.0.0.1:{port}");
    let code = local
        .invite(ClientKind::Device, Access::Auto)
        .await
        .unwrap();
    let token = remote::pair(&url, &code, "laptop").await.unwrap().token;
    let device = remote::Host::connect_to(&url, &token, "laptop")
        .await
        .unwrap();
    let thread = device
        .project(&repo)
        .await
        .unwrap()
        .start(start(
            "Open the browser",
            worktree(),
            Permissions::FullAccess,
        ))
        .await
        .unwrap();
    let tabs = thread.browser_tabs().await.unwrap();
    assert_eq!(tabs.current(), Vec::new());

    let missing = thread
        .browser_download("missing-tab", "missing")
        .await
        .unwrap_err();
    assert!(missing.contains("404"), "{missing}");
    let file = meta_harness_core::BrowserFile {
        name: "a \"quoted\" name.json".to_owned(),
        mime_type: "application/json".to_owned(),
        bytes: b"{}".to_vec(),
    };
    for files in [vec![file], Vec::new()] {
        let gone = thread
            .browser_upload("missing-tab", "missing", &files)
            .await
            .unwrap_err();
        assert!(gone.contains("no longer open"), "{gone}");
    }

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
}
