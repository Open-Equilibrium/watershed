use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn a_threads_files_and_terminals_are_those_of_its_checkout() {
    let (_dir, repo, home) = fixture();
    let (_, host) = &start_service(&home).await;
    let pixel = include_bytes!("../fixtures/pixel.png");
    std::fs::write(repo.join("pixel.png"), pixel).unwrap();
    git(&repo, &["add", "pixel.png"]);
    git(&repo, &["commit", "-qm", "Add an image"]);
    let project = host.project(&repo).await.unwrap();
    let thread = project
        .start(start("List the files", worktree(), Permissions::FullAccess))
        .await
        .unwrap();
    wait(&thread, completed(1)).await;
    let checkout = thread.worktree().await.unwrap().unwrap();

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
    let search = thread
        .search_files(meta_harness_core::ContentQuery {
            query: "Liquid".into(),
            limit: 10,
            case_sensitive: true,
            whole_word: true,
            regex: false,
        })
        .await
        .unwrap();
    let found = search
        .matches
        .iter()
        .find(|m| m.path == "README.md")
        .unwrap();
    assert_eq!(found.line, 1);
    assert_eq!(found.text, "edited in Liquid");
    assert_eq!(
        found.spans,
        [meta_harness_core::Span { start: 10, end: 16 }]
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
    let image = thread.read_asset("pixel.png").await.unwrap();
    assert_eq!(image.mime_type, "image/png");
    assert_eq!(image.bytes, pixel);
    let part = thread.read_asset_part("pixel.png", 1, 3).await.unwrap();
    assert_eq!((part.size, &*part.bytes), (pixel.len() as u64, &b"PNG"[..]));
    let rest = thread.read_asset_part("pixel.png", 1, 4096).await.unwrap();
    assert_eq!(rest.bytes, pixel[1..]);
    let missing = thread.read_asset_part("missing.dmg", 0, 512).await;
    assert!(missing.is_err());
    for path in [
        "pixel.png".to_owned(),
        format!("{}/pixel.png", shell.folder),
    ] {
        let media = meta_harness_core::Media::File(path);
        assert_eq!(thread.read_media(media).await.unwrap(), image);
    }
    for (name, mime) in [("clip.mp4", "video/mp4"), ("tone.wav", "audio/wav")] {
        std::fs::write(checkout.join(name), name).unwrap();
        let media = meta_harness_core::Media::File(name.to_owned());
        let read = thread.read_media(media).await.unwrap();
        assert_eq!(
            (read.mime_type.as_str(), read.bytes),
            (mime, name.as_bytes().to_vec())
        );
    }
    let beside = checkout.parent().unwrap().join("beside.png");
    std::fs::write(&beside, pixel).unwrap();
    std::fs::write(checkout.join("../notes.txt"), "private").unwrap();
    for path in ["../beside.png", &beside.to_string_lossy()] {
        let media = meta_harness_core::Media::File(path.to_owned());
        assert_eq!(thread.read_media(media).await.unwrap(), image);
    }
    let text = meta_harness_core::Media::File("../notes.txt".to_owned());
    assert_refused(
        thread.read_media(text).await,
        "AssetPreviewTypeValidationError",
    );
    super::terminal::check(&thread).await;
    super::terminal::command_output(&thread).await;
    super::terminal::page(&thread, &home).await;
}
