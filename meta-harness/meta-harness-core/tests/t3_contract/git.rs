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
    while let Some(step) = progress.recv().await.unwrap() {
        last = Some(step);
    }
    last.expect("the action reports how it ended")
}

pub(super) async fn project_operations(host: &remote::Host) {
    let (dir, repo, _) = fixture();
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
}

#[tokio::test(flavor = "multi_thread")]
async fn remote_branches_are_the_checkouts_remote_refs_with_their_default_as_t3_names_them() {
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
    git(&repo, &["remote", "set-head", "origin", "main"]);
    git(&repo, &["checkout", "-q", "-b", "feature"]);
    git(&repo, &["push", "-q", "-u", "origin", "feature"]);
    let (service, host) = start_service(&home).await;
    let checkout = host.project(&repo).await.unwrap().git();
    let listed = checkout.remote_branches("", 0, 50).await.unwrap();
    let mut branches: Vec<(String, String, bool)> = listed
        .branches
        .iter()
        .map(|branch| (branch.name.clone(), branch.remote.clone(), branch.default))
        .collect();
    branches.sort();
    assert_eq!(
        branches,
        [
            ("feature".to_owned(), "origin".to_owned(), false),
            ("main".to_owned(), "origin".to_owned(), true),
        ]
    );
    assert!(
        listed
            .branches
            .iter()
            .all(|branch| branch.pull_request.is_none())
    );
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn issue_and_pull_request_calls_reach_the_offline_github_project() {
    let (dir, repo, home) = fixture();
    git(
        &repo,
        &["remote", "add", "origin", "git@github.com:owner/repo.git"],
    );
    use std::os::unix::fs::PermissionsExt;
    let mut config = service_config(&home);
    config.t3 = dir.path().join("offline-t3");
    std::fs::write(
        &config.t3,
        r#"#!/bin/sh
unset GH_TOKEN GITHUB_TOKEN GH_ENTERPRISE_TOKEN GITHUB_ENTERPRISE_TOKEN
export HOME="$T3CODE_HOME" GH_CONFIG_DIR="$T3CODE_HOME/gh"
exec "$META_HARNESS_T3" "$@"
"#,
    )
    .unwrap();
    std::fs::set_permissions(&config.t3, std::fs::Permissions::from_mode(0o700)).unwrap();
    let (service, host) = start_with(config, &home).await;
    let checkout = host.project(&repo).await.unwrap().git();
    checkout.status().await.unwrap();
    super::issues::check(&checkout, &repo).await;
    let error = checkout.pull_request(42).await.unwrap_err();
    assert!(error.contains("getChangeRequest"), "{error}");
    let query = PullRequestQuery {
        state: "open".to_owned(),
        involvement: "all".to_owned(),
        ..PullRequestQuery::default()
    };
    for projects in [Vec::new(), vec![repo.to_string_lossy().into_owned()]] {
        let listed = checkout
            .pull_requests(&PullRequestQuery {
                projects,
                ..query.clone()
            })
            .await
            .unwrap();
        assert!(listed.pull_requests.is_empty(), "{listed:?}");
        assert!(
            listed
                .problems
                .iter()
                .any(|problem| problem.contains("could not be read")),
            "{listed:?}"
        );
    }
    for (commit, step) in [(None, "getdiff"), (Some("abc1234"), "activity")] {
        let error = checkout.pull_request_files(42, commit).await.unwrap_err();
        assert!(error.to_lowercase().contains(step), "{error}");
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

pub(super) async fn initial_branches(host: &remote::Host) {
    let dir = tempdir::Dir::new();
    for (name, through_t3) in [("agent", false), ("liquid", true)] {
        let folder = dir.path().join(name);
        std::fs::create_dir(&folder).unwrap();
        let project = host.project(&folder).await.unwrap();
        let ended = |n| {
            move |s: &Snapshot| {
                s.turns
                    .iter()
                    .filter(|t| t.status == TurnStatus::Completed)
                    .count()
                    >= n
            }
        };
        let thread = project
            .start(start("first", Workspace::Checkout, Permissions::FullAccess))
            .await
            .unwrap();
        wait(&thread, ended(1)).await;
        if through_t3 {
            project.git().init().await.unwrap();
        } else {
            git(&folder, &["init", "-q", "-b", "main"]);
        }
        thread
            .send_with("second", false, Default::default())
            .await
            .unwrap();
        wait(&thread, ended(2)).await;
        let later = project
            .start(start("third", Workspace::Checkout, Permissions::FullAccess))
            .await
            .unwrap();
        wait(&later, ended(1)).await;
        let threads = project.threads().await.unwrap();
        let branch = |id: &str| threads.iter().find(|t| t.id == id).unwrap().branch.clone();
        let status = thread.git().status().await.unwrap();
        assert!(status.branch.is_some(), "{name}");
        assert_eq!(branch(thread.id()), None, "{name}");
        assert_eq!(branch(later.id()), status.branch, "{name}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn github_status_and_repository_lookup_are_read_from_pinned_t3_without_a_login() {
    let (_dir, _repo, home) = fixture();
    let (service, host) = start_service(&home).await;
    match host.github_status().await.unwrap() {
        meta_harness_core::GitHubStatus::SignedIn { login } => assert!(!login.is_empty()),
        meta_harness_core::GitHubStatus::SignedOut
        | meta_harness_core::GitHubStatus::CliMissing
        | meta_harness_core::GitHubStatus::Unknown => {}
    }
    let lookup = host.lookup_repository("owner/").await.unwrap();
    assert_eq!(lookup.repository, None);
    assert_eq!(lookup.reason, Some(meta_harness_core::ReadProblem::Other));
    assert!(lookup.detail.is_some());
    service.stop().await;
}
