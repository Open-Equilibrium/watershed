use super::*;

async fn run(git: &remote::Git, action: GitAction, message: Option<&str>) -> GitProgress {
    let mut progress = git
        .run(GitActionRequest {
            action,
            message: message.map(str::to_owned),
            files: None,
            feature_branch: false,
        })
        .await
        .unwrap();
    let mut last = None;
    while let Some(step) = progress.recv().await {
        last = Some(step);
    }
    last.expect("the action reports how it ended")
}

#[tokio::test(flavor = "multi_thread")]
async fn git_commits_branches_pushes_and_compares_branches_with_their_base_as_t3_does() {
    let (dir, repo, home) = fixture();
    let origin = dir.path().join("origin.git");
    git(
        dir.path(),
        &["init", "-q", "--bare", "-b", "main", "origin.git"],
    );
    git(
        &repo,
        &["remote", "add", "origin", &origin.to_string_lossy()],
    );
    git(&repo, &["push", "-q", "-u", "origin", "main"]);
    let (service, host) = start_service(&home).await;
    let project = host.project(&repo).await.unwrap();
    let checkout = project.git();

    std::fs::write(repo.join("README.md"), "contract\nchanged\n").unwrap();
    let status = checkout.status().await.unwrap();
    assert_eq!(status.branch.as_deref(), Some("main"));
    assert!(status.repository && status.remote && status.default_branch);
    assert_eq!(status.changes.len(), 1);
    assert!(
        checkout
            .uncommitted_diff(false)
            .await
            .unwrap()
            .contains("+changed")
    );

    checkout.create_branch("feature").await.unwrap();
    let refs = checkout.refs("feat", 0, 50).await.unwrap();
    assert!(refs.refs.iter().any(|r| r.name == "feature" && r.current));
    let ended = run(&checkout, GitAction::CommitPush, Some("Change the readme")).await;
    assert!(matches!(ended, GitProgress::Finished { .. }), "{ended:?}");
    let status = checkout.status().await.unwrap();
    assert!(status.changes.is_empty() && status.upstream);
    assert_eq!(status.ahead, 0);
    assert_eq!(pushed_subject(&origin, "feature"), "Change the readme");

    checkout.switch("main").await.unwrap();
    assert_eq!(
        checkout.status().await.unwrap().branch.as_deref(),
        Some("main")
    );
    let plain = dir.path().join("plain");
    std::fs::create_dir(&plain).unwrap();
    let plain_git = host.project(&plain).await.unwrap().git();
    assert!(!plain_git.status().await.unwrap().repository);
    plain_git.init().await.unwrap();
    assert!(plain_git.status().await.unwrap().repository);

    let destination = dir.path().join("cloned");
    let cloned = host
        .clone_project(&origin.to_string_lossy(), &destination.to_string_lossy())
        .await
        .unwrap();
    assert_eq!(cloned.root, destination.to_string_lossy());
    assert!(destination.join("README.md").exists());
    let added = dir.path().join("added");
    std::fs::create_dir(&added).unwrap();
    let listed = host.add_project(&added.to_string_lossy()).await.unwrap();
    assert_eq!(listed.root, added.to_string_lossy().into_owned());

    checkout.create_branch("compare").await.unwrap();
    std::fs::write(repo.join("README.md"), "contract\nbranch\n").unwrap();
    git(&repo, &["commit", "-qam", "Change the readme"]);
    std::fs::write(repo.join("README.md"), "contract\nbranch\nmore\n").unwrap();

    let status = checkout.status().await.unwrap();
    assert_eq!(
        status.working_tree_lines,
        LineCount {
            added: 1,
            removed: 0
        }
    );
    let branch = status
        .branch_changes
        .expect("T3 counts the branch against its base");
    assert_eq!(branch.base.as_deref(), Some("origin/main"));
    assert_eq!(
        branch.lines,
        LineCount {
            added: 2,
            removed: 0
        }
    );
    let diff = checkout.branch_diff(false, None).await.unwrap();
    assert!(diff.contains("+branch") && diff.contains("+more"), "{diff}");
    let against_tip = checkout.branch_diff(false, Some("compare")).await.unwrap();
    assert!(
        against_tip.contains("+more") && !against_tip.contains("+branch"),
        "{against_tip}"
    );
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pull_request_read_reaches_t3_which_fails_at_github_offline() {
    let (_dir, repo, home) = fixture();
    git(
        &repo,
        &["remote", "add", "origin", "git@github.com:owner/repo.git"],
    );
    let (service, host) = start_service(&home).await;
    let checkout = host.project(&repo).await.unwrap().git();
    checkout.status().await.unwrap();
    let error = checkout.pull_request(42).await.unwrap_err();
    assert!(error.contains("getChangeRequest"), "{error}");
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_pull_requests_page_reaches_t3_which_fails_at_github_offline() {
    let (_dir, repo, home) = fixture();
    git(
        &repo,
        &["remote", "add", "origin", "git@github.com:owner/repo.git"],
    );
    let (service, host) = start_service(&home).await;
    let checkout = host.project(&repo).await.unwrap().git();
    checkout.status().await.unwrap();
    let query = PullRequestQuery {
        state: "open".to_owned(),
        involvement: "all".to_owned(),
        ..PullRequestQuery::default()
    };
    let error = checkout.pull_requests(&query).await.unwrap_err();
    assert!(error.contains("could not be read"), "{error}");
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pull_request_diff_and_review_reach_t3_which_fail_at_github_offline() {
    let (_dir, repo, home) = fixture();
    git(
        &repo,
        &["remote", "add", "origin", "git@github.com:owner/repo.git"],
    );
    let (service, host) = start_service(&home).await;
    let checkout = host.project(&repo).await.unwrap().git();
    checkout.status().await.unwrap();
    for (commit, step) in [
        (None, "getDiff"),
        (Some("abc1234"), "\"operation\":\"activity\""),
    ] {
        let error = checkout.pull_request_files(42, commit).await.unwrap_err();
        assert!(error.contains(step), "{error}");
    }
    let error = checkout
        .submit_review(42, ReviewVerdict::Approve, "Looks good", &[])
        .await
        .unwrap_err();
    assert!(error.contains("\"_tag\":\"PullRequest"), "{error}");
    for error in [
        checkout.pull_request_threads(42).await.unwrap_err(),
        checkout.pull_request_viewed(42).await.unwrap_err(),
        checkout
            .set_pull_request_viewed(42, vec![("README.md".to_owned(), true)])
            .await
            .unwrap_err(),
        checkout
            .pull_request_thread_comments(42, "thread", "cursor")
            .await
            .unwrap_err(),
        checkout
            .reply_to_thread(42, "thread", "Done")
            .await
            .unwrap_err(),
        checkout
            .resolve_thread(42, "thread", true)
            .await
            .unwrap_err(),
        checkout
            .update_comment(42, "comment", "Renamed")
            .await
            .unwrap_err(),
        checkout.review_guide(42).await.unwrap_err(),
        checkout.generate_review_guide(42).await.unwrap_err(),
        checkout
            .run_pull_request_action(42, "merge", Some("squash"), None, Some("abc1234"))
            .await
            .unwrap_err(),
    ] {
        assert!(error.contains("\"_tag\":\"PullRequest"), "{error}");
    }
    let error = checkout.pull_request_timeline(42).await.unwrap_err();
    assert!(error.contains("\"_tag\":\"PullRequest"), "{error}");
    let error = checkout
        .comment_on_pull_request(42, "Looks good")
        .await
        .unwrap_err();
    assert!(error.contains("\"_tag\":\"PullRequest"), "{error}");
    service.stop().await;
}
