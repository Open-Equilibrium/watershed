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

    thread
        .write_file("README.md", "edited in Liquid\n")
        .await
        .unwrap();
    assert_eq!(
        thread.read_file("README.md").await.unwrap().text,
        "edited in Liquid\n"
    );
    let shell = thread.file_shell().await.unwrap();
    assert!(
        std::path::Path::new(&shell.folder)
            .join("README.md")
            .is_file()
    );
    assert_eq!(
        host.editors().await.unwrap(),
        thread.editors().await.unwrap()
    );
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_checkout_image_reads_as_its_bytes_through_t3s_asset_url() {
    let (_dir, repo, home) = fixture();
    let pixel = include_bytes!("../fixtures/pixel.png");
    std::fs::write(repo.join("pixel.png"), pixel).unwrap();
    git(&repo, &["add", "pixel.png"]);
    git(&repo, &["commit", "-qm", "Add an image"]);
    let (service, host) = start_service(&home).await;
    let project = host.project(&repo).await.unwrap();
    let thread = project
        .start(start("Read the image", worktree(), Permissions::FullAccess))
        .await
        .unwrap();

    let image = thread.read_asset("pixel.png").await.unwrap();
    assert_eq!(image.mime_type, "image/png");
    assert_eq!(image.bytes, pixel);
    service.stop().await;
}
