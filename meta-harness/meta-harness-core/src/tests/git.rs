use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::mpsc::Receiver;

use super::fake_t3::{Fake, chunk, fail, ok};
use super::within;
use crate::git::{Git, GitAction, GitActionRequest, GitProgress};

pub(super) const SHELL: &str = "orchestration.subscribeShell";
const RUN: &str = "git.runStackedAction";

#[derive(Clone)]
pub(super) enum Reply {
    Value(Value),
    Fail(Value),
    Items(Vec<Value>),
}

pub(super) async fn answering(answers: Vec<(&'static str, Reply)>) -> Fake {
    let answered = std::sync::Mutex::new(Vec::new());
    Fake::start(move |tag, _, id| {
        let mut answered = answered.lock().unwrap();
        let earlier = answered.iter().filter(|known| *known == tag).count();
        answered.push(tag.to_owned());
        let mut known = answers.iter().filter(|(known, _)| *known == tag);
        let reply = known.clone().nth(earlier).or(known.next_back());
        match &reply.unwrap_or_else(|| panic!("T3 was asked for {tag}")).1 {
            Reply::Value(value) => vec![ok(id, value.clone())],
            Reply::Fail(error) => vec![fail(id, json!([{"_tag": "Fail", "error": error}]))],
            Reply::Items(items) if items.is_empty() => Vec::new(),
            Reply::Items(items) => vec![chunk(id, items.clone())],
        }
    })
    .await
}

pub(super) async fn checkout(answers: Vec<(&'static str, Reply)>) -> (Fake, Git) {
    let fake = answering(answers).await;
    let client = fake.client().await;
    let git = Git::new(client, "/repo".to_owned(), Some("thread-1".to_owned()));
    (fake, git)
}

pub(super) fn shell() -> Reply {
    shell_on("github.com", "github")
}

pub(super) fn shell_on(host: &str, provider: &str) -> Reply {
    let project = |id: &str, deleted: Value| {
        json!({"id": id, "title": "repo", "workspaceRoot": "/repo", "deletedAt": deleted,
            "repositoryIdentity": {"canonicalKey": format!("{host}/owner/repo"),
                "provider": provider, "owner": "owner", "name": "repo",
                "locator": {"remoteName": "origin",
                    "remoteUrl": "https://github.com/owner/repo.git"}}})
    };
    Reply::Items(vec![json!({"snapshot": {
        "projects": [project("project-0", json!("2026-11-01")), project("project-1", Value::Null)],
        "threads": [{"id": "thread-1", "projectId": "project-1"}],
    }})])
}

pub(super) fn extended(mut value: Value, fields: Value) -> Value {
    let fields = fields.as_object().unwrap().clone();
    value.as_object_mut().unwrap().extend(fields);
    value
}

fn local(file: &str) -> Value {
    json!({
        "isRepo": true, "hasPrimaryRemote": true, "isDefaultRef": true, "refName": "main", "headSha":"abc",
        "sourceControlProvider": {"name": "GitHub"},
        "workingTree": {"files": [{"path": file, "insertions": 2, "deletions": 1}],
            "insertions": 5, "deletions": 3},
        "branchChanges": {"baseRef": "origin/main", "insertions": 9, "deletions": 4},
    })
}

fn remote(behind: u64) -> Value {
    json!({"hasUpstream": true, "aheadCount": 0, "behindCount": behind, "aheadOfDefaultCount": 2,
        "pr": {"number": 42, "title": "Add", "url": "https://example.test/42", "state": "open",
            "isDraft": true, "baseRef": "main"}})
}

#[tokio::test(flavor = "multi_thread")]
async fn status_is_read_whole_and_watched_part_by_part_until_the_watcher_leaves() {
    let status = Reply::Value(extended(local("README.md"), remote(3)));
    let (fake, git) = checkout(vec![
        ("vcs.refreshStatus", status),
        ("subscribeVcsStatus", Reply::Items(Vec::new())),
    ])
    .await;
    assert_eq!(
        json!(git.status().await.unwrap()),
        json!({
            "repository": true, "branch": "main", "head_sha":"abc", "default_branch": true, "remote": true,
            "provider": "GitHub",
            "changes": [{"path": "README.md", "added": 2, "removed": 1}],
            "working_tree_lines": {"added": 5, "removed": 3},
            "branch_changes": {"base": "origin/main", "lines": {"added": 9, "removed": 4}},
            "upstream": true, "ahead": 0, "behind": 3, "ahead_of_default": 2,
            "pull_request": {"number": 42, "title": "Add", "url": "https://example.test/42",
                "state": "open", "draft": true, "base": "main"},
        })
    );
    let mut statuses = git.watch().await.unwrap();
    fake.received("subscribeVcsStatus", 1).await;
    fake.push(
        "subscribeVcsStatus",
        vec![
            json!({"_tag": "snapshot", "local": local("README.md"), "remote": remote(0)}),
            json!({"_tag": "localUpdated", "local": local("src/lib.rs")}),
            json!({"_tag": "unknown"}),
            json!({"_tag": "remoteUpdated", "remote": remote(3)}),
            json!({"_tag": "localUpdated", "local": {"refName": "feature"}}),
        ],
    );
    for (file, behind) in [("README.md", 0), ("src/lib.rs", 0), ("src/lib.rs", 3)] {
        let seen = statuses.recv().await.unwrap();
        assert_eq!((seen.changes[0].path.as_str(), seen.behind), (file, behind));
    }
    let switched = statuses.recv().await.unwrap();
    assert_eq!(switched.behind, 0);
    assert!(switched.pull_request.is_none());
    let id = fake.request_id("subscribeVcsStatus");
    drop(statuses);
    fake.interrupted(&id).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn each_checkout_command_sends_what_t3_expects_and_reads_its_answer() {
    let pulled = json!({"status": "pulled", "refName": "main", "upstreamRef": "origin/main"});
    let current = json!({"status": "skipped_up_to_date", "refName": "main", "upstreamRef": null});
    let prepared = json!({"branch": "feature", "worktreePath": "/wt"});
    let (fake, git) = checkout(vec![
        ("vcs.pull", Reply::Value(pulled)),
        ("vcs.pull", Reply::Value(current)),
        ("git.preparePullRequestThread", Reply::Value(prepared)),
        ("sourceControl.publishRepository", Reply::Value(json!({}))),
    ])
    .await;
    let prepare = "git.preparePullRequestThread";
    let publish = "sourceControl.publishRepository";
    for (answer, expected, tag, sent) in [
        (
            json!(git.pull().await.unwrap()),
            json!(["Pulled", "Updated main from origin/main"]),
            "vcs.pull",
            json!({}),
        ),
        (
            json!(git.pull().await.unwrap()),
            json!(["Already up to date", "main is already synchronized."]),
            "vcs.pull",
            json!({}),
        ),
        (
            json!(git.check_out_pull_request("#42", true).await.unwrap()),
            json!(["feature", "/wt"]),
            prepare,
            json!({"reference": "#42", "mode": "worktree", "threadId": "thread-1"}),
        ),
        (
            json!(git.check_out_pull_request("#42", false).await.unwrap()),
            json!(["feature", "/wt"]),
            prepare,
            json!({"reference": "#42", "mode": "local"}),
        ),
        (
            json!(git.publish("github", "o/r", true).await.unwrap()),
            Value::Null,
            publish,
            json!({"provider": "github", "repository": "o/r", "visibility": "public"}),
        ),
        (
            json!(git.publish("github", "o/r", false).await.unwrap()),
            Value::Null,
            publish,
            json!({"provider": "github", "repository": "o/r", "visibility": "private"}),
        ),
    ] {
        assert_eq!(answer, expected, "{tag}");
        let sent = extended(json!({"cwd": "/repo"}), sent);
        assert!(fake.payloads(tag).contains(&sent), "{tag}: {sent}");
    }
}

async fn acting() -> (Fake, Git) {
    checkout(vec![(RUN, Reply::Items(Vec::new()))]).await
}

fn request(action: GitAction) -> GitActionRequest {
    GitActionRequest {
        action,
        expected_branch: Some("feature".to_owned()),
        message: None,
        files: match action {
            GitAction::Push | GitAction::CreatePullRequest => None,
            _ => Some(vec!["README.md".to_owned()]),
        },
        feature_branch: false,
    }
}

async fn progress(mut receiver: Receiver<GitProgress>) -> Vec<GitProgress> {
    within("the action ends", async {
        let mut all = Vec::new();
        while let Some(step) = receiver.recv().await {
            all.push(step);
        }
        all
    })
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn checking_detached_head_before_a_commit_needs_no_remote_refresh() {
    let (fake, git) = checkout(vec![("vcs.refreshStatus", Reply::Value(local("a")))]).await;
    let mut asked = request(GitAction::Commit);
    asked.expected_branch = None;
    assert!(
        git.run(asked)
            .await
            .unwrap_err()
            .contains("no longer detached")
    );
    assert_eq!(fake.payloads("vcs.refreshStatus")[0]["localOnly"], true);
}

#[tokio::test(flavor = "multi_thread")]
async fn each_stacked_action_is_sent_under_its_t3_name_and_stops_with_its_listener() {
    let (fake, git) = acting().await;
    for (sent, (action, name)) in [
        (GitAction::Commit, "commit"),
        (GitAction::Push, "push"),
        (GitAction::CreatePullRequest, "create_pr"),
        (GitAction::CommitPush, "commit_push"),
        (GitAction::CommitPushPullRequest, "commit_push_pr"),
    ]
    .into_iter()
    .enumerate()
    {
        let receiver = git.run(request(action)).await.unwrap();
        fake.received(RUN, sent + 1).await;
        assert_eq!(fake.payloads(RUN)[sent]["action"], name);
        assert_eq!(fake.payloads(RUN)[sent]["expectedBranch"], "feature");
        let id = fake.request_id(RUN);
        drop(receiver);
        fake.interrupted(&id).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stacked_action_reports_its_phases_hooks_and_how_it_ended() {
    let (fake, git) = acting().await;
    let asked = GitActionRequest {
        message: Some("  ".to_owned()),
        files: Some(vec!["README.md".to_owned()]),
        feature_branch: true,
        ..request(GitAction::CommitPushPullRequest)
    };
    let receiver = git.run(asked).await.unwrap();
    fake.received(RUN, 1).await;
    let mut sent = fake.payloads(RUN).remove(0);
    assert!(sent["actionId"].take().is_string());
    assert_eq!(
        sent,
        json!({"actionId": null, "cwd": "/repo", "action": "commit_push_pr",
            "filePaths": ["README.md"], "expectedBranch":"feature", "featureBranch": true, "threadId": "thread-1"})
    );
    let finished = json!({"toast": {"title": "Committed 3f2a91c", "description": "to feature"},
        "pr": {"url": "https://example.test/1"}});
    fake.push(
        RUN,
        vec![
            json!({"kind": "action_started", "phases": ["commit", "push"]}),
            json!({"kind": "phase_started", "phase": "commit", "label": "Committing..."}),
            json!({"kind": "hook_started", "hookName": "pre-commit"}),
            json!({"kind": "hook_output", "text": "linting\nfailed: style"}),
            json!({"kind": "action_finished", "result": finished}),
            json!({"kind": "action_failed", "message": "not sent"}),
        ],
    );
    assert_eq!(
        progress(receiver).await,
        [
            GitProgress::Phase("Committing...".to_owned()),
            GitProgress::Hook("pre-commit".to_owned()),
            GitProgress::Output("failed: style".to_owned()),
            GitProgress::Finished {
                title: "Committed 3f2a91c".to_owned(),
                description: Some("to feature".to_owned()),
                pull_request: Some("https://example.test/1".to_owned()),
            },
        ]
    );

    let failed = json!({"kind": "action_failed", "message": "nothing to commit"});
    for reply in [
        Reply::Items(vec![failed]),
        Reply::Fail(json!("nothing to commit")),
    ] {
        let (fake, git) = checkout(vec![(RUN, reply)]).await;
        let asked = GitActionRequest {
            message: Some("fix".to_owned()),
            ..request(GitAction::Commit)
        };
        let ended = progress(git.run(asked).await.unwrap()).await;
        assert!(
            matches!(ended.as_slice(), [GitProgress::Failed(why)] if why.contains("nothing to commit")),
            "{ended:?}"
        );
        assert_eq!(fake.payloads(RUN)[0]["commitMessage"], "fix");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stacked_action_is_never_sent_again_after_t3_drops_the_connection() {
    let (fake, git) = acting().await;
    let receiver = git.run(request(GitAction::CommitPush)).await.unwrap();
    fake.received(RUN, 1).await;
    fake.drop_connection();
    let ended = progress(receiver).await;
    assert!(
        matches!(ended.as_slice(), [GitProgress::Failed(why)] if why.contains("connection")),
        "{ended:?}"
    );
    fake.accepted(2).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(fake.payloads(RUN).len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_open_pull_request_from_a_later_page_replaces_a_closed_one_of_its_branch() {
    let page = |number: u64, state: &str, next: Value| {
        Reply::Value(json!({"nextCursors": next,
            "entries": [{"number": number, "state": state, "headBranch": "feature", "repository": "owner/repo"}]}))
    };
    let (_fake, git) = checkout(vec![
        (SHELL, shell()),
        (
            "pullRequests.list",
            page(5, "closed", json!({"project-1": "page-2"})),
        ),
        ("pullRequests.list", page(42, "open", json!({}))),
        ("pullRequests.detail", Reply::Value(head_in("owner/repo"))),
        ("pullRequests.checks", Reply::Value(json!({}))),
        ("server.getConfig", Reply::Value(json!({}))),
    ])
    .await;
    let read = git.branch_pull_requests().await.unwrap();
    let heads = crate::remote::branch_heads::BranchHeads::default();
    let links = heads
        .verified(read.ambiguous, |number| git.pull_request(number))
        .await;
    assert_eq!(links.first().unwrap().number, 42);
}

fn head_in(repository: &str) -> Value {
    json!({"headBranch": "feature", "headRepositoryNameWithOwner": repository})
}

#[tokio::test(flavor = "multi_thread")]
async fn a_fork_cannot_claim_a_branch_with_the_same_name() {
    use crate::t3::answer::Answer;
    let (fake, git) = checkout(vec![
        (SHELL, shell()),
        (
            "pullRequests.list",
            Reply::Value(json!({"entries": [
                {"number": 1, "headBranch": "gone", "repository": "owner/repo"},
                {"number": 4, "headBranch": "other", "repository": "owner/repo"},
                {"number": 5, "headBranch": "other", "repository": "owner/repo"},
                {"number": 2, "headBranch": "feature", "repository": "owner/repo", "state": "open"},
                {"number": 3, "headBranch": "feature", "repository": "owner/repo", "state": "open"}
            ]})),
        ),
    ])
    .await;
    let read = git.branch_pull_requests().await.unwrap();
    assert_eq!(read.pull_requests.len(), 1);
    assert_eq!(read.pull_requests[0].number, 1);
    assert!(fake.payloads("pullRequests.detail").is_empty());
    let heads = crate::remote::branch_heads::BranchHeads::default();
    let calls = &std::cell::Cell::new(0);
    let lookup = |number| async move {
        calls.set(calls.get() + 1);
        tokio::task::yield_now().await;
        assert!(calls.get() >= 2);
        let head = head_in(if number == 2 {
            "fork/repo"
        } else {
            "OWNER/REPO"
        });
        Ok(crate::PullRequestDetail::of(&head))
    };
    let mut both = read.ambiguous_on(&["feature".to_owned()]);
    for _ in 0..2 {
        let linked = heads.verified(both.clone(), lookup).await;
        assert_eq!(linked.len(), 1);
        assert_eq!(linked[0].number, 3);
    }
    assert_eq!(calls.get(), 2);
    let mut single = crate::BranchPullRequests {
        pull_requests: both.clone(),
        ..Default::default()
    };
    heads.apply(&mut single);
    assert_eq!(single.pull_requests.len(), 1);
    assert_eq!(single.pull_requests[0].number, 3);
    both[0].updated = "newer".into();
    heads.verified(both, lookup).await;
    assert_eq!(calls.get(), 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn branch_links_need_no_ref_scan_or_head_repository_for_a_unique_name() {
    for provider in ["github", "gitlab", "azure-devops"] {
        let failed_page = if provider == "github" {
            Reply::Value(json!({"errors": [{"reason": "not-found"}]}))
        } else {
            Reply::Fail(json!("later page failed"))
        };
        let (fake, git) = checkout(vec![
            (SHELL, shell_on("example.test", provider)),
            ("vcs.listRefs", Reply::Value(json!({"nextCursor": 1}))),
            ("vcs.listRefs", Reply::Fail(json!("later page failed"))),
            (
                "pullRequests.list",
                Reply::Value(json!({"entries": [
                {"number": 7, "headBranch": "feature", "repository": "Owner/Repo", "state": "open"}
            ], "nextCursors": {"project-1": "page-2"}})),
            ),
            ("pullRequests.list", failed_page),
            (
                "pullRequests.detail",
                Reply::Value(json!({"headBranch":"feature"})),
            ),
        ])
        .await;
        let read = git.branch_pull_requests().await.unwrap();
        assert_eq!(read.pull_requests[0].number, 7);
        assert!(read.problems.is_empty());
        assert!(read.reason.is_none());
        assert!(fake.payloads("pullRequests.detail").is_empty());
        assert!(fake.payloads("vcs.listRefs").is_empty());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_push_is_refused_when_the_reviewed_branch_has_moved() {
    let fake = Fake::start(|tag, sent, id| {
        assert_eq!(tag, RUN);
        let event = if sent["expectedBranch"] == "feature" {
            json!({"kind":"action_failed","message":"feature is no longer checked out"})
        } else {
            json!({"kind":"action_finished","result":{"toast":{"title":"Pushed main"}}})
        };
        vec![chunk(id, vec![event])]
    })
    .await;
    let git = Git::new(fake.client().await, "/repo".to_owned(), None);
    let steps = progress(git.run(request(GitAction::Push)).await.unwrap()).await;
    assert!(
        matches!(steps.as_slice(), [GitProgress::Failed(why)] if why.contains("feature")),
        "{steps:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_empty_commit_selection_never_stages_the_whole_checkout() {
    let (fake, git) = acting().await;
    for files in [None, Some(Vec::new())] {
        let asked = GitActionRequest {
            files,
            ..request(GitAction::Commit)
        };
        assert!(git.run(asked).await.is_err());
    }
    assert!(fake.payloads(RUN).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn finishing_an_operation_commits_the_whole_index_without_a_pathspec() {
    let (fake, git) = acting().await;
    let asked = serde_json::from_value(json!({
        "action": "FinishOperation", "expected_branch": "feature", "message": "Resolve",
        "feature_branch": false
    }))
    .unwrap();
    let _stream = git.run(asked).await.unwrap();
    fake.received(RUN, 1).await;
    let sent = &fake.payloads(RUN)[0];
    assert_eq!(sent["action"], "commit");
    assert_eq!(sent["expectedBranch"], "feature");
    assert_eq!(sent["commitMessage"], "Resolve");
    assert!(sent.get("filePaths").is_none());
}

#[tokio::test]
async fn git_watch_follows_the_thread_into_its_worktree() {
    use super::thread::{event, follow_answering, projection};
    let initial = projection(json!({}));
    let mut moved = initial["thread"].clone();
    moved["worktreePath"] = json!("/wt");
    let (fake, thread) = follow_answering(initial, 1, |tag, payload, id| {
        if tag != "subscribeVcsStatus" {
            return Vec::new();
        }
        let status = local(payload["cwd"].as_str().unwrap());
        vec![chunk(id, vec![json!({"_tag":"snapshot", "local":status})])]
    })
    .await;
    let mut statuses = thread.git().watch().await.unwrap();
    assert_eq!(statuses.recv().await.unwrap().changes[0].path, "/repo");
    fake.send_events(vec![event(2, "thread.updated", moved)]);
    let next = within("status of the worktree", statuses.recv())
        .await
        .unwrap();
    assert_eq!(next.changes[0].path, "/wt");
}
