use std::path::PathBuf;
use std::time::Duration;

use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

use super::fake_t3::{Fake, chunk, fail, ok};
use super::within;
use crate::git::{
    BranchChanges, BranchPullRequest, ChangedFile, FileEntry, Git, GitAction, GitActionRequest,
    GitProgress, GitStatus, LineCount, ReadProblem, ResolvedPullRequest,
};

const CWD: &str = "/repo";

pub(super) async fn checkout_in(
    answer: impl Fn(&str, &Value, &str) -> Vec<Message> + Send + 'static,
    thread: Option<&str>,
) -> (Fake, Git) {
    let fake = Fake::start(answer).await;
    let client = fake.client().await;
    (
        fake,
        Git::new(client, CWD.to_owned(), thread.map(str::to_owned)),
    )
}

async fn checkout(
    answer: impl Fn(&str, &Value, &str) -> Vec<Message> + Send + 'static,
) -> (Fake, Git) {
    checkout_in(answer, None).await
}

fn local(file: &str) -> Value {
    json!({
        "isRepo": true, "hasPrimaryRemote": true, "isDefaultRef": true, "refName": "main",
        "sourceControlProvider": {"name": "GitHub"},
        "workingTree": {"files": [{"path": file, "insertions": 2, "deletions": 1}],
            "insertions": 2, "deletions": 1},
    })
}

fn remote(behind: u64, pull_request: Value) -> Value {
    json!({
        "hasUpstream": true, "aheadCount": 0, "behindCount": behind, "aheadOfDefaultCount": 2,
        "pr": pull_request,
    })
}

fn merged(mut local: Value, remote: Value) -> Value {
    local
        .as_object_mut()
        .unwrap()
        .extend(remote.as_object().unwrap().clone());
    local
}

fn github_shell() -> Value {
    json!({"snapshot": {
        "projects": [{"id": "project-1", "workspaceRoot": CWD, "deletedAt": null,
            "repositoryIdentity": {"canonicalKey": "github.com/owner/repo", "provider": "github",
                "owner": "owner", "name": "repo"}}],
        "threads": [],
    }})
}

fn remote_ref(name: &str) -> Value {
    let remote = name.split('/').next().unwrap_or_default();
    json!({"name": name, "isRemote": true, "remoteName": remote, "current": false,
        "isDefault": name == "origin/main", "worktreePath": null, "upstreamRef": null})
}

fn refs_page(names: &[&str]) -> Value {
    json!({"refs": names.iter().map(|name| remote_ref(name)).collect::<Vec<_>>(),
        "nextCursor": null, "totalCount": names.len(), "isRepo": true,
        "hasPrimaryRemote": true, "isAtRepositoryRoot": true})
}

fn pull_request_entry(number: u64, head: &str, checks: &str) -> Value {
    json!({"projectId": "project-1", "repository": "owner/repo", "number": number,
        "title": "Change it", "url": format!("https://github.com/owner/repo/pull/{number}"),
        "state": "open", "isDraft": false, "headBranch": head, "baseBranch": "main",
        "author": null, "createdAt": "2026-11-15T10:00:00.000Z",
        "updatedAt": "2026-11-16T10:00:00.000Z", "checksState": checks, "reviewDecision": null,
        "labels": [], "viewerReviewRequested": false})
}

fn pull_requests_page(entries: Vec<Value>, next: Value) -> Value {
    json!({"viewers": {}, "providers": [], "errors": [], "truncated": false,
        "nextCursors": next, "entries": entries})
}

#[tokio::test(flavor = "multi_thread")]
async fn remote_branches_are_the_refs_of_the_projects_remote_with_their_default() {
    let mut shell = github_shell();
    shell["snapshot"]["projects"][0]["repositoryIdentity"]["locator"] = json!({"source": "git-remote", "remoteName": "origin",
            "remoteUrl": "https://github.com/owner/repo.git"});
    let (fake, git) = checkout(move |tag, _, id| match tag {
        "orchestration.subscribeShell" => vec![chunk(id, vec![shell.clone()])],
        "vcs.listRefs" => vec![ok(
            id,
            refs_page(&["origin/main", "origin/feature", "fork/feature"]),
        )],
        other => panic!("the branches page asked T3 for {other}"),
    })
    .await;
    let listed = git.remote_branches("", 0, 50).await.unwrap();
    let names: Vec<(&str, &str, bool)> = listed
        .branches
        .iter()
        .map(|branch| (branch.name.as_str(), branch.remote.as_str(), branch.default))
        .collect();
    assert_eq!(
        names,
        [("main", "origin", true), ("feature", "origin", false)]
    );
    assert_eq!(fake.payloads("vcs.listRefs")[0]["refKind"], "remote");
}

