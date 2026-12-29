use super::*;
use std::os::unix::fs::PermissionsExt;

use meta_harness_core::{
    ArtifactPage, DiffFile, DiffFiles, DiffSource, FileChange, GitHubStatus, HostSettingsPatch,
    PullRequestAction, PullRequestAt, PullRequestEdit, ReadProblem, StackHeads, Turn,
};

async fn commit_and_push(git: &remote::Git, message: &str) -> GitProgress {
    let mut progress = git
        .run(GitActionRequest {
            action: GitAction::CommitPush,
            message: Some(message.to_owned()),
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

fn against(base: Option<&str>, merge_base: Option<String>) -> DiffSource {
    DiffSource::Branch {
        base: base.map(str::to_owned),
        merge_base,
    }
}

async fn whole_diff(git: &remote::Git, source: DiffSource) -> (DiffFiles, String) {
    let listed = git.diff_files(&source, false).await.unwrap();
    let source = match source {
        DiffSource::Branch { base, .. } => against(base.as_deref(), listed.merge_base.clone()),
        other => other,
    };
    let mut text = String::new();
    for file in &listed.files {
        text += &git.file_patch(&source, file, false).await.unwrap().text;
    }
    (listed, text)
}

async fn large_diff(git: &remote::Git, repo: &Path) {
    let lines = |word: &str| format!("{word} of a file with a line of some length\n").repeat(40);
    let write = |name: &str, text: &[u8]| std::fs::write(repo.join(name), text).unwrap();
    for n in 0..130 {
        write(&format!("file-{n:03}.txt"), lines("start").as_bytes());
    }
    write("before.txt", lines("moved").as_bytes());
    self::git(repo, &["add", "."]);
    self::git(repo, &["commit", "-qm", "Add many files"]);
    for n in 0..130 {
        write(&format!("file-{n:03}.txt"), lines("end").as_bytes());
    }
    self::git(repo, &["mv", "before.txt", "after.txt"]);
    write("picture.bin", b"\0\x01\x02");
    write("huge.txt", lines("huge").repeat(700).as_bytes());
    let (listed, text) = whole_diff(git, DiffSource::WorkingTree).await;
    assert!(!listed.incomplete);
    assert_eq!(listed.files.len(), 133);
    assert_eq!(text.matches("diff --git ").count(), 133);
    let named =
        |path: &str| -> &DiffFile { listed.files.iter().find(|file| file.path == path).unwrap() };
    let last = named("file-129.txt");
    assert_eq!((last.added, last.removed), (40, 40));
    assert_eq!(named("after.txt").change, FileChange::Renamed);
    assert_eq!(
        named("after.txt").previous_path.as_deref(),
        Some("before.txt")
    );
    assert_eq!(named("picture.bin").change, FileChange::Added);
    let huge = named("huge.txt");
    assert_eq!(huge.added, 28_000);
    let cut = git.file_patch(&DiffSource::WorkingTree, huge, false).await;
    let cut = cut.unwrap();
    assert!(cut.cut && cut.text.contains("+huge") && !cut.text.contains("[truncated]"));
    let picture = git.file_patch(&DiffSource::WorkingTree, named("picture.bin"), false);
    assert!(!picture.await.unwrap().cut);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_project_commits_pushes_clones_and_compares_its_branches() {
    let (dir, repo, home) = fixture();
    let (_, host) = &start_service(&home).await;
    let origin = dir.path().join("origin.git");
    let origin_url = origin.to_string_lossy().into_owned();
    git(
        dir.path(),
        &["init", "-q", "--bare", "-b", "main", "origin.git"],
    );
    git(&repo, &["remote", "add", "origin", &origin_url]);
    git(&repo, &["push", "-q", "-u", "origin", "main"]);
    git(&repo, &["remote", "set-head", "origin", "main"]);
    let checkout = host.project(&repo).await.unwrap().git();

    std::fs::write(repo.join("README.md"), "contract\nchanged\n").unwrap();
    let status = checkout.status().await.unwrap();
    assert_eq!(status.branch.as_deref(), Some("main"));
    assert!(status.repository && status.remote && status.default_branch);
    assert_eq!(status.changes.len(), 1);
    let (_, diff) = whole_diff(&checkout, DiffSource::WorkingTree).await;
    assert!(diff.contains("+changed"), "{diff}");

    checkout.create_branch("feature").await.unwrap();
    let refs = checkout.refs("feat", 0, 50).await.unwrap();
    assert!(refs.refs.iter().any(|r| r.name == "feature" && r.current));
    let ended = commit_and_push(&checkout, "Change the readme").await;
    assert!(matches!(ended, GitProgress::Finished { .. }), "{ended:?}");
    let status = checkout.status().await.unwrap();
    assert!(status.changes.is_empty() && status.upstream);
    assert_eq!(status.ahead, 0);
    assert_eq!(pushed_subject(&origin, "feature"), "Change the readme");
    let listed = checkout.remote_branch_page("", 0, 50).await.unwrap();
    let named =
        |b: &meta_harness_core::RemoteBranch| format!("{}/{} {}", b.remote, b.name, b.default);
    let mut branches: Vec<String> = listed.branches.iter().map(named).collect();
    branches.sort();
    assert_eq!(branches, ["origin/feature false", "origin/main true"]);

    checkout.switch("main").await.unwrap();
    let status = checkout.status().await.unwrap();
    assert_eq!(status.branch.as_deref(), Some("main"));
    let plain = dir.path().join("plain");
    std::fs::create_dir(&plain).unwrap();
    let plain_git = host.project(&plain).await.unwrap().git();
    assert!(!plain_git.status().await.unwrap().repository);
    plain_git.init().await.unwrap();
    assert!(plain_git.status().await.unwrap().repository);

    let destination = dir.path().join("cloned").to_string_lossy().into_owned();
    let cloned = host.clone_project(&origin_url, &destination).await.unwrap();
    assert_eq!(cloned.root, destination);
    assert!(Path::new(&destination).join("README.md").exists());
    let added = dir.path().join("added");
    std::fs::create_dir(&added).unwrap();
    git(&added, &["init", "-q"]);
    let url = "https://example.com/added.git";
    git(&added, &["remote", "add", "origin", url]);
    let listed = host.add_project(&added.to_string_lossy()).await.unwrap();
    assert_eq!(listed.root, added.to_string_lossy());
    assert_eq!(listed.remote_url.as_deref(), Some(url));
    let listing = tokio::time::timeout(Duration::from_millis(1500), host.projects());
    let projects = listing
        .await
        .expect("T3 said which projects have no remote");
    let plain = projects
        .unwrap()
        .into_iter()
        .filter(|project| project.remote_url.is_none());
    assert_eq!(plain.count(), 3);

    checkout.create_branch("compare").await.unwrap();
    std::fs::write(repo.join("README.md"), "contract\nbranch\n").unwrap();
    git(&repo, &["commit", "-qam", "Change the readme"]);
    std::fs::write(repo.join("README.md"), "contract\nbranch\nmore\n").unwrap();
    let status = checkout.status().await.unwrap();
    let branch = status
        .branch_changes
        .expect("T3 counts the branch against its base");
    assert_eq!(branch.base.as_deref(), Some("origin/main"));
    assert_eq!(
        (status.working_tree_lines.added, branch.lines.added),
        (1, 2)
    );
    let (_, diff) = whole_diff(&checkout, against(None, None)).await;
    assert!(diff.contains("+branch") && diff.contains("+more"), "{diff}");
    let (_, tip) = whole_diff(&checkout, against(Some("compare"), None)).await;
    assert!(tip.contains("+more") && !tip.contains("+branch"), "{tip}");
    let listed = checkout.branch_commits(None).await.unwrap();
    assert!(!listed.truncated);
    assert_eq!(listed.commits.len(), 1);
    assert_eq!(listed.commits[0].subject, "Change the readme");
    assert!(listed.commits[0].committed_ms.is_some());
    let commit = DiffSource::Commit(listed.commits[0].sha.clone());
    let (_, commit) = whole_diff(&checkout, commit).await;
    assert!(
        commit.contains("+branch") && !commit.contains("+more"),
        "{commit}"
    );
    large_diff(&checkout, &repo).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_without_git_takes_its_branch_once_it_has_one() {
    let dir = tempdir::Dir::new();
    let (_, host) = &start_service(&dir.path().join("t3")).await;
    let (own, through) = (dir.path().join("own"), dir.path().join("through"));
    tokio::join!(
        Box::pin(initial_branch(host, &own, false)),
        Box::pin(initial_branch(host, &through, true))
    );
}

async fn initial_branch(host: &remote::Host, folder: &Path, through_t3: bool) {
    let ended = |n| {
        move |s: &Snapshot| {
            let done = |t: &&Turn| t.status == TurnStatus::Completed;
            s.turns.iter().filter(done).count() >= n
        }
    };
    std::fs::create_dir(folder).unwrap();
    let project = host.project(folder).await.unwrap();
    let thread = project
        .start(start("first", Workspace::Checkout, Permissions::FullAccess))
        .await
        .unwrap();
    wait(&thread, ended(1)).await;
    if through_t3 {
        project.git().init().await.unwrap();
    } else {
        git(folder, &["init", "-q", "-b", "main"]);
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
    assert!(status.branch.is_some(), "through T3: {through_t3}");
    assert_eq!(branch(thread.id()), None, "through T3: {through_t3}");
    assert_eq!(
        branch(later.id()),
        status.branch,
        "through T3: {through_t3}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_host_without_a_github_login_says_so_and_refuses_each_issue_and_pull_request_call() {
    let (dir, repo, home) = fixture();
    git(
        &repo,
        &["remote", "add", "origin", "git@github.com:owner/repo.git"],
    );
    let mut config = service_config(&home);
    config.t3 = dir.path().join("offline-t3");
    let signed_out = r#"#!/bin/sh
unset GH_TOKEN GITHUB_TOKEN GH_ENTERPRISE_TOKEN GITHUB_ENTERPRISE_TOKEN
export HOME="$T3CODE_HOME" GH_CONFIG_DIR="$T3CODE_HOME/gh"
exec "$META_HARNESS_T3" "$@"
"#;
    std::fs::write(&config.t3, signed_out).unwrap();
    std::fs::set_permissions(&config.t3, std::fs::Permissions::from_mode(0o700)).unwrap();
    let (service, host) = start_with(config, &home).await;
    let status = host.github_status().await.unwrap();
    assert!(
        matches!(status, GitHubStatus::SignedOut | GitHubStatus::CliMissing),
        "{status:?}"
    );
    let lookup = host.lookup_repository("owner/").await.unwrap();
    assert_eq!(
        (lookup.repository, lookup.reason),
        (None, Some(ReadProblem::Other))
    );
    assert!(lookup.detail.is_some());

    let checkout = host.project(&repo).await.unwrap().git();
    checkout.status().await.unwrap();
    super::issues::check(&checkout, &repo).await;
    for projects in [Vec::new(), vec![repo.to_string_lossy().into_owned()]] {
        let query = PullRequestQuery {
            state: "open".to_owned(),
            involvement: "all".to_owned(),
            projects,
            ..PullRequestQuery::default()
        };
        let listed = checkout.pull_requests(&query).await.unwrap();
        assert!(listed.pull_requests.is_empty(), "{listed:?}");
        let unread = |problem: &String| problem.contains("could not be read");
        assert!(listed.problems.iter().any(unread), "{listed:?}");
    }
    assert_refused(checkout.pull_request(42).await, "getChangeRequest");
    assert_refused(checkout.pull_request_files(42, None).await, "getDiff");
    assert_refused(
        checkout.pull_request_files(42, Some("abc1234")).await,
        "ctivity",
    );
    let refused = "\"_tag\":\"PullRequest";
    let marks = vec![("README.md".to_owned(), true)];
    let approve = ReviewVerdict::Approve;
    assert_refused(
        checkout.submit_review(42, approve, "Good", &[], None).await,
        refused,
    );
    assert_refused(checkout.pull_request_threads(42).await, refused);
    assert_refused(checkout.pull_request_activity(42).await, refused);
    let artifacts = ArtifactPage {
        number: 42,
        head: Some("abc1234".to_owned()),
        page: 1,
    };
    assert_refused(checkout.pull_request_artifacts(&artifacts).await, refused);
    assert_refused(
        checkout
            .pull_request_artifact_html(&artifacts, 1, "2026-12-22T08:00:00Z")
            .await,
        refused,
    );
    assert_refused(checkout.pull_request_viewed(42).await, refused);
    assert_refused(checkout.set_pull_request_viewed(42, &marks).await, refused);
    assert_refused(
        checkout.pull_request_thread_comments(42, "t", "c").await,
        refused,
    );
    assert_refused(checkout.reply_to_thread(42, "t", "Done").await, refused);
    assert_refused(checkout.resolve_thread(42, "t", true).await, refused);
    assert_refused(checkout.update_comment(42, "c", "Renamed").await, refused);
    assert_refused(checkout.comment_on_pull_request(42, "Good").await, refused);
    assert_refused(checkout.review_guide(42).await, refused);
    let guides_off = "Review guides are off";
    assert_refused(checkout.generate_review_guide(42).await, guides_off);
    host.update_host_settings(&HostSettingsPatch {
        review_guides: Some(true),
        ..HostSettingsPatch::default()
    })
    .await
    .unwrap();
    assert!(host.host_settings().await.unwrap().review_guides);
    let past_the_switch = checkout.generate_review_guide(42).await.unwrap_err();
    assert!(!past_the_switch.contains(guides_off), "{past_the_switch}");
    assert!(past_the_switch.contains(refused), "{past_the_switch}");
    let merge = PullRequestAction {
        action: "merge".to_owned(),
        merge_method: Some("squash".to_owned()),
        expected_head_sha: Some("abc1234".to_owned()),
        stack: Some(StackHeads {
            number: 7,
            heads: vec![(42, "abc1234".to_owned())],
        }),
        ..PullRequestAction::default()
    };
    assert_refused(checkout.run_pull_request_action(42, &merge).await, refused);
    let edit = PullRequestEdit {
        title: Some("Renamed".to_owned()),
        ..PullRequestEdit::default()
    };
    assert_refused(checkout.update_pull_request(42, &edit).await, refused);
    assert_refused(
        checkout
            .react_to_pull_request(42, None, "heart", true)
            .await,
        refused,
    );
    assert_refused(checkout.reviewer_candidates(42, None).await, refused);
    let asked = [("u1".to_owned(), "user".to_owned())];
    assert_refused(checkout.request_reviewers(42, &asked, true).await, refused);
    assert_refused(checkout.label_candidates(42).await, refused);
    let bug = ["bug".to_owned()];
    assert_refused(
        checkout.set_pull_request_labels(42, &bug, true).await,
        refused,
    );
    let asked = [PullRequestAt {
        project: repo.to_string_lossy().into_owned(),
        repository: "owner/repo".to_owned(),
        number: 42,
    }];
    let sizes = checkout.pull_request_sizes(&asked).await.unwrap();
    assert_eq!(sizes, [None]);
    assert_refused(checkout.pull_request_stack(42).await, refused);
    checkout.forget_pull_request(42).await.unwrap();
    service.stop().await;
}
