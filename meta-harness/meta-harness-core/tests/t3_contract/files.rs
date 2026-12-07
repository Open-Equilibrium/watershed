use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_lists_and_reads_its_checkout_files_as_t3_does() {
    let (_dir, repo, home) = fixture();
    let (service, host) = start_service(&home).await;
    let project = host.project(&repo).await.unwrap();
    let thread = project
        .start(start("List the files", worktree(), Permissions::FullAccess))
        .await
        .unwrap();

    let listing = thread.list_files(None).await.unwrap();
    assert!(
        listing
            .entries
            .iter()
            .any(|entry| entry.path == "README.md" && !entry.directory && !entry.ignored)
    );

    let file = thread.read_file("README.md").await.unwrap();
    assert_eq!(file.path, "README.md");
    assert_eq!(file.text, "contract\n");
    assert!(!file.truncated);
    service.stop().await;
}