#[tokio::test(flavor = "multi_thread")]
async fn branch_pull_requests_are_read_across_pages_with_one_project_lookup() {
    let (fake, git) = checkout(move |tag, payload, id| match tag {
        "orchestration.subscribeShell" => vec![chunk(id, vec![github_shell()])],
        "pullRequests.list" => {
            if payload["cursors"] == json!({"project-1": "page-2"}) {
                vec![ok(
                    id,
                    pull_requests_page(
                        vec![pull_request_entry(42, "feature", "failing")],
                        json!({}),
                    ),
                )]
            } else {
                assert!(payload.get("cursors").is_none(), "{payload}");
                vec![ok(
                    id,
                    pull_requests_page(
                        vec![pull_request_entry(7, "other", "passing")],
                        json!({"project-1": "page-2"}),
                    ),
                )]
            }
        }
        other => panic!("the branches page asked T3 for {other}"),
    })
    .await;
    let read = git.branch_pull_requests().await.unwrap();
    let heads: Vec<(&str, u64, Option<&str>)> = read
        .pull_requests
        .iter()
        .map(|pull| {
            (
                pull.head.as_str(),
                pull.number,
                pull.checks_state.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        heads,
        [
            ("other", 7, Some("passing")),
            ("feature", 42, Some("failing"))
        ]
    );
    assert_eq!(fake.payloads("pullRequests.list").len(), 2);
    assert_eq!(fake.payloads("orchestration.subscribeShell").len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_open_pull_request_on_a_branch_wins_over_a_closed_or_merged_one_in_any_order() {
    let mut closed = pull_request_entry(5, "feature", "passing");
    closed["state"] = json!("closed");
    let mut merged = pull_request_entry(9, "other", "passing");
    merged["state"] = json!("merged");
    let mut late_closed = pull_request_entry(3, "feature", "passing");
    late_closed["state"] = json!("closed");
    let (_, git) = checkout(move |tag, payload, id| match tag {
        "orchestration.subscribeShell" => vec![chunk(id, vec![github_shell()])],
        "pullRequests.list" => {
            if payload["cursors"] == json!({"project-1": "page-2"}) {
                vec![ok(
                    id,
                    pull_requests_page(
                        vec![
                            pull_request_entry(42, "feature", "failing"),
                            pull_request_entry(10, "other", "passing"),
                            late_closed.clone(),
                        ],
                        json!({}),
                    ),
                )]
            } else {
                vec![ok(
                    id,
                    pull_requests_page(
                        vec![closed.clone(), merged.clone()],
                        json!({"project-1": "page-2"}),
                    ),
                )]
            }
        }
        other => panic!("the branches page asked T3 for {other}"),
    })
    .await;
    let read = git.branch_pull_requests().await.unwrap();
    let found: Vec<(&str, u64, &str)> = read
        .pull_requests
        .iter()
        .map(|pull| (pull.head.as_str(), pull.number, pull.state.as_str()))
        .collect();
    assert_eq!(found, [("feature", 42, "open"), ("other", 10, "open")]);
}

#[tokio::test(flavor = "multi_thread")]
async fn branch_pull_requests_say_why_github_cannot_list_them() {
    let cause = json!([{"_tag": "Fail", "error": {
        "_tag": "PullRequestUnavailableError", "reason": "cli-missing",
        "provider": "github", "requirement": "Install the GitHub CLI.",
        "listResult": {"viewers": {}, "providers": [], "truncated": false, "nextCursors": {},
            "entries": [], "errors": []},
    }}]);
    let (_fake, git) = checkout(move |tag, _, id| match tag {
        "orchestration.subscribeShell" => vec![chunk(id, vec![github_shell()])],
        "pullRequests.list" => vec![fail(id, cause.clone())],
        other => panic!("the branches page asked T3 for {other}"),
    })
    .await;
    let read = git.branch_pull_requests().await.unwrap();
    assert!(read.pull_requests.is_empty());
    assert_eq!(read.reason, Some(ReadProblem::CliMissing));
    assert_eq!(read.problems, ["Install the GitHub CLI."]);
}

#[tokio::test(flavor = "multi_thread")]
async fn status_reports_the_checkout_and_its_pull_request() {
    let pull_request = json!({"number": 42, "title": "Add", "url": "https://example.test/pull/42",
        "state": "open", "isDraft": true, "baseRef": "main"});
    let mut checkout_status = local("README.md");
    checkout_status["workingTree"]["insertions"] = json!(5);
    checkout_status["workingTree"]["deletions"] = json!(3);
    checkout_status["branchChanges"] =
        json!({"baseRef": "origin/main", "insertions": 9, "deletions": 4});
    let status = merged(checkout_status, remote(3, pull_request));
    let (fake, git) = checkout(move |_, _, id| vec![ok(id, status.clone())]).await;
    assert_eq!(
        git.status().await.unwrap(),
        GitStatus {
            repository: true,
            branch: Some("main".to_owned()),
            default_branch: true,
            remote: true,
            provider: Some("GitHub".to_owned()),
            changes: vec![ChangedFile {
                path: "README.md".to_owned(),
                added: 2,
                removed: 1
            }],
            working_tree_lines: LineCount {
                added: 5,
                removed: 3,
            },
            branch_changes: Some(BranchChanges {
                base: Some("origin/main".to_owned()),
                lines: LineCount {
                    added: 9,
                    removed: 4,
                },
            }),
            upstream: true,
            ahead: 0,
            behind: 3,
            ahead_of_default: Some(2),
            pull_request: Some(BranchPullRequest {
                number: 42,
                title: "Add".to_owned(),
                url: "https://example.test/pull/42".to_owned(),
                state: "open".to_owned(),
                draft: true,
                base: "main".to_owned(),
            }),
        }
    );
    assert_eq!(
        fake.payloads("vcs.refreshStatus"),
        vec![json!({"cwd": CWD})]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn watch_reports_each_change_of_the_status_and_ends_when_dropped() {
    let (fake, git) = checkout(|_, _, _| Vec::new()).await;
    let mut statuses = git.watch().await.unwrap();
    fake.received("subscribeVcsStatus", 1).await;
    fake.push(
        "subscribeVcsStatus",
        vec![
            json!({"_tag": "snapshot", "local": local("README.md"), "remote": remote(0, Value::Null)}),
            json!({"_tag": "localUpdated", "local": local("src/lib.rs")}),
            json!({"_tag": "unknown"}),
            json!({"_tag": "remoteUpdated", "remote": remote(3, Value::Null)}),
        ],
    );
    let mut seen = Vec::new();
    for _ in 0..3 {
        seen.push(statuses.recv().await.unwrap());
    }
    let shown: Vec<_> = seen
        .iter()
        .map(|s| (s.changes[0].path.as_str(), s.behind))
        .collect();
    assert_eq!(
        shown,
        vec![("README.md", 0), ("src/lib.rs", 0), ("src/lib.rs", 3)]
    );
    assert_eq!(
        fake.payloads("subscribeVcsStatus"),
        vec![json!({"cwd": CWD, "includeRemote": true})]
    );
    let id = fake.request_id("subscribeVcsStatus");
    drop(statuses);
    fake.interrupted(&id).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn files_and_folders_are_searched_under_the_checkout() {
    let page = json!({
        "entries": [
            {"path": "src/main.rs", "kind": "file"},
            {"path": "src", "kind": "directory"},
        ],
        "truncated": false,
    });
    let (fake, git) = checkout(move |_, _, id| vec![ok(id, page.clone())]).await;
    let entries = git.search_entries("ma", 5).await.unwrap();
    assert_eq!(
        entries,
        vec![
            FileEntry {
                path: "src/main.rs".to_owned(),
                directory: false,
                ignored: false,
            },
            FileEntry {
                path: "src".to_owned(),
                directory: true,
                ignored: false,
            },
        ]
    );
    assert_eq!(
        fake.payloads("projects.searchEntries"),
        vec![json!({"cwd": CWD, "query": "ma", "limit": 5})]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn pull_says_whether_it_pulled_or_was_up_to_date() {
    let cases = [
        (
            json!({"status": "pulled", "refName": "main", "upstreamRef": "origin/main"}),
            "Pulled",
            "Updated main from origin/main",
        ),
        (
            json!({"status": "skipped_up_to_date", "refName": "main", "upstreamRef": null}),
            "Already up to date",
            "main is already synchronized.",
        ),
    ];
    for (reply, title, body) in cases {
        let (_, git) = checkout(move |_, _, id| vec![ok(id, reply.clone())]).await;
        assert_eq!(
            git.pull().await.unwrap(),
            (title.to_owned(), body.to_owned())
        );
    }
}

fn action(mut item: Value) -> Value {
    item["actionId"] = json!("action-1");
    item
}

async fn progress(mut receiver: tokio::sync::mpsc::Receiver<GitProgress>) -> Vec<GitProgress> {
    let mut all = Vec::new();
    while let Some(step) = receiver.recv().await {
        all.push(step);
    }
    all
}

fn request(action: GitAction, message: Option<&str>) -> GitActionRequest {
    GitActionRequest {
        action,
        message: message.map(str::to_owned),
        files: None,
        feature_branch: false,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn every_stacked_action_is_sent_under_its_t3_name() {
    let (fake, git) = checkout(|_, _, _| Vec::new()).await;
    let actions = [
        (GitAction::Commit, "commit"),
        (GitAction::Push, "push"),
        (GitAction::CreatePullRequest, "create_pr"),
        (GitAction::CommitPush, "commit_push"),
        (GitAction::CommitPushPullRequest, "commit_push_pr"),
    ];
    for (count, (action, name)) in actions.into_iter().enumerate() {
        let _progress = git.run(request(action, None)).await.unwrap();
        fake.received("git.runStackedAction", count + 1).await;
        assert_eq!(fake.payloads("git.runStackedAction")[count]["action"], name);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn dropping_an_idle_action_stops_its_t3_subscription_without_another_event() {
    let (fake, git) = checkout(|_, _, _| Vec::new()).await;
    let receiver = git.run(request(GitAction::Commit, None)).await.unwrap();
    fake.received("git.runStackedAction", 1).await;
    let id = fake.request_id("git.runStackedAction");
    drop(receiver);
    fake.interrupted(&id).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stacked_action_reports_its_phases_hooks_and_result() {
    let (fake, git) = checkout_in(|_, _, _| Vec::new(), Some("thread-1")).await;
    let receiver = git
        .run(GitActionRequest {
            action: GitAction::CommitPushPullRequest,
            message: Some("  ".to_owned()),
            files: Some(vec!["README.md".to_owned()]),
            feature_branch: true,
        })
        .await
        .unwrap();
    fake.received("git.runStackedAction", 1).await;
    let mut sent = fake.payloads("git.runStackedAction").remove(0);
    sent.as_object_mut().unwrap().remove("actionId");
    assert_eq!(
        sent,
        json!({"cwd": CWD, "action": "commit_push_pr", "filePaths": ["README.md"], "featureBranch": true,
            "threadId": "thread-1"})
    );
    fake.push(
        "git.runStackedAction",
        vec![
            action(json!({"kind": "action_started", "phases": ["commit", "push"]})),
            action(json!({"kind": "phase_started", "phase": "commit", "label": "Committing..."})),
            action(json!({"kind": "hook_started", "hookName": "pre-commit"})),
            action(json!({"kind": "hook_output", "hookName": "pre-commit", "stream": "stdout",
                "text": "linting\nfailed: style"})),
            action(json!({"kind": "hook_finished", "hookName": "pre-commit", "exitCode": 1, "durationMs": 5})),
            action(json!({"kind": "phase_started", "phase": "push", "label": "Pushing..."})),
            action(json!({"kind": "action_finished", "result": {
                "action": "commit_push_pr",
                "toast": {"title": "Committed 3f2a91c", "description": "to feature",
                    "cta": {"kind": "none"}},
                "pr": {"url": "https://example.test/pull/1"},
            }})),
            action(json!({"kind": "action_failed", "phase": null, "message": "not sent"})),
        ],
    );
    assert_eq!(
        progress(receiver).await,
        vec![
            GitProgress::Phase("Committing...".to_owned()),
            GitProgress::Hook("pre-commit".to_owned()),
            GitProgress::Output("failed: style".to_owned()),
            GitProgress::Phase("Pushing...".to_owned()),
            GitProgress::Finished {
                title: "Committed 3f2a91c".to_owned(),
                description: Some("to feature".to_owned()),
                pull_request: Some("https://example.test/pull/1".to_owned()),
            },
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stacked_action_that_fails_says_why_and_ends() {
    let (fake, git) = checkout(|_, _, _| Vec::new()).await;
    let receiver = git
        .run(GitActionRequest {
            action: GitAction::Commit,
            message: Some("fix".to_owned()),
            files: None,
            feature_branch: false,
        })
        .await
        .unwrap();
    fake.received("git.runStackedAction", 1).await;
    fake.push(
        "git.runStackedAction",
        vec![
            json!({"kind": "action_failed", "phase": "commit", "message": "nothing to commit",
            "actionId": "action-1"}),
        ],
    );
    assert_eq!(
        progress(receiver).await,
        vec![GitProgress::Failed("nothing to commit".to_owned())]
    );
    let sent = &fake.payloads("git.runStackedAction")[0];
    assert_eq!(sent["commitMessage"], "fix");
    assert!(sent.get("filePaths").is_none() && sent.get("featureBranch").is_none());

    let (_fake, git) = checkout(|_, _, id| {
        vec![fail(
            id,
            json!({"_tag": "Fail", "error": "nothing to commit"}),
        )]
    })
    .await;
    let receiver = git.run(request(GitAction::Commit, None)).await.unwrap();
    let ended = within("the action ends", progress(receiver)).await;
    assert!(
        matches!(ended.as_slice(), [GitProgress::Failed(message)] if message.contains("nothing to commit")),
        "{ended:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pull_request_reference_resolves_and_checks_out_in_the_thread_or_locally() {
    let pull = json!({"pullRequest": {"number": 42, "title": "Add", "url": "https://example.test/pull/42",
        "baseBranch": "main", "headBranch": "feature", "state": "open"}});
    let in_worktree = json!({"branch": "feature", "worktreePath": "/repo/wt"});
    let in_folder = json!({"branch": "feature", "worktreePath": null});
    let fake = Fake::start(move |tag, payload, id| {
        let reply = match tag {
            "git.resolvePullRequest" => pull.clone(),
            "git.preparePullRequestThread" if payload["mode"] == "worktree" => in_worktree.clone(),
            _ => in_folder.clone(),
        };
        vec![ok(id, reply)]
    })
    .await;
    let client = fake.client().await;
    let git = Git::new(client.clone(), CWD.to_owned(), Some("thread-1".to_owned()));
    assert_eq!(
        git.resolve_pull_request("#42").await.unwrap(),
        ResolvedPullRequest {
            number: 42,
            title: "Add".to_owned(),
            url: "https://example.test/pull/42".to_owned(),
            base: "main".to_owned(),
            head: "feature".to_owned(),
            state: "open".to_owned(),
        }
    );
    assert_eq!(
        git.check_out_pull_request("#42", true).await.unwrap(),
        ("feature".to_owned(), Some(PathBuf::from("/repo/wt")))
    );
    let local = Git::new(client, CWD.to_owned(), Some("thread-1".to_owned()));
    assert_eq!(
        local.check_out_pull_request("#42", false).await.unwrap(),
        ("feature".to_owned(), None)
    );
    assert_eq!(
        fake.payloads("git.resolvePullRequest"),
        vec![json!({"cwd": CWD, "reference": "#42"})]
    );
    let prepared = fake.payloads("git.preparePullRequestThread");
    assert_eq!(
        prepared[0],
        json!({"cwd": CWD, "reference": "#42", "mode": "worktree", "threadId": "thread-1"})
    );
    assert_eq!(
        prepared[1],
        json!({"cwd": CWD, "reference": "#42", "mode": "local"})
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn publishing_names_the_provider_repository_and_visibility() {
    let (fake, git) = checkout(|_, _, id| vec![ok(id, json!({}))]).await;
    git.publish("github", "owner/repo", true).await.unwrap();
    git.publish("github", "owner/private", false).await.unwrap();
    assert_eq!(
        fake.payloads("sourceControl.publishRepository"),
        vec![
            json!({"cwd": CWD, "provider": "github", "repository": "owner/repo", "visibility": "public"}),
            json!({"cwd": CWD, "provider": "github", "repository": "owner/private", "visibility": "private"}),
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stacked_action_is_never_sent_again_after_t3_drops_the_connection() {
    let (fake, git) = checkout_in(|_, _, _| Vec::new(), None).await;
    let receiver = git.run(request(GitAction::CommitPush, None)).await.unwrap();
    fake.received("git.runStackedAction", 1).await;
    fake.drop_connection();
    let ended = within("the action ends with the connection", progress(receiver)).await;
    assert!(
        matches!(ended.as_slice(), [GitProgress::Failed(message)] if message.contains("connection")),
        "{ended:?}"
    );
    fake.accepted(2).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(fake.payloads("git.runStackedAction").len(), 1);
}
